//! Thin wrappers over the Win32 calls the app needs.
use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Security::*,
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Diagnostics::ToolHelp::*, Power::*, ProcessStatus::*, SystemInformation::*, Threading::*,
    },
    UI::{Accessibility::*, Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn from_wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

/// (used, total) physical memory in bytes.
pub fn memory() -> (u64, u64) {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys)
    }
}

/// (memory Windows can promise to programs, physical memory) in bytes. The first includes the page file.
pub fn commit() -> (u64, u64) {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        (m.ullTotalPageFile, m.ullTotalPhys)
    }
}

/// Cumulative (idle, total) processor time. Load is the change between two calls.
pub fn cpu_times() -> (u64, u64) {
    let v = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    unsafe {
        let (mut i, mut k, mut u) = std::mem::zeroed();
        GetSystemTimes(&mut i, &mut k, &mut u);
        (v(i), v(k) + v(u)) // kernel time already includes idle time
    }
}

/// (pid, exe name) for every process.
pub fn processes() -> Vec<(u32, String)> {
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            out.push((e.th32ProcessID, from_wide(&e.szExeFile)));
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

fn with_process<T>(pid: u32, access: u32, f: impl FnOnce(HANDLE) -> T) -> Option<T> {
    unsafe {
        let h = OpenProcess(access, 0, pid);
        if h.is_null() {
            return None;
        }
        let r = f(h);
        CloseHandle(h);
        Some(r)
    }
}

/// When a process started. Windows reuses the numbers of closed ones, so both together name a process.
pub fn started(pid: u32) -> Option<u64> {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let mut t: [FILETIME; 4] = std::mem::zeroed();
        let [a, b, c, d] = &mut t;
        (GetProcessTimes(h, a, b, c, d) != 0).then(|| (t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64)
    })?
}

pub fn process_path(pid: u32) -> Option<String> {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        (QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) != 0)
            .then(|| String::from_utf16_lossy(&b[..n as usize]))
    })?
}

pub fn process_memory(pid: u32) -> u64 {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        K32GetProcessMemoryInfo(h, &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        c.WorkingSetSize as u64
    })
    .unwrap_or(0)
}

/// Memory Windows keeps as file cache, in bytes.
pub fn cached() -> u64 {
    unsafe {
        let mut p: PERFORMANCE_INFORMATION = std::mem::zeroed();
        K32GetPerformanceInfo(&mut p, size_of::<PERFORMANCE_INFORMATION>() as u32);
        (p.SystemCache * p.PageSize) as u64
    }
}

/// Empties the standby cache. Needs administrator rights.
pub fn purge_standby() -> bool {
    #[link(name = "ntdll")]
    extern "system" {
        fn NtSetSystemInformation(class: i32, info: *const i32, len: u32) -> i32;
    }
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 { return false }
        let mut p: TOKEN_PRIVILEGES = std::mem::zeroed();
        p.PrivilegeCount = 1;
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        LookupPrivilegeValueW(null_mut(), wide("SeProfileSingleProcessPrivilege").as_ptr(), &mut p.Privileges[0].Luid);
        AdjustTokenPrivileges(token, 0, &p, 0, null_mut(), null_mut());
        CloseHandle(token);
        NtSetSystemInformation(80, &4, 4) >= 0 // SystemMemoryListInformation, MemoryPurgeStandbyList
    }
}

/// A handle that only allows asking for the exit code.
pub struct Watch(HANDLE);
unsafe impl Send for Watch {}
impl Watch {
    pub fn new(pid: u32) -> Option<Self> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Watch(h))
    }
    pub fn exit_code(&self) -> u32 {
        let mut c = 0;
        unsafe { GetExitCodeProcess(self.0, &mut c) };
        c
    }
}
impl Drop for Watch {
    fn drop(&mut self) { unsafe { CloseHandle(self.0) }; }
}

pub fn trim(pid: u32) {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, |h| unsafe {
        K32EmptyWorkingSet(h)
    });
}

/// The same for a program and the helpers it started.
pub fn trim_family(pid: u32) {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            if e.th32ProcessID == pid || e.th32ParentProcessID == pid { trim(e.th32ProcessID) }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
}

