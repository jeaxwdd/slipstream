//! Keys that work while a game is in front.
use crate::rec;
use std::sync::{Mutex, atomic::{AtomicU32, Ordering::Relaxed}};
use windows_sys::Win32::{System::Threading::GetCurrentThreadId, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

static THREAD: AtomicU32 = AtomicU32::new(0);
static BUSY: Mutex<Vec<String>> = Mutex::new(vec![]);
/// Keys another program already owns.
pub fn busy() -> Vec<String> { BUSY.lock().unwrap().clone() }

/// "Ctrl+Alt+F8" to Windows' modifier flags and key code.
fn parse(s: &str) -> Option<(u32, u32)> {
    let (mut mods, mut key) = (0, None);
    for p in s.split('+') {
        match p.to_uppercase().as_str() {
            "CTRL" => mods |= MOD_CONTROL, "ALT" => mods |= MOD_ALT, "SHIFT" => mods |= MOD_SHIFT,
            k => {
                let b = k.as_bytes();
                key = Some(match b {
                    [c] if c.is_ascii_uppercase() || c.is_ascii_digit() => *c as u32,
                    [b'F', ..] => k[1..].parse::<u32>().ok().filter(|n| (1..=12).contains(n))? + 0x6F,
                    _ => return None,
                })
            }
        }
    }
    let key = key?;
    // A plain letter would stop working everywhere else, so only function keys may stand alone.
    (mods != 0 || key >= 0x70).then_some((mods, key))
}
pub fn reload() { unsafe { PostThreadMessageW(THREAD.load(Relaxed), WM_APP, 0, 0) }; }

pub fn run() {
    unsafe {
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let register = || {
            let mut taken = vec![];
            for (i, k) in rec::keys().iter().enumerate() {
                UnregisterHotKey(std::ptr::null_mut(), i as i32);
                if k.is_empty() { continue }
                if !parse(k).is_some_and(|(m, v)| RegisterHotKey(std::ptr::null_mut(), i as i32, m | MOD_NOREPEAT, v) != 0) { taken.push(k.clone()) }
            }
            *BUSY.lock().unwrap() = taken;
        };
        register();
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            match (m.message, m.wParam) {
                (WM_APP, _) => register(),
                (WM_HOTKEY, 0) => { std::thread::spawn(rec::clip); }
                (WM_HOTKEY, 1) => { std::thread::spawn(rec::toggle); }
                (WM_HOTKEY, 2) => { std::thread::spawn(rec::screenshot); }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_names() {
        assert_eq!(parse("Alt+F8"), Some((MOD_ALT, 0x77)));
        assert_eq!(parse("Ctrl+Shift+S"), Some((MOD_CONTROL | MOD_SHIFT, 'S' as u32)));
        assert_eq!(parse("F9"), Some((0, 0x78)));
        for bad in ["S", "Alt", "", "Alt+F13", "Alt+Ü"] { assert_eq!(parse(bad), None, "{bad}") }
    }
}
