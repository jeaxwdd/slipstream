//! Windows settings, startup entries and temp file cleanup.
use crate::{store, sys};
use serde::Serialize;
use std::{fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};
use winreg::{enums::*, RegKey, RegValue};

struct Reg { hive: bool, path: &'static str, name: &'static str, on: u32, off: Option<u32> }
const CU: bool = false;
const LM: bool = true;
fn hive(machine: bool) -> RegKey { RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }) }
const fn r(hive: bool, path: &'static str, name: &'static str, on: u32, off: Option<u32>) -> Reg {
    Reg { hive, path, name, on, off }
}

struct Tweak {
    id: &'static str,
    impact: u8,
    recommended: bool,
    restart: bool,
    regs: &'static [Reg],
}
const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
static TWEAKS: &[Tweak] = &[
    Tweak { id: "gamemode", impact: 2, recommended: true, restart: false, regs: &[
        r(CU, r"Software\Microsoft\GameBar", "AutoGameModeEnabled", 1, Some(0))] },
    Tweak { id: "dvr", impact: 2, recommended: true, restart: false, regs: &[
        r(CU, r"System\GameConfigStore", "GameDVR_Enabled", 0, Some(1)),
        r(CU, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", 0, Some(1))] },
    // Not recommended: on some Windows 10 versions it stops Start menu search and app notifications.
    Tweak { id: "bgapps", impact: 2, recommended: false, restart: false, regs: &[
        r(CU, r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications", "GlobalUserDisabled", 1, Some(0))] },
    Tweak { id: "sticky", impact: 1, recommended: true, restart: false, regs: &[] },
    Tweak { id: "tips", impact: 1, recommended: true, restart: false, regs: &[
        r(CU, CDM, "SilentInstalledAppsEnabled", 0, Some(1)),
        r(CU, CDM, "SystemPaneSuggestionsEnabled", 0, Some(1)),
        r(CU, CDM, "SoftLandingEnabled", 0, Some(1)),
        r(CU, CDM, "SubscribedContent-338389Enabled", 0, Some(1))] },
    Tweak { id: "mouse", impact: 1, recommended: false, restart: false, regs: &[] },
    Tweak { id: "visuals", impact: 1, recommended: false, restart: false, regs: &[
        r(CU, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency", 0, Some(1))] },
    Tweak { id: "hags", impact: 2, recommended: false, restart: true, regs: &[
        r(LM, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", 2, Some(1))] },
    Tweak { id: "throttle", impact: 2, recommended: false, restart: true, regs: &[
        r(LM, r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling", "PowerThrottlingOff", 1, None)] },
    Tweak { id: "delivery", impact: 1, recommended: false, restart: false, regs: &[
        r(LM, r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", 0, None)] },
    Tweak { id: "updlimit", impact: 2, recommended: false, restart: false, regs: &[
        r(LM, r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DOPercentageMaxBackgroundBandwidth", 10, None)] },
    Tweak { id: "netthrottle", impact: 1, recommended: false, restart: true, regs: &[
        r(LM, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile", "NetworkThrottlingIndex", u32::MAX, Some(10))] },
    Tweak { id: "browsers", impact: 2, recommended: false, restart: false, regs: &[
        r(LM, r"SOFTWARE\Policies\Microsoft\Edge", "StartupBoostEnabled", 0, None),
        r(LM, r"SOFTWARE\Policies\Microsoft\Edge", "BackgroundModeEnabled", 0, None),
        r(LM, r"SOFTWARE\Policies\Google\Chrome", "BackgroundModeEnabled", 0, None)] },
    Tweak { id: "news", impact: 2, recommended: false, restart: true, regs: &[
        r(LM, r"SOFTWARE\Policies\Microsoft\Windows\Windows Feeds", "EnableFeeds", 0, None),
        r(LM, r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", 0, None)] },
    Tweak { id: "startdelay", impact: 1, recommended: false, restart: true, regs: &[
        r(CU, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize", "StartupDelayInMSec", 0, None)] },
    Tweak { id: "fastboot", impact: 1, recommended: false, restart: true, regs: &[
        r(LM, r"SYSTEM\CurrentControlSet\Control\Session Manager\Power", "HiberbootEnabled", 0, Some(1))] },
    Tweak { id: "adid", impact: 1, recommended: true, restart: false, regs: &[
        r(CU, r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0, Some(1)),
        r(CU, r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0, Some(1))] },
    Tweak { id: "diag", impact: 1, recommended: false, restart: true, regs: &[
        r(LM, r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", 1, None)] },
];

fn read(e: &Reg) -> Option<u32> {
    hive(e.hive).open_subkey(e.path).ok()?.get_value(e.name).ok()
}
fn write(e: &Reg, v: Option<u32>) -> bool {
    let root = hive(e.hive);
    match v {
        Some(v) => root.create_subkey(e.path).and_then(|(k, _)| k.set_value(e.name, &v)).is_ok(),
        None => match root.open_subkey_with_flags(e.path, KEY_SET_VALUE) {
            Ok(k) => k.delete_value(e.name).is_ok() || read(e).is_none(),
            Err(_) => read(e).is_none(),
        },
    }
}
fn is_on(t: &Tweak) -> bool {
    match t.id {
        "mouse" => !sys::mouse_accel(),
        "sticky" => !sys::sticky_hotkey(),
        "gamemode" => read(&t.regs[0]) != Some(0), // Windows ships with it on
        "visuals" => read(&t.regs[0]) == Some(0) && !sys::window_animation(),
        _ => t.regs.iter().all(|e| read(e) == Some(e.on)),
    }
}

pub fn is_on_id(id: &str) -> bool { TWEAKS.iter().any(|t| t.id == id && is_on(t)) }

#[derive(Serialize)]
pub struct View { id: &'static str, on: bool, impact: u8, recommended: bool, restart: bool, admin: bool }
pub fn list() -> Vec<View> {
    TWEAKS.iter().map(|t| View {
        id: t.id, on: is_on(t), impact: t.impact, recommended: t.recommended, restart: t.restart,
        admin: t.regs.iter().any(|e| e.hive),
    }).collect()
}

/// Switches tweaks on or off. The first switch-on saves the old values, switch-off puts them back.
pub fn set(ids: &[String], on: bool) -> bool {
    let mut ok = true;
    let mut admin = String::new();
    let mut touched = vec![];
    for t in TWEAKS.iter().filter(|t| ids.iter().any(|i| i == t.id)) {
        if is_on(t) == on {
            continue;
        }
        let old: Vec<Option<u32>> = t.regs.iter().map(read).collect();
        let undo = store::lock().undo.get(t.id).cloned();
        let mut need_admin = false;
        for (i, e) in t.regs.iter().enumerate() {
            let v = if on { Some(e.on) } else {
                // A saved value equal to the "on" value would leave the switch stuck.
                undo.as_ref().and_then(|u| u.get(i).copied()).filter(|v| *v != Some(e.on)).unwrap_or(e.off)
            };
            if e.hive {
                need_admin = true;
                admin += &format!(" {}.{i}={}", t.id, v.map_or("-".into(), |v| v.to_string()));
            } else {
                ok &= write(e, v);
            }
        }
        ok &= match t.id {
            "mouse" => sys::set_mouse_accel(!on),
            "sticky" => sys::set_sticky_hotkey(!on),
            "visuals" => sys::set_window_animation(!on),
            _ => true,
        };
        touched.push((t.id, old, need_admin));
    }
    let admin_ok = admin.is_empty() || sys::run_elevated(&format!("--elevated{admin}")) == Some(0);
    let mut s = store::lock();
    for (id, old, need_admin) in touched {
        if need_admin && !admin_ok {
            continue;
        }
        if on { s.undo.entry(id.into()).or_insert(old); } else { s.undo.remove(id); }
    }
    s.save();
    ok && admin_ok
}

pub fn restore_all() -> bool {
    let ids: Vec<String> = store::lock().undo.keys().cloned().collect();
    set(&ids, false)
}

/// Entry point of the short-lived administrator copy. Accepts only known ids and numbers.
pub fn elevated(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("fps") {
        return args.get(1).map_or(0, |dir| crate::fps::measure(dir)) as i32;
    }
    if args.first().map(String::as_str) == Some("fpslive") {
        return !(args.len() == 2 && crate::counter::grant(&args[1])) as i32;
    }
    if args == ["restore_point"] {
        return !crate::system::restore_point() as i32;
    }
    if args.first().map(String::as_str) == Some("repair") {
        return crate::repair::elevated(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("dns") {
        return !(args.len() == 3 && crate::net::dns_write(&args[1], &args[2])) as i32;
    }
    if args == ["purge"] {
        return !sys::purge_standby() as i32;
    }
    let ok = if args.first().map(String::as_str) == Some("startup") {
        args.len() == 4 && write_startup(LM, args[1] == "32", &args[2], args[3] == "on")
    } else {
        args.iter().all(|a| {
            let Some((id, v)) = a.split_once('=') else { return false };
            let Some((id, i)) = id.split_once('.') else { return false };
            let Some(e) = TWEAKS.iter().find(|t| t.id == id).and_then(|t| t.regs.get(i.parse::<usize>().ok()?)).filter(|e| e.hive)
            else { return false };
            match v { "-" => write(e, None), v => v.parse().is_ok_and(|v| write(e, Some(v))) }
        })
    };
    !ok as i32
}

// --- startup apps ---
#[derive(Serialize)]
pub struct Startup { name: String, scope: &'static str, on: bool }
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

pub fn startup_list() -> Vec<Startup> {
    let mut out = vec![];
    for (machine, path, sub, scope) in [(CU, RUN, "Run", "user"), (LM, RUN, "Run", "64"), (LM, RUN32, "Run32", "32")] {
        let root = hive(machine);
        let Ok(k) = root.open_subkey(path) else { continue };
        let approved = root.open_subkey(format!(r"{APPROVED}\{sub}")).ok();
        for (name, _) in k.enum_values().flatten() {
            if name.is_empty() || name == "Slipstream" { continue }
            let off = approved.as_ref().and_then(|a| a.get_raw_value(&name).ok())
                .is_some_and(|v| v.bytes.first().is_some_and(|b| b & 1 == 1));
            out.push(Startup { name, scope, on: !off });
        }
    }
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}
fn write_startup(machine: bool, is32: bool, name: &str, on: bool) -> bool {
    let root = hive(machine);
    let run = if is32 { RUN32 } else { RUN };
    if root.open_subkey(run).and_then(|k| k.get_raw_value(name)).is_err() {
        return false;
    }
    let mut bytes = vec![0u8; 12];
    bytes[0] = if on { 2 } else { 3 };
    root.create_subkey(format!(r"{APPROVED}\{}", if is32 { "Run32" } else { "Run" }))
        .and_then(|(k, _)| k.set_raw_value(name, &RegValue { bytes: bytes.into(), vtype: REG_BINARY }))
        .is_ok()
}
pub fn startup_set(name: &str, scope: &str, on: bool) -> bool {
    if scope == "user" {
        return write_startup(CU, false, name, on);
    }
    // The name goes on a command line, so refuse anything that could break out of the quotes.
    if name.contains('"') || name.ends_with('\\') {
        return false;
    }
    let bits = if scope == "32" { "32" } else { "64" };
    sys::run_elevated(&format!("--elevated startup {bits} \"{name}\" {}", if on { "on" } else { "off" })) == Some(0)
}

pub fn set_autostart(on: bool) -> bool {
    let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN) else { return false };
    if !on {
        return k.delete_value("Slipstream").is_ok() || k.get_raw_value("Slipstream").is_err();
    }
    std::env::current_exe().is_ok_and(|e| k.set_value("Slipstream", &format!("\"{}\" --tray", e.display())).is_ok())
}

// --- cleanup ---
const KEEP: Duration = Duration::from_secs(2 * 24 * 3600);

/// Size of files older than two days, deleting them when `delete` is set.
fn sweep(dir: &Path, delete: bool, now: SystemTime) -> u64 {
    let mut sum = 0;
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        // DirEntry metadata does not follow links, so a junction can never lead outside the folder.
        let Ok(m) = e.metadata() else { continue };
        if m.is_symlink() {
            continue;
        }
        let path = e.path();
        if m.is_dir() {
            sum += sweep(&path, delete, now);
            let old = m.modified().is_ok_and(|t| now.duration_since(t).is_ok_and(|d| d > KEEP));
            if delete && old { let _ = fs::remove_dir(&path); } // only succeeds when empty
        } else if m.modified().is_ok_and(|t| now.duration_since(t).is_ok_and(|d| d > KEEP))
            && (!delete || fs::remove_file(&path).is_ok()) {
            sum += m.len();
        }
    }
    sum
}
pub fn cleanup(delete: bool) -> u64 {
    let Ok(local) = std::env::var("LOCALAPPDATA") else { return 0 };
    let local = PathBuf::from(local);
    [local.join("Temp"), local.join("CrashDumps")].iter().map(|d| sweep(d, delete, SystemTime::now())).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sweep_keeps_new_files() {
        let d = std::env::temp_dir().join(format!("slipstream-test-{}", std::process::id()));
        fs::create_dir_all(d.join("sub")).unwrap();
        for n in ["new.tmp", "sub/old.tmp"] { fs::write(d.join(n), "12345").unwrap(); }
        let old = SystemTime::now() - KEEP * 2;
        fs::File::options().write(true).open(d.join("sub/old.tmp")).unwrap().set_modified(old).unwrap();
        assert_eq!(sweep(&d, false, SystemTime::now()), 5);
        assert!(d.join("sub/old.tmp").exists());
        assert_eq!(sweep(&d, true, SystemTime::now()), 5);
        assert!(!d.join("sub/old.tmp").exists() && d.join("new.tmp").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn elevated_rejects_unknown() {
        for a in ["nope.0=1", "hags.0=x", "hags=1", "hags.7=1", "gamemode.0=1", "junk"] { assert_eq!(elevated(&[a.into()]), 1); }
    }
}
