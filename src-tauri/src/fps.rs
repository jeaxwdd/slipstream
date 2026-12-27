//! Counts frames a game shows, using Windows' own event tracing. Only listens: the game's process is not opened or changed.
use crate::{boost, profile, steam, store, sys};
use std::{mem::{size_of, zeroed}, ptr::null_mut, sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows_sys::{core::GUID, Win32::System::Diagnostics::Etw::*};

const WARM_UP: Duration = Duration::from_secs(45);
const MEASURE: Duration = Duration::from_secs(60);
const NAME: &str = "SlipstreamFps";
/// (provider, keyword, ids of its "present" events), best source first. The kernel one covers Vulkan and OpenGL.
const SOURCES: [(u128, u64, &[u16]); 3] = [
    (0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9, 0, &[42, 55]),
    (0x783ACA0A_790E_4D7F_8451_AA850511C6B9, 0, &[1]),
    (0x802EC45A_1E99_4B83_9920_87C98277BA9D, 0x800_0000, &[184]),
];
static FRAMES: Mutex<Vec<(u8, u32, i64)>> = Mutex::new(vec![]);
static RECORD: AtomicBool = AtomicBool::new(false);

/// Which source a "frame shown" event belongs to. None for every other event.
pub fn source(h: &EVENT_HEADER) -> Option<u8> {
    SOURCES.iter().position(|(guid, _, ids)| {
        let g = GUID::from_u128(*guid);
        ids.contains(&h.EventDescriptor.Id) && g.data1 == h.ProviderId.data1 && g.data2 == h.ProviderId.data2
    }).map(|i| i as u8)
}
#[repr(C)]
pub struct Props { pub p: EVENT_TRACE_PROPERTIES, name: [u16; 64] }
pub fn props() -> Props {
    unsafe {
        let mut b: Props = zeroed();
        b.p.Wnode.BufferSize = size_of::<Props>() as u32;
        b.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        b.p.Wnode.ClientContext = 1;
        b.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        b.p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        b
    }
}
pub unsafe fn enable(session: CONTROLTRACE_HANDLE) {
    for (g, keyword, _) in &SOURCES {
        EnableTraceEx2(session, &GUID::from_u128(*g), EVENT_CONTROL_CODE_ENABLE_PROVIDER, 4, *keyword, 0, 0, null_mut());
    }
}

unsafe extern "system" fn on_event(e: *mut EVENT_RECORD) {
    let h = &(*e).EventHeader;
    if !RECORD.load(Relaxed) { return }
    if let Some(i) = source(h) { FRAMES.lock().unwrap().push((i, h.ProcessId, h.TimeStamp)) }
}

/// [average, slowest 1%] from frame times in 100 ns units.
fn stats(mut times: Vec<i64>) -> Option<[f32; 2]> {
    times.sort_unstable();
    let mut gaps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0).collect();
    if gaps.len() < 100 { return None }
    let average = gaps.len() as f64 * 1e7 / gaps.iter().sum::<i64>() as f64;
    gaps.sort_unstable();
    let slow = &gaps[gaps.len() - (gaps.len() / 100).max(1)..];
    let low = slow.len() as f64 * 1e7 / slow.iter().sum::<i64>() as f64;
    Some([average as f32, low as f32])
}
fn pack(r: Option<[f32; 2]>) -> u32 {
    r.map_or(0, |[a, l]| ((a * 10.).min(32000.) as u32) << 16 | (l * 10.).min(65535.) as u32)
}
fn unpack(v: u32) -> Option<[f32; 2]> { (v >> 16 > 0).then(|| [(v >> 16) as f32 / 10., (v & 0xffff) as f32 / 10.]) }

pub fn pids(prefix: &str) -> Vec<u32> {
    sys::processes().into_iter()
        .filter(|(p, n)| (prefix.ends_with(".exe") || profile::is_game_exe(n)) && sys::process_path(*p).is_some_and(|x| x.to_lowercase().starts_with(prefix)))
        .map(|p| p.0).collect()
}

