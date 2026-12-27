//! Per-game changes: the game's own graphics file, Windows' per-app switches, and undoing all of it.
use crate::{boost, steam, store, sys};
use serde::Serialize;
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::Mutex};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const NOT_GAME: &[&str] = &["crashh", "crashr", "crashp", "crashd", "crashs", "crashu", "crash.exe", "crash_", "crashmon", "unins", "setup", "install", "redist", "launcher", "anticheat", "battleye", "beservice", "helper", "report", "updater", "dotnet", "directx", "dxweb"];
pub fn is_game_exe(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".exe") && !NOT_GAME.iter().any(|w| n.contains(w))
}

/// The program that is the game itself: Unreal's shipping build if there is one, otherwise the largest exe.
fn main_exe(dir: &Path) -> Option<PathBuf> {
    fn walk(d: &Path, depth: u8, best: &mut Option<(bool, u64, PathBuf)>) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if m.is_dir() { if depth > 0 { walk(&e.path(), depth - 1, best) } }
            else if is_game_exe(&name) {
                let c = (name.ends_with("-Shipping.exe"), m.len(), e.path());
                if best.as_ref().is_none_or(|b| (c.0, c.1) > (b.0, b.1)) { *best = Some(c) }
            }
        }
    }
    let mut best = None;
    walk(dir, 5, &mut best);
    best.map(|b| b.2)
}
fn exe(g: &steam::Game) -> Option<PathBuf> {
    static CACHE: Mutex<Option<HashMap<u32, Option<PathBuf>>>> = Mutex::new(None);
    if let Some(e) = &g.exe { return Some(e.into()) }
    let mut c = CACHE.lock().unwrap();
    let e = c.get_or_insert_default().entry(g.id).or_default();
    // Looked up again after an update moved it, or while the game was still downloading.
    if !e.as_ref().is_some_and(|p| p.is_file()) { *e = main_exe(Path::new(&g.dir)) }
    e.clone()
}

