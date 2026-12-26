//! The clip library and the editor's exports. Originals are never changed: every edit becomes a new file.
use crate::{rec, steam, store, sys};
use serde::{Deserialize, Serialize};
use std::{fs, io::{BufRead, BufReader}, path::{Path, PathBuf}, process::Stdio, sync::{Mutex, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}, time::UNIX_EPOCH};

#[derive(Serialize)]
pub struct Clip { name: String, path: String, size: u64, time: u64, image: bool }
pub fn list() -> Vec<Clip> {
    let mut v: Vec<Clip> = fs::read_dir(rec::folder()).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let (stem, ext) = name.rsplit_once('.')?;
        if name.starts_with('~') || !["mp4", "png"].contains(&ext) { return None }
        let m = e.metadata().ok()?;
        Some(Clip { name: stem.into(), path: e.path().to_string_lossy().into(), size: m.len(), image: ext == "png",
            time: m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64 })
    }).collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.time));
    v
}
/// The page may only name files that sit directly in the clips folder.
fn own(path: &str) -> Option<PathBuf> {
    let p = fs::canonicalize(path).ok()?;
    (p.parent()? == fs::canonicalize(rec::folder()).ok()?).then(|| PathBuf::from(path))
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Meta { seconds: f64, width: u32, height: u32, fps: f64, sound: bool }
/// Reads ffmpeg's description of a file.
fn parse(info: &str) -> Option<Meta> {
    let mut m = Meta::default();
    let d = info.split("Duration: ").nth(1)?.split(',').next()?;
    for p in d.split(':') { m.seconds = m.seconds * 60. + p.trim().parse::<f64>().ok()? }
    let v = info.lines().find(|l| l.contains("Video:"))?;
    for p in v.split([',', ' ']) {
        if let Some((w, h)) = p.split_once('x') { if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) { if w > 15 { (m.width, m.height) = (w, h) } } }
    }
    m.fps = v.split(',').find_map(|p| p.trim().strip_suffix(" fps")?.parse().ok()).unwrap_or(0.);
    m.sound = info.contains("Audio:");
    Some(m)
}
pub fn meta(path: &str) -> Option<Meta> {
    let p = own(path)?;
    let out = rec::ffmpeg().args(["-loglevel", "info", "-i"]).arg(p).stderr(Stdio::piped()).output().ok()?;
    parse(&String::from_utf8_lossy(&out.stderr))
}
fn frame(p: &Path, at: f64, width: u32) -> Option<Vec<u8>> {
    let out = rec::ffmpeg().args(["-ss", &format!("{at:.2}"), "-i"]).arg(p)
        .args(["-frames:v", "1", "-vf", &format!("scale={width}:-2"), "-q:v", "5", "-f", "mjpeg", "pipe:1"]).stdout(Stdio::piped()).output().ok()?;
    (!out.stdout.is_empty()).then_some(out.stdout)
}
fn url(b: &[u8]) -> String { format!("data:image/jpeg;base64,{}", steam::base64(b)) }
pub fn thumb(path: &str, time: u64) -> Option<String> {
    let p = own(path)?;
    let key = path.bytes().chain(time.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let cache = store::dir().join("thumbs").join(format!("{key:x}.jpg"));
    if let Ok(b) = fs::read(&cache) { return Some(url(&b)) }
    let b = frame(&p, 0.5, 480).or_else(|| frame(&p, 0., 480))?;
    let _ = fs::create_dir_all(cache.parent()?).and_then(|_| fs::write(&cache, &b));
    Some(url(&b))
}
/// Small pictures along the timeline.
pub fn strip(path: &str, seconds: f64) -> Vec<String> {
    let Some(p) = own(path) else { return vec![] };
    std::thread::scope(|s| {
        let jobs: Vec<_> = (0..12).map(|i| { let p = &p; s.spawn(move || frame(p, seconds * (i as f64 + 0.5) / 12., 160)) }).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten().map_or(String::new(), |b| url(&b))).collect()
    })
}

pub fn rename(path: &str, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() || name.starts_with('~') || name.ends_with('.') || name.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)) { return false }
    let Some(p) = own(path) else { return false };
    let to = p.with_file_name(format!("{name}.{}", p.extension().unwrap_or_default().to_string_lossy()));
    !to.exists() && fs::rename(p, to).is_ok()
}
pub fn delete(path: &str) -> bool { own(path).is_some_and(|p| sys::recycle(&p.to_string_lossy())) }