/// Moves a process from one priority class to another. False if it was not in `from`.
pub fn shift_priority(pid: u32, from: u32, to: u32) -> bool {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, |h| unsafe {
        GetPriorityClass(h) == from && SetPriorityClass(h, to) != 0
    })
    .unwrap_or(false)
}
/// Background mode: Windows runs the program at an efficient clock speed and reuses its memory first.
/// Both are documented hints that end when switched off or when the program closes.
pub fn efficient(pid: u32, on: bool) {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, |h| unsafe {
        let p = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 }, StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 } };
        SetProcessInformation(h, ProcessPowerThrottling, &p as *const _ as _, size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32);
        let m = MEMORY_PRIORITY_INFORMATION { MemoryPriority: if on { MEMORY_PRIORITY_LOW } else { MEMORY_PRIORITY_NORMAL } };
        SetProcessInformation(h, ProcessMemoryPriority, &m as *const _ as _, size_of::<MEMORY_PRIORITY_INFORMATION>() as u32);
    });
}
pub const NORMAL: u32 = NORMAL_PRIORITY_CLASS;
pub const BELOW: u32 = BELOW_NORMAL_PRIORITY_CLASS;
pub const ABOVE: u32 = ABOVE_NORMAL_PRIORITY_CLASS;

pub fn foreground_pid() -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid
}

// Power plans travel as u128 so they can be saved as plain text.
pub const HIGH_PERFORMANCE: u128 = 0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c;
/// "Ultimate Performance", hidden by default but switched on by many players.
pub const ULTIMATE: u128 = 0xe9a42b02_d5df_448d_aa00_03f14749eb61;
pub fn power_plan() -> Option<u128> {
    unsafe {
        let mut g = null_mut();
        if PowerGetActiveScheme(null_mut(), &mut g) != 0 {
            return None;
        }
        let v = *g;
        LocalFree(g as _);
        Some((v.data1 as u128) << 96 | (v.data2 as u128) << 80 | (v.data3 as u128) << 64
            | u64::from_be_bytes(v.data4) as u128)
    }
}
pub fn set_power_plan(plan: u128) -> bool {
    unsafe { PowerSetActiveScheme(null_mut(), &windows_sys::core::GUID::from_u128(plan)) == 0 }
}

/// Visible top-level windows as (hwnd, pid).
pub fn windows() -> Vec<(isize, u32)> {
    unsafe extern "system" fn cb(h: HWND, p: LPARAM) -> windows_sys::core::BOOL {
        if IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0 && GetWindow(h, GW_OWNER).is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            (*(p as *mut Vec<(isize, u32)>)).push((h as isize, pid));
        }
        1
    }
    let mut v: Vec<(isize, u32)> = vec![];
    unsafe { EnumWindows(Some(cb), &mut v as *mut _ as LPARAM) };
    v
}
/// Asks a window to close, so the app can still offer to save.
pub fn close_window(h: isize) {
    unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
}

/// Runs this exe again with administrator rights and waits. None if the user refused.
pub fn run_elevated(args: &str) -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    let (verb, file, params) = (wide("runas"), wide(exe), wide(args));
    unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOCLOSEPROCESS;
        i.lpVerb = verb.as_ptr();
        i.lpFile = file.as_ptr();
        i.lpParameters = params.as_ptr();
        if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() {
            return None;
        }
        let mut code = 1;
        WaitForSingleObject(i.hProcess, INFINITE);
        GetExitCodeProcess(i.hProcess, &mut code);
        CloseHandle(i.hProcess);
        Some(code)
    }
}

/// True while an administrator copy of this app is alive.
pub fn helper_running() -> bool {
    processes().iter().filter(|p| p.1.eq_ignore_ascii_case("slipstream.exe")).count() > 1
}

pub fn pick_exe() -> Option<String> {
    let filter = wide("*.exe\0*.exe\0");
    let mut buf = [0u16; 1024];
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = GetForegroundWindow();
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
        (GetOpenFileNameW(&mut o) != 0).then(|| from_wide(&buf))
    }
}

// --- settings that live behind SystemParametersInfo instead of the registry ---
const SAVE: u32 = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;

