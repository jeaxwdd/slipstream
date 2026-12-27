//! In-memory index of file names on the fixed drives. Built while the window is open, dropped when it closes.
use memchr::memmem;
use serde::Serialize;
use std::{
    fs,
    sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, Arc, Condvar, Mutex, RwLock},
};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};

const ROOT: u32 = u32::MAX;
const CHUNK: usize = 8192;

struct Entry { fold_end: u32, name_end: u32, parent: u32, dir: bool, size: u64 }
/// `fold` holds lowercase names, one per line, so one pass over plain text finds every match.
#[derive(Default)]
struct Chunk { fold: String, names: String, entries: Vec<Entry> }

#[derive(Default)]
struct Work { dirs: Vec<(u32, Box<str>)>, queue: Vec<u32>, busy: usize }
#[derive(Default)]
struct Index {
    work: Mutex<Work>,
    wake: Condvar,
    chunks: RwLock<Vec<Arc<Chunk>>>,
    count: AtomicU64,
    done: AtomicBool,
    stop: AtomicBool,
}
static INDEX: Mutex<Option<Arc<Index>>> = Mutex::new(None);

#[derive(Serialize)]
pub struct Hit { name: String, folder: String, size: u64, dir: bool }
#[derive(Serialize)]
pub struct State { count: u64, done: bool, compared: u32 }

/// Lowercase, with the Turkish dotted and dotless i treated as one letter.
fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').map(|c| if c == 'ı' { 'i' } else { c }).collect()
}

impl Chunk {
    fn push(&mut self, name: &str, parent: u32, dir: bool, size: u64) {
        self.fold += &fold(name);
        self.fold.push('\n');
        self.names += name;
        self.entries.push(Entry { fold_end: self.fold.len() as u32, name_end: self.names.len() as u32, parent, dir, size });
    }
    fn fold_of(&self, i: usize) -> &str {
        let a = if i == 0 { 0 } else { self.entries[i - 1].fold_end };
        &self.fold[a as usize..self.entries[i].fold_end as usize - 1]
    }
    fn name(&self, i: usize) -> &str {
        let a = if i == 0 { 0 } else { self.entries[i - 1].name_end };
        &self.names[a as usize..self.entries[i].name_end as usize]
    }
}

impl Index {
    fn path(work: &Work, mut id: u32) -> String {
        let mut parts = vec![];
        while id != ROOT {
            let (parent, name) = &work.dirs[id as usize];
            parts.push(&**name);
            id = *parent;
        }
        parts.reverse();
        let p = parts.join("\\");
        if parts.len() == 1 { p + "\\" } else { p }
    }

    fn worker(&self) {
        let mut chunk = Chunk::default();
        loop {
            let (id, path) = {
                let mut w = self.work.lock().unwrap();
                loop {
                    if self.stop.load(Relaxed) { return }
                    if let Some(id) = w.queue.pop() {
                        w.busy += 1;
                        break (id, Self::path(&w, id));
                    }
                    if w.busy == 0 {
                        drop(w);
                        self.wake.notify_all();
                        self.publish(&mut chunk);
                        return;
                    }
                    w = self.wake.wait(w).unwrap();
                }
            };
            let mut subdirs = vec![];
            for e in fs::read_dir(&path).into_iter().flatten().flatten() {
                // On Windows this comes from the listing itself, with no extra disk access.
                let Ok(m) = e.metadata() else { continue };
                let name = e.file_name().to_string_lossy().into_owned();
                if skip(&path, &name) { continue }
                chunk.push(&name, id, m.is_dir(), if m.is_dir() { 0 } else { m.len() });
                if m.is_dir() { subdirs.push(name.into_boxed_str()) } // links are not followed
            }
            if chunk.entries.len() >= CHUNK { self.publish(&mut chunk) }
            let mut w = self.work.lock().unwrap();
            for name in subdirs {
                let new = w.dirs.len() as u32;
                w.dirs.push((id, name));
                w.queue.push(new);
            }
            w.busy -= 1;
            drop(w);
            self.wake.notify_all();
        }
    }
    fn publish(&self, c: &mut Chunk) {
        self.count.fetch_add(c.entries.len() as u64, Relaxed);
        if !c.entries.is_empty() { self.chunks.write().unwrap().push(Arc::new(std::mem::take(c))) }
    }

    /// Best `limit` entries by `rank` (lower is better), looking only at entries `pick` returns.
    fn best<K: Ord>(&self, limit: usize, scan: impl Fn(&Chunk, &mut dyn FnMut(usize, K))) -> Vec<Hit> {
        let chunks = self.chunks.read().unwrap().clone();
        let mut all: Vec<(K, usize, usize)> = vec![];
        for (ci, c) in chunks.iter().enumerate() {
            scan(c, &mut |i, k| all.push((k, ci, i)));
        }
        if all.len() > limit {
            all.select_nth_unstable(limit);
            all.truncate(limit);
        }
        all.sort_unstable();
        let w = self.work.lock().unwrap();
        all.into_iter().map(|(_, ci, i)| {
            let e = &chunks[ci].entries[i];
            Hit { name: chunks[ci].name(i).into(), folder: Self::path(&w, e.parent), size: e.size, dir: e.dir }
        }).collect()
    }