// Values are upper limits: a setting the player already has lower stays lower. A leading '=' always applies,
// '!' switches a yes-or-no value off in the file's own wording, '^' is a lower limit and "^hz" raises a frame limit below the screen's refresh rate.
type Set = &'static [(&'static str, &'static str)];
/// `smooth` never changes the picture. `cloud` means the game loads its settings from the player's account,
/// so the file can be read for advice but writing it would do nothing.
struct Config { ids: &'static [u32], name: &'static str, path: &'static str, section: Option<&'static str>, cloud: bool, smooth: Set, balanced: Set, performance: Set }
const UNREAL_SMOOTH: Set = &[("bUseVSync", "=False"), ("FrameRateLimit", "^hz")];
const UNREAL: (Set, Set) = (
    &[("sg.ViewDistanceQuality", "2"), ("sg.AntiAliasingQuality", "2"), ("sg.ShadowQuality", "1"), ("sg.GlobalIlluminationQuality", "1"),
      ("sg.ReflectionQuality", "1"), ("sg.PostProcessQuality", "1"), ("sg.TextureQuality", "2"), ("sg.EffectsQuality", "1"),
      ("sg.FoliageQuality", "1"), ("sg.ShadingQuality", "2"), ("bUseVSync", "=False")],
    &[("sg.ViewDistanceQuality", "1"), ("sg.AntiAliasingQuality", "1"), ("sg.ShadowQuality", "1"), ("sg.GlobalIlluminationQuality", "0"),
      ("sg.ReflectionQuality", "0"), ("sg.PostProcessQuality", "0"), ("sg.TextureQuality", "1"), ("sg.EffectsQuality", "0"),
      ("sg.FoliageQuality", "0"), ("sg.ShadingQuality", "0"), ("bUseVSync", "=False")],
);
const GTA: (Set, Set) = (
    &[("ReflectionMSAA", "0"), ("MSAA", "0"), ("GrassQuality", "1"), ("ShadowQuality", "2"), ("ReflectionQuality", "2"), ("PostFX", "2"),
      ("ParticleQuality", "1"), ("WaterQuality", "1"), ("UltraShadows_Enabled", "=false"), ("DoF", "=false")],
    &[("ReflectionMSAA", "0"), ("MSAA", "0"), ("GrassQuality", "0"), ("ShadowQuality", "1"), ("ReflectionQuality", "0"), ("PostFX", "0"),
      ("ParticleQuality", "0"), ("WaterQuality", "0"), ("ShaderQuality", "1"), ("SSAO", "0"), ("UltraShadows_Enabled", "=false"), ("DoF", "=false")],
);
static CONFIGS: &[Config] = &[
    Config { ids: &[], name: "Fortnite", path: r"%LOCALAPPDATA%\FortniteGame\Saved\Config\WindowsClient\GameUserSettings.ini", section: None, cloud: false,
        smooth: &[("bUseVSync", "=False"), ("FrameRateLimit", "^hz"), ("LatencyTweak2", "^1"), ("LowInputLatencyModeIsEnabled", "=True")],
        balanced: &[("sg.ShadowQuality", "0"), ("sg.GlobalIlluminationQuality", "0"), ("sg.ReflectionQuality", "0"), ("sg.EffectsQuality", "1"), ("sg.PostProcessQuality", "1"),
            ("sg.ViewDistanceQuality", "2"), ("sg.TextureQuality", "2"), ("bMotionBlur", "=False"), ("bUseNanite", "=False")],
        performance: &[("PreferredFeatureLevel", "=es31"), ("sg.ShadowQuality", "0"), ("sg.GlobalIlluminationQuality", "0"), ("sg.ReflectionQuality", "0"), ("sg.EffectsQuality", "0"), ("sg.PostProcessQuality", "0"),
            ("sg.ViewDistanceQuality", "1"), ("sg.TextureQuality", "1"), ("sg.FoliageQuality", "0"), ("bShowGrass", "=False"), ("bMotionBlur", "=False"), ("bUseNanite", "=False")] },
    Config { ids: &[], name: "VALORANT", path: r"%LOCALAPPDATA%\VALORANT\Saved\Config\*\Windows\RiotUserSettings.ini", section: None, cloud: true,
        smooth: &[("EAresFloatSettingName::MaxFramerateAlways", "^hz")], balanced: &[],
        performance: &[("EAresIntSettingName::MaterialQuality", "0"), ("EAresIntSettingName::DetailQuality", "0"), ("EAresIntSettingName::TextureQuality", "0"), ("EAresIntSettingName::UIQuality", "0"),
            ("EAresIntSettingName::BloomQuality", "0"), ("EAresIntSettingName::AntiAliasing", "1"), ("EAresBoolSettingName::ShadowsEnabled", "=False"), ("EAresBoolSettingName::VignetteEnabled", "=False")] },
    Config { ids: &[1874880], name: "Arma Reforger", path: r"{docs}\My Games\ArmaReforger\profile\.save\*\settings\ReforgerEngineSettings.conf", section: None, cloud: false,
        smooth: &[("Vsync", "=0"), ("MaxFps", "^hz")],
        balanced: &[("ShadowQuality", "Medium"), ("DistantShadowsQuality", "MEDIUM"), ("EnvironmentQuality", "MEDIUM"), ("SSR", "0"), ("Distance", "100")],
        performance: &[("ShadowQuality", "Low"), ("DistantShadowsQuality", "LOW"), ("EnvironmentQuality", "LOW"), ("ObjectDrawDistanceScale", "Medium"), ("SSR", "0"), ("HBAO", "0"), ("SSDO", "0"), ("Distance", "50")] },
    Config { ids: &[359550], name: "Rainbow Six Siege|Rainbow Six Siege X", path: r"{docs}\My Games\Rainbow Six - Siege\*\GameSettings.ini", section: None, cloud: false, smooth: &[("VSync", "0"), ("FPSLimit", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[2357570], name: "Overwatch|Overwatch 2", path: r"{docs}\Overwatch\Settings\Settings_v0.ini", section: None, cloud: false, smooth: &[("VerticalSyncEnabled", "0"), ("FrameRateCap", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[1238860], name: "Battlefield 4", path: r"{docs}\Battlefield 4\settings\PROFSAVE_profile", section: None, cloud: false, smooth: &[("GstRender.VSyncMode", "0"), ("GstRender.FrameRateLimit", "^hz")], balanced: &[("GstRender.EffectsQuality", "1"), ("GstRender.LightingQuality", "1"), ("GstRender.PostProcessQuality", "1"), ("GstRender.UndergrowthQuality", "1")], performance: &[("GstRender.EffectsQuality", "0"), ("GstRender.LightingQuality", "0"), ("GstRender.PostProcessQuality", "0"), ("GstRender.UndergrowthQuality", "0"), ("GstRender.TerrainQuality", "0"), ("GstRender.MeshQuality", "0")] },
    Config { ids: &[1238840], name: "Battlefield 1", path: r"{docs}\Battlefield 1\settings\PROFSAVE_profile", section: None, cloud: false, smooth: &[("GstRender.VSyncMode", "0"), ("GstRender.FrameRateLimit", "^hz")], balanced: &[("GstRender.EffectsQuality", "1"), ("GstRender.LightingQuality", "1"), ("GstRender.PostProcessQuality", "1"), ("GstRender.UndergrowthQuality", "1")], performance: &[("GstRender.EffectsQuality", "0"), ("GstRender.LightingQuality", "0"), ("GstRender.PostProcessQuality", "0"), ("GstRender.UndergrowthQuality", "0"), ("GstRender.TerrainQuality", "0"), ("GstRender.MeshQuality", "0")] },
    Config { ids: &[1238810], name: "Battlefield V", path: r"{docs}\Battlefield V\settings\PROFSAVE_profile", section: None, cloud: false, smooth: &[("GstRender.VSyncMode", "0"), ("GstRender.FrameRateLimit", "^hz")], balanced: &[("GstRender.EffectsQuality", "1"), ("GstRender.LightingQuality", "1"), ("GstRender.PostProcessQuality", "1"), ("GstRender.UndergrowthQuality", "1")], performance: &[("GstRender.EffectsQuality", "0"), ("GstRender.LightingQuality", "0"), ("GstRender.PostProcessQuality", "0"), ("GstRender.UndergrowthQuality", "0"), ("GstRender.TerrainQuality", "0"), ("GstRender.MeshQuality", "0")] },
    Config { ids: &[1517290], name: "Battlefield 2042", path: r"{docs}\Battlefield 2042\settings\PROFSAVE_profile", section: None, cloud: false, smooth: &[("GstRender.VSyncMode", "0"), ("GstRender.FrameRateLimit", "^hz")], balanced: &[("GstRender.EffectsQuality", "1"), ("GstRender.LightingQuality", "1"), ("GstRender.PostProcessQuality", "1"), ("GstRender.UndergrowthQuality", "1")], performance: &[("GstRender.EffectsQuality", "0"), ("GstRender.LightingQuality", "0"), ("GstRender.PostProcessQuality", "0"), ("GstRender.UndergrowthQuality", "0"), ("GstRender.TerrainQuality", "0"), ("GstRender.MeshQuality", "0")] },
    Config { ids: &[], name: "Escape from Tarkov", path: r"%APPDATA%\Battlestate Games\Escape from Tarkov\Settings\Graphics.ini", section: None, cloud: false, smooth: &[("VSync", "!"), ("GameFramerate", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[], name: "League of Legends", path: r"{dir}\Config\game.cfg", section: None, cloud: false, smooth: &[("WaitForVerticalSync", "0")], balanced: &[("ShadowQuality", "1")], performance: &[("ShadowQuality", "0"), ("EffectsQuality", "1"), ("EnvironmentQuality", "1")] },
    Config { ids: &[], name: "Minecraft|Minecraft: Java Edition|Minecraft Launcher", path: r"%APPDATA%\.minecraft\options.txt", section: None, cloud: false, smooth: &[("enableVsync", "!"), ("maxFps", "^hz")], balanced: &[("renderDistance", "12"), ("simulationDistance", "8"), ("biomeBlendRadius", "1")], performance: &[("renderDistance", "8"), ("simulationDistance", "6"), ("biomeBlendRadius", "0"), ("entityShadows", "!")] },
    Config { ids: &[], name: "World of Warcraft", path: r"{dir}\_retail_\WTF\Config.wtf", section: None, cloud: false, smooth: &[("vsync", "0"), ("maxFPS", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[292030], name: "", path: r"{docs}\The Witcher 3\*.settings", section: None, cloud: false, smooth: &[("VSync", "!"), ("LimitFPS", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[440], name: "", path: r"{dir}\tf\cfg\config.cfg", section: None, cloud: false, smooth: &[("mat_vsync", "0"), ("fps_max", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[4000], name: "", path: r"{dir}\garrysmod\cfg\config.cfg", section: None, cloud: false, smooth: &[("mat_vsync", "0"), ("fps_max", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[240], name: "", path: r"{dir}\cstrike\cfg\config.cfg", section: None, cloud: false, smooth: &[("mat_vsync", "0"), ("fps_max", "^hz")], balanced: &[], performance: &[] },
    Config { ids: &[550], name: "", path: r"{dir}\left4dead2\cfg\video.txt", section: None, cloud: false, smooth: &[("setting.mat_vsync", "0")], balanced: &[], performance: &[] },
    Config { ids: &[620], name: "", path: r"{dir}\portal2\cfg\video.txt", section: None, cloud: false, smooth: &[("setting.mat_vsync", "0")], balanced: &[], performance: &[] },
    Config { ids: &[1422450], name: "", path: r"{dir}\game\citadel\cfg\video.txt", section: None, cloud: false, smooth: &[("setting.mat_vsync", "0"), ("setting.r_low_latency", "^1")], balanced: &[], performance: &[] },
    Config { ids: &[107410], name: "", path: r"{docs}\Arma 3\Arma3.cfg", section: None, cloud: false, smooth: &[("vsync", "0")], balanced: &[], performance: &[] },
    Config { ids: &[244210], name: "", path: r"{docs}\Assetto Corsa\cfg\video.ini", section: None, cloud: false, smooth: &[("VSYNC", "0")], balanced: &[], performance: &[] },
    Config { ids: &[1361210], name: "", path: r"%APPDATA%\Fatshark\Darktide\user_settings.config", section: None, cloud: false, smooth: &[("vsync", "!")], balanced: &[], performance: &[] },
    Config { ids: &[552500], name: "", path: r"%APPDATA%\Fatshark\Vermintide 2\user_settings.config", section: None, cloud: false, smooth: &[("vsync", "!")], balanced: &[], performance: &[] },
    Config { ids: &[553850], name: "", path: r"%APPDATA%\Arrowhead\Helldivers2\user_settings.config", section: None, cloud: false, smooth: &[("vsync", "!")], balanced: &[], performance: &[] },
    Config { ids: &[238960], name: "", path: r"{docs}\My Games\Path of Exile\production_Config.ini", section: None, cloud: false, smooth: &[("vsync", "!")], balanced: &[], performance: &[] },
    Config { ids: &[2694490], name: "", path: r"{docs}\My Games\Path of Exile 2\poe2_production_Config.ini", section: None, cloud: false, smooth: &[("vsync", "!")], balanced: &[], performance: &[] },
    Config { ids: &[730], name: "", path: r"{steam}\userdata\*\730\local\cfg\cs2_video.txt", section: None, cloud: false, smooth: &[("setting.mat_vsync", "0"), ("setting.r_low_latency", "^1")],
        balanced: &[("setting.mat_vsync", "0"), ("setting.r_low_latency", "^1"), ("setting.videocfg_ao_detail", "1"), ("setting.videocfg_particle_detail", "1"), ("setting.msaa_samples", "4")],
        performance: &[("setting.mat_vsync", "0"), ("setting.r_low_latency", "^1"), ("setting.videocfg_ao_detail", "0"), ("setting.videocfg_particle_detail", "0"), ("setting.shaderquality", "0"), ("setting.videocfg_texture_detail", "0"), ("setting.msaa_samples", "2"), ("setting.videocfg_shadow_quality", "1")] },
    Config { ids: &[570], name: "", path: r"{dir}\game\dota\cfg\video.txt", section: None, cloud: false, smooth: &[("setting.mat_vsync", "0")],
        balanced: &[("setting.mat_vsync", "0"), ("setting.r_ssao", "0"), ("setting.dota_portrait_animate", "0"), ("setting.r_grass_quality", "1")],
        performance: &[("setting.mat_vsync", "0"), ("setting.r_ssao", "0"), ("setting.dota_portrait_animate", "0"), ("setting.r_grass_quality", "0"), ("setting.shaderquality", "0"), ("setting.dota_cheap_water", "=1")] },
    Config { ids: &[1172470], name: "", path: r"%USERPROFILE%\Saved Games\Respawn\Apex\local\videoconfig.txt", section: None, cloud: false, smooth: &[("setting.mat_vsync_mode", "0")],
        balanced: &[("setting.mat_vsync_mode", "0"), ("setting.ssao_enabled", "0"), ("setting.volumetric_lighting", "0"), ("setting.cl_ragdoll_maxcount", "4")],
        performance: &[("setting.mat_vsync_mode", "0"), ("setting.ssao_enabled", "0"), ("setting.volumetric_lighting", "0"), ("setting.cl_ragdoll_maxcount", "0"), ("setting.csm_enabled", "0"), ("setting.shadow_enable", "0"), ("setting.r_decals", "0"), ("setting.particle_cpu_level", "0")] },
    Config { ids: &[271590], name: "", path: r"{docs}\Rockstar Games\GTA V\settings.xml", section: None, cloud: false, smooth: &[], balanced: GTA.0, performance: GTA.1 },
    Config { ids: &[3240220], name: "", path: r"{docs}\Rockstar Games\GTAV Enhanced\settings.xml", section: None, cloud: false, smooth: &[], balanced: GTA.0, performance: GTA.1 },
    Config { ids: &[1174180], name: "", path: r"{docs}\Rockstar Games\Red Dead Redemption 2\Settings\system.xml", section: None, cloud: false, smooth: &[("vSync", "0")],
        balanced: &[("shadowQuality", "kSettingLevel_Medium"), ("reflectionQuality", "kSettingLevel_Medium"), ("volumetricsQuality", "kSettingLevel_Medium"), ("waterQuality", "kSettingLevel_Medium"), ("vSync", "0")],
        performance: &[("shadowQuality", "kSettingLevel_Low"), ("farShadowQuality", "kSettingLevel_Low"), ("reflectionQuality", "kSettingLevel_Low"), ("mirrorQuality", "kSettingLevel_Low"), ("volumetricsQuality", "kSettingLevel_Low"), ("lightingQuality", "kSettingLevel_Medium"), ("globalIlluminationQuality", "kSettingLevel_Low"), ("ssao", "kSettingLevel_Low"), ("waterQuality", "kSettingLevel_Low"), ("vSync", "0")] },
    Config { ids: &[252490], name: "", path: r"{dir}\cfg\client.cfg", section: None, cloud: false, smooth: &[],
        balanced: &[("effects.motionblur", "=False"), ("effects.bloom", "=False"), ("effects.shafts", "=False"), ("graphics.contactshadows", "=False")],
        performance: &[("effects.motionblur", "=False"), ("effects.bloom", "=False"), ("effects.shafts", "=False"), ("effects.ao", "=False"), ("effects.vignet", "=False"), ("graphics.contactshadows", "=False"), ("grass.displacement", "=False")] },
    Config { ids: &[252950], name: "", path: r"{docs}\My Games\Rocket League\TAGame\Config\TASystemSettings.ini", section: Some("SystemSettings"), cloud: false, smooth: &[("UseVsync", "=False")],
        balanced: &[("MotionBlur", "=False"), ("DepthOfField", "=False"), ("bAllowLightShafts", "=False"), ("UseVsync", "=False")],
        performance: &[("MotionBlur", "=False"), ("DepthOfField", "=False"), ("bAllowLightShafts", "=False"), ("UseVsync", "=False"), ("AmbientOcclusion", "=False"), ("DynamicShadows", "=False"), ("Bloom", "=False"), ("LensFlares", "=False")] },
    Config { ids: &[227300], name: "", path: r"{docs}\Euro Truck Simulator 2\config.cfg", section: None, cloud: false, smooth: &[],
        balanced: &[("r_grass_density", "1"), ("r_dof", "0"), ("r_sun_shadow_quality", "2")], performance: &[("r_grass_density", "0"), ("r_dof", "0"), ("r_sun_shadow_quality", "1")] },
    Config { ids: &[270880], name: "", path: r"{docs}\American Truck Simulator\config.cfg", section: None, cloud: false, smooth: &[],
        balanced: &[("r_grass_density", "1"), ("r_dof", "0"), ("r_sun_shadow_quality", "2")], performance: &[("r_grass_density", "0"), ("r_dof", "0"), ("r_sun_shadow_quality", "1")] },
];

/// Comparable level of a value: a number, or a word such as Low or kSettingLevel_High.
fn level(v: &str) -> Option<f64> {
    v.parse().ok().or_else(|| {
        let word = v.rsplit('_').next()?.to_lowercase();
        ["off", "low", "medium", "high", "ultra"].iter().position(|w| *w == word).map(|i| i as f64)
    })
}
/// Byte range of the value when `line` sets `key`. Knows `key=v`, `"key" "v"`, `uset key "v"` and `<key value="v"`.
fn value_range(line: &str, key: &str) -> Option<(usize, usize)> {
    let t = line.trim_start();
    let t = t.strip_prefix("uset ").or_else(|| t.strip_prefix("SET ")).unwrap_or(t);
    let xml = t.starts_with('<');
    let t = t.trim_start_matches(['<', '"']);
    if !t.get(..key.len())?.eq_ignore_ascii_case(key) { return None }
    let rest = &t[key.len()..];
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    let body = rest.trim_start();
    let at = |s: &str| line.len() - s.len();
    if let Some(v) = body.strip_prefix(['=', ':']).filter(|_| !xml) {
        let v = v.trim_start_matches([' ', '\t']);
        if let Some(q) = v.strip_prefix('"') { return Some((at(q), at(q) + q.find('"')?)) }
        return Some((at(v), at(v) + v.trim_end().trim_end_matches([',', ';']).len()));
    }
    let v = if xml { body.strip_prefix("value=\"")? } else if rest.len() > body.len() {
        match body.strip_prefix('"') { Some(v) => v, None if body.contains(['{', '"']) || body.trim().is_empty() => return None, None => return Some((at(body), at(body) + body.trim_end().len())) }
    } else { return None };
    Some((at(v), at(v) + v.find('"')?))
}
/// The value a rule asks for, or None if the current one already fits it.
fn aim(old: &str, rule: &str, hz: u32) -> Option<String> {
    if old.is_empty() { return None }
    if let Some(v) = rule.strip_prefix('=') { return (!old.eq_ignore_ascii_case(v)).then(|| v.into()) }
    if rule == "!" {
        let v = match old.to_lowercase().as_str() { "true" => "false", "1" => "0", "on" => "off", "yes" => "no", _ => return None };
        return Some(if old.starts_with(char::is_uppercase) { v[..1].to_uppercase() + &v[1..] } else { v.into() });
    }
    let now = level(old)?;
    // Players with a variable refresh screen cap a little below its rate on purpose, so that is left alone.
    if rule == "^hz" { return (now > 0. && now < hz as f64 * 0.9).then(|| if old.contains('.') { format!("{hz}.000000") } else { hz.to_string() }) }
    match rule.strip_prefix('^') { Some(v) => (now < level(v)?).then(|| v.into()), None => (now > level(rule)?).then(|| rule.into()) }
}
/// Rewrites the values `f` returns something for. Returns the new text and how many values changed.
fn rewrite(text: &str, section: Option<&str>, mut f: impl FnMut(&str) -> Option<((usize, usize), String)>) -> (String, usize) {
    let (mut out, mut n, mut here) = (String::with_capacity(text.len()), 0, section.is_none());
    for line in text.split_inclusive('\n') {
        if let (Some(want), Some(s)) = (section, line.trim().strip_prefix('[')) { here = s.trim_end_matches(']') == want }
        match here.then(|| f(line)).flatten() {
            Some(((a, b), v)) => { out += &line[..a]; out += &v; out += &line[b..]; n += 1 }
            None => out += line,
        }
    }
    (out, n)
}
/// Changes only settings the file already has.
fn patch(text: &str, section: Option<&str>, set: Set, hz: u32) -> (String, usize) {
    rewrite(text, section, |line| set.iter().find_map(|(k, rule)| { let r = value_range(line, k)?; Some((r, aim(&line[r.0..r.1], rule, hz)?)) }))
}
fn find_value(text: &str, section: Option<&str>, key: &str) -> Option<String> {
    let mut found = None;
    rewrite(text, section, |line| { if found.is_none() { found = value_range(line, key).map(|(a, b)| line[a..b].to_string()) } None });
    found
}
/// Puts back only the values that are still as this app wrote them, so changes made inside the game survive.
fn revert(now: &str, original: &str, c: &Conf, hz: u32) -> String {
    rewrite(now, c.section, |line| [c.smooth, c.balanced, c.performance].iter().flat_map(|s| s.iter()).find_map(|(k, rule)| {
        let (a, b) = value_range(line, k)?;
        let old = find_value(original, c.section, k)?;
        (line[a..b] != old && aim(&old, rule, hz).is_some_and(|v| v == line[a..b])).then_some(((a, b), old))
    })).0
}
/// Refresh rate a frame limit should at least reach.
fn hz() -> u32 { sys::screens().iter().map(|s| s.hz).max().unwrap_or(60) }

/// Turns a path pattern into existing files. `*` stands for one whole folder name.
fn expand(pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::new()];
    for (i, part) in pattern.split('\\').enumerate() {
        found = found.into_iter().flat_map(|p| {
            if let Some(end) = part.strip_prefix("*.") { fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == end)).collect() }
            else if part == "*" { fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).collect() }
            else if i == 0 { vec![PathBuf::from(format!("{part}\\"))] }
            else { vec![p.join(part)] }
        }).collect();
    }
    found.retain(|p| p.is_file());
    found
}
struct Conf { path: PathBuf, section: Option<&'static str>, cloud: bool, smooth: Set, balanced: Set, performance: Set }
fn configs(g: &steam::Game) -> Vec<Conf> {
    let env = |k| std::env::var(k).unwrap_or_default();
    if let Some(c) = CONFIGS.iter().find(|c| c.ids.contains(&g.id) || c.name.split('|').any(|n| !n.is_empty() && g.name.eq_ignore_ascii_case(n))) {
        let docs: String = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
            .and_then(|k| k.get_value("Personal")).unwrap_or_default();
        let path = c.path.replace("{dir}", g.dir.strip_suffix("\\_retail_").unwrap_or(&g.dir)).replace("{docs}", &docs).replace("%USERPROFILE%", &env("USERPROFILE")).replace("%LOCALAPPDATA%", &env("LOCALAPPDATA")).replace("%APPDATA%", &env("APPDATA"))
            .replace("{steam}", &steam::root().unwrap_or_default().to_string_lossy().replace('/', "\\"));
        return expand(&path).into_iter().map(|path| Conf { path, section: c.section, cloud: c.cloud, smooth: c.smooth, balanced: c.balanced, performance: c.performance }).collect();
    }
    // Any Unreal Engine game: <Project>\Binaries\Win64\X.exe keeps its settings under the project's name.
    let Some(exe) = exe(g) else { return vec![] };
    let up: Vec<_> = exe.ancestors().skip(1).take(3).filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
    match &up[..] {
        [w, b, project] if w.starts_with("Win") && b == "Binaries" =>
            expand(&format!(r"{}\{project}\Saved\Config\*\GameUserSettings.ini", env("LOCALAPPDATA")))
                .into_iter().map(|path| Conf { path, section: None, cloud: false, smooth: UNREAL_SMOOTH, balanced: UNREAL.0, performance: UNREAL.1 }).collect(),
        _ => vec![],
    }
}
/// Replaces a settings file. Players often write-protect it against the game, so that is lifted and put back.
fn put(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let Ok(old) = fs::metadata(path).map(|m| m.permissions()) else { return store::write_atomic(path, data) };
    if !old.readonly() { return store::write_atomic(path, data) }
    let mut open = old.clone();
    #[allow(clippy::permissions_set_readonly_false)] // Windows only: clears the read-only mark
    open.set_readonly(false);
    fs::set_permissions(path, open)?;
    let r = store::write_atomic(path, data);
    let _ = fs::set_permissions(path, old);
    r
}
fn read(c: &Conf) -> String { fs::read_to_string(&c.path).unwrap_or_default() }

/// One setting of the game's own file: what it is now and what gives the most frames. `look` means it changes the picture.
#[derive(Serialize)]
pub struct Tip { key: &'static str, now: String, want: String, good: bool, look: bool }
fn tips(list: &[Conf]) -> Vec<Tip> {
    // Some games keep one file per account. The one used last counts.
    let Some(c) = list.iter().max_by_key(|c| fs::metadata(&c.path).and_then(|m| m.modified()).ok()) else { return vec![] };
    let (text, hz) = (read(c), hz());
    [(c.smooth, false), (c.performance, true)].into_iter().flat_map(|(set, look)| set.iter().map(move |r| (r, look))).filter_map(|((key, rule), look)| {
        let now = find_value(&text, c.section, key)?;
        let to = aim(&now, rule, hz);
        Some(Tip { key, good: to.is_none(), want: to.unwrap_or_default(), now, look })
    }).collect()
}
/// None when the game has no such settings, otherwise whether they are all in place.
fn is_smooth(list: &[Conf]) -> Option<bool> {
    let t: Vec<Tip> = list.iter().filter(|c| !c.cloud).flat_map(|c| tips(std::slice::from_ref(c))).filter(|t| !t.look).collect();
    (!t.is_empty()).then(|| t.iter().all(|t| t.good))
}

fn backup_dir(id: u32) -> PathBuf { store::dir().join("backups").join(id.to_string()) }
/// Each backup is a copy plus a text file holding the path it came from.
fn back_up(id: u32, n: usize, file: &Path) -> bool {
    let d = backup_dir(id);
    let (copy, from) = (d.join(format!("{n}.bak")), d.join(format!("{n}.path")));
    if copy.exists() && from.exists() { return true } // the first backup is the original, never replace it
    fs::create_dir_all(&d).is_ok() && fs::copy(file, &copy).is_ok() && fs::write(from, file.to_string_lossy().as_bytes()).is_ok()
}
fn restore(id: u32, list: &[Conf]) -> bool {
    let d = backup_dir(id);
    let mut ok = true;
    for e in fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "path")) {
        let from = e.path();
        ok &= (|| {
            let to = PathBuf::from(fs::read_to_string(&from)?);
            if !to.exists() { return Ok(()) } // the game or its settings are gone, so nothing is left to put back
            let original = fs::read(from.with_extension("bak"))?;
            let new = match (list.iter().find(|c| c.path == to), fs::read_to_string(&to), std::str::from_utf8(&original)) {
                (Some(c), Ok(now), Ok(o)) => revert(&now, o, c, hz()).into_bytes(),
                _ => original,
            };
            put(&to, &new)
        })().is_ok();
    }
    if ok { let _ = fs::remove_dir_all(d); }
    ok
}

fn set_files(g: &steam::Game, preset: &str, smooth: bool) -> &'static str {
    if boost::running().is_some_and(|r| r.0 == g.id) { return "running" } // the game would overwrite the file on exit
    let mut list = configs(g);
    list.retain(|c| !c.cloud && fs::read_to_string(&c.path).is_ok()); // some games write another text encoding: leave those alone
    // Start from the original each time, so Balanced after Performance is really Balanced.
    if backup_dir(g.id).exists() && !restore(g.id, &list) { return "failed" }
    if preset == "original" && !smooth { return "ok" }
    if list.is_empty() { return "no_config" }
    let hz = hz();
    for (i, c) in list.iter().enumerate() {
        let Ok(text) = fs::read_to_string(&c.path) else { return "failed" };
        let (mut new, mut n) = if smooth { patch(&text, c.section, c.smooth, hz) } else { (text, 0) };
        if let Some(set) = match preset { "performance" => Some(c.performance), "balanced" => Some(c.balanced), _ => None } {
            let (t, m) = patch(&new, c.section, set, hz);
            (new, n) = (t, n + m);
        }
        if n > 0 && !(back_up(g.id, i, &c.path) && put(&c.path, new.as_bytes()).is_ok()) { restore(g.id, &list); return "failed" }
    }
    "ok"
}

const LAYERS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
pub const GPU: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
fn reg_get(path: &str, exe: &str) -> Option<String> { RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).ok()?.get_value(exe).ok() }
fn reg_set(path: &str, exe: &str, v: Option<&str>) -> bool {
    RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)
        .is_ok_and(|(k, _)| match v { Some(v) => k.set_value(exe, &v).is_ok(), None => k.delete_value(exe).is_ok() || reg_get(path, exe).is_none() })
}
fn per_app(g: &steam::Game, path: &str, on: bool, was: bool, old: &mut Option<String>) -> bool {
    if on == was { return true }
    let Some(exe) = exe(g).map(|e| e.to_string_lossy().into_owned()) else { return false };
    if !on { return reg_set(path, &exe, old.take().as_deref()) }
    *old = reg_get(path, &exe);
    let had = old.clone().unwrap_or_default();
    let new = if path == GPU {
        had.split(';').filter(|p| !p.is_empty() && !p.starts_with("GpuPreference")).map(|p| format!("{p};")).collect::<String>() + "GpuPreference=2;"
    } else if had.contains("DISABLEDXMAXIMIZEDWINDOWEDMODE") { had }
    else { format!("{} DISABLEDXMAXIMIZEDWINDOWEDMODE", if had.is_empty() { "~" } else { &had }) };
    reg_set(path, &exe, Some(&new))
}

/// Whether the graphics choice is really there: it belongs to a path, and an update can move the game.
fn gpu_set(g: &steam::Game) -> bool { exe(g).and_then(|e| reg_get(GPU, &e.to_string_lossy())).is_some_and(|v| v.contains("GpuPreference=2")) }

/// Applies wanted options and saves what really took effect. Returns "ok" or the reason something did not.
pub fn apply(id: u32, want: store::GameOpts) -> &'static str {
    let games = steam::known();
    let Some(g) = games.iter().find(|g| g.id == id) else { return "failed" };
    let mut now = store::lock().games.get(&id).cloned().unwrap_or_default();
    let before = now.clone();
    let mut result = "ok";
    if want.preset != now.preset || want.smooth != now.smooth {
        match set_files(g, &want.preset, want.smooth) { "ok" => { now.preset = want.preset; now.smooth = want.smooth } e => result = e }
    }
    if per_app(g, LAYERS, want.fso, now.fso, &mut now.old_fso) { now.fso = want.fso } else { result = "failed" }
    if per_app(g, GPU, want.gpu, now.gpu && (!want.gpu || gpu_set(g)), &mut now.old_gpu) { now.gpu = want.gpu } else { result = "failed" }
    if (&now.preset, now.smooth, now.priority, now.fso, now.gpu) != (&before.preset, before.smooth, before.priority, before.fso, before.gpu)
        || want.priority != before.priority || want.args != before.args { now.after = None } // measured with other settings
    now.auto = want.auto;
    now.priority = want.priority && g.guard.is_none();
    now.args = want.args;
    now.crashes = 0;
    let mut s = store::lock();
    s.games.insert(id, now);
    s.save();
    result
}
/// Puts every changed game back. False if one of them could not be restored.
pub fn reset_all() -> bool {
    let ids: Vec<u32> = {
        let here = steam::known();
        store::lock().games.iter().filter(|g| g.1.touched() && here.iter().any(|h| h.id == *g.0)).map(|g| *g.0).collect() // removed games have nothing to undo
    };
    ids.into_iter().fold(true, |ok, id| reset(id) == "ok" && ok)
}
pub fn reset(id: u32) -> &'static str {
    let auto = store::lock().games.get(&id).is_none_or(|o| o.auto);
    apply(id, store::GameOpts { auto, ..Default::default() })
}
/// One line of the automatic plan. None of them changes how the game looks.
#[derive(Serialize)]
pub struct Step { id: &'static str, done: bool, blocked: Option<&'static str> }
pub fn plan(id: u32) -> Vec<Step> {
    let games = steam::known();
    let Some(g) = games.iter().find(|g| g.id == id) else { return vec![] };
    let o = store::lock().games.get(&id).cloned().unwrap_or_default();
    let step = |id, done| Step { id, done, blocked: None };
    let mut v = vec![step("auto", o.auto)];
    // A game outside the list may have a protection nobody told us about, so its process is left alone.
    // Small 2D games never wait for the processor, so changing their priority would only be noise.
    if g.kind != "l" && !g.kind.is_empty() { v.push(Step { id: "priority", done: o.priority, blocked: g.guard }) }
    if exe(g).is_some() { v.push(step("gpu", o.gpu && gpu_set(g))) }
    if let Some(done) = is_smooth(&configs(g)) { v.push(step("smooth", done)) }
    v.push(step("dvr", crate::tweaks::is_on_id("dvr")));
    v.push(step("gamemode", crate::tweaks::is_on_id("gamemode")));
    // In shooters a download in the background is felt at once.
    if ["c", "f"].contains(&g.kind) { v.push(step("updlimit", crate::tweaks::is_on_id("updlimit"))) }
    v
}
/// Applies the chosen lines of the plan. Graphics, resolution, launch options and fullscreen mode stay as they are.
pub fn tune(id: u32, steps: &[String]) -> &'static str {
    let has = |s: &str| steps.iter().any(|x| x == s);
    let mut want = store::lock().games.get(&id).cloned().unwrap_or_default();
    want.auto |= has("auto");
    want.priority |= has("priority");
    want.gpu |= has("gpu");
    if has("smooth") && want.smooth {
        // The game or the player has changed the file since, so write it again.
        let list = steam::known();
        let g = list.iter().find(|g| g.id == id);
        if g.is_some_and(|g| is_smooth(&configs(g)) == Some(false)) { want.smooth = false; let r = apply(id, want.clone()); if r != "ok" { return r } }
    }
    want.smooth |= has("smooth");
    let r = apply(id, want);
    let windows: Vec<String> = steps.iter().filter(|s| ["dvr", "gamemode", "updlimit"].contains(&s.as_str())).cloned().collect();
    if !windows.is_empty() && !crate::tweaks::set(&windows, true) { return "failed" }
    r
}

#[derive(Serialize)]
pub struct Info { config: bool, cloud: bool, tips: Vec<Tip>, running: bool, opts: store::GameOpts }
pub fn info(id: u32) -> Option<Info> {
    let games = steam::known();
    let g = games.iter().find(|g| g.id == id)?;
    let opts = store::lock().games.get(&id).cloned().unwrap_or_default();
    let list = configs(g);
    Some(Info { config: list.iter().any(|c| !c.cloud), cloud: list.iter().any(|c| c.cloud), tips: tips(&list), running: boost::running().is_some_and(|r| r.0 == id), opts })
}
/// Set when Slipstream itself opened Steam, so it may close it again.
static STEAM_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn is_open(exe: &str) -> bool { sys::processes().iter().any(|p| p.1.eq_ignore_ascii_case(exe)) }
/// The store program a game needs, and whether it is open already.
pub fn store_of(id: u32) -> Option<(&'static str, bool)> {
    let games = steam::known();
    let g = games.iter().find(|g| g.id == id)?;
    let (name, exe) = match (&g.launch, &g.exe) {
        (Some((t, _)), _) if t.starts_with("com.epicgames") => ("Epic Games", "EpicGamesLauncher.exe"),
        (Some((t, _)), _) if t.ends_with("RiotClientServices.exe") => ("Riot Client", "RiotClientServices.exe"),
        (None, None) if id & 0x8000_0000 == 0 => ("Steam", "steam.exe"),
        _ => return None,
    };
    Some((name, is_open(exe)))
}
/// Called when a game has ended. Steam gets a minute to upload saves and is left alone if it is in use.
pub fn close_steam_again() {
    use std::sync::atomic::Ordering::Relaxed;
    if !STEAM_OPENED.load(Relaxed) || !store::lock().flag("steamclose") { return }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        let front = sys::foreground_pid();
        let used = sys::processes().iter().any(|p| p.0 == front && p.1.to_lowercase().starts_with("steam"));
        if used || boost::running().is_some() || !STEAM_OPENED.swap(false, Relaxed) || !is_open("steam.exe") { return }
        if let Some(root) = steam::root() { sys::shell(&root.join("steam.exe").to_string_lossy(), "-shutdown", None); }
    });
}
pub fn play(id: u32) -> bool {
    let games = steam::known();
    let Some(g) = games.iter().find(|g| g.id == id) else { return false };
    let args = store::lock().games.get(&id).map(|o| o.args.clone()).unwrap_or_default();
    if let Some((target, own)) = &g.launch { return sys::shell(target, format!("{own} {args}").trim(), None) }
    match (&g.exe, steam::root()) {
        (Some(exe), _) => sys::shell(exe, &args, Some(&g.dir)),
        // Steam is closed: open it in the tray only, without its window in front of the game.
        (None, Some(root)) if id & 0x8000_0000 == 0 && !is_open("steam.exe") => {
            let ok = sys::shell(&root.join("steam.exe").to_string_lossy(), &format!("-silent -applaunch {id} {args}"), None);
            STEAM_OPENED.store(ok, std::sync::atomic::Ordering::Relaxed);
            ok
        }
        (None, Some(root)) if !args.is_empty() => sys::shell(&root.join("steam.exe").to_string_lossy(), &format!("-applaunch {id} {args}"), None),
        // Added from another store without a start command: run the game itself.
        _ if id & 0x8000_0000 != 0 => exe(g).is_some_and(|e| sys::shell(&e.to_string_lossy(), &args, e.parent().and_then(|p| p.to_str()))),
        _ => sys::shell(&format!("steam://rungameid/{id}"), "", None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patches_each_format_and_never_raises() {
        let ini = "[ScalabilityGroups]\r\nsg.ShadowQuality=3\r\nsg.ShadowQualityX=3\r\nsg.EffectsQuality=0\r\nbUseVSync=True\r\n";
        let (t, n) = patch(ini, None, UNREAL.0, 60);
        assert_eq!((t.as_str(), n), ("[ScalabilityGroups]\r\nsg.ShadowQuality=1\r\nsg.ShadowQualityX=3\r\nsg.EffectsQuality=0\r\nbUseVSync=False\r\n", 2));
        assert_eq!(patch("\t\"setting.mat_vsync\"\t\t\"1\"\n", None, CONFIGS.iter().find(|c| c.ids == [730]).unwrap().smooth, 60).0, "\t\"setting.mat_vsync\"\t\t\"0\"\n");
        assert_eq!(patch("uset r_dof \"1\"\n", None, &[("r_dof", "0")], 60).0, "uset r_dof \"0\"\n");
        assert_eq!(patch("  <MSAA value=\"4\" />\n  <ReflectionMSAA value=\"2\" />", None, GTA.0, 60).0, "  <MSAA value=\"0\" />\n  <ReflectionMSAA value=\"0\" />");
        assert_eq!(patch("<shadowQuality value=\"kSettingLevel_Low\" />", None, &[("shadowQuality", "kSettingLevel_Medium")], 60).1, 0);
        assert_eq!(patch("<shadowQuality value=\"kSettingLevel_Ultra\" />", None, &[("shadowQuality", "kSettingLevel_Medium")], 60).1, 1);
        assert_eq!(patch("[A]\nBloom=True\n[SystemSettings]\nBloom=True\n", Some("SystemSettings"), &[("Bloom", "=False")], 60).0, "[A]\nBloom=True\n[SystemSettings]\nBloom=False\n");
    }
    /// Shows what would be read and changed in the settings files on this PC. Writes nothing.
    #[test]
    #[ignore]
    fn real_files() {
        for c in CONFIGS.iter().filter(|c| !c.name.is_empty() || c.ids == [730]) {
            let g = steam::Game { id: c.ids.first().copied().unwrap_or(0), name: c.name.into(), dir: String::new(), guard: None, exe: None, kind: "", launch: None, opts: Default::default() };
            let list = configs(&g);
            println!("{} {:?} files {}", c.name, c.ids, list.len());
            for t in tips(&list) { println!("  {} {} -> {} look {}", t.key, t.now, t.want, t.look) }
            for c in list.iter().filter(|c| !c.cloud) {
                let (a, hz) = (read(c), 200);
                let b = patch(&patch(&a, c.section, c.smooth, hz).0, c.section, c.performance, hz);
                println!("  performance changes {}, undone exactly: {}", b.1, revert(&b.0, &a, c, hz) == a);
            }
        }
    }
    #[test]
    fn rules() {
        let a = |old, rule| aim(old, rule, 200);
        assert_eq!(a("60.000000", "^hz").as_deref(), Some("200.000000"));
        assert!(a("190", "^hz").is_none() && a("0.000000", "^hz").is_none() && a("240", "^hz").is_none() && a("0", "0").is_none() && a("true", "=True").is_none());
        assert_eq!((a("0", "^1").as_deref(), a("2", "^1"), a("HIGH", "Medium").as_deref()), (Some("1"), None, Some("Medium")));
        assert_eq!(patch("  Vsync 1\n  MaxFps \"60\"\n  Curve X \"{1}\" {\n", None, &[("Vsync", "=0"), ("MaxFps", "^hz"), ("Curve", "=0")], 200), ("  Vsync 0\n  MaxFps \"200\"\n  Curve X \"{1}\" {\n".into(), 2));
    }
    #[test]
    fn more_formats() {
        let p = |t: &str, k, r| patch(t, None, Box::leak(Box::new([(k, r)])), 144).0;
        assert_eq!(p("  \"VSync\": true,\n", "VSync", "!"), "  \"VSync\": false,\n");
        assert_eq!(p("enableVsync:true\n", "enableVsync", "!"), "enableVsync:false\n");
        assert_eq!(p("vsync=1;\r\n", "vsync", "0"), "vsync=0;\r\n");
        assert_eq!(p("SET maxFPS \"60\"\n", "maxFPS", "^hz"), "SET maxFPS \"144\"\n");
        assert_eq!(p("FrameRateCap = \"60\"\n", "FrameRateCap", "^hz"), "FrameRateCap = \"144\"\n");
        assert_eq!(p("GstRender.VSyncMode 1\n", "GstRender.VSyncMode", "0"), "GstRender.VSyncMode 0\n");
        assert_eq!(p("fps_max \"60\"\nfps_max_menu \"60\"\n", "fps_max", "^hz"), "fps_max \"144\"\nfps_max_menu \"60\"\n");
        assert_eq!(p("vsync = adaptive\n", "vsync", "!"), "vsync = adaptive\n");
    }
    #[test]
    fn undo_keeps_what_the_player_changed_later() {
        let c = Conf { path: "x".into(), section: None, cloud: false, smooth: UNREAL_SMOOTH, balanced: UNREAL.0, performance: UNREAL.1 };
        let original = "bUseVSync=True\nsg.ShadowQuality=3\nsg.EffectsQuality=3\nResolutionSizeX=1280\n";
        let ours = patch(&patch(original, None, c.smooth, 144).0, None, c.balanced, 144).0;
        assert_eq!(ours, "bUseVSync=False\nsg.ShadowQuality=1\nsg.EffectsQuality=1\nResolutionSizeX=1280\n");
        assert_eq!(revert(&ours, original, &c, 144), original);
        let later = ours.replace("1280", "1920").replace("Effects", "Effects").replace("EffectsQuality=1", "EffectsQuality=2");
        assert_eq!(revert(&later, original, &c, 144), "bUseVSync=True\nsg.ShadowQuality=3\nsg.EffectsQuality=2\nResolutionSizeX=1920\n");
    }
    #[test]
    fn backup_and_restore() {
        let id = u32::MAX - std::process::id();
        let f = std::env::temp_dir().join(format!("slipstream-cfg-{id}.ini"));
        fs::write(&f, "a").unwrap();
        assert!(back_up(id, 0, &f));
        fs::write(&f, "b").unwrap();
        assert!(back_up(id, 0, &f)); // must keep the first copy
        assert!(restore(id, &[]));
        assert_eq!(fs::read_to_string(&f).unwrap(), "a");
        assert!(!backup_dir(id).exists());
        // Write-protected files are changed and stay protected. A file that is gone does not block the reset.
        let mut p = fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&f, p.clone()).unwrap();
        put(&f, b"c").unwrap();
        assert!(fs::read_to_string(&f).unwrap() == "c" && fs::metadata(&f).unwrap().permissions().readonly());
        assert!(back_up(id, 0, &f));
        p.set_readonly(false);
        fs::set_permissions(&f, p).unwrap();
        fs::remove_file(f).unwrap();
        assert!(restore(id, &[]) && !backup_dir(id).exists());
    }
    #[test]
    fn game_programs() {
        assert!(["CrashBandicootNSaneTrilogy.exe", "cs2.exe", "FortniteClient-Win64-Shipping.exe"].iter().all(|n| is_game_exe(n)));
        assert!(["UnityCrashHandler64.exe", "CrashReportClient.exe", "crashpad_handler.exe", "unins000.exe", "notes.txt"].iter().all(|n| !is_game_exe(n)));
    }
}
