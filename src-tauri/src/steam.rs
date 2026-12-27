//! The game library: installed Steam games, games added by hand, and Steam's cover images.
use crate::{catalog, store::{self, GameOpts}};
use serde::Serialize;
use std::{fs, path::{Path, PathBuf}, sync::{Arc, Mutex}};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

#[derive(Serialize, Clone)]
pub struct Game { pub id: u32, pub name: String, pub dir: String, pub guard: Option<&'static str>, pub exe: Option<String>, pub kind: &'static str, #[serde(skip)] pub launch: Option<(String, String)>, pub opts: GameOpts }
impl Game {
    /// Lowercase start of the path of every program that belongs to this game.
    pub fn prefix(&self) -> String {
        self.exe.as_ref().map_or_else(|| self.dir.to_lowercase() + "\\", |e| e.to_lowercase())
    }
}

/// Roblox moves to a new folder with every update, so its place is read from the registry each time.
fn roblox() -> Option<Game> {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\roblox-player").ok()?;
    let dir: String = k.get_value("InstallLocation").ok()?;
    let exe = Path::new(&dir).join("RobloxPlayerBeta.exe");
    exe.is_file().then(|| Game { id: 0x8000_0001, name: "Roblox".into(), dir, guard: Some("Hyperion"),
        exe: Some(exe.to_string_lossy().into()), kind: "", launch: None, opts: GameOpts::default() })
}

fn installed(name: String, dir: String, launch: Option<(String, String)>) -> Option<Game> {
    let dir = dir.trim().trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_string();
    if dir.len() < 4 || !Path::new(&dir).is_dir() { return None } // never treat a whole drive as a game
    let id = dir.to_lowercase().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) | 0x8000_0000;
    let guard = guard(id, Path::new(&dir), 2);
    Some(Game { id, name, dir, guard, exe: None, kind: "", launch, opts: GameOpts::default() })
}
/// Games from Epic's own list of installed titles.
fn epic_item(text: &str) -> Option<Game> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
    if v.get("bIsApplication").and_then(|b| b.as_bool()) == Some(false) { return None }
    let app = s("AppName")?;
    if !app.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) { return None }
    installed(s("DisplayName")?, s("InstallLocation")?, Some((format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true"), String::new())))
}
fn epic() -> Vec<Game> {
    let dir = PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default()).join(r"Epic\EpicGamesLauncher\Data\Manifests");
    fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "item"))
        .filter_map(|e| epic_item(&fs::read_to_string(e.path()).ok()?)).collect()
}
/// Riot removes and starts games through one program, so its uninstall line tells how to start the game.
fn riot_launch(uninstall: &str) -> Option<(String, String)> {
    let (exe, args) = uninstall.trim().strip_prefix('"')?.split_once('"')?;
    (exe.ends_with("RiotClientServices.exe") && args.contains("--uninstall-product=")).then(|| (exe.into(), args.replace("--uninstall-", "--launch-").trim().into()))
}
/// Known games from other stores (Riot, Battle.net, EA, Ubisoft, GOG), found in Windows' list of installed programs.
fn windows_list() -> Vec<Game> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    let mut out = vec![];
    for (hive, view) in [(HKEY_CURRENT_USER, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY)] {
        let Ok(k) = RegKey::predef(hive).open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Uninstall", KEY_READ | view) else { continue };
        for key in k.enum_keys().flatten().filter(|n| !n.starts_with("Steam App ")) {
            let Ok(k) = k.open_subkey(&key) else { continue };
            let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
            if let Some(e) = catalog::by_name(&s("DisplayName")) {
                out.extend(installed(e.name.into(), s("InstallLocation"), riot_launch(&s("UninstallString"))));
            }
        }
    }
    out
}