    fn find(&self, query: &str, kind: &str) -> Vec<Hit> {
        let q = fold(query);
        let mut terms: Vec<&str> = q.split_whitespace().collect();
        terms.sort_by_key(|t| std::cmp::Reverse(t.len()));
        let Some((first, rest)) = terms.split_first() else { return vec![] };
        let (finder, whole) = (memmem::Finder::new(first.as_bytes()), q.trim());
        self.best(100, |c, add| {
            let (text, mut at, mut i) = (c.fold.as_bytes(), 0, 0);
            while let Some(p) = finder.find(&text[at..]) {
                let pos = (at + p) as u32;
                i += c.entries[i..].partition_point(|e| e.fold_end <= pos);
                at = c.entries[i].fold_end as usize; // one hit per name is enough
                let (name, dir) = (c.fold_of(i), c.entries[i].dir);
                if rest.iter().all(|t| name.contains(t)) && is_kind(name, dir, kind) {
                    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
                    let rank = if name == whole || stem == whole { 0 } else if name.starts_with(whole) { 1 } else { 2 };
                    add(i, (rank, name.len()));
                }
                if at >= text.len() { break }
            }
        })
    }
}

fn skip(parent: &str, name: &str) -> bool {
    (parent.len() == 3 && (name.starts_with('$') || name == "System Volume Information"))
        || (name.eq_ignore_ascii_case("WinSxS") && parent.len() == 10) // duplicates of system files
}
fn is_kind(name: &str, dir: bool, kind: &str) -> bool {
    let list: &[&str] = match kind {
        "folders" => return dir,
        "pictures" => &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "heic", "psd"],
        "videos" => &["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v"],
        "documents" => &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "odt", "rtf", "csv", "md"],
        "programs" => &["exe", "msi", "lnk", "bat"],
        _ => return true,
    };
    !dir && name.rsplit_once('.').is_some_and(|(_, e)| list.contains(&e))
}

fn drives() -> Vec<Box<str>> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask >> i & 1 == 1).map(|i| format!("{}:", (b'A' + i) as char))
        .filter(|d| {
            let w: Vec<u16> = format!("{d}\\\0").encode_utf16().collect();
            unsafe { GetDriveTypeW(w.as_ptr()) == 3 } // DRIVE_FIXED
        })
        .map(String::into_boxed_str).collect()
}
fn build(roots: Vec<Box<str>>) -> Arc<Index> {
    let ix = Arc::new(Index::default());
    {
        let mut w = ix.work.lock().unwrap();
        w.queue = (0..roots.len() as u32).collect();
        w.dirs = roots.into_iter().map(|r| (ROOT, r)).collect();
    }
    let me = ix.clone();
    std::thread::spawn(move || {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()).div_ceil(3).clamp(2, 4);
        std::thread::scope(|s| { for _ in 0..n { s.spawn(|| { crate::sys::calm_thread(); me.worker() }); } });
        me.done.store(true, Relaxed);
    });
    ix
}

fn current() -> Option<Arc<Index>> { INDEX.lock().unwrap().clone() }
pub fn start(fresh: bool) {
    let mut ix = INDEX.lock().unwrap();
    if fresh { if let Some(old) = ix.take() { old.halt() } }
    if ix.is_none() { *ix = Some(build(drives())) }
}
pub fn clear() {
    if let Some(ix) = INDEX.lock().unwrap().take() { ix.halt() }
}
impl Index {
    fn halt(&self) {
        // Taking the lock first means no worker can miss the wake-up.
        let _w = self.work.lock().unwrap();
        self.stop.store(true, Relaxed);
        self.wake.notify_all();
    }
}
pub fn state() -> State {
    current().map_or(State { count: 0, done: false, compared: 0 }, |i| State { compared: COMPARED.load(Relaxed), count: i.count.load(Relaxed), done: i.done.load(Relaxed) })
}
pub fn find(query: &str, kind: &str) -> Vec<Hit> { current().map_or(vec![], |i| i.find(query, kind)) }
pub fn biggest() -> Vec<Hit> {
    current().map_or(vec![], |ix| ix.best(100, |c, add| {
        for (i, e) in c.entries.iter().enumerate() {
            if e.size > 100 << 20 { add(i, std::cmp::Reverse(e.size)) }
        }
    }))
}

