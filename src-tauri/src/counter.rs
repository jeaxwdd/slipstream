//! A small frame counter above the game. The frames come from Windows' own event tracing and the number is drawn in
//! an ordinary window that ignores the mouse, so the game itself is neither opened nor changed.
use crate::{boost, fps, steam, store, sys};
use std::{collections::{HashMap, VecDeque}, mem::{size_of, zeroed}, ptr::null_mut, sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows_sys::{core::GUID, Win32::{Foundation::*, Graphics::Gdi::*, Security::Authorization::ConvertStringSidToSidW, System::{Diagnostics::Etw::*, LibraryLoader::GetModuleHandleW}, UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*}}};

const NAME: &str = "SlipstreamLive";
const SESSION: GUID = GUID::from_u128(0x5d1f3a62_7c4e_4b8a_9d20_6e1b0c95a7f4);
/// Times of the last frames per (source, process), in 100 ns.
static SEEN: Mutex<Option<HashMap<(u8, u32), VecDeque<i64>>>> = Mutex::new(None);
static LISTENING: AtomicBool = AtomicBool::new(false);
static OWN: AtomicBool = AtomicBool::new(false);
static LABEL: Mutex<String> = Mutex::new(String::new());

unsafe extern "system" fn on_event(e: *mut EVENT_RECORD) {
    let h = &(*e).EventHeader;
    let Some(source) = fps::source(h) else { return };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let q = seen.get_or_insert_default().entry((source, h.ProcessId)).or_default();
    q.push_back(h.TimeStamp);
    while q.front().is_some_and(|t| h.TimeStamp - t > 10_000_000) { q.pop_front(); }
}
/// Frames per second in the last second of the list.
fn rate(q: &VecDeque<i64>) -> Option<f32> {
    let span = q.back()? - q.front()?;
    (q.len() > 2 && span > 0).then(|| (q.len() - 1) as f32 * 1e7 / span as f32)
}
/// Takes what arrived since the last call. A game that stopped drawing gives None.
fn current(pids: &[u32]) -> Option<f32> {
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    (0..3).find_map(|s| pids.iter().filter_map(|p| rate(seen.get(&(s, *p))?)).max_by(f32::total_cmp))
}

fn start_session() -> u32 {
    let name = sys::wide(NAME);
    unsafe {
        let mut session = zeroed();
        let mut p = fps::props();
        p.p.Wnode.Guid = SESSION;
        p.p.FlushTimer = 1;
        let r = StartTraceW(&mut session, name.as_ptr(), &mut p.p);
        if r == 0 { fps::enable(session) }
        r
    }
}
fn stop_session() { unsafe { ControlTraceW(zeroed(), sys::wide(NAME).as_ptr(), &mut fps::props().p, EVENT_TRACE_CONTROL_STOP) }; }

/// Needs the right to trace: either from the group joined at first use, or from the session the administrator copy opened.
fn listen() -> bool {
    if LISTENING.load(Relaxed) { return true }
    if start_session() == 0 { OWN.store(true, Relaxed) }
    LISTENING.store(true, Relaxed);
    std::thread::spawn(|| unsafe {
        let mut name = sys::wide(NAME);
        let mut log: EVENT_TRACE_LOGFILEW = zeroed();
        log.LoggerName = name.as_mut_ptr();
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(on_event);
        let h = OpenTraceW(&mut log);
        if h.Value != u64::MAX { ProcessTrace(&h, 1, null_mut(), null_mut()); CloseTrace(h); }
        LISTENING.store(false, Relaxed);
    });
    std::thread::sleep(Duration::from_millis(900));
    LISTENING.load(Relaxed)
}
pub fn stop() { if LISTENING.load(Relaxed) { OWN.store(false, Relaxed); stop_session() } }

