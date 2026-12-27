//! The short message at the top right of the screen, above the game. An ordinary window that ignores
//! the mouse and never takes focus, so nothing is put inside the game.
use crate::{store, sys};
use std::{sync::{LazyLock, Mutex}, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, Media::Audio::*, System::LibraryLoader::GetModuleHandleW, UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*}};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Good, Live, Bad }
static TEXT: Mutex<(String, String, Kind)> = Mutex::new((String::new(), String::new(), Kind::Good));

/// A soft two-note chime, made here so no sound file is needed: rising for good news, falling for bad.
fn chime(notes: [f32; 2]) -> Vec<u8> {
    let rate = 44_100u32;
    let len = 0.62;
    let data: Vec<u8> = (0..(rate as f32 * len) as u32).flat_map(|i| {
        let t = i as f32 / rate as f32;
        let s: f32 = notes.iter().zip([0., 0.085]).map(|(f, from)| {
            let t = t - from;
            if t < 0. { return 0. }
            let wave = |k: f32| (t * f * k * std::f32::consts::TAU).sin();
            // The slow start takes the click away, the quiet octave gives it a little glass.
            (t / 0.014).min(1.).powi(2) * (-t * 8.5).exp() * (wave(1.) + 0.18 * wave(2.) * (-t * 14.).exp())
        }).sum();
        ((s * 0.13 * ((len - t) / 0.08).min(1.) * 32_767.) as i16).to_le_bytes()
    }).collect();
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    for n in [16u32, 1 | 1 << 16, rate, rate * 2, 2 | 16 << 16] { w.extend(n.to_le_bytes()) }
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    w
}
static CHIMES: LazyLock<[Vec<u8>; 3]> = LazyLock::new(|| [chime([587.33, 880.]), chime([440., 659.26]), chime([392., 311.13])]);
fn on(key: &str) -> bool { store::lock().prefs.get("rec").and_then(|r| r.get(key)).and_then(|v| v.as_bool()).unwrap_or(true) }
/// A sentence in the chosen language. The page stores them, because it may be closed when a key is pressed.
fn say(key: &str, default: &str) -> String {
    store::lock().prefs.get("say").and_then(|s| s.get(key)).and_then(|v| v.as_str()).unwrap_or(default).into()
}

/// An off-screen picture that GDI can draw into.
struct Canvas { dc: HDC, bmp: HBITMAP, old: HGDIOBJ, bits: *mut u32, w: i32, h: i32 }
impl Canvas {
    fn new(w: i32, h: i32) -> Option<Canvas> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut i: BITMAPINFO = std::mem::zeroed();
            i.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bmp.is_null() { DeleteDC(dc); return None }
            Some(Canvas { dc, bmp, old: SelectObject(dc, bmp), bits: bits as _, w, h })
        }
    }
    fn px(&mut self) -> &mut [u32] { unsafe { GdiFlush(); std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) } }
}
impl Drop for Canvas { fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); DeleteObject(self.bmp); DeleteDC(self.dc); } } }

