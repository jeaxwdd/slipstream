//! Screen recording and the "last seconds" replay. ffmpeg grabs the screen from Windows, never from inside a game.
use crate::{audio, boost, notice::{self, Kind}, profile, store, sys, system};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::VecDeque, fs::{self, File}, io::{Read, Write}, os::windows::process::CommandExt, path::{Path, PathBuf},
    process::{Child, Command, Stdio}, sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant},
};

#[derive(Clone, PartialEq)]
struct Config { fps: u32, height: u32, quality: String, cursor: bool, monitor: u32 }
fn pref(key: &str) -> Option<Value> { store::lock().prefs.get("rec")?.get(key).cloned() }
fn num(key: &str, default: u64) -> u32 { pref(key).and_then(|v| v.as_u64()).unwrap_or(default) as u32 }
fn text(key: &str, default: &str) -> String { pref(key).and_then(|v| v.as_str().map(String::from)).unwrap_or(default.into()) }
fn yes(key: &str, default: bool) -> bool { pref(key).and_then(|v| v.as_bool()).unwrap_or(default) }
/// One recorder serves recordings and instant replay, so starting a recording never forgets the last seconds.
fn config() -> Config {
    Config { fps: num("fps", 60).clamp(24, 240), height: num("height", 0), quality: text("quality", "mid"), cursor: yes("cursor", true), monitor: num("monitor", 0) }
}
pub fn keys() -> [String; 3] { [text("key_clip", "Alt+F8"), text("key_rec", "Alt+F7"), text("key_shot", "Alt+F6")] }
fn seconds() -> u32 { num("seconds", 30).clamp(5, 300) }

