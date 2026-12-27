//! Repairs for things that break in Windows. Every step uses Windows' own tools and touches no personal file.
use crate::{health, net, sys, system};
use serde::Serialize;
use std::{fs, path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}};

/// id, needs administrator, needs a restart, usual minutes
const STEPS: [(&str, bool, bool, u32); 11] = [
    ("system", true, false, 15), ("disk", true, false, 5), ("drives", true, false, 5), ("network", true, true, 1), ("update", true, false, 1), ("audio", true, false, 1),
    ("clock", true, false, 1), ("shaders", false, false, 1), ("explorer", false, false, 1), ("store", false, false, 1),
    ("tcp", true, false, 1), // offered by the internet tool only
];

#[derive(Serialize)]
pub struct Offer { id: &'static str, admin: bool, restart: bool, minutes: u32, why: Option<&'static str> }
/// Looks for signs of trouble and says which repairs fit them. Changes nothing.
pub fn scan() -> Vec<Offer> {
    let service_down = |name: &str| sys::output("sc", &["query", name]).is_some_and(|o| !o.contains(": 4 "));
    let (seen, update, net, clock) = std::thread::scope(|s| {
        let seen = s.spawn(|| health::scan().unwrap_or_default());
        let update = s.spawn(|| sys::output("wevtutil", &["qe", "System", "/q:*[System[Provider[@Name='Microsoft-Windows-WindowsUpdateClient'] and EventID=20 and TimeCreated[timediff(@SystemTime) <= 1209600000]]]", "/f:xml", "/c:50"]).map_or(0, |x| x.matches("<Event ").count()));
        // Addresses answer but names don't: the part between them is broken.
        let net = s.spawn(|| sys::ping([1, 1, 1, 1]).is_some() && std::net::ToSocketAddrs::to_socket_addrs("www.microsoft.com:443").is_err());
        let clock = s.spawn(net::clock_error);
        (seen.join().unwrap_or_default(), update.join().unwrap_or(0), net.join().unwrap_or(false), clock.join().ok().flatten())
    });
    let has = |k: &str| seen.iter().any(|p| p.is(k));
    STEPS.iter().filter(|s| s.0 != "tcp").map(|&(id, admin, restart, minutes)| Offer { id, admin, restart, minutes, why: match id {
        "system" if has("power") => Some("power"),
        "disk" if has("disk") => Some("disk"),
        "disk" if has("power") => Some("power"),
        "network" if net => Some("net_down"),
        "update" if update >= 3 => Some("update"),
        "audio" if service_down("Audiosrv") => Some("audio"),
        "clock" if clock.is_some_and(|c| c.abs() > 30.) => Some("clock"),
        "shaders" if has("driver") => Some("driver"),
        _ => None,
    } }).collect()
}

#[derive(Serialize, Clone)]
pub struct Progress { id: String, state: String }
static WORK: Mutex<Vec<Progress>> = Mutex::new(vec![]);
static BUSY: AtomicBool = AtomicBool::new(false);
/// The administrator copy reports here, because it may run under another account.
fn report_file() -> PathBuf { PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default()).join("Slipstream").join("repair.txt") }
fn read_report() -> Vec<Progress> {
    fs::read_to_string(report_file()).unwrap_or_default().lines().filter_map(|l| l.split_once(' ')).map(|(id, s)| Progress { id: id.into(), state: s.into() }).collect()
}
#[derive(Serialize)]
pub struct State { busy: bool, steps: Vec<Progress> }
pub fn state() -> State {
    let mut steps = WORK.lock().unwrap().clone();
    let busy = BUSY.load(Relaxed);
    if busy { merge(&mut steps, read_report()) }
    State { busy, steps }
}
fn merge(steps: &mut [Progress], news: Vec<Progress>) {
    for n in news { if let Some(s) = steps.iter_mut().find(|s| s.id == n.id && s.state == "wait") { s.state = n.state } }
}
/// Runs the chosen repairs in a fixed order. `point` makes a Windows restore point first.
pub fn run(ids: &[String], point: bool) -> bool {
    if BUSY.swap(true, Relaxed) { return false }
    let chosen: Vec<_> = STEPS.iter().filter(|s| ids.iter().any(|i| i == s.0)).collect();
    let mut admin: Vec<&str> = chosen.iter().filter(|s| s.1).map(|s| s.0).collect();
    if point && !admin.is_empty() { admin.insert(0, "point") }
    let _ = fs::remove_file(report_file());
    *WORK.lock().unwrap() = admin.iter().copied().chain(chosen.iter().filter(|s| !s.1).map(|s| s.0)).map(|id| Progress { id: id.into(), state: "wait".into() }).collect();
    let set = |id: &str, state: &str| if let Some(p) = WORK.lock().unwrap().iter_mut().find(|p| p.id == id) { p.state = state.into() };
    if !admin.is_empty() {
        let allowed = sys::run_elevated(&format!("--elevated repair {}", admin.join(" "))).is_some();
        let mut w = WORK.lock().unwrap();
        if allowed { merge(&mut w, read_report()) }
        // Anything without a result was refused or cut off.
        for p in w.iter_mut().filter(|p| admin.contains(&p.id.as_str()) && !["done", "fail"].contains(&p.state.as_str())) { p.state = if allowed { "fail" } else { "refused" }.into() }
    }
    for s in chosen.iter().filter(|s| !s.1) {
        set(s.0, "run");
        set(s.0, if step(s.0) { "done" } else { "fail" });
    }
    let ok = WORK.lock().unwrap().iter().all(|p| p.state == "done" || p.id == "point");
    BUSY.store(false, Relaxed);
    ok
}
/// Runs in the administrator copy. Knows only the ids above.
pub fn elevated(ids: &[String]) -> i32 {
    if ids.is_empty() || !ids.iter().all(|i| i == "point" || STEPS.iter().any(|s| s.0 == i && s.1)) { return 1 }
    let file = report_file();
    if let Some(d) = file.parent() { let _ = fs::create_dir_all(d); }
    let mut log = String::new();
    let mut ok = true;
    for id in ids {
        let _ = fs::write(&file, format!("{log}{id} run\n"));
        let good = if id == "point" { system::restore_point() } else { step(id) };
        ok &= good;
        log += &format!("{id} {}\n", if good { "done" } else { "fail" });
        let _ = fs::write(&file, &log);
    }
    !ok as i32
}