/// Sizes in units of `u` pixels: the slab is a square tile with a sign, and the text beside it.
const TILE: i32 = 14;
const PAD: i32 = 5; // room for the shadow
const TEXT_MAX: i32 = 84;
/// The two lines as a coverage mask (white on black), and how wide they are.
fn lettering(title: &str, line: &str, u: i32) -> Option<(Canvas, i32)> {
    let c = Canvas::new(TEXT_MAX * u, TILE * u)?;
    let mut wide = 0;
    unsafe {
        SetBkMode(c.dc, TRANSPARENT as i32);
        for (text, size, weight, top, color) in [(title, 17, 600, 10, 0xFFFFFFu32), (line, 14, 400, 31, 0xA8A8A8)] {
            let font = CreateFontW(-u * size / 4, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, ANTIALIASED_QUALITY as u32, 0, sys::wide("Bahnschrift").as_ptr());
            let old = SelectObject(c.dc, font);
            SetTextColor(c.dc, color);
            let text = sys::wide(text);
            let mut b = RECT { left: 0, top: u * top / 4, right: c.w, bottom: c.h };
            let mut size = b;
            DrawTextW(c.dc, text.as_ptr(), -1, &mut size, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
            wide = wide.max((size.right - size.left).min(c.w));
            DrawTextW(c.dc, text.as_ptr(), -1, &mut b, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(c.dc, old);
            DeleteObject(font);
        }
    }
    Some((c, wide))
}
fn slab_color() -> [f32; 3] {
    match store::lock().prefs.get("theme").and_then(|t| t.as_str()) {
        Some("radar") => [9., 32., 23.], Some("ember") => [38., 18., 15.], Some("titan") => [29., 38., 46.], _ => [8., 27., 40.],
    }
}

const STAY: f32 = 3.4;
const END: f32 = STAY + 0.6;
/// Paints the moment `t`: a tile glides in, travels to the left and uncovers the text, its sign draws itself; then all of it back.
fn paint(out: &mut Canvas, text: &mut Canvas, wide: i32, kind: Kind, slab: [f32; 3], u: i32, t: f32, motion: bool) {
    let part = |from: f32, len: f32| ((t - from) / len).clamp(0., 1.);
    let slow = |x: f32| 1. - (1. - x).powi(5);
    let both = |x: f32| x * x * (3. - 2. * x);
    let gone = both(part(STAY + 0.34, 0.24));
    let (glide, open, sign, words) = if motion {
        (slow(part(0., 0.4)) - gone, slow(part(0.16, 0.7)) * (1. - both(part(STAY, 0.4))), both(part(0.3, 0.38)), both(part(0.34, 0.34)) * (1. - part(STAY, 0.16)))
    } else { (1., 1., 1., 1.) };
    let alpha = if motion { part(0., 0.18) * (1. - gone) } else { part(0., 0.2) * (1. - part(STAY + 0.3, 0.3)) };
    let (uf, w) = (u as f32, out.w);
    let tile = (TILE * u) as f32;
    let x1 = (w - PAD * u) as f32 + (1. - glide) * uf * 4.;
    let x0 = x1 - tile - open * (wide as f32 + uf * 8.);
    let (y0, cut) = ((PAD * u) as f32, uf * 2.6);
    let y1 = y0 + tile;
    // Distance to the slab's edge, below zero inside. Two corners are cut, as in the app.
    let edge = |x: f32, y: f32| {
        const R: f32 = std::f32::consts::FRAC_1_SQRT_2;
        (x0 - x).max(x - x1).max(y0 - y).max(y - y1).max(((x - x1) + (y0 - y) + cut) * R).max(((x0 - x) + (y - y1) + cut) * R)
    };
    let main = match kind { Kind::Good => [34., 139., 92.], Kind::Live => [217., 91., 30.], Kind::Bad => [186., 44., 38.] };
    let (cx, cy) = (x0 + tile / 2., (y0 + y1) / 2.);
    // The sign is made of strokes that grow with `sign`: a tick, a cross, or a ring that breathes around a dot.
    let lines: &[[f32; 4]] = match kind { Kind::Good => &[[-2.7, 0.2, -0.8, 2.1], [-0.8, 2.1, 2.9, -2.1]], Kind::Bad => &[[-2., -2., 2., 2.], [2., -2., -2., 2.]], Kind::Live => &[] };
    let ink = |x: f32, y: f32| {
        let (x, y) = ((x - cx) / uf, (y - cy) / uf);
        let mut d = 99f32;
        for (i, l) in lines.iter().enumerate() {
            let k = (sign * lines.len() as f32 - i as f32).clamp(0., 1.);
            if k <= 0. { continue }
            let (dx, dy) = ((l[2] - l[0]) * k, (l[3] - l[1]) * k);
            let p = (((x - l[0]) * dx + (y - l[1]) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
            d = d.min((x - l[0] - dx * p).hypot(y - l[1] - dy * p) - 0.42);
        }
        let mut c = (0.5 - d * uf).clamp(0., 1.);
        if kind == Kind::Live {
            let far = x.hypot(y);
            let beat = if motion { (t * 1.1).fract() } else { 0.4 };
            c = (0.5 - (far - 1.7 * sign) * uf).clamp(0., 1.).max((0.5 - ((far - 1.7 - beat * 2.6).abs() - 0.2) * uf).clamp(0., 1.) * (1. - beat) * sign);
        }
        c
    };
    let (tw, th) = (text.w, text.h);
    // The words stand still while the tile uncovers them; they only settle a little.
    let words_x = x1 - uf * 4. - wide as f32 + (1. - words) * uf * 2.;
    let mask = text.px();
    for (i, p) in out.px().iter_mut().enumerate() {
        let (px, py) = (i as i32 % w, i as i32 / w);
        let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
        let d = edge(x, y);
        let shade = 0.42 * (-(edge(x, y - uf * 0.9).max(0.) / (uf * 1.9)).powi(2)).exp();
        let cover = (0.5 - d).clamp(0., 1.);
        let mut c = slab;
        if cover > 0. {
            let on_tile = (x0 + tile - x + 0.5).clamp(0., 1.);
            // A one-pixel brighter rim keeps the slab readable over a dark game.
            let rim = (1. - (d + 1.).abs()).clamp(0., 1.) * 0.16;
            for (n, c) in c.iter_mut().enumerate() { *c += (main[n] - *c) * on_tile; *c += (255. - *c) * rim }
            if on_tile > 0. { let k = ink(x, y); for c in &mut c { *c += (255. - *c) * k } }
            else {
                let (mx, my) = ((x - words_x).floor() as i32, py - PAD * u);
                if (0..tw).contains(&mx) && (0..th).contains(&my) {
                    let k = (mask[(my * tw + mx) as usize] & 255) as f32 / 255. * words;
                    for c in &mut c { *c += (244. - *c) * k }
                }
            }
        }
        let a = (cover + shade * (1. - cover)) * alpha;
        let v = |n: usize| (c[n] * cover * alpha + 0.5) as u32;
        *p = ((a * 255. + 0.5) as u32) << 24 | v(0) << 16 | v(1) << 8 | v(2);
    }
}

/// Shows a message for a moment, with the chime. `n` replaces {n} in the sentence.
pub fn show(kind: Kind, key: &str, default: &str, n: &str, line: &str) {
    if on("tick") { unsafe { PlaySoundW(CHIMES[kind as usize].as_ptr() as _, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) }; }
    if !on("notice") { return }
    *TEXT.lock().unwrap() = (say(key, default).replace("{n}", n), line.into(), kind);
    std::thread::spawn(|| unsafe { run() });
}
unsafe fn run() {
    static ONE: Mutex<()> = Mutex::new(());
    static LATEST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    let mine = LATEST.fetch_add(1, Relaxed) + 1; // a newer message replaces this one
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if LATEST.load(Relaxed) != mine { return }
    unsafe {
        let class = sys::wide("SlipstreamNotice");
        let module = GetModuleHandleW(std::ptr::null());
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: module, lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let u = (5 * GetDpiForSystem() / 96).max(4) as i32;
        let (title, line, kind) = TEXT.lock().unwrap().clone();
        let Some((mut text, wide)) = lettering(&title, &line, u) else { return };
        let (w, h) = (wide + (TILE + 8 + PAD * 2 + 4) * u, (TILE + PAD * 2) * u);
        let Some(mut out) = Canvas::new(w, h) else { return };
        let (slab, motion) = (slab_color(), store::lock().prefs.get("motion").and_then(|v| v.as_bool()).unwrap_or(true));
        let at = POINT { x: mi.rcMonitor.right - w, y: mi.rcMonitor.top };
        let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP,
            at.x, at.y, w, h, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null());
        if win.is_null() { return }
        // Clear pixels come from the desktop composer. UpdateLayeredWindow would also give them, but Windows 10
        // cannot keep such a window out of recordings.
        SetLayeredWindowAttributes(win, 0, 255, LWA_ALPHA);
        let none = CreateRectRgn(0, 0, -1, -1);
        DwmEnableBlurBehindWindow(win, &DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: 1, hRgnBlur: none, fTransitionOnMaximized: 0 });
        DeleteObject(none);
        SetWindowDisplayAffinity(win, WDA_EXCLUDEFROMCAPTURE); // the message must not end up in the video
        let (start, mut m) = (Instant::now(), std::mem::zeroed::<MSG>());
        let mut shown = false;
        loop {
            while PeekMessageW(&mut m, win, 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
            let t = start.elapsed().as_secs_f32();
            if t > END || LATEST.load(Relaxed) != mine { break }
            paint(&mut out, &mut text, wide, kind, slab, u, t, motion);
            if !shown { shown = true; ShowWindow(win, SW_SHOWNOACTIVATE); }
            let dc = GetDC(win);
            BitBlt(dc, 0, 0, w, h, out.dc, 0, 0, SRCCOPY);
            ReleaseDC(win, dc);
            let still = t > 1. && t < STAY - 0.07;
            std::thread::sleep(Duration::from_millis(if !still { 7 } else if kind == Kind::Live && motion { 24 } else { 60 }));
        }
        DestroyWindow(win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paints_every_moment() {
        let u = 4;
        for kind in [Kind::Good, Kind::Live, Kind::Bad] {
            let (mut text, wide) = lettering("Son 30 saniye kaydedildi", "Counter-Strike 2", u).unwrap();
            assert!(wide > 100 && wide < TEXT_MAX * u, "{wide}");
            let (w, h) = (wide + 36 * u, 24 * u);
            let mut out = Canvas::new(w, h).unwrap();
            let mut film = vec![];
            for t in [0., 0.1, 0.22, 0.3, 0.4, 0.55, 1.2, STAY + 0.12, STAY + 0.25, STAY + 0.45, END] {
                paint(&mut out, &mut text, wide, kind, [8., 27., 40.], u, t, true);
                // Premultiplied: no color may be stronger than its alpha, or the edges glow.
                assert!(out.px().iter().all(|p| [16, 8, 0].iter().all(|s| (p >> s & 255) <= (p >> 24) + 1)));
                film.extend(out.px().iter().flat_map(|p| p.to_le_bytes()));
            }
            let size = (w * h * 4) as usize;
            assert!(film[..size].iter().all(|b| *b == 0) && film[film.len() - size..].iter().all(|b| *b == 0), "starts and ends invisible");
            assert!(film[size * 6..size * 7].chunks(4).filter(|p| p[0] > 200 && p[2] > 200).count() > 200, "no text");
            if let Ok(f) = std::env::var("NOTICE_RAW") { std::fs::write(format!("{f}{}_{w}x{h}.raw", kind as u8), film).unwrap() }
        }
        assert!(chime([587.33, 880.])[44..].chunks(2).all(|b| i16::from_le_bytes([b[0], b[1]]).abs() < 11_000));
        if let Ok(f) = std::env::var("NOTICE_RAW") { for (i, c) in CHIMES.iter().enumerate() { std::fs::write(format!("{f}{i}.wav"), c).unwrap() } }
    }
}
