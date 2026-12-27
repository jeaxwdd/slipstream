//! The setup people see. It asks for a language and a folder, then runs the plain installer packed inside without its window.
#![windows_subsystem = "windows"]
use std::{fs, os::windows::{ffi::OsStrExt, process::CommandExt}, path::{Path, PathBuf}, process::{Child, Command}, sync::Mutex, time::Duration};
use tauri::{RunEvent, WebviewUrl, WebviewWindowBuilder};
use winreg::{enums::{HKEY_CURRENT_USER, KEY_READ}, RegKey};

static INNER: &[u8] = include_bytes!(env!("INNER"));
fn unpacked() -> u64 { env!("UNPACKED").parse().unwrap() }

/// 0 to 99 while files are written, 100 when done, or the reason it stopped.
#[derive(Clone)]
enum State { Percent(u64), Failed }
static STATE: Mutex<State> = Mutex::new(State::Percent(0));
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn work_dir() -> PathBuf { std::env::temp_dir().join(format!("slipstream-setup-{}", std::process::id())) }
fn unpack() -> std::io::Result<PathBuf> {
    fs::create_dir_all(work_dir())?;
    let exe = work_dir().join("installer.exe");
    fs::write(&exe, INNER)?;
    Ok(exe)
}
/// Where an earlier version lives, if it is still there.
fn installed() -> Option<PathBuf> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Slipstream", KEY_READ).ok()?;
    let dir = PathBuf::from(key.get_value::<String, _>("InstallLocation").ok()?.trim_matches('"'));
    dir.join("slipstream.exe").exists().then_some(dir)
}
fn free(dir: &Path) -> Option<u64> {
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let there = dir.ancestors().find(|d| d.exists())?;
    let wide: Vec<u16> = there.as_os_str().encode_wide().chain([0]).collect();
    let mut n = 0;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut n), None, None) }.ok()?;
    Some(n)
}
/// The app always gets a folder of its own, so removing it can never touch anything else.
fn own_folder(picked: &Path) -> PathBuf {
    if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Slipstream")) { picked.into() } else { picked.join("Slipstream") }
}
fn writable(dir: &Path) -> bool {
    let fresh = !dir.exists();
    let probe = dir.join(".slipstream-probe");
    let ok = fs::create_dir_all(dir).and_then(|_| fs::write(&probe, b"")).is_ok();
    let _ = fs::remove_file(&probe);
    if fresh { let _ = fs::remove_dir(dir); } // only removes an empty folder
    ok
}
fn size(dir: &Path) -> u64 {
    fs::read_dir(dir).map_or(0, |all| all.flatten().map(|f| f.metadata().map_or(0, |m| if m.is_dir() { size(&f.path()) } else { m.len() })).sum())
}