pub fn mouse_accel() -> bool {
    let mut v = [0i32; 3];
    unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, v.as_mut_ptr() as _, 0) };
    v[2] != 0
}
pub fn set_mouse_accel(on: bool) -> bool {
    let mut v = if on { [6i32, 10, 1] } else { [0; 3] };
    unsafe { SystemParametersInfoW(SPI_SETMOUSE, 0, v.as_mut_ptr() as _, SAVE) != 0 }
}
fn sticky() -> STICKYKEYS {
    let mut s = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, dwFlags: 0 };
    unsafe { SystemParametersInfoW(SPI_GETSTICKYKEYS, s.cbSize, &mut s as *mut _ as _, 0) };
    s
}
pub fn sticky_hotkey() -> bool {
    sticky().dwFlags & SKF_HOTKEYACTIVE != 0
}
pub fn set_sticky_hotkey(on: bool) -> bool {
    let mut s = sticky();
    s.dwFlags = if on { s.dwFlags | SKF_HOTKEYACTIVE } else { s.dwFlags & !SKF_HOTKEYACTIVE };
    unsafe { SystemParametersInfoW(SPI_SETSTICKYKEYS, s.cbSize, &mut s as *mut _ as _, SAVE) != 0 }
}
pub fn window_animation() -> bool {
    let mut a = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
    unsafe { SystemParametersInfoW(SPI_GETANIMATION, a.cbSize, &mut a as *mut _ as _, 0) };
    a.iMinAnimate != 0
}
pub fn set_window_animation(on: bool) -> bool {
    let mut a = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: on as i32 };
    unsafe { SystemParametersInfoW(SPI_SETANIMATION, a.cbSize, &mut a as *mut _ as _, SAVE) != 0 }
}

/// One echo request. Round trip in milliseconds, or None when it was lost.
pub fn ping(ip: [u8; 4]) -> Option<u32> {
    use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, NetworkManagement::IpHelper::*};
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE { return None }
        let data = [0u8; 32];
        let mut reply = [0u64; 32]; // u64 keeps the reply struct aligned
        let n = IcmpSendEcho(h, u32::from_ne_bytes(ip), data.as_ptr() as _, 32, std::ptr::null(),
            reply.as_mut_ptr() as _, size_of_val(&reply) as u32, 1000);
        IcmpCloseHandle(h);
        let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        (n > 0 && r.Status == 0).then_some(r.RoundTripTime)
    }
}

/// Opens a file or folder, or shows it selected in Explorer.
pub fn open(path: &str, reveal: bool) -> bool {
    if path.contains('"') || !std::path::Path::new(path).exists() { return false }
    if reveal { shell("explorer.exe", &format!("/select,\"{path}\""), None) } else { shell(path, "", None) }
}
pub fn shell(target: &str, args: &str, dir: Option<&str>) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let dir = dir.map(wide);
    let dir = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
    let (verb, file, args) = (wide("open"), wide(target), wide(args));
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), dir, SW_SHOWNORMAL) as isize > 32 }
}