/// Asks for approval at most once. "restart" means the right only counts after the next sign-in.
pub fn allow() -> &'static str {
    if listen() { return "ok" }
    let Some(sid) = sys::output("whoami", &["/user", "/fo", "csv", "/nh"]).and_then(|o| o.trim().rsplit(',').next().map(|s| s.trim_matches('"').to_string())) else { return "failed" };
    match sys::run_elevated(&format!("--elevated fpslive {sid}")) {
        None => "refused",
        Some(_) if listen() => "ok",
        Some(0) => "restart",
        Some(_) => "failed",
    }
}
fn is_user(sid: &str) -> bool { (sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-")) && sid.len() < 190 && sid[2..].bytes().all(|b| b.is_ascii_digit() || b == b'-') }
/// Administrator copy: lets this one account trace from now on, opens the first session and ends.
pub fn grant(sid: &str) -> bool {
    if !is_user(sid) { return false }
    // "Performance Log Users", the group Windows has for this. Being a member already is fine.
    let joined = sys::quiet("powershell", &["-NoProfile", "-Command", &format!("try {{ Add-LocalGroupMember -SID S-1-5-32-559 -Member {sid} -ErrorAction Stop }} catch {{ if ($_.FullyQualifiedErrorId -notlike 'MemberExists*') {{ exit 1 }} }}")]);
    unsafe {
        let mut p = null_mut();
        if ConvertStringSidToSidW(sys::wide(sid).as_ptr(), &mut p) != 0 {
            EventAccessControl(&SESSION, EventSecurityAddDACL as u32, p, 0xFFF, true);
            LocalFree(p);
        }
    }
    stop_session();
    start_session();
    joined
}

fn corner() -> String { store::lock().prefs.get("corner").and_then(|v| v.as_str()).unwrap_or("tl").into() }
fn wanted() -> bool { store::lock().prefs.get("counter").and_then(|v| v.as_bool()).unwrap_or(false) }
/// First letter: top, middle, bottom. Second: left, right.
fn place(corner: &str, m: RECT, w: i32, h: i32, gap: i32) -> (i32, i32) {
    let mut c = corner.chars();
    let y = match c.next() { Some('b') => m.bottom - h - gap, Some('m') => (m.top + m.bottom - h) / 2, _ => m.top + gap };
    (if c.next() == Some('r') { m.right - w - gap } else { m.left + gap }, y)
}

pub fn watch() {
    let mut tried = 0;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let Some((id, _)) = boost::running().filter(|_| wanted()) else {
            tried = 0;
            if OWN.load(Relaxed) { stop() }
            continue;
        };
        if tried == id || !listen() { tried = id; continue } // no question is ever asked during a game
        let Some(prefix) = steam::known().iter().find(|g| g.id == id).map(|g| g.prefix()) else { continue };
        let (mut pids, mut last) = (fps::pids(&prefix), Instant::now());
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).take();
        show(|| {
            if last.elapsed() > Duration::from_secs(4) { pids = fps::pids(&prefix); last = Instant::now() }
            if !wanted() || !LISTENING.load(Relaxed) || boost::running().is_none_or(|r| r.0 != id) { return None }
            Some(current(&pids).map_or("–".into(), |f| format!("{f:.0}")))
        });
        if !LISTENING.load(Relaxed) { tried = id }
    }
}
/// Shows a sample at the chosen place.
pub fn preview() {
    static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
    *UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(4)); // choosing again keeps it up
    std::thread::spawn(|| show(|| UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t).then(|| "144".into())));
}