static KNOWN: Mutex<Option<Arc<Vec<Game>>>> = Mutex::new(None);
/// The library from the last scan. `opts` in it may be old; the store has the current ones.
pub fn known() -> Arc<Vec<Game>> {
    KNOWN.lock().unwrap().get_or_insert_with(|| Arc::new(scan())).clone()
}
pub fn games() -> Vec<Game> {
    let list = scan();
    *KNOWN.lock().unwrap() = Some(Arc::new(list.clone()));
    list
}
/// Ids for games added by hand. The top bit keeps them apart from Steam's.
fn added(path: &str) -> Option<Game> {
    let p = Path::new(path);
    let id = path.to_lowercase().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) | 0x8000_0000;
    let dir = p.parent()?;
    p.is_file().then(|| Some(Game { id, name: p.file_stem()?.to_string_lossy().into(), dir: dir.to_string_lossy().into(),
        guard: guard(id, dir, 1), exe: Some(path.into()), kind: "", launch: None, opts: GameOpts::default() }))?
}

/// Steam entries that are not games: redistributables, runtimes, Proton, Wallpaper Engine, SteamVR, Lossless Scaling, Crosshair V2, Soundpad, ScreenPlay.
const TOOLS: &[u32] = &[228980, 1070560, 1391110, 1628350, 1493710, 431960, 250820, 993090, 2250040, 629520, 672870];

pub fn root() -> Option<PathBuf> {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam").ok()?;
    k.get_value::<String, _>("SteamPath").ok().map(PathBuf::from)
}

/// All values of `key` in Valve's `"key"  "value"` text format.
fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |l| {
        let mut p = l.trim().splitn(5, '"');
        (p.nth(1)? == key).then(|| p.nth(1).map(|v| v.replace(r"\\", r"\")))?
    })
}

fn scan() -> Vec<Game> {
    let libs = root().and_then(|r| fs::read_to_string(r.join("steamapps/libraryfolders.vdf")).ok()).unwrap_or_default();
    let mut out: Vec<Game> = store::lock().added.clone().iter().filter_map(|p| added(p)).collect();
    out.extend(roblox());
    for lib in values(&libs, "path") {
        for f in fs::read_dir(Path::new(&lib).join("steamapps")).into_iter().flatten().flatten() {
            if f.path().extension().is_none_or(|e| e != "acf") { continue }
            let Ok(text) = fs::read_to_string(f.path()) else { continue };
            let id = values(&text, "appid").next().and_then(|v| v.parse().ok());
            let name = values(&text, "name").next();
            let dir = values(&text, "installdir").next().unwrap_or_default();
            if let (Some(id), Some(name)) = (id, name) {
                if !TOOLS.contains(&id) && out.iter().all(|g| g.id != id) {
                    let dir = Path::new(&lib).join(r"steamapps\common").join(dir);
                    if !dir.is_dir() { continue } // queued in Steam, not on the disk yet
                    let guard = guard(id, &dir, 2);
                    out.push(Game { id, name, dir: dir.to_string_lossy().into_owned(), guard, exe: None, kind: "", launch: None, opts: GameOpts::default() })
                }
            }
        }
    }
    for g in epic().into_iter().chain(windows_list()) {
        if out.iter().all(|o| o.dir.to_lowercase() != g.dir.to_lowercase()) { out.push(g) }
    }
    for g in &mut out {
        if let Some(e) = catalog::get(g.id, &g.name) {
            g.kind = e.kind;
            // The list knows protections that leave no trace in the game's folder.
            if g.guard.is_none() && !e.guard.is_empty() { g.guard = Some(e.guard) }
        }
    }
    let s = store::lock();
    for g in &mut out { g.opts = s.games.get(&g.id).cloned().unwrap_or_default() }
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

#[derive(Serialize)]
pub struct Size { id: u32, name: String, dir: String, size: u64, last: u64, steam: bool }
/// Space each game takes, largest first, with the day it was last played if Steam knows it.
pub fn sizes() -> Vec<Size> {
    fn weigh(d: &Path) -> u64 {
        fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| { let m = e.metadata().ok()?; Some(if m.is_symlink() { 0 } else if m.is_dir() { weigh(&e.path()) } else { m.len() }) }).sum()
    }
    let mut v: Vec<Size> = known().iter().map(|g| {
        let text = Path::new(&g.dir).ancestors().nth(2).and_then(|apps| fs::read_to_string(apps.join(format!("appmanifest_{}.acf", g.id))).ok()).unwrap_or_default();
        let n = |k| values(&text, k).next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let size = match n("SizeOnDisk") { 0 => weigh(Path::new(&g.dir)), s => s };
        Size { id: g.id, name: g.name.clone(), dir: g.dir.clone(), size, last: n("LastPlayed"), steam: !text.is_empty() }
    }).collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.size));
    v
}