fn step(id: &str) -> bool {
    let run = sys::quiet;
    match id {
        "system" => {
            let store = run("dism", &["/Online", "/Cleanup-Image", "/RestoreHealth", "/NoRestart"]);
            run("sfc", &["/scannow"]) && store
        }
        "disk" => run("chkdsk", &[&std::env::var("SystemDrive").unwrap_or("C:".into()), "/scan"]),
        "drives" => run("defrag", &["/C", "/O"]), // trims SSDs, defragments hard disks
        "tcp" => run("netsh", &["int", "tcp", "set", "global", "autotuninglevel=normal"]),
        "network" => { step("tcp"); system::flush_dns(); run("netsh", &["winsock", "reset"]) }
        "update" => {
            let dir = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default());
            let (now, old) = (dir.join("SoftwareDistribution"), dir.join("SoftwareDistribution.slipstream-old"));
            for s in ["wuauserv", "bits"] { run("net", &["stop", s]); }
            let _ = fs::remove_dir_all(&old);
            let ok = !now.exists() || fs::rename(&now, &old).is_ok();
            for s in ["bits", "wuauserv"] { run("net", &["start", s]); }
            if ok { let _ = fs::remove_dir_all(&old); } // what is still in use goes with the next run
            ok
        }
        "audio" => run("powershell", &["-NoProfile", "-Command", "$ErrorActionPreference='Stop'; Restart-Service AudioEndpointBuilder -Force; Start-Service Audiosrv"]),
        "clock" => { run("net", &["start", "w32time"]); run("w32tm", &["/resync", "/force"]) }
        "shaders" => {
            let base = |v: &str| PathBuf::from(std::env::var_os(v).unwrap_or_default());
            let (local, low) = (base("LOCALAPPDATA"), base("USERPROFILE").join(r"AppData\LocalLow"));
            for d in [r"D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", r"AMD\VkCache", r"AMD\GLCache", r"Intel\ShaderCache"] { empty(&local.join(d)) }
            for d in [r"NVIDIA\PerDriverVersion\DXCache", r"NVIDIA\PerDriverVersion\GLCache", r"Intel\ShaderCache"] { empty(&low.join(d)) }
            true
        }
        "explorer" => {
            run("taskkill", &["/f", "/im", "explorer.exe"]);
            // Windows normally brings the desktop back by itself. Starting it twice would open a folder window.
            for _ in 0..6 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                if sys::processes().iter().any(|p| p.1.eq_ignore_ascii_case("explorer.exe")) { return true }
            }
            sys::shell("explorer.exe", "", None)
        }
        "store" => run("wsreset", &[]),
        _ => false,
    }
}
/// Deletes the files in a cache folder. Files in use stay, links are not followed.
fn empty(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.is_symlink() { continue }
        if m.is_dir() { empty(&e.path()); let _ = fs::remove_dir(e.path()); } else { let _ = fs::remove_file(e.path()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn administrator_copy_rejects_unknown_steps() {
        for bad in [vec![], vec!["format"], vec!["disk", "x"], vec!["explorer"]] { assert_eq!(elevated(&bad.iter().map(|s| s.to_string()).collect::<Vec<_>>()), 1); }
    }
    #[test]
    fn progress_fills_only_waiting_steps() {
        let p = |i: &str, s: &str| Progress { id: i.into(), state: s.into() };
        let mut w = vec![p("disk", "wait"), p("audio", "fail")];
        merge(&mut w, vec![p("disk", "run"), p("audio", "done"), p("odd", "done")]);
        assert_eq!(w.iter().map(|p| p.state.as_str()).collect::<Vec<_>>(), ["run", "fail"]);
    }
    #[test]
    fn empties_only_the_folder() {
        let d = std::env::temp_dir().join(format!("slipstream-empty-{}", std::process::id()));
        fs::create_dir_all(d.join("a/b")).unwrap();
        fs::write(d.join("a/b/x"), "1").unwrap(); fs::write(d.join("y"), "1").unwrap();
        empty(&d);
        assert!(d.exists() && fs::read_dir(&d).unwrap().next().is_none());
        fs::remove_dir(d).unwrap();
    }
}