unsafe fn draw(dc: HDC, r: RECT) {
    let text = LABEL.lock().unwrap().clone();
    let u = r.bottom / 10;
    let b = CreateSolidBrush(0x1C1304);
    FillRect(dc, &r, b);
    DeleteObject(b);
    let b = CreateSolidBrush(0x1F62E0);
    FillRect(dc, &RECT { right: u, ..r }, b);
    DeleteObject(b);
    SetBkMode(dc, TRANSPARENT as i32);
    for (t, size, weight, color, left, right, side) in [(text.as_str(), 8, 700, 0x94D345u32, u * 2, r.right - u * 12, DT_RIGHT), ("FPS", 5, 600, 0xC6BAA3, r.right - u * 11, r.right - u, DT_LEFT)] {
        let font = CreateFontW(-u * size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, ANTIALIASED_QUALITY as u32, 0, sys::wide("Bahnschrift").as_ptr());
        let old = SelectObject(dc, font);
        SetTextColor(dc, color);
        let mut b = RECT { left, right, ..r };
        DrawTextW(dc, sys::wide(t).as_ptr(), -1, &mut b, DT_SINGLELINE | DT_VCENTER | side);
        SelectObject(dc, old);
        DeleteObject(font);
    }
}
unsafe extern "system" fn proc(w: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    if m != WM_PAINT { return DefWindowProcW(w, m, a, l) }
    let mut p: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(w, &mut p);
    let mut r: RECT = zeroed();
    GetClientRect(w, &mut r);
    draw(dc, r);
    EndPaint(w, &p);
    0
}
/// Keeps the window up, one new text a second, until `next` gives None.
fn show(mut next: impl FnMut() -> Option<String>) {
    static ONE: Mutex<()> = Mutex::new(());
    let Ok(_one) = ONE.try_lock() else { return };
    let Some(first) = next() else { return };
    *LABEL.lock().unwrap() = first;
    unsafe {
        let (class, module) = (sys::wide("SlipstreamCounter"), GetModuleHandleW(std::ptr::null()));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), ..zeroed() });
        let u = (2 * GetDpiForSystem() / 96).max(2) as i32;
        let (w, h) = (u * 32, u * 10);
        let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, w, h, null_mut(), null_mut(), module, std::ptr::null());
        if win.is_null() { return }
        SetLayeredWindowAttributes(win, 0, 225, LWA_ALPHA);
        SetWindowDisplayAffinity(win, WDA_EXCLUDEFROMCAPTURE); // stays out of recordings
        let (mut m, mut due, mut ticks) = (zeroed::<MSG>(), Instant::now(), 0);
        loop {
            while PeekMessageW(&mut m, win, 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
            if due.elapsed() >= Duration::from_secs(1) {
                due = Instant::now();
                let Some(t) = next() else { break };
                let mut l = LABEL.lock().unwrap();
                if *l != t { *l = t; InvalidateRect(win, std::ptr::null(), 0); }
            }
            if ticks % 10 == 0 {
                // Follows the game to another screen and stays on top of it.
                let mut mi: MONITORINFO = zeroed();
                mi.cbSize = size_of::<MONITORINFO>() as u32;
                GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY), &mut mi);
                let (x, y) = place(&corner(), mi.rcMonitor, w, h, u * 5);
                SetWindowPos(win, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            ticks += 1;
            std::thread::sleep(Duration::from_millis(50));
        }
        DestroyWindow(win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draws_number() {
        unsafe {
            let (w, h) = (128, 40);
            let dc = CreateCompatibleDC(null_mut());
            let mut i: BITMAPINFO = zeroed();
            i.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..zeroed() };
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            SelectObject(dc, bmp);
            *LABEL.lock().unwrap() = "144".into();
            draw(dc, RECT { left: 0, top: 0, right: w, bottom: h });
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            assert!(px.iter().filter(|p| **p & 0xFFFFFF == 0x45D394).count() > 50, "no number");
            if let Ok(f) = std::env::var("COUNTER_RAW") { std::fs::write(f, std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize)).unwrap() }
        }
    }
    #[test]
    fn counts_and_places() {
        let q: VecDeque<i64> = (0..145).map(|i| i * 10_000_000 / 144).collect();
        assert!((rate(&q).unwrap() - 144.).abs() < 0.1);
        assert!(rate(&VecDeque::from([1, 2])).is_none());
        let m = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(["tl", "tr", "ml", "mr", "bl", "br"].map(|c| place(c, m, 60, 20, 10)), [(10, 10), (1850, 10), (10, 530), (1850, 530), (10, 1050), (1850, 1050)]);
        assert!(is_user("S-1-5-21-1-2-3-1001") && !is_user("S-1-5-32-544") && !is_user("S-1-5-21-1;calc") && !is_user("x"));
    }
}