#[derive(Serialize)]
pub struct Copies { size: u64, paths: Vec<String> }
/// Percentage of the comparison that is done.
static COMPARED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Identical files over 20 MB in the user's own folders. Every byte is compared, nothing is changed.
pub fn copies() -> Vec<Copies> {
    let Some(ix) = current() else { return vec![] };
    let hits = ix.best(20_000, |c, add| for (i, e) in c.entries.iter().enumerate() { if !e.dir && e.size > 20 << 20 { add(i, std::cmp::Reverse(e.size)) } });
    let skip = [r"\windows\", r"\program files", r"\programdata\", r"\appdata\", r"\steamapps\", r"\$recycle.bin\", r"\node_modules\", r"\.git\", r"\target\"];
    let mut by_size: std::collections::BTreeMap<u64, Vec<String>> = Default::default();
    for h in hits {
        let p = format!("{}\\{}", h.folder.trim_end_matches('\\'), h.name);
        let low = p.to_lowercase();
        if !skip.iter().any(|s| low.contains(s)) { by_size.entry(h.size).or_default().push(p) }
    }
    by_size.retain(|_, p| p.len() > 1);
    let weigh = |size: u64, n: usize| size * (n as u64 - 1);
    let (all, mut seen) = (by_size.iter().map(|(s, p)| weigh(*s, p.len())).sum::<u64>().max(1), 0);
    let mut out = vec![];
    for (size, mut paths) in by_size.into_iter().rev() {
        COMPARED.store((seen * 100 / all) as u32, Relaxed);
        seen += weigh(size, paths.len());
        while let Some(first) = paths.pop() {
            let (mut same, rest): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| same_bytes(&first, p));
            paths = rest;
            if !same.is_empty() { same.push(first); same.sort(); out.push(Copies { size, paths: same }) }
        }
        if out.len() >= 100 || ix.stop.load(Relaxed) { break }
    }
    out
}
fn same_bytes(a: &str, b: &str) -> bool {
    use std::{io::Read, os::windows::fs::MetadataExt};
    let open = |p: &str| {
        let m = fs::metadata(p).ok()?;
        // Files kept in the cloud would be downloaded just by reading them.
        (m.file_attributes() & 0x0040_1000 == 0).then(|| fs::File::open(p).ok())?
    };
    let (Some(mut a), Some(mut b)) = (open(a), open(b)) else { return false };
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 { return matches!(b.read(&mut y), Ok(0)) }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] { return false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wait(ix: &Index) { while !ix.done.load(Relaxed) { std::thread::sleep(std::time::Duration::from_millis(5)) } }

    #[test]
    fn compares_bytes() {
        let p = |n: &str| std::env::temp_dir().join(format!("slipstream-same-{n}-{}", std::process::id())).to_string_lossy().into_owned();
        let mut data = vec![7u8; 1_500_000];
        fs::write(p("a"), &data).unwrap(); fs::write(p("b"), &data).unwrap();
        data[1_400_000] = 8; fs::write(p("c"), &data).unwrap();
        assert!(same_bytes(&p("a"), &p("b")) && !same_bytes(&p("a"), &p("c")) && !same_bytes(&p("a"), &p("none")));
        for n in ["a", "b", "c"] { fs::remove_file(p(n)).unwrap() }
    }
    #[test]
    fn finds_and_ranks() {
        let root = std::env::temp_dir().join(format!("slipstream-ix-{}", std::process::id()));
        fs::create_dir_all(root.join("Alt Klasör")).unwrap();
        for n in ["my report.pdf", "Report.pdf", "Alt Klasör/IŞIK İzmir.txt", "Alt Klasör/big.mp4"] { fs::write(root.join(n), "xyz").unwrap() }
        let r = root.to_string_lossy().into_owned();
        let ix = build(vec![r.clone().into()]);
        wait(&ix);
        let names = |q, k| ix.find(q, k).into_iter().map(|h| h.name).collect::<Vec<_>>();
        assert_eq!(names("report", "all"), ["Report.pdf", "my report.pdf"]);
        assert_eq!(names("REPORT my", "all"), ["my report.pdf"]);
        assert_eq!(names("ışık izm", "all"), ["IŞIK İzmir.txt"]);
        assert_eq!(names("alt", "folders"), ["Alt Klasör"]);
        assert_eq!(names("i", "videos"), ["big.mp4"]);
        assert!(names("pdf\nmy", "all").len() == 1 && names("  ", "all").is_empty());
        assert_eq!(ix.find("big", "all")[0].folder, format!("{r}\\Alt Klasör"));
        fs::remove_dir_all(root).unwrap();
    }

    /// Run by hand: cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_drives() {
        let t = std::time::Instant::now();
        let ix = build(drives());
        wait(&ix);
        println!("indexed {} in {:?}", ix.count.load(Relaxed), t.elapsed());
        for q in ["a", "steam", "readme txt", "zzzqqq"] {
            let t = std::time::Instant::now();
            println!("{q:?}: {} hits in {:?}", ix.find(q, "all").len(), t.elapsed());
        }
    }
}