/// Where clips go: the chosen folder, else Videos, else the app's own folder. The last one matters when
/// Windows' ransomware protection keeps unknown programs out of Videos.
pub fn folder() -> PathBuf {
    static LAST: Mutex<Option<(String, PathBuf, Instant)>> = Mutex::new(None);
    let chosen = text("folder", "");
    let mut last = LAST.lock().unwrap();
    // Another place is only used for a while: an unplugged drive may be back.
    if let Some((c, d, t)) = last.as_ref() { if *c == chosen && d.is_dir() && (c.is_empty() || *d == Path::new(c) || t.elapsed() < Duration::from_secs(20)) { return d.clone() } }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Slipstream\Clips");
    let wanted = if chosen.is_empty() { videos() } else { PathBuf::from(&chosen) };
    let d = [wanted, videos()].into_iter().find(|d| writable(d)).unwrap_or_else(|| { let _ = fs::create_dir_all(&local); local });
    *last = Some((chosen, d.clone(), Instant::now()));
    d
}
pub fn writable(d: &Path) -> bool {
    let probe = d.join(format!("~slipstream-{}", std::process::id()));
    let ok = fs::create_dir_all(d).is_ok() && fs::write(&probe, b"x").is_ok();
    let _ = fs::remove_file(probe);
    ok
}
fn videos() -> PathBuf {
    let base: String = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders").and_then(|k| k.get_value("My Video"))
        .unwrap_or_else(|_| std::env::var("USERPROFILE").unwrap_or_default() + r"\Videos");
    Path::new(&base).join("Slipstream")
}
fn program() -> PathBuf { std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(r"ffmpeg\ffmpeg.exe"))).unwrap_or_default() }
pub fn ffmpeg() -> Command {
    let mut c = Command::new(program());
    c.creation_flags(0x0800_0000).args(["-hide_banner", "-loglevel", "error", "-y"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// How a picture gets from the screen to the encoder, cheapest first.
#[derive(Clone, Copy, PartialEq)]
enum Route {
    /// NVIDIA: the encoder reads the screen texture itself.
    Direct,
    /// AMD: the card converts and scales, only the small result passes through memory.
    /// Without that detour a tenth of the recordings showed a frozen picture.
    Amd,
    /// NVIDIA laptops, where another card owns the screen: the encoder does the colours.
    Rgb,
    /// Works everywhere, costs the most processor time.
    Cpu,
}
/// Where the picture comes from. The later ones are only for PCs where the first does not work.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    /// The screen as the graphics card has it.
    Card,
    /// The way of Windows 11. Not for Windows 10, which draws a yellow frame around the screen meanwhile.
    Windows,
    /// The oldest way: works without the graphics card, but slow, and some full-screen games stay black.
    Old,
}
/// Encoder name, path, source and the picture settings this PC can keep up with.
/// "mf_hw" is Windows' own way to the card's encoder, for old drivers.
#[derive(Clone)]
struct Encoder { name: &'static str, route: Route, source: Source, config: Config }
/// The ways to try, best first.
fn sources() -> impl Iterator<Item = Source> {
    [Source::Card, Source::Windows, Source::Old].into_iter().filter(|s| *s != Source::Windows || !sys::capture_frame())
}
/// The card a screen is connected to and its number there. Laptops can have the screen on the second card.
fn owner(c: &Config) -> (u32, u32) { sys::screens().get(c.monitor as usize).and_then(|s| sys::screen_card(s.handle())).unwrap_or((0, c.monitor)) }
/// Options that must stand before the picture's description. ffmpeg takes the first card by itself.
fn card_args(c: &Config, source: Source) -> Vec<String> {
    let card = owner(c).0;
    if source != Source::Card || card == 0 { return vec![] }
    ["-init_hw_device", &format!("d3d11va=screen:{card}"), "-filter_hw_device", "screen"].map(String::from).into()
}
/// On a laptop Windows may run ffmpeg on the fast card, which is not allowed to see the screen.
/// This is the same choice as "Power saving" for ffmpeg in Windows' graphics settings.
fn use_screen_card() {
    if let Ok((k, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(profile::GPU) {
        let _ = k.set_value(program().as_os_str(), &"GpuPreference=1;");
    }
}
/// Leaves nothing behind when the app is removed.
pub fn forget_screen_card() {
    if let Ok(k) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags(profile::GPU, winreg::enums::KEY_SET_VALUE) { let _ = k.delete_value(program().as_os_str()); }
}
impl Encoder { fn software(&self) -> bool { self.name == "libopenh264" } }
fn size(c: &Config) -> (u32, u32) {
    let (w, h) = sys::screens().get(c.monitor as usize).map_or((1920, 1080), |s| (s.width, s.height));
    let (w, h) = if c.height > 0 && c.height < h { (w * c.height / h, c.height) } else { (w, h) };
    (w & !1, h & !1)
}
fn grab(c: &Config, path: Route, source: Source) -> String {
    const HD: &str = "setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709";
    let (w, h) = size(c);
    // Above 60 the grabber oversleeps and misses pictures, so it looks twice as often and the extra ones are dropped at once.
    let (look, pick) = if c.fps > 60 { (c.fps * 2, format!(",fps={}", c.fps)) } else { (c.fps, String::new()) };
    let (cursor, screen) = (c.cursor as u8, sys::screens());
    let monitor = screen.get(c.monitor as usize);
    let f = match source {
        Source::Card => format!("ddagrab=output_idx={}:framerate={look}:draw_mouse={cursor}:output_fmt=bgra{pick}", owner(c).1),
        Source::Windows => format!("gfxcapture=hmonitor={}:max_framerate={look}:capture_cursor={cursor}:output_fmt=bgra{pick}", monitor.map_or(0, sys::Screen::handle)),
        Source::Old => { let (x, y, w, h) = monitor.map_or((0, 0, 1920, 1080), |s| (s.x, s.y, s.width, s.height));
            format!(r"movie=filename=desktop:f=gdigrab:format_opts=framerate={}\\:draw_mouse={cursor}\\:offset_x={x}\\:offset_y={y}\\:video_size={w}x{h},setpts=PTS-STARTPTS", c.fps) }
    };
    let down = if source == Source::Old { ",format=bgra" } else { ",hwdownload,format=bgra" };
    f + &match path {
        Route::Direct => String::new(),
        Route::Amd => format!(",vpp_amf=w={w}:h={h}:format=nv12:color_profile=bt709:out_color_range=studio,hwdownload,format=nv12,{HD}"),
        Route::Rgb => down.into(),
        Route::Cpu => format!("{down},scale={w}:{h}:flags=bilinear:out_color_matrix=bt709:out_range=tv,format=nv12,{HD}"),
    } + "[v]"
}
/// No graphics card can encode here, so recording costs the processor a lot.
static SOFTWARE: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<Vec<((u32, u32), Encoder)>> = Mutex::new(vec![]);
/// Encoders that passed the short test and then stood still while recording.
static STUCK: Mutex<Vec<(&str, Route)>> = Mutex::new(vec![]);
/// Records a moment. A driver that hangs counts as one that fails.
fn works(e: &Encoder) -> bool {
    if STUCK.lock().unwrap().contains(&(e.name, e.route)) { return false }
    let Ok(mut child) = ffmpeg().args(card_args(&e.config, e.source)).args(["-filter_complex", &grab(&e.config, e.route, e.source), "-map", "[v]", "-fps_mode", "cfr"]).args(encoder_args(e.name, 8_000_000))
        .args(["-frames:v", "8", "-f", "null", "-"]).spawn() else { return false };
    for _ in 0..400 {
        match child.try_wait() { Ok(None) => std::thread::sleep(Duration::from_millis(25)), r => return r.is_ok_and(|s| s.is_some_and(|s| s.success())) }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
/// The picture made small enough for a processor that has to do the work of the card.
fn light(c: &Config, screen: u32) -> Config {
    let h = if c.height > 0 { c.height } else { screen };
    Config { fps: c.fps.min(30), height: h.min(720), ..c.clone() }
}
/// Smaller pictures for cards that cannot encode the full one: old ones stop at 4096 points of width.
fn smaller(c: &Config, (w, h): (u32, u32)) -> Vec<Config> {
    [2160, 1440, 1080].into_iter().map(|s| if w * s / h > 4096 { 4096 * h / w } else { s }).filter(|s| *s < h && (c.height == 0 || *s < c.height))
        .map(|height| Config { height, ..c.clone() }).collect()
}
/// Finds the first encoder that really works on this PC. The result is remembered.
fn encoder(c: &Config) -> Option<Encoder> {
    let key = (c.monitor, c.height);
    let mut found = FOUND.lock().unwrap();
    if let Some((_, e)) = found.iter().find(|f| f.0 == key) {
        // The size that was found stays, everything else follows the settings.
        let config = Config { height: e.config.height, fps: if e.software() || e.source == Source::Old { c.fps.min(30) } else { c.fps }, ..c.clone() };
        return Some(Encoder { config, ..e.clone() });
    }
    let e = search(c)?;
    SOFTWARE.store(e.software(), Relaxed);
    found.push((key, e.clone()));
    Some(e)
}
fn search(c: &Config) -> Option<Encoder> {
    let normal = [("h264_nvenc", Route::Direct), ("h264_amf", Route::Amd), ("h264_nvenc", Route::Rgb), ("h264_nvenc", Route::Cpu),
        ("h264_amf", Route::Cpu), ("h264_qsv", Route::Cpu), ("mf_hw", Route::Cpu)];
    let make = |(name, route): (&'static str, Route), source: Source, config: &Config| Encoder { name, route, source, config: config.clone() };
    let scales = |e: &(&str, Route)| matches!(e.1, Route::Amd | Route::Cpu);
    if let Some(e) = normal.into_iter().filter(|e| c.height == 0 || scales(e)).map(|e| make(e, Source::Card, c)).find(works) { return Some(e) }
    // While the screen is locked nothing can be recorded. That says nothing about the card, so it is asked again later.
    if sys::locked() { return None }
    let (w, h) = sys::screens().get(c.monitor as usize).map_or((1920, 1080), |s| (s.width, s.height));
    let small = light(c, h);
    // OpenH264 needs nothing from Windows or the card, so if it fails the picture itself is missing.
    let sees = |s: &Source| works(&make(("libopenh264", Route::Cpu), *s, &small));
    let mut source = sources().find(sees)?;
    let spare = source != Source::Card;
    if spare && system::cards().len() > 1 {
        use_screen_card();
        if sees(&Source::Card) { source = Source::Card }
    }
    let card = |c: &Config| normal.into_iter().filter(|e| e.1 == Route::Cpu).map(|e| make(e, source, c)).find(works);
    let c = Config { fps: if source == Source::Old { c.fps.min(30) } else { c.fps }, ..c.clone() };
    if spare { if let Some(e) = card(&c) { return Some(e) } }
    smaller(&c, (w, h)).iter().find_map(card)
        // Not the software encoder of Windows: it stops after a second as soon as sound is recorded with it.
        .or_else(|| Some(make(("libopenh264", Route::Cpu), source, &small)))
}
/// A PC on a spare way may only have had a bad moment. Asked now and then, so it finds back to the normal one.
fn normal_again(c: &Config) -> bool {
    let ok = !sys::locked() && works(&Encoder { name: "libopenh264", route: Route::Cpu, source: Source::Card, config: light(c, 720) });
    if ok { FOUND.lock().unwrap().clear() }
    ok
}
/// Encoder for finished clips, where frames come from memory.
pub fn file_encoder() -> &'static str {
    let c = Config { height: 720, ..config() };
    encoder(&c).map_or("libopenh264", |e| e.name)
}
pub fn encoder_args(name: &str, bitrate: u64) -> Vec<String> {
    let extra: &[&str] = match name {
        "h264_amf" => &["-quality", "balanced", "-rc", "vbr_peak"],
        "h264_nvenc" => &["-preset", "p4", "-rc", "vbr"],
        "h264_qsv" => &["-preset", "faster"],
        "mf_hw" => &["-hw_encoding", "1", "-rate_control", "u_vbr", "-shortest_buf_duration", "0.2"], // left alone it writes twice the size; with the usual 10 seconds it waits for the sound forever
        "libopenh264" => &["-rc_mode", "bitrate"],
        _ => &[],
    };
    let mut v: Vec<String> = ["-c:v", if name == "mf_hw" { "h264_mf" } else { name }].iter().chain(extra).map(|s| s.to_string()).collect();
    v.extend(["-b:v".into(), bitrate.to_string(), "-maxrate".into(), (bitrate * 3 / 2).to_string(), "-bufsize".into(), (bitrate * 2).to_string()]);
    v
}
pub fn bitrate(w: u32, h: u32, fps: u32, quality: &str) -> u64 {
    let per_pixel = match quality { "low" => 0.04, "high" => 0.11, _ => 0.065 };
    ((w * h) as f64 * fps as f64 * per_pixel) as u64
}

#[derive(Default)]
struct Shared {
    /// When a piece arrived, which run of the recorder made it, and the piece.
    ring: VecDeque<(Instant, u32, Arc<[u8]>)>,
    run: u32,
    file: Option<File>,
    parts: Vec<PathBuf>,
    recording: Option<Instant>,
    /// The last pictures of a stopped recording are still on their way to the file.
    stopping: bool,
    live: bool,
    error: Option<&'static str>,
    saved: Option<String>,
    saving: u32,
}
static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
fn shared() -> MutexGuard<'static, Option<Shared>> {
    let mut s = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    s.get_or_insert_default();
    s
}
macro_rules! with { ($s:ident => $e:expr) => {{ let mut g = shared(); let $s = g.as_mut().unwrap(); $e }} }

struct Engine { child: Child, way: (&'static str, Route), stop: Arc<AtomicBool>, config: Config, /// When it began, until the memory it needed only for that is given back.
    fresh: Option<Instant>, /// Set while the picture comes a spare way: when that was last checked.
    spare: Option<Instant> }
impl Engine {
    fn start(c: Config) -> Option<Engine> {
        let Encoder { name, route, source, config: fit } = encoder(&c)?;
        let (w, h) = size(&fit);
        let fps = fit.fps.to_string();
        let mut child = ffmpeg().args(card_args(&fit, source))
            // One thread per core only adds memory and processor time here.
            .args(["-filter_complex_threads", "2", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0", "-filter_complex", &grab(&fit, route, source)])
            .args(["-map", "[v]", "-map", "0:a", "-fps_mode", "cfr", "-r", &fps, "-g", &fps])
            .args(encoder_args(name, bitrate(w, h, fit.fps, &fit.quality)))
            // Every second starts with a complete picture and its headers, so a clip can begin at any second.
            .args(["-bsf:v", "dump_extra=freq=keyframe", "-c:a", "aac", "-b:a", "160k", "-shortest", "-flush_packets", "1", "-muxdelay", "0", "-muxpreload", "0", "-f", "mpegts", "pipe:1"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        audio::stream(false, stop.clone(), child.stdin.take()?);
        let mut out = child.stdout.take()?;
        let run = with!(s => { s.run += 1; s.run });
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 1 << 17];
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 { break }
                let keep = Duration::from_secs(seconds() as u64 + 2);
                with!(s => {
                    if s.run != run { break } // the tail of an older run
                    s.live = true;
                    if let Some(f) = &mut s.file { if f.write_all(&buf[..n]).is_err() { s.error = Some("disk"); s.file = None } }
                    s.ring.push_back((Instant::now(), run, buf[..n].into()));
                    while s.ring.front().is_some_and(|c| c.0.elapsed() > keep) { s.ring.pop_front(); }
                });
            }
        });
        Some(Engine { child, way: (name, route), stop, config: c, fresh: Some(Instant::now()), spare: (source != Source::Card).then(Instant::now) })
    }
    fn end(mut self) {
        self.stop.store(true, Relaxed); // sound ends, so ffmpeg finishes the stream by itself
        for _ in 0..30 {
            if matches!(self.child.try_wait(), Ok(Some(_))) { return }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn replay_wanted() -> bool {
    match text("replay", "always").as_str() { "always" => !SOFTWARE.load(Relaxed) || boost::running().is_some(), "game" => boost::running().is_some(), _ => false }
}
/// Keeps the recorder in the state the settings and buttons ask for, and restarts it if the screen mode changes.
pub fn supervise() {
    recover();
    let (mut engine, mut failures): (Option<Engine>, Vec<Instant>) = (None, vec![]);
    // The newest piece, turns of the loop without a new one and with one, and how often in a row the recorder stood still.
    let (mut seen, mut quiet, mut healthy, mut stalls) = (None, 0, 0, 0);
    let mut shape = None; // picture settings and size of what waits in memory
    loop {
        std::thread::sleep(Duration::from_millis(120));
        audio::want(audio::Want { sound: yes("sound", true), mic: yes("mic", false), volume: [num("vol_sound", 100).min(200), num("vol_mic", 100).min(200)], mic_id: text("mic_id", "") });
        let (recording, started, stopping, live) = with!(s => (s.recording.is_some(), !s.parts.is_empty(), s.stopping, s.live));
        if stopping { continue }
        let want = recording || replay_wanted();
        let c = config();
        // Turns are counted instead of time, because the clock runs on while the PC sleeps.
        let newest = with!(s => s.ring.back().map(|p| p.0));
        if engine.is_none() || newest != seen { quiet = 0 } else { quiet += 1 }
        if newest != seen && live { healthy += 1; if healthy > 100 { stalls = 0 } }
        seen = newest;
        if quiet > 80 && sys::locked() { quiet = 0 } // nothing to record there, the encoder is fine
        let stuck = quiet > 80;
        if stuck {
            (quiet, healthy, stalls) = (0, 0, stalls + 1);
            // No second chance for an encoder that already stood still another way.
            let known = |e: &Engine| STUCK.lock().unwrap().iter().any(|s| s.0 == e.way.0);
            if let Some(e) = engine.as_ref().filter(|e| (stalls > 1 || known(e)) && e.way.0 != "libopenh264") {
                STUCK.lock().unwrap().push(e.way);
                FOUND.lock().unwrap().clear();
                stalls = 0;
            }
        }
        let ended = stuck || engine.as_mut().is_some_and(|e| !matches!(e.child.try_wait(), Ok(None)));
        let mut changed = !(recording && started) && engine.as_ref().is_some_and(|e| e.config != c);
        if let Some(t) = engine.as_mut().and_then(|e| e.spare.as_mut()).filter(|t| t.elapsed() > Duration::from_secs(600)) {
            if !recording && boost::running().is_none() { *t = Instant::now(); changed |= normal_again(&c); }
        }
        if engine.is_some() && (!want || ended || changed) {
            engine.take().unwrap().end();
            // After a restart with the same picture the older seconds still fit in front of the new ones.
            with!(s => { s.live = false; if !want { s.ring.clear() } });
            if ended { failures.push(Instant::now()) }
        }
        // Most of ffmpeg's memory is only used while it starts: 127 MB become 30, and no picture is lost.
        if let Some(e) = engine.as_mut().filter(|e| live && e.fresh.is_some_and(|t| t.elapsed() > Duration::from_secs(10))) { e.fresh = None; sys::trim(e.child.id()) }
        if recording && !started && live && engine.is_some() { new_part(true) }
        failures.retain(|t| t.elapsed() < Duration::from_secs(20));
        if want && engine.is_none() {
            if failures.len() >= 4 {
                with!(s => { s.ring.clear(); s.error = Some(if program().exists() { "capture" } else { "missing" }) });
                if recording { stop() }
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            // The first search may find that the processor must do it. Then the last seconds wait for a game.
            if encoder(&c).is_some() && !recording && !replay_wanted() { continue }
            let now = Some((c.clone(), size(&c)));
            if shape != now { with!(s => s.ring.clear()); shape = now }
            if recording { new_part(false) }
            engine = Engine::start(c);
            match &engine { Some(_) => with!(s => if s.error == Some("capture") { s.error = None }), None => failures.push(Instant::now()) }
        }
        if recording && sys::free_space(&folder()) < 1 << 30 { with!(s => s.error = Some("disk")); stop() }
    }
}

/// `running` means the recorder is in the middle of its work. The last moment from memory goes first then, because the
/// video can only begin at one of the complete pictures that come once a second.
fn new_part(running: bool) {
    let p = folder().join(format!("~{}-{}.ts", sys::stamp(), with!(s => s.parts.len())));
    let mut f = File::create(&p).ok();
    with!(s => {
        if running { if let Some(f) = &mut f { for c in s.ring.iter().filter(|c| c.1 == s.run && c.0.elapsed() < Duration::from_millis(1200)) { let _ = f.write_all(&c.2); } } }
        if f.is_none() { s.error = Some("disk") } s.file = f; s.parts.push(p);
    });
}
pub fn start() {
    if with!(s => s.recording.is_some() || s.stopping) { return }
    // The supervisor opens the file as soon as the recorder runs with the right settings.
    with!(s => { s.parts.clear(); s.error = None; s.saved = None; s.recording = Some(Instant::now()); });
    notice::show(Kind::Live, "rec_on", "Recording started", "", &title());
}
pub fn stop() {
    if with!(s => { let r = s.recording.take(); s.stopping = r.is_some(); r }).is_none() { return }
    let name = title();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400)); // the encoder is a few frames behind
        let parts = with!(s => { s.file = None; s.saving += 1; s.stopping = false; std::mem::take(&mut s.parts) });
        report(finish(&parts, &name), "rec_off", "Recording saved", "");
    });
}
pub fn toggle() { if with!(s => s.recording.is_some()) { stop() } else { start() } }

fn title() -> String {
    boost::running().map_or("Slipstream".into(), |g| g.1).chars().filter(|c| !r#"<>:"/\|?*~"#.contains(*c)).collect::<String>().trim().to_string()
}
pub fn free_name(name: &str, ext: &str) -> PathBuf {
    let d = folder();
    (1..).map(|i| d.join(if i == 1 { format!("{name}.{ext}") } else { format!("{name} ({i}).{ext}") })).find(|p| !p.exists()).unwrap()
}
/// Turns raw parts into one mp4 without re-encoding. The parts are deleted only after that worked.
fn finish(parts: &[PathBuf], name: &str) -> bool {
    // A part this small holds no picture.
    let (parts, empty): (Vec<&PathBuf>, Vec<&PathBuf>) = parts.iter().partition(|p| fs::metadata(p).is_ok_and(|m| m.len() > 10_000));
    for p in empty { let _ = fs::remove_file(p); }
    let out = free_name(&format!("{name} {}", sys::stamp()), "mp4");
    let list = folder().join(format!("~{}.txt", std::process::id()));
    let lines: String = parts.iter().map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', r"'\''"))).collect();
    let mut c = ffmpeg();
    if let [one] = parts[..] { c.arg("-i").arg(one); } else {
        let _ = fs::write(&list, lines);
        c.args(["-f", "concat", "-safe", "0", "-i"]).arg(&list);
    }
    let ok = !parts.is_empty() && c.args(["-c", "copy", "-movflags", "+faststart"]).arg(&out).status().is_ok_and(|s| s.success());
    let _ = fs::remove_file(list);
    if ok { for p in parts { let _ = fs::remove_file(p); } } else { let _ = fs::remove_file(&out); }
    with!(s => {
        s.saving = s.saving.saturating_sub(1);
        if ok { s.saved = out.file_name().map(|n| n.to_string_lossy().into()) } else { s.error = Some("save") }
    });
    ok
}
fn report(ok: bool, key: &str, default: &str, n: &str) {
    if ok { notice::show(Kind::Good, key, default, n, &title()) } else { notice::show(Kind::Bad, "fail", "Couldn't save", "", &title()) }
}
/// Parts left by a crash or power cut become normal recordings at the next start.
fn recover() {
    for e in fs::read_dir(folder()).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if !(n.starts_with('~') && n.ends_with(".ts")) { continue }
        finish(&[e.path()], "Slipstream");
    }
    with!(s => { s.saved = None; s.error = None; });
}

/// Saves the last seconds. They wait in memory, so nothing is written to the disk until now.
pub fn clip() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) { return true } // a double press is one clip
        *last = Some(Instant::now());
    }
    let from = Duration::from_secs(seconds() as u64 + 1);
    // Shares the pieces instead of copying them, so saving needs no extra memory and the recorder never waits.
    let (data, age) = with!(s => {
        let v: Vec<_> = s.ring.iter().filter(|c| c.0.elapsed() <= from).cloned().collect();
        let age = v.first().map_or(0, |c| c.0.elapsed().as_secs());
        (v, age)
    });
    if data.iter().map(|c| c.2.len()).sum::<usize>() < 10_000 {
        with!(s => s.error = Some("empty"));
        notice::show(Kind::Bad, "empty", "Instant replay is off", "", "Slipstream");
        return false
    }
    // The clock starts again in every run of the recorder, so each one gets its own part.
    let (stamp, mut parts) = (sys::stamp(), vec![]);
    let ok = data.chunk_by(|a, b| a.1 == b.1).try_for_each(|run| {
        let part = folder().join(format!("~clip-{stamp}-{}.ts", parts.len()));
        parts.push(part.clone());
        File::create(&part).and_then(|mut f| run.iter().try_for_each(|c| f.write_all(&c.2)))
    });
    if ok.is_err() {
        for p in parts { let _ = fs::remove_file(p); }
        with!(s => s.error = Some("disk"));
        report(false, "", "", "");
        return false
    }
    drop(data);
    with!(s => { s.error = None; s.saving += 1; });
    let ok = finish(&parts, &title());
    report(ok, "clip", "Last {n} seconds saved", &age.min(seconds() as u64).to_string());
    ok
}
pub fn screenshot() -> bool {
    let out = free_name(&format!("{} {}", title(), sys::stamp()), "png");
    let c = Config { fps: 30, cursor: false, height: 0, ..config() };
    let ok = sources().any(|s| {
        let f = grab(&c, Route::Rgb, s).replace("[v]", ",format=rgb24[v]");
        ffmpeg().args(card_args(&c, s)).args(["-filter_complex", &f, "-map", "[v]", "-frames:v", "1"]).arg(&out).status().is_ok_and(|s| s.success())
    });
    with!(s => if ok { s.saved = out.file_name().map(|n| n.to_string_lossy().into()) } else { s.error = Some("capture") });
    report(ok, "shot", "Screenshot saved", "");
    ok
}

#[derive(Serialize)]
pub struct State { /// The processor does the work of the card.
    slow: bool, recording: Option<u64>, live: bool, replay: bool, seconds: u32, saving: bool, error: Option<&'static str>, saved: Option<String>, busy_keys: Vec<String>, folder: String, /// Seconds waiting in memory.
    held: u64 }
pub fn state() -> State {
    let (replay, folder) = (replay_wanted(), folder().to_string_lossy().into());
    with!(s => State { slow: SOFTWARE.load(Relaxed), recording: s.recording.map(|t| t.elapsed().as_secs()), live: s.live, replay, seconds: seconds(), saving: s.saving > 0,
        error: s.error.take(), saved: s.saved.take(), busy_keys: crate::hotkey::busy(), folder, held: s.ring.front().map_or(0, |c| c.0.elapsed().as_secs()).min(seconds() as u64) })
}
pub fn is_recording() -> bool { with!(s => s.recording.is_some()) }
/// Called when the app quits: closes a running recording properly instead of losing it.
pub fn shut_down() {
    if with!(s => s.recording.take()).is_none() { return }
    let parts = with!(s => { s.file = None; std::mem::take(&mut s.parts) });
    finish(&parts, &title());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_screen_has_a_card() {
        for s in sys::screens() { assert!(sys::screen_card(s.handle()).is_some()) }
        assert!(!sys::capture_frame() || sources().all(|s| s != Source::Windows));
    }
    #[test]
    fn card_choice_is_written_and_forgotten() {
        let read = || winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(profile::GPU).and_then(|k| k.get_value::<String, _>(program().as_os_str())).ok();
        use_screen_card();
        assert_eq!(read().as_deref(), Some("GpuPreference=1;"));
        forget_screen_card();
        assert_eq!(read(), None);
    }
    #[test]
    fn old_cards_get_a_smaller_picture() {
        let c = |height, fps| Config { fps, height, quality: "mid".into(), cursor: true, monitor: 0 };
        let heights = |own, screen| smaller(&c(own, 60), screen).iter().map(|c| c.height).collect::<Vec<_>>();
        assert!(heights(0, (1920, 1080)).is_empty());
        assert_eq!(heights(0, (3840, 2160)), [1440, 1080]);
        assert_eq!(heights(1440, (3840, 2160)), [1080]);
        assert!(heights(0, (5120, 1440)).iter().all(|h| 5120 * h / 1440 <= 4096));
        assert!(!heights(0, (7680, 1440)).is_empty());
        assert!(light(&c(0, 144), 1080) == c(720, 30) && light(&c(480, 24), 1080) == c(480, 24));
    }
}