pub struct Screen { pub device: Vec<u16>, pub x: i32, pub y: i32, pub width: u32, pub height: u32, pub hz: u32, pub best_hz: u32 }
impl Screen {
    pub fn handle(&self) -> usize { unsafe { MonitorFromPoint(POINT { x: self.x, y: self.y }, MONITOR_DEFAULTTOPRIMARY) as usize } }
}
/// Which graphics card a screen belongs to, and its number among the screens of that card.
pub fn screen_card(handle: usize) -> Option<(u32, u32)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..).map_while(|a| Some((a, f.EnumAdapters1(a).ok()?))).find_map(|(a, card)| {
            (0..).map_while(|o| card.EnumOutputs(o).ok()).position(|o| o.GetDesc().is_ok_and(|d| d.Monitor.0 as usize == handle)).map(|o| (a, o as u32))
        })
    }
}
/// The lock screen or a question for approval covers the desktop; programs cannot see it then.
pub fn locked() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    unsafe {
        let d = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if d.is_null() { return true }
        CloseDesktop(d);
        false
    }
}
fn mode(device: &[u16], n: u32) -> Option<DEVMODEW> {
    unsafe {
        let mut m: DEVMODEW = std::mem::zeroed();
        m.dmSize = size_of::<DEVMODEW>() as u16;
        (EnumDisplaySettingsW(device.as_ptr(), n, &mut m) != 0).then_some(m)
    }
}
/// Windows 10 draws a yellow frame around the screen while programs use its newer way of capturing. Windows 11 can leave it out.
pub fn capture_frame() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuild")).ok().and_then(|b| b.parse::<u32>().ok()).is_none_or(|b| b < 22000)
}
/// Screens in use, with the current refresh rate and the best one for the same resolution.
pub fn screens() -> Vec<Screen> {
    let mut out = vec![];
    for i in 0.. {
        let mut d: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(null_mut(), i, &mut d, 0) } == 0 { break }
        if d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 { continue }
        let device = d.DeviceName.to_vec();
        let Some(now) = mode(&device, ENUM_CURRENT_SETTINGS) else { continue };
        let best = (0..).map_while(|n| mode(&device, n))
            .filter(|m| (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel))
            .map(|m| m.dmDisplayFrequency).max().unwrap_or(0);
        let at = unsafe { now.Anonymous1.Anonymous2.dmPosition };
        out.push(Screen { device, x: at.x, y: at.y, width: now.dmPelsWidth, height: now.dmPelsHeight, hz: now.dmDisplayFrequency, best_hz: best.max(now.dmDisplayFrequency) });
    }
    out
}
/// Switches every screen to its best refresh rate. Without `keep` Windows forgets it at the next restart.
pub fn best_refresh(keep: bool) -> bool {
    screens().iter().all(|s| {
        if !keep && s.hz == s.best_hz { return true }
        let Some(mut m) = mode(&s.device, ENUM_CURRENT_SETTINGS) else { return false };
        m.dmDisplayFrequency = s.best_hz;
        m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
        let set = |flags| unsafe { ChangeDisplaySettingsExW(s.device.as_ptr(), &m, null_mut(), flags, null_mut()) } == DISP_CHANGE_SUCCESSFUL;
        set(CDS_TEST) && set(if keep { CDS_UPDATEREGISTRY } else { 0 })
    })
}
/// Back to the refresh rates saved in Windows.
pub fn saved_refresh() { unsafe { ChangeDisplaySettingsExW(null_mut(), null_mut(), null_mut(), 0, null_mut()) }; }

pub fn free_space(dir: &std::path::Path) -> u64 {
    let mut n = 0;
    unsafe { GetDiskFreeSpaceExW(wide(dir).as_ptr(), &mut n, null_mut(), null_mut()) };
    n
}
/// Local time as it appears in file names.
pub fn stamp() -> String {
    let mut t = unsafe { std::mem::zeroed::<SYSTEMTIME>() };
    unsafe { GetLocalTime(&mut t) };
    format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
pub fn recycle(path: &str) -> bool {
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    unsafe {
        let mut o: SHFILEOPSTRUCTW = std::mem::zeroed();
        o.wFunc = FO_DELETE;
        o.pFrom = from.as_ptr();
        o.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
        SHFileOperationW(&mut o) == 0 && o.fAnyOperationsAborted == 0
    }
}
/// Runs a Windows command without a window.
pub fn quiet(program: &str, args: &[&str]) -> bool { output(program, args).is_some() }
/// What the command printed, or None if it failed.
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let o = std::process::Command::new(program).args(args).creation_flags(0x0800_0000).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// A message box in Turkish or English, for moments when the window can't be shown.
pub fn tell(tr: &str, en: &str) {
    let text = if unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF == 0x1F { tr } else { en };
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Slipstream").as_ptr(), MB_OK | MB_ICONWARNING) };
}
pub fn pick_folder() -> Option<String> {
    use windows::Win32::{System::Com::*, UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH}};
    let owner = unsafe { GetForegroundWindow() } as usize;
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
    }).join().ok()?
}
/// Lets every normal program go first on the calling thread.
pub fn calm_thread() { unsafe { windows_sys::Win32::System::Threading::SetThreadPriority(windows_sys::Win32::System::Threading::GetCurrentThread(), -1) }; }