/// Name of the anti-cheat a game ships with. Such games must never have their process touched.
fn guard(id: u32, dir: &Path, depth: u8) -> Option<&'static str> {
    if [10, 240, 440, 550, 570, 730].contains(&id) { return Some("VAC") }
    let mut sub = vec![];
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.contains("easyanticheat") { return Some("Easy Anti-Cheat") }
        if n.starts_with("battleye") || n.starts_with("beservice") { return Some("BattlEye") }
        if depth > 0 && e.file_type().is_ok_and(|t| t.is_dir()) { sub.push(e.path()) }
    }
    sub.iter().find_map(|d| guard(id, d, depth - 1))
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() { return Some(direct) }
    fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join(name)).find(|p| p.is_file())
}
pub fn art(id: u32, kind: &str) -> Option<PathBuf> {
    let dir = root()?.join("appcache/librarycache").join(id.to_string());
    let names: &[&str] = if kind == "wide" { &["library_hero.jpg", "library_header.jpg", "header.jpg"] }
        else { &["library_600x900.jpg", "library_capsule.jpg"] };
    names.iter().find_map(|n| find(&dir, n))
}

pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i > c.len() { '=' } else { A[(n >> (18 - 6 * i) & 63) as usize] as char });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_padding() {
        assert_eq!([&b"M"[..], b"Ma", b"Man"].map(base64), ["TQ==", "TWE=", "TWFu"]);
    }
    #[test]
    fn finds_anti_cheat() {
        let d = std::env::temp_dir().join(format!("slipstream-ac-{}", std::process::id()));
        fs::create_dir_all(d.join("Game/Binaries/EasyAntiCheat")).unwrap();
        assert_eq!(guard(1, &d, 2), Some("Easy Anti-Cheat"));
        assert_eq!(guard(1, &d.join("Game/Binaries/EasyAntiCheat"), 2), None);
        assert_eq!(guard(730, &d, 2), Some("VAC"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn other_stores() {
        assert_eq!(riot_launch(r#""C:\Riot Games\Riot Client\RiotClientServices.exe" --uninstall-product=valorant --uninstall-patchline=live"#).unwrap(),
            (r"C:\Riot Games\Riot Client\RiotClientServices.exe".into(), "--launch-product=valorant --launch-patchline=live".into()));
        assert!(riot_launch(r#""C:\x\unins000.exe" /S"#).is_none());
        let g = epic_item(r#"{"AppName":"Fortnite","DisplayName":"Fortnite","InstallLocation":"C:\\Windows","bIsApplication":true}"#).unwrap();
        assert_eq!((g.name.as_str(), g.launch.unwrap().0.as_str()), ("Fortnite", "com.epicgames.launcher://apps/Fortnite?action=launch&silent=true"));
        assert!(epic_item(r#"{"AppName":"a&b","DisplayName":"x","InstallLocation":"C:\\Windows"}"#).is_none());
        assert!(installed("x".into(), "C:\\".into(), None).is_none());
    }
    #[test]
    fn vdf_values() {
        let t = "\"a\"\n{\n\t\"path\"\t\t\"D:\\\\Steam Library\"\n\t\"x\"\t\"1\"\n}";
        assert_eq!(values(t, "path").collect::<Vec<_>>(), [r"D:\Steam Library"]);
    }
}