#[derive(Deserialize)]
pub struct Edit {
    path: String,
    /// Kept pieces as [from, to] in seconds, in order.
    parts: Vec<[f64; 2]>,
    volume: f64, speed: f64, crop: String, crop_x: f64, height: u32, fps: u32, quality: String,
    /// Cut without re-encoding. Starts at the nearest full picture, at most a second early.
    fast: bool,
}
/// The whole edit as one ffmpeg filter graph. Times count from `start`.
fn graph(e: &Edit, sound: bool, start: f64) -> String {
    let mut g = String::new();
    for (i, [a, b]) in e.parts.iter().enumerate() {
        let (a, b) = (a - start, b - start);
        g += &format!("[0:v]trim={a:.3}:{b:.3},setpts=PTS-STARTPTS[v{i}];");
        if sound { g += &format!("[0:a]atrim={a:.3}:{b:.3},asetpts=PTS-STARTPTS[a{i}];") }
    }
    for i in 0..e.parts.len() { g += &format!("[v{i}]"); if sound { g += &format!("[a{i}]") } }
    g += &format!("concat=n={}:v=1:a={}[vc]{};[vc]setpts=PTS/{}", e.parts.len(), sound as u8, if sound { "[ac]" } else { "" }, e.speed);
    let x = e.crop_x.clamp(0., 1.);
    match e.crop.as_str() {
        "tall" => g += &format!(",crop='trunc(ih*9/32)*2':ih:'(iw-ow)*{x:.3}':0"),
        "square" => g += &format!(",crop='trunc(min(iw,ih)/2)*2':'trunc(min(iw,ih)/2)*2':'(iw-ow)*{x:.3}':0"),
        _ => {}
    }
    if e.height > 0 { g += &format!(",scale=-2:{}", e.height) }
    if e.fps > 0 { g += &format!(",fps={}", e.fps) }
    g += ",format=nv12[v]";
    if sound { g += &format!(";[ac]volume={:.2},atempo={}[a]", e.volume, e.speed) }
    g
}
static PROGRESS: AtomicU32 = AtomicU32::new(0);
static CANCEL: AtomicBool = AtomicBool::new(false);
static ONE: Mutex<()> = Mutex::new(());
pub fn progress() -> u32 { PROGRESS.load(Relaxed) }
pub fn cancel() { CANCEL.store(true, Relaxed) }

pub fn export(mut e: Edit) -> Result<String, &'static str> {
    let _one = ONE.try_lock().map_err(|_| "busy")?;
    let src = own(&e.path).ok_or("save")?;
    let m = meta(&e.path).ok_or("save")?;
    for p in &mut e.parts { *p = [p[0].clamp(0., m.seconds), p[1].clamp(0., m.seconds)] }
    e.parts.retain(|p| p[1] - p[0] > 0.05);
    let (Some(first), Some(last)) = (e.parts.first().copied(), e.parts.last().copied()) else { return Err("save") };
    if e.parts.windows(2).any(|w| w[1][0] < w[0][1]) || !(0.25..=4.).contains(&e.speed) || !(0. ..=3.).contains(&e.volume) { return Err("save") }
    e.fast &= e.parts.len() == 1;
    PROGRESS.store(0, Relaxed);
    CANCEL.store(false, Relaxed);
    let total = if e.fast { last[1] - first[0] } else { e.parts.iter().map(|p| p[1] - p[0]).sum::<f64>() / e.speed };
    let out = rec::free_name(&format!("{} - edit", src.file_stem().unwrap_or_default().to_string_lossy()), "mp4");
    let mut c = rec::ffmpeg();
    c.args(["-ss", &format!("{:.3}", first[0]), "-to", &format!("{:.3}", last[1]), "-i"]).arg(&src);
    if e.fast { c.args(["-c", "copy", "-avoid_negative_ts", "make_zero"]); } else {
        let h = if e.height > 0 { e.height } else { m.height };
        let w = match e.crop.as_str() { "tall" => h * 9 / 16, "square" => h, _ => m.width * h / m.height.max(1) };
        let fps = if e.fps > 0 { e.fps } else { (m.fps.round() as u32).clamp(24, 240) };
        c.args(["-filter_complex", &graph(&e, m.sound, first[0]), "-map", "[v]"]);
        if m.sound { c.args(["-map", "[a]", "-c:a", "aac", "-b:a", "192k"]); }
        c.args(rec::encoder_args(rec::file_encoder(), rec::bitrate(w, h, fps, &e.quality) * 5 / 4));
    }
    let mut child = c.args(["-movflags", "+faststart", "-progress", "pipe:1"]).arg(&out).stdout(Stdio::piped()).spawn().map_err(|_| "save")?;
    for line in BufReader::new(child.stdout.take().ok_or("save")?).lines().map_while(Result::ok) {
        if CANCEL.load(Relaxed) { let _ = child.kill(); break }
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            PROGRESS.store((us / 1e4 / total).clamp(0., 99.) as u32, Relaxed);
        }
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    if CANCEL.load(Relaxed) || !ok {
        let _ = fs::remove_file(&out);
        return Err(if ok || !CANCEL.load(Relaxed) { "save" } else { "cancelled" });
    }
    PROGRESS.store(100, Relaxed);
    Ok(out.file_stem().unwrap_or_default().to_string_lossy().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_info() {
        let m = parse("  Duration: 00:01:30.50, start: 0.0, bitrate: 1 kb/s\n Stream #0:0[0x1](und): Video: h264 (Main) (avc1 / 0x31637661), yuv420p(tv), 1920x1080 [SAR 1:1 DAR 16:9], 278 kb/s, 59.94 fps, 60 tbr\n Stream #0:1: Audio: aac").unwrap();
        assert_eq!(m, Meta { seconds: 90.5, width: 1920, height: 1080, fps: 59.94, sound: true });
        assert_eq!(parse("garbage"), None);
    }
    #[test]
    fn outside_files_are_refused() {
        assert!(own(r"C:\Windows\win.ini").is_none() && !delete(r"C:\Windows\win.ini") && !rename(r"C:\Windows\win.ini", "x"));
    }
}