/// Runs in the administrator copy: waits for the game, lets it load, then listens for a minute.
pub fn measure(dir: &str) -> u32 {
    let prefix = dir.to_lowercase();
    let until = |limit: Duration, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() { if t.elapsed() > limit { return false } std::thread::sleep(Duration::from_secs(1)); }
        true
    };
    if !until(Duration::from_secs(600), &|| !pids(&prefix).is_empty()) { return 0 }
    until(WARM_UP, &|| false);
    let mut game = pids(&prefix);
    let name = sys::wide(NAME);
    unsafe {
        let mut session = zeroed();
        // A session left over from an interrupted run would block the new one.
        ControlTraceW(zeroed(), name.as_ptr(), &mut props().p, EVENT_TRACE_CONTROL_STOP);
        if StartTraceW(&mut session, name.as_ptr(), &mut props().p) != 0 { return 0 }
        enable(session);
        let reader = std::thread::spawn(|| {
            let mut name = sys::wide(NAME);
            let mut log: EVENT_TRACE_LOGFILEW = zeroed();
            log.LoggerName = name.as_mut_ptr();
            log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            log.Anonymous2.EventRecordCallback = Some(on_event);
            let h = OpenTraceW(&mut log);
            ProcessTrace(&h, 1, null_mut(), null_mut());
            CloseTrace(h);
        });
        RECORD.store(true, Relaxed);
        until(MEASURE, &|| pids(&prefix).is_empty());
        RECORD.store(false, Relaxed);
        game.extend(pids(&prefix));
        ControlTraceW(session, name.as_ptr(), &mut props().p, EVENT_TRACE_CONTROL_STOP);
        let _ = reader.join();
    }
    let frames = FRAMES.lock().unwrap();
    pack((0..SOURCES.len() as u8).find_map(|s| {
        // The process that shows the most frames is the game, not its launcher.
        game.iter().filter_map(|p| stats(frames.iter().filter(|f| f.0 == s && f.1 == *p).map(|f| f.2).collect()))
            .max_by(|a, b| a[0].total_cmp(&b[0]))
    }))
}

static BUSY: AtomicBool = AtomicBool::new(false);
pub fn busy() -> bool { BUSY.load(Relaxed) }
/// Starts the game and measures it. Untouched games fill "before" without boost, optimized ones fill "after".
pub fn test(id: u32) -> &'static str {
    let games = steam::known();
    let Some(g) = games.iter().find(|g| g.id == id) else { return "failed" };
    if boost::running().is_some() { return "running" }
    if BUSY.swap(true, Relaxed) { return "busy" }
    let touched = store::lock().games.get(&id).is_some_and(|o| o.touched());
    if !touched { boost::off(); boost::RAW.store(id, Relaxed) }
    // The administrator question comes first, so it never pops up over the game.
    let dir = g.prefix();
    let helper = std::thread::spawn(move || sys::run_elevated(&format!("--elevated fps \"{dir}{}\"", if dir.ends_with('\\') { "\\" } else { "" })));
    std::thread::sleep(Duration::from_millis(300));
    while !helper.is_finished() && !sys::helper_running() { std::thread::sleep(Duration::from_millis(300)) }
    let refused = helper.is_finished();
    if !refused { profile::play(id); }
    let got = helper.join().ok().flatten();
    boost::RAW.store(0, Relaxed);
    BUSY.store(false, Relaxed);
    if refused && got.is_none() { return "refused" }
    let Some(r) = got.and_then(unpack) else { return "no_frames" };
    let mut s = store::lock();
    let o = s.games.entry(id).or_default();
    if touched { o.after = Some(r) } else { o.before = Some(r) }
    s.save();
    "ok"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_math() {
        // 990 frames at 10 ms and 10 at 50 ms
        let mut t = vec![0i64];
        for i in 0..1000 { t.push(t[i] + if i % 100 == 0 { 500_000 } else { 100_000 }) }
        let [avg, low] = stats(t).unwrap();
        assert!((avg - 96.15).abs() < 0.1 && (low - 20.).abs() < 0.1, "{avg} {low}");
        assert_eq!(unpack(pack(Some([144.2, 90.5]))), Some([144.2, 90.5]));
        assert_eq!(unpack(pack(None)), None);
        assert!(stats(vec![1, 2, 3]).is_none());
    }
}
