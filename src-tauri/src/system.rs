//! Checks the PC for things that quietly cost speed.
use crate::{sys, tweaks};
use serde::Serialize;
use std::path::Path;
use windows_sys::Win32::System::SystemInformation::{GetSystemFirmwareTable, GetTickCount64};
use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

#[derive(Debug, PartialEq, Serialize)]
pub struct Module { mb: u64, speed: u32, rated: u32 }
/// Speed printed in a part number, such as 3200 in LD4BU008G-3200XG.
fn rated(part: &str) -> u32 {
    part.split(|c: char| !c.is_ascii_digit()).filter(|d| d.len() == 4).filter_map(|d| d.parse().ok()).find(|n| (2133..=9000).contains(n)).unwrap_or(0)
}
/// Memory modules from the mainboard's SMBIOS table.
fn modules(t: &[u8]) -> Vec<Module> {
    let (mut out, mut i) = (vec![], 0);
    while i + 4 <= t.len() {
        let (kind, len) = (t[i], t[i + 1] as usize);
        if len < 4 || i + len > t.len() { break }
        let s = &t[i..i + len];
        let mut end = i + len;
        while end + 1 < t.len() && (t[end] != 0 || t[end + 1] != 0) { end += 1 }
        if kind == 17 && len > 0x21 {
            let w = |o: usize| u16::from_le_bytes([s[o], s[o + 1]]) as u32;
            let mut mb = w(0x0C) as u64;
            if mb == 0x7FFF && len >= 0x20 { mb = u32::from_le_bytes(s[0x1C..0x20].try_into().unwrap()) as u64 }
            if mb > 0 && mb != 0xFFFF {
                let part = t[i + len..end].split(|b| *b == 0).nth((s[0x1A] as usize).wrapping_sub(1)).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                out.push(Module { mb, speed: w(0x20), rated: rated(&part).max(w(0x15)) });
            }
        }
        i = end + 2;
    }
    out
}
fn memory_modules() -> Vec<Module> {
    unsafe {
        let sig = u32::from_be_bytes(*b"RSMB");
        let mut b = vec![0u8; GetSystemFirmwareTable(sig, 0, std::ptr::null_mut(), 0) as usize];
        GetSystemFirmwareTable(sig, 0, b.as_mut_ptr(), b.len() as u32);
        if b.len() < 8 { vec![] } else { modules(&b[8..]) }
    }
}

