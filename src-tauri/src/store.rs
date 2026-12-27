//! Everything the app remembers, in one JSON file.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, sync::{LazyLock, Mutex, MutexGuard}};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct GameOpts {
    pub auto: bool,
    pub preset: String,
    /// No vertical sync, low latency and no frame limit below the screen's rate, in the game's own file.
    pub smooth: bool,
    pub priority: bool,
    pub fso: bool,
    pub gpu: bool,
    pub args: String,
    /// Registry values from before fso and gpu were switched on.
    pub old_fso: Option<String>,
    pub old_gpu: Option<String>,
    /// Measured [average, slowest 1%] frames per second, untouched and optimized.
    pub before: Option<[f32; 2]>,
    pub after: Option<[f32; 2]>,
    pub crashes: u8,
}
impl Default for GameOpts {
    fn default() -> Self {
        GameOpts {
            auto: true, preset: "original".into(), smooth: false, priority: false, fso: false, gpu: false, args: String::new(),
            old_fso: None, old_gpu: None, before: None, after: None, crashes: 0,
        }
    }
}
impl GameOpts {
    pub fn touched(&self) -> bool {
        self.preset != "original" || self.smooth || self.priority || self.fso || self.gpu || !self.args.is_empty()
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Store {
    /// Owned by the page. The core only reads the switches it needs.
    pub prefs: Value,
    pub games: BTreeMap<u32, GameOpts>,
    pub added: Vec<String>,
    pub undo: BTreeMap<String, Vec<Option<u32>>>,
    /// Power plan to return to. Still set at launch means the last run ended while boosted.
    pub plan: Option<String>,
    /// Programs that run slower, with the time they started. Still set at launch means the same.
    pub slowed: Vec<(u32, u64)>,
    /// Adapter whose DNS server was switched, and the servers typed in there before.
    pub dns: Option<(String, String)>,
}

pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Slipstream")
}
/// Writes through a temp file so a crash never leaves half a file behind.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".slipstream-tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path).inspect_err(|_| { let _ = fs::remove_file(&tmp); })
}
impl Store {
    pub fn save(&self) {
        let _ = fs::create_dir_all(dir());
        if let Ok(j) = serde_json::to_vec(self) { let _ = write_atomic(&dir().join("state.json"), &j); }
    }
    pub fn flag(&self, key: &str) -> bool {
        self.prefs.get(key).and_then(Value::as_bool).unwrap_or(!matches!(key, "ram" | "start"))
    }
}
/// Reads the saved state. It holds the old values of every changed setting, so a damaged file is
/// set aside and the copy from the last good start is used.
fn load(dir: &Path) -> Store {
    let (main, copy) = (dir.join("state.json"), dir.join("state.last-good.json"));
    let read = |p: &Path| fs::read(p).ok().and_then(|b| serde_json::from_slice::<Store>(&b).ok());
    if let Some(s) = read(&main) { let _ = fs::copy(&main, &copy); return s }
    if main.exists() { let _ = fs::copy(&main, dir.join("state.damaged.json")); }
    read(&copy).unwrap_or_default()
}
/// The setup leaves the language picked there in a small file. It counts once.
fn chosen_language(dir: &Path, s: &mut Store) {
    let file = dir.join("language.txt");
    let Ok(lang) = fs::read_to_string(&file) else { return };
    let _ = fs::remove_file(&file);
    if !s.prefs.is_object() { s.prefs = Value::Object(Default::default()) }
    s.prefs["lang"] = lang.trim().into(); // the page checks that it knows it
}
/// Up to 1.2.0 the last seconds were only kept while a known game ran, and had picture settings of their own.
fn newer_recorder(s: &mut Store) {
    let Some(r) = s.prefs.get_mut("rec").and_then(Value::as_object_mut) else { return };
    if r.contains_key("v") { return }
    r.insert("v".into(), 2.into());
    if r.get("replay").and_then(Value::as_str) == Some("game") { r.insert("replay".into(), "always".into()); }
    for k in ["r_fps", "r_height", "r_quality"] { r.remove(k); }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damaged_state_uses_last_good_copy() {
        let d = std::env::temp_dir().join(format!("slipstream-state-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        assert!(load(&d).added.is_empty());
        fs::write(d.join("state.json"), r#"{"added":["C:\\a.exe"]}"#).unwrap();
        assert_eq!(load(&d).added.len(), 1);
        for bad in ["", "{\"added\":[", "\0\0\0"] { fs::write(d.join("state.json"), bad).unwrap(); assert_eq!(load(&d).added.len(), 1); }
        let mut s = Store::default();
        fs::write(d.join("language.txt"), "de\n").unwrap();
        chosen_language(&d, &mut s);
        assert!(s.prefs["lang"] == "de" && !d.join("language.txt").exists());
        s.prefs["lang"] = "tr".into();
        chosen_language(&d, &mut s);
        assert_eq!(s.prefs["lang"], "tr");
        s.prefs["rec"] = serde_json::json!({ "replay": "game", "r_fps": 30, "fps": 60 });
        newer_recorder(&mut s);
        assert_eq!(s.prefs["rec"], serde_json::json!({ "replay": "always", "fps": 60, "v": 2 }));
        s.prefs["rec"]["replay"] = "game".into();
        newer_recorder(&mut s);
        assert_eq!(s.prefs["rec"]["replay"], "game");
        fs::remove_dir_all(d).unwrap();
    }
}
static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| {
    let mut s = load(&dir());
    chosen_language(&dir(), &mut s);
    newer_recorder(&mut s);
    Mutex::new(s)
});
pub fn lock() -> MutexGuard<'static, Store> { STORE.lock().unwrap_or_else(|e| e.into_inner()) }
