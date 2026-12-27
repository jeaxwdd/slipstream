//! Boost, memory cleanup and the loop that notices games starting and closing.
use crate::{profile, steam, store, sys};
use serde::Serialize;
use std::{collections::HashMap, sync::{Mutex, MutexGuard, atomic::{AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};

#[derive(Default, Clone, Serialize)]
pub struct Boost { freed: u64, apps: usize, #[serde(skip)] lowered: Vec<(u32, u64)>, /// When it was last of use to a game.
    #[serde(skip)] used: Option<Instant> }
static BOOST: Mutex<Option<Boost>> = Mutex::new(None);
static RUNNING: Mutex<Option<(u32, String)>> = Mutex::new(None);
/// Game being measured untouched, so it must not be boosted.
pub static RAW: AtomicU32 = AtomicU32::new(0);

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
pub fn current() -> Option<Boost> { lock(&BOOST).clone() }
pub fn running() -> Option<(u32, String)> { lock(&RUNNING).clone() }

/// Voice, capture, drivers, peripherals and anti-cheat stay as they are: slowing them causes crackle, lag or bans.
const KEEP: &[&str] = &["slipstream", "msedgewebview2", "discord", "obs", "teamspeak", "ts3", "steam", "voicemod", "audio",
    "amd", "radeon", "nv", "lghub", "logi", "razer", "icue", "rtss", "msiafterburner", "vgc", "vgtray", "easyanticheat", "beservice",
    "ffmpeg", "vrserver", "vrcompositor", "vrmonitor", "oculus", "ovr", "virtualdesktop", "faceit", "esportal", "sguard", "pnkb",
    // Windows starts a program at the lowered priority of the one that opened it, so game stores must keep theirs.
    "epic", "riot", "battle.net", "agent.exe", "ea", "origin", "ubisoft", "upc", "uplay", "galaxy", "gog", "rockstar", "socialclub", "minecraft",
    "xbox", "gamingservices", "playnite", "heroic", "itch", "roblox", "bethesda", "wargaming", "amazon games", "hoyoplay", "legionlauncher"];

/// Background programs that may be slowed or trimmed: not Windows, not a game, not in front.
fn background() -> Vec<u32> {
    let front = sys::foreground_pid();
    let win = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase() + "\\";
    let games: Vec<String> = steam::known().iter().map(|g| g.prefix()).collect();
    sys::processes().into_iter().filter(|(pid, name)| {
        let name = name.to_lowercase();
        *pid > 4 && *pid != front && !KEEP.iter().any(|k| name.starts_with(k)) && !name.contains("launcher")
            && sys::process_path(*pid).is_some_and(|p| {
                let p = p.to_lowercase();
                !p.starts_with(&win) && !games.iter().any(|g| p.starts_with(g))
            })
    }).map(|(pid, _)| pid).collect()
}

/// Asks background programs to hand back memory they are not using. Returns bytes freed.
pub fn trim() -> u64 {
    let before = sys::memory().0;
    background().into_iter().for_each(sys::trim);
    std::thread::sleep(Duration::from_millis(400));
    before.saturating_sub(sys::memory().0)
}

/// False when the PC does not offer the plan, as on many thin laptops.
fn fast_plan() -> bool {
    let Some(plan) = sys::power_plan() else { return false };
    if [sys::HIGH_PERFORMANCE, sys::ULTIMATE].contains(&plan) { return true } // never step down from the faster one
    let mut s = store::lock();
    s.plan = Some(plan.to_string()); // saved first, so a crash can still be undone
    s.save();
    if sys::set_power_plan(sys::HIGH_PERFORMANCE) { return true }
    s.plan = None;
    s.save();
    false
}
impl Boost {
    /// Safe to repeat: programs already slowed are no longer at normal priority, so only new ones are added.
    fn slow_others(&mut self) {
        let new: Vec<(u32, u64)> = background().into_iter().filter(|p| sys::shift_priority(*p, sys::NORMAL, sys::BELOW)).filter_map(|p| Some((p, sys::started(p)?))).collect();
        new.iter().for_each(|p| sys::efficient(p.0, true));
        self.lowered.extend(new);
        let mut s = store::lock();
        s.slowed = self.lowered.clone(); // a crash can still be undone at the next start
        s.save();
        self.apps = self.lowered.len();
    }
}
/// One part of the boost, for the detailed view. Can run any number of times; `off` undoes them together.
pub fn step(id: &str) -> Option<u64> {
    match id {
        "power" => { lock(&BOOST).get_or_insert_default(); Some(fast_plan() as u64) }
        "apps" => { let mut b = lock(&BOOST); let b = b.get_or_insert_default(); b.slow_others(); Some(b.apps as u64) }
        "mem" => { let n = trim(); lock(&BOOST).get_or_insert_default().freed += n; Some(n) }
        "dns" => crate::system::flush_dns().then_some(1),
        "temp" => Some(crate::tweaks::cleanup(true)),
        _ => None,
    }
}
/// Already on when a game starts: programs opened since then are slowed too and memory is freed again.
pub fn on() {
    let mut slot = lock(&BOOST);
    let (power, lower, clean) = { let s = store::lock(); (s.flag("power"), s.flag("lower"), s.flag("trim")) };
    let mut b = slot.take().unwrap_or_default();
    if power { fast_plan(); }
    if lower { b.slow_others(); }
    if clean { b.freed += trim() }
    *slot = Some(b);
}
pub fn off() {
    lock(&BOOST).take();
    restore();
}
/// Also called at launch, in case the last run ended while boosted.
pub fn restore() {
    let mut s = store::lock();
    if !s.slowed.is_empty() {
        for (p, at) in std::mem::take(&mut s.slowed) {
            if sys::started(p) == Some(at) { sys::efficient(p, false); sys::shift_priority(p, sys::BELOW, sys::NORMAL); }
        }
        s.save();
    }
    if let Some(old) = s.plan.take() {
        // Leave the plan alone if the user picked another one in the meantime.
        if sys::power_plan() == Some(sys::HIGH_PERFORMANCE) { old.parse().ok().map(sys::set_power_plan); }
        s.save();
    }
}

#[derive(Serialize)]
pub struct App { name: String, mem: u64, count: usize }
/// Memory use per program, largest first. `windowed` keeps only programs with a window that can be closed.
pub fn apps(windowed: bool) -> Vec<App> {
    let with_window: Vec<u32> = if windowed { sys::windows().into_iter().map(|w| w.1).collect() } else { vec![] };
    let procs = sys::processes();
    let names: Vec<&String> = procs.iter().filter(|p| with_window.contains(&p.0)).map(|p| &p.1).collect();
    let mut sum: HashMap<&str, (u64, usize)> = HashMap::new();
    for (pid, name) in procs.iter().filter(|p| p.0 > 4) {
        let low = name.to_lowercase();
        if windowed && (!names.contains(&name) || HIDE.contains(&low.as_str())) { continue }
        let e = sum.entry(name).or_default();
        e.0 += sys::process_memory(*pid);
        e.1 += 1;
    }
    let mut v: Vec<App> = sum.into_iter().map(|(n, (mem, count))| App { name: n.trim_end_matches(".exe").into(), mem, count }).collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.mem));
    v.truncate(if windowed { 30 } else { 10 });
    v
}
const HIDE: &[&str] = &["explorer.exe", "slipstream.exe", "applicationframehost.exe", "textinputhost.exe", "systemsettings.exe", "shellexperiencehost.exe", "searchapp.exe"];
/// Asks one program to hand back memory it is not using.
pub fn trim_app(name: &str) {
    sys::processes().into_iter().filter(|p| p.0 > 4 && p.1.trim_end_matches(".exe") == name).for_each(|p| sys::trim(p.0));
}
pub fn close(name: &str) {
    let pids: Vec<u32> = sys::processes().into_iter().filter(|p| p.1.trim_end_matches(".exe") == name).map(|p| p.0).collect();
    sys::windows().into_iter().filter(|w| pids.contains(&w.1)).for_each(|w| sys::close_window(w.0));
}

/// A boost without a game ends after this long.
const UNUSED: Duration = Duration::from_secs(30 * 60);
struct Session { id: u32, since: Instant, seen: Vec<u32>, watch: Option<sys::Watch> }
/// Two unexpected endings in a row undo the game's changes. An error exit code or a very short run counts.
/// A player may open and close a game quickly, so a clean exit counts only when no one could have done that.
fn crashed(code: u32, lived: Duration) -> bool { code >= 0x8000_0000 || lived < Duration::from_secs(if code == 0 { 15 } else { 40 }) }

/// Percentage of memory use that starts a cleanup, if wanted.
fn ram_limit() -> Option<u64> {
    let s = store::lock();
    s.flag("ram").then(|| s.prefs.get("ram_at").and_then(|v| v.as_u64()).unwrap_or(85).clamp(50, 95))
}
pub fn watch() {
    let mut known: HashMap<u32, Option<u32>> = HashMap::new();
    let mut session: Option<Session> = None;
    let mut last_trim: Option<Instant> = None;
    let mut scanned = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(3));
        // Games installed while the app sits in the tray are noticed too.
        if session.is_none() && scanned.elapsed() > Duration::from_secs(600) { steam::games(); known.clear(); scanned = Instant::now() }
        let games = steam::known();
        let procs = sys::processes();
        known.retain(|pid, _| procs.iter().any(|p| p.0 == *pid));
        for (pid, name) in &procs {
            known.entry(*pid).or_insert_with(|| {
                let path = sys::process_path(*pid)?.to_lowercase();
                games.iter().find(|g| path.starts_with(&g.prefix()) && (g.exe.is_some() || profile::is_game_exe(name))).map(|g| g.id)
            });
        }
        let live = |id: u32| known.iter().filter(|(_, g)| **g == Some(id)).map(|(p, _)| *p).collect::<Vec<_>>();
        if let Some(s) = &mut session {
            let pids = live(s.id);
            if pids.is_empty() { end(session.take().unwrap()) } else {
                for p in pids {
                    if !s.seen.contains(&p) { s.seen.push(p); s.watch = sys::Watch::new(p); raise(s.id, p) }
                }
            }
        }
        if session.is_none() {
            if let Some(id) = known.values().flatten().next().copied() {
                let Some(g) = games.iter().find(|g| g.id == id) else { continue };
                *lock(&RUNNING) = Some((id, g.name.clone()));
                let (auto, opts) = { let s = store::lock(); (s.flag("auto"), s.games.get(&id).cloned().unwrap_or_default()) };
                if auto && opts.auto && RAW.load(Relaxed) != id { on() }
                let seen = live(id);
                seen.iter().for_each(|p| raise(id, *p));
                session = Some(Session { id, since: Instant::now(), watch: seen.last().and_then(|p| sys::Watch::new(*p)), seen });
            }
        }
        // Forgotten boosts end by themselves. During a game, programs that were opened later are slowed too.
        let forgotten = lock(&BOOST).as_mut().is_some_and(|b| {
            if session.is_some() {
                if b.used.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) { b.used = Some(Instant::now()); if b.apps > 0 { b.slow_others() } }
                return false
            }
            b.used.get_or_insert_with(Instant::now).elapsed() > UNUSED
        });
        if forgotten { off() }
        let (used, total) = sys::memory();
        if ram_limit().is_some_and(|p| used * 100 > total * p) && last_trim.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
            last_trim = Some(Instant::now());
            trim();
        }
    }
}
fn raise(id: u32, pid: u32) {
    let wanted = store::lock().games.get(&id).is_some_and(|o| o.priority);
    // Checked again here: a protected game's process is never changed, whatever the saved switch says.
    if wanted && steam::known().iter().any(|g| g.id == id && g.guard.is_none()) { sys::shift_priority(pid, sys::NORMAL, sys::ABOVE); }
}
fn end(s: Session) {
    *lock(&RUNNING) = None;
    profile::close_steam_again();
    if current().is_some() { off() } // also when switched on by hand: it was for the game
    let bad = s.watch.is_some_and(|w| crashed(w.exit_code(), s.since.elapsed()));
    let undo = {
        let mut st = store::lock();
        let guard = st.flag("crash");
        let Some(o) = st.games.get_mut(&s.id).filter(|o| o.touched()) else { return };
        o.crashes = if bad { o.crashes + 1 } else { 0 };
        let undo = guard && o.crashes >= 2;
        st.save();
        undo
    };
    if undo { profile::reset(s.id); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn processes_are_told_apart() {
        let me = std::process::id();
        assert!(sys::started(me).is_some() && sys::started(me) == sys::started(me) && sys::started(me) != sys::started(4) && sys::started(u32::MAX - 1).is_none());
    }
    #[test]
    fn crash_rule() {
        let long = Duration::from_secs(600);
        assert!(crashed(0xC000_0005, long) && crashed(0, Duration::from_secs(5)));
        assert!(!crashed(0, long) && !crashed(1, long) && !crashed(0, Duration::from_secs(20)) && crashed(1, Duration::from_secs(20)));
    }
}