#[derive(Serialize)]
pub struct Check { id: &'static str, good: bool, a: String, b: String, fix: bool }
#[derive(Serialize)]
pub struct Report { cpu: String, gpu: String, vendor: &'static str, ram: String, windows: String, screen: String, checks: Vec<Check> }

/// Graphics cards as name, driver date (month-day-year) and maker.
pub fn cards() -> Vec<(String, String, &'static str)> {
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}") else { return vec![] };
    let mut v: Vec<_> = class.enum_keys().flatten().filter_map(|k| {
        let k = class.open_subkey(k).ok()?;
        let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
        let id = s("MatchingDeviceId").to_lowercase();
        let vendor = if id.contains("ven_10de") { "nvidia" } else if id.contains("ven_1002") { "amd" } else if id.contains("ven_8086") { "intel" } else { return None };
        Some((s("DriverDesc"), s("DriverDate"), vendor))
    }).collect();
    v.sort_by_key(|c| ["nvidia", "amd", "intel"].iter().position(|x| *x == c.2)); // the card games run on comes first
    v.dedup_by(|a, b| a.0 == b.0);
    v
}
/// Whole months since a month-day-year date.
fn months_since(date: &str, year: i32, month: i32) -> Option<i32> {
    let mut p = date.split(['-', '/']).map(|n| n.parse::<i32>());
    let (m, _, y) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
    Some((year - y) * 12 + month - m)
}

pub fn report() -> Report {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let read = |path: &str, name: &str| hklm.open_subkey(path).and_then(|k| k.get_value::<String, _>(name)).unwrap_or_default().trim().to_string();
    let mods = memory_modules();
    let screens = sys::screens();
    let mut checks = vec![];
    let mut add = |id, good, a: String, b: String, fix| checks.push(Check { id, good, a, b, fix });
    for s in &screens { add("refresh", s.hz + 1 >= s.best_hz, s.hz.to_string(), s.best_hz.to_string(), true) }
    if let Some(m) = mods.iter().filter(|m| m.speed > 0).min_by_key(|m| m.speed) {
        let rated = mods.iter().map(|m| m.rated).min().unwrap_or(0);
        add("ram_speed", m.speed + 40 >= rated, m.speed.to_string(), rated.to_string(), false);
        add("ram_dual", mods.len() > 1, mods.len().to_string(), String::new(), false);
    }
    let free = sys::free_space(Path::new(r"C:\"));
    add("disk", free > 20 << 30, (free >> 30).to_string(), String::new(), false);
    let cards = cards();
    let today = sys::stamp(); // year-month-day
    let now = |i: usize| today.split(['-', ' ']).nth(i).and_then(|n| n.parse().ok()).unwrap_or(0);
    if let Some(m) = cards.first().and_then(|c| months_since(&c.1, now(0), now(1))) { add("driver", m < 12, m.to_string(), String::new(), false) }
    // Without a page file, games that reserve a lot of memory close without a message.
    let (commit, total) = sys::commit();
    add("pagefile", commit > total + (1 << 30) || total > 60 << 30, String::new(), String::new(), false);
    let runtime = ["x64", "x86"].iter().all(|a| hklm.open_subkey(format!(r"SOFTWARE\{}Microsoft\VisualStudio\14.0\VC\Runtimes\{a}", if *a == "x86" { r"WOW6432Node\" } else { "" }))
        .and_then(|k| k.get_value::<u32, _>("Installed")).is_ok_and(|v| v == 1));
    add("runtime", runtime, String::new(), String::new(), true);
    let days = unsafe { GetTickCount64() } / 86_400_000;
    add("uptime", days < 7, days.to_string(), String::new(), false);
    let pending = hklm.open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired").is_ok();
    add("pending", !pending, String::new(), String::new(), false);
    let on = |id: &str| tweaks::is_on_id(id);
    add("check_gamemode", on("gamemode"), String::new(), String::new(), true);
    add("check_dvr", on("dvr"), String::new(), String::new(), true);
    let total: u64 = mods.iter().map(|m| m.mb).sum();
    let build = read(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild");
    let name = read(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName");
    Report {
        cpu: read(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
        gpu: cards.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(" + "),
        vendor: cards.first().map_or("", |c| c.2),
        ram: format!("{} GB{}", total >> 10, mods.first().map_or(String::new(), |m| format!(", {} MHz", m.speed))),
        // Windows 11 still calls itself Windows 10 here.
        windows: format!("{} ({build})", if build.parse::<u32>().unwrap_or(0) >= 22000 { name.replace("10", "11") } else { name }),
        screen: screens.iter().map(|s| format!("{} × {}, {} Hz", s.width, s.height, s.hz)).collect::<Vec<_>>().join(" + "),
        checks,
    }
}

#[derive(Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Drive { name: String, kind: String, health: String, size: u64, letters: Vec<String>, games: Vec<String> }
/// Physical drives with their own health report and the games stored on them.
pub fn drives() -> Option<Vec<Drive>> {
    let out = sys::output("powershell", &["-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; ConvertTo-Json -Compress -Depth 3 @(Get-PhysicalDisk | ForEach-Object { $d=$_; @{name=$d.FriendlyName; kind=[string]$d.MediaType; health=[string]$d.HealthStatus; size=[uint64]$d.Size; letters=@(Get-Partition -DiskNumber $d.DeviceId -ErrorAction SilentlyContinue | Where-Object DriveLetter | ForEach-Object { [string]$_.DriveLetter })} })"])?;
    let mut v: Vec<Drive> = serde_json::from_str(out.trim()).ok()?;
    for g in crate::steam::known().iter() {
        if let Some(d) = v.iter_mut().find(|d| d.letters.iter().any(|l| g.dir.to_uppercase().starts_with(&l.to_uppercase()))) { d.games.push(g.name.clone()) }
    }
    Some(v)
}

static HEAT: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(vec![]);
pub const HEAT_SECONDS: usize = 20;
/// Work done in each second so far while every processor core is busy.
pub fn heat_state() -> Vec<u64> { HEAT.lock().unwrap().clone() }
/// Keeps all cores busy for a short while. A processor that gets too hot does less work towards the end.
pub fn heat_run() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Relaxed) { return }
    HEAT.lock().unwrap().clear();
    let (stop, work) = (AtomicBool::new(false), AtomicU64::new(0));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                // Below everything else, so the PC stays usable.
                sys::calm_thread();
                let mut x = 1.000001f64;
                while !stop.load(Relaxed) {
                    for _ in 0..20_000 { x = (x * 1.0000001 + 0.000001).sqrt(); }
                    std::hint::black_box(x);
                    work.fetch_add(1, Relaxed);
                }
            });
        }
        for _ in 0..HEAT_SECONDS {
            std::thread::sleep(std::time::Duration::from_secs(1));
            HEAT.lock().unwrap().push(work.swap(0, Relaxed));
        }
        stop.store(true, Relaxed);
    });
    BUSY.store(false, Relaxed);
}

/// Shuts the PC down after some minutes; 0 cancels.
pub fn shutdown_in(minutes: u32) -> bool {
    let secs = (minutes.min(24 * 60) * 60).to_string();
    let ran = |args: &[&str]| sys::quiet("shutdown", args);
    let _ = ran(&["/a"]);
    minutes == 0 || ran(&["/s", "/t", &secs])
}
pub fn flush_dns() -> bool { sys::quiet("ipconfig", &["/flushdns"]) }
/// Asks Windows for a restore point. Runs in the administrator copy.
pub fn restore_point() -> bool {
    // Windows skips a second point within 24 hours unless this value is 0, so it is 0 for a moment. Counting shows whether one was really made.
    sys::quiet("powershell", &["-NoProfile", "-Command", "$ErrorActionPreference='Stop'; $k='HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\SystemRestore'; $v='SystemRestorePointCreationFrequency'; $old=(Get-ItemProperty $k -ErrorAction SilentlyContinue).$v; try { Set-ItemProperty $k $v 0 -Type DWord; Enable-ComputerRestore -Drive 'C:\\'; $n=@(Get-ComputerRestorePoint).Count; Checkpoint-Computer -Description 'Slipstream' -RestorePointType MODIFY_SETTINGS -WarningAction SilentlyContinue; $made=@(Get-ComputerRestorePoint).Count -gt $n } finally { if ($null -eq $old) { Remove-ItemProperty $k $v -ErrorAction SilentlyContinue } else { Set-ItemProperty $k $v $old -Type DWord } }; if (!$made) { exit 1 }"])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn driver_age() {
        assert_eq!(months_since("11-5-2025", 2026, 2), Some(3));
        assert_eq!(months_since("", 2026, 2), None);
    }
    #[test]
    fn part_numbers() {
        assert_eq!(rated("LD4BU008G-3200XG"), 3200);
        assert_eq!(rated("CMK16GX4M2B3200C16"), 3200);
        assert_eq!(rated("F5-6000J3038F16G"), 6000);
        assert_eq!(rated("HMA81GU6CJR8N"), 0);
    }
    #[test]
    fn broken_tables_do_not_panic() {
        assert!(modules(&[17, 40, 0]).is_empty() && modules(&[17, 2, 0, 0, 0]).is_empty() && modules(&[17, 0x28, 1, 1, 0]).is_empty());
    }
}