#[tauri::command(async)]
fn info() -> serde_json::Value {
    let old = installed();
    let dir = old.clone().or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Slipstream")));
    serde_json::json!({ "dir": dir, "old": old.is_some(), "need": unpacked() })
}
#[tauri::command(async)]
fn license() -> &'static str { include_str!("../../LICENSE.txt").trim_start_matches('\u{feff}') }
#[tauri::command(async)]
fn pick() -> Option<PathBuf> {
    use windows::Win32::{System::Com::*, UI::{Shell::*, WindowsAndMessaging::GetForegroundWindow}};
    let owner = unsafe { GetForegroundWindow() }.0 as usize;
    // The dialog needs a thread of its own kind.
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(Some(windows::Win32::Foundation::HWND(owner as _))).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }).join().ok()?.map(|p| own_folder(Path::new(&p)))
}
/// Starts installing. Returns "write" or "space" if the folder cannot be used.
#[tauri::command(async)]
fn install(dir: PathBuf, lang: String) -> &'static str {
    use std::sync::atomic::Ordering::SeqCst;
    if !dir.is_absolute() || dir.to_string_lossy().contains('"') { return "write" }
    // Room for the files and for the packed installer beside them.
    if free(&dir).is_some_and(|n| n < unpacked() + INNER.len() as u64 * 2) { return "space" }
    if !writable(&dir) { return "write" }
    if BUSY.swap(true, SeqCst) { return "ok" }
    *STATE.lock().unwrap() = State::Percent(0);
    std::thread::spawn(move || {
        let done = run(&dir, &lang);
        *STATE.lock().unwrap() = if done { State::Percent(100) } else { State::Failed };
        BUSY.store(false, SeqCst);
    });
    "ok"
}
fn run(dir: &Path, lang: &str) -> bool {
    // /D= has to come last and must not be quoted, even with spaces in it.
    let child = unpack().and_then(|exe| Command::new(exe).raw_arg(format!("/S /D={}", dir.display())).spawn());
    let Ok(child) = child else { return false };
    let ok = watch(child, dir);
    let _ = fs::remove_dir_all(work_dir());
    if !(ok && dir.join("slipstream.exe").exists()) { return false }
    remember(lang);
    // An older copy may still run from another folder. It would answer the first start and ignore the chosen language.
    if Command::new(dir.join("slipstream.exe")).arg("--quit").status().is_ok() { std::thread::sleep(Duration::from_millis(1500)) }
    true
}
fn watch(mut child: Child, dir: &Path) -> bool {
    // Over an older version the folder is full from the start, so the bar follows the clock there.
    let (before, start) = (size(dir), std::time::Instant::now());
    loop {
        if let Ok(Some(s)) = child.try_wait() { return s.success() }
        let files = size(dir).saturating_sub(before) * 99 / unpacked();
        let clock = if before > unpacked() / 2 { start.elapsed().as_millis() as u64 / 90 } else { 0 };
        if let State::Percent(p) = &mut *STATE.lock().unwrap() { *p = files.max(clock).clamp(*p, 99) }
        std::thread::sleep(Duration::from_millis(60));
    }
}
/// The app reads this once at its next start. A language is never worth a failed installation.
fn remember(lang: &str) {
    if let Some(d) = std::env::var_os("APPDATA") {
        let d = PathBuf::from(d).join("Slipstream");
        let _ = fs::create_dir_all(&d).and_then(|_| fs::write(d.join("language.txt"), lang));
    }
}
#[tauri::command(async)]
fn progress() -> i32 { match *STATE.lock().unwrap() { State::Percent(p) => p as i32, State::Failed => -1 } }
#[tauri::command(async)]
fn start(dir: PathBuf) -> bool { Command::new(dir.join("slipstream.exe")).current_dir(&dir).spawn().is_ok() }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Unattended installs, and PCs without the part of Windows that draws this window: the plain installer brings it along.
    if !args.is_empty() || tauri::webview_version().is_err() {
        let code = unpack().and_then(|exe| Command::new(exe).raw_arg(args.join(" ")).status()).ok().and_then(|s| s.code()).unwrap_or(1);
        let _ = fs::remove_dir_all(work_dir());
        std::process::exit(code);
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![info, license, pick, install, progress, start])
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("setup.html".into()))
                .title("Slipstream Setup").inner_size(980.0, 640.0).resizable(false).maximizable(false).center().decorations(false)
                .background_color(tauri::window::Color(11, 48, 71, 255))
                .data_directory(work_dir().join("view")).build()?;
            Ok(())
        })
        .build(tauri::generate_context!()).expect("setup window")
        .run(|_, e| match e {
            // Closing the window halfway would leave half an app behind.
            RunEvent::ExitRequested { api, .. } if BUSY.load(std::sync::atomic::Ordering::SeqCst) => api.prevent_exit(),
            RunEvent::Exit => for _ in 0..30 {
                if fs::remove_dir_all(work_dir()).is_ok() || !work_dir().exists() { break }
                std::thread::sleep(Duration::from_millis(100)); // the browser parts let go of their files a little later
            },
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_are_checked() {
        assert_eq!(own_folder(Path::new(r"D:\Games")), Path::new(r"D:\Games\Slipstream"));
        assert_eq!(own_folder(Path::new(r"D:\slipstream")), Path::new(r"D:\slipstream"));
        assert_eq!(own_folder(Path::new(r"D:\")), Path::new(r"D:\Slipstream"));
        let d = std::env::temp_dir().join("slipstream-setup-test");
        assert!(writable(&d) && !d.exists(), "leaves nothing behind");
        assert!(!writable(Path::new(r"C:\Windows\System32\slipstream-test")));
        assert!(free(&d).unwrap() > 0 && install("relative".into(), "en".into()) == "write");
    }
}
