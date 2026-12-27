#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod update;
mod boost;
mod counter;
mod deals;
mod limit;
mod catalog;
mod clips;
mod files;
mod fps;
mod health;
mod hotkey;
mod net;
mod notice;
mod profile;
mod rec;
mod repair;
mod security;
mod steam;
mod store;
mod sys;
mod system;
mod tweaks;

use serde::Serialize;
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

#[derive(Serialize)]
struct Status { used: u64, total: u64, cpu: u64, cached: u64, boost: Option<boost::Boost>, running: Option<(u32, String)>, measuring: bool, recording: bool }

#[tauri::command(async)]
fn status() -> Status {
    static LAST: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let now = sys::cpu_times();
    let last = std::mem::replace(&mut *LAST.lock().unwrap(), now);
    let (idle, all) = (now.0 - last.0, (now.1 - last.1).max(1));
    let (used, total) = sys::memory();
    Status { used, total, cpu: 100 - (idle * 100 / all).min(100), cached: sys::cached(),
        boost: boost::current(), running: boost::running(), measuring: fps::busy(), recording: rec::is_recording() }
}

#[tauri::command(async)]
fn games() -> Vec<steam::Game> { steam::games() }

#[tauri::command(async)]
fn art(app: AppHandle, id: u32, kind: &str) -> Option<std::path::PathBuf> {
    let file = steam::art(id, kind)?;
    app.asset_protocol_scope().allow_file(&file).ok()?; // the page may read this one picture, not the folder
    Some(file)
}

#[tauri::command(async)]
fn files_start(fresh: bool) { files::start(fresh) }
#[tauri::command(async)]
fn files_state() -> files::State { files::state() }
#[tauri::command(async)]
fn files_find(query: &str, kind: &str) -> Vec<files::Hit> { files::find(query, kind) }
#[tauri::command(async)]
fn files_biggest() -> Vec<files::Hit> { files::biggest() }
#[tauri::command(async)]
fn open_path(path: &str, reveal: bool) -> bool { sys::open(path, reveal) }
#[tauri::command(async)]
fn ping() -> Option<u32> { sys::ping([1, 1, 1, 1]) }

#[tauri::command(async)]
fn play(id: u32) -> bool { profile::play(id) }
#[tauri::command(async)]
fn store_of(id: u32) -> Option<(&'static str, bool)> { profile::store_of(id) }

#[tauri::command(async)]
fn prefs_get() -> serde_json::Value { store::lock().prefs.clone() }
#[tauri::command(async)]
fn prefs_set(prefs: serde_json::Value) -> bool {
    let mut s = store::lock();
    let start = s.flag("start");
    s.prefs = prefs;
    s.save();
    let now = s.flag("start");
    drop(s);
    hotkey::reload();
    start == now || tweaks::set_autostart(now)
}
#[tauri::command(async)]
fn boost_set(on: bool) { if on { boost::on() } else { boost::off() } }
#[tauri::command(async)]
fn boost_step(id: &str) -> Option<u64> { boost::step(id) }
#[tauri::command(async)]
fn counter_allow() -> &'static str { counter::allow() }
#[tauri::command(async)]
fn counter_preview() { counter::preview() }
#[tauri::command(async)]
fn deals_load(lang: &str, fresh: bool) -> Option<deals::Page> { deals::load(lang, fresh) }
#[tauri::command(async)]
fn deals_open(url: &str) -> bool { deals::open(url) }
#[tauri::command(async)]
fn limit_start() { limit::start() }
#[tauri::command(async)]
fn limit_state() -> Option<limit::Limit> { limit::state() }
#[tauri::command(async)]
fn ram_apps() -> Vec<boost::App> { boost::apps(false) }
/// `deep` also empties the file cache and asks for administrator approval.
#[tauri::command(async)]
fn ram_clean(deep: bool) -> Option<u64> {
    if deep && sys::run_elevated("--elevated purge") != Some(0) { return None }
    Some(boost::trim())
}
#[tauri::command(async)]
fn open_apps() -> Vec<boost::App> { boost::apps(true) }
#[tauri::command(async)]
fn close_app(name: &str) { boost::close(name) }
#[tauri::command(async)]
fn tweaks_list() -> Vec<tweaks::View> { tweaks::list() }
#[tauri::command(async)]
fn tweaks_set(ids: Vec<String>, on: bool) -> bool { tweaks::set(&ids, on) }
#[tauri::command(async)]
fn tweaks_restore() -> bool { let windows = tweaks::restore_all(); net::dns_set("back") && windows }
#[tauri::command(async)]
fn startup_list() -> Vec<tweaks::Startup> { tweaks::startup_list() }
#[tauri::command(async)]
fn startup_set(name: &str, scope: &str, on: bool) -> bool { tweaks::startup_set(name, scope, on) }
#[tauri::command(async)]
fn cleanup(delete: bool) -> u64 { tweaks::cleanup(delete) }
#[tauri::command(async)]
fn game_info(id: u32) -> Option<profile::Info> { profile::info(id) }
#[tauri::command(async)]
fn game_apply(id: u32, opts: store::GameOpts) -> &'static str { profile::apply(id, opts) }
#[tauri::command(async)]
fn game_plan(id: u32) -> Vec<profile::Step> { profile::plan(id) }
#[tauri::command(async)]
fn game_tune(id: u32, steps: Vec<String>) -> &'static str { profile::tune(id, &steps) }
#[tauri::command(async)]
fn catalog_list() -> &'static [catalog::Entry] { catalog::all() }
#[tauri::command(async)]
fn rec_state() -> rec::State { rec::state() }
#[tauri::command(async)]
fn rec_toggle() { rec::toggle() }
#[tauri::command(async)]
fn rec_clip() -> bool { rec::clip() }
#[tauri::command(async)]
fn rec_shot() -> bool { rec::screenshot() }
#[tauri::command]
async fn update_check(app: AppHandle) -> Result<Option<update::Offer>, String> { update::check(app).await }
#[tauri::command]
async fn update_start() { update::install().await }
#[tauri::command(async)]
fn update_step() -> i32 { update::step() }
#[tauri::command(async)]
fn mics() -> Vec<(String, String)> { audio::mics() }
#[tauri::command(async)]
fn sound_try(on: bool) { audio::try_out(on) }
#[tauri::command(async)]
fn sound_levels() -> (f32, f32, u32) { audio::levels() }
#[tauri::command(async)]
fn screens() -> Vec<(u32, u32, u32)> { sys::screens().iter().map(|s| (s.width, s.height, s.best_hz)).collect() }
#[tauri::command(async)]
fn clips_list(app: AppHandle) -> Vec<clips::Clip> {
    let _ = app.asset_protocol_scope().allow_directory(rec::folder(), false); // the folder can change while the app runs
    clips::list()
}
/// The chosen folder, or None if nothing was chosen. An unusable folder comes back as an empty text.
#[tauri::command(async)]
fn rec_folder_pick() -> Option<String> {
    sys::pick_folder().map(|d| if rec::writable(std::path::Path::new(&d)) { d } else { String::new() })
}
#[tauri::command(async)]
fn security_check() -> Vec<security::Guard> { security::check() }
#[tauri::command(async)]
fn net_talkers() -> Vec<security::Talker> { security::talkers() }
#[tauri::command(async)]
fn drives() -> Option<Vec<system::Drive>> { system::drives() }
#[tauri::command(async)]
fn heat_run() { system::heat_run() }
#[tauri::command(async)]
fn heat_state() -> Vec<u64> { system::heat_state() }
#[tauri::command(async)]
fn game_sizes() -> Vec<steam::Size> { steam::sizes() }
/// Opens Steam's own removal question.
#[tauri::command(async)]
fn game_remove(id: u32) -> bool { sys::shell(&format!("steam://uninstall/{id}"), "", None) }
#[tauri::command(async)]
fn net_scan() -> Option<net::Report> { net::scan() }
#[tauri::command(async)]
fn dns_set(id: &str) -> bool { net::dns_set(id) }
#[tauri::command(async)]
fn repair_scan() -> Vec<repair::Offer> { repair::scan() }
#[tauri::command(async)]
fn repair_run(ids: Vec<String>, point: bool) -> bool { repair::run(&ids, point) }
#[tauri::command(async)]
fn repair_state() -> repair::State { repair::state() }
/// Opens one of a few fixed pages.
#[tauri::command(async)]
fn open_page(id: &str) -> bool {
    match id {
        "proxy" => sys::shell("ms-settings:network-proxy", "", None),
        "runtime" => sys::shell("https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist", "", None),
        "firewall" | "antivirus" => sys::shell("windowsdefender:", "", None),
        "mic" => sys::shell("ms-settings:privacy-microphone", "", None),
        "github" => sys::shell("https://github.com/jeaxwdd?tab=repositories", "", None),
        "site" => sys::shell("https://jeaxtech.org", "", None),
        "license" | "third" => std::env::current_exe().is_ok_and(|e| sys::shell("notepad.exe", &format!("\"{}\"", e.with_file_name(if id == "license" { "LICENSE.txt" } else { "THIRD-PARTY.txt" }).display()), None)),
        "rdp" => sys::shell("ms-settings:remotedesktop", "", None),
        "uac" => sys::shell("UserAccountControlSettings.exe", "", None),
        "hosts" => sys::shell("notepad.exe", &format!(r"{}\System32\drivers\etc\hosts", std::env::var("SystemRoot").unwrap_or_default()), None),
        _ => false,
    }
}
#[tauri::command(async)]
fn ram_trim(name: &str) { boost::trim_app(name) }
#[tauri::command(async)]
fn clip_meta(path: &str) -> Option<clips::Meta> { clips::meta(path) }
#[tauri::command(async)]
fn clip_thumb(path: &str, time: u64) -> Option<String> { clips::thumb(path, time) }
#[tauri::command(async)]
fn clip_strip(path: &str, seconds: f64) -> Vec<String> { clips::strip(path, seconds) }
#[tauri::command(async)]
fn clip_rename(path: &str, name: &str) -> bool { clips::rename(path, name) }
#[tauri::command(async)]
fn clip_delete(path: &str) -> bool { clips::delete(path) }
#[tauri::command(async)]
fn clip_export(edit: clips::Edit) -> Result<String, &'static str> { clips::export(edit) }
#[tauri::command(async)]
fn export_progress() -> u32 { clips::progress() }
#[tauri::command(async)]
fn export_cancel() { clips::cancel() }
#[tauri::command(async)]
fn system_report() -> system::Report { system::report() }
/// "try" lasts until a restart, "keep" stays, "undo" goes back.
#[tauri::command(async)]
fn refresh_rate(step: &str) -> bool {
    match step { "try" => sys::best_refresh(false), "keep" => sys::best_refresh(true), _ => { sys::saved_refresh(); true } }
}
#[tauri::command(async)]
fn shutdown_in(minutes: u32) -> bool { system::shutdown_in(minutes) }
#[tauri::command(async)]
fn health_scan() -> Option<Vec<health::Problem>> { health::scan() }
#[tauri::command(async)]
fn file_copies() -> Vec<files::Copies> { files::copies() }
#[tauri::command(async)]
fn notice_test() { notice::show(notice::Kind::Good, "clip", "Last {n} seconds saved", "30", "Slipstream") }
#[tauri::command(async)]
fn flush_dns() -> bool { system::flush_dns() }
#[tauri::command(async)]
fn restore_point() -> bool { sys::run_elevated("--elevated restore_point") == Some(0) }
#[tauri::command(async)]
fn game_reset(id: u32) -> &'static str { profile::reset(id) }
#[tauri::command(async)]
fn fps_test(id: u32) -> &'static str { fps::test(id) }
#[tauri::command(async)]
fn game_add() -> bool {
    let Some(p) = sys::pick_exe() else { return false };
    let mut s = store::lock();
    if !s.added.contains(&p) { s.added.push(p); s.save() }
    true
}

/// The page has drawn itself; showing the window only now avoids a white flash.
#[tauri::command]
fn ready(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// True once per run, so the opening plays at launch but not each time the tray icon is clicked.
#[tauri::command]
fn first_open() -> bool {
    static SEEN: AtomicBool = AtomicBool::new(false);
    !SEEN.swap(true, Ordering::Relaxed)
}

fn open_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let app = app.clone();
    // Building a window inside an event handler deadlocks on Windows, so use a thread.
    std::thread::spawn(move || {
        // Small laptop screens get a maximized window instead of one that runs off the edge.
        let small = app.primary_monitor().ok().flatten()
            .is_some_and(|m| m.size().height as f64 / m.scale_factor() < 900.0);
        let _ = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .title("Slipstream")
            // The first part is what Tauri sets itself. The last one keeps the page's memory smaller.
            .additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --js-flags=--optimize-for-size")
            .inner_size(1280.0, 840.0)
            .min_inner_size(960.0, 640.0)
            .maximized(small)
            .center()
            .decorations(false)
            .visible(false)
            .build();
    });
}

/// Asks the page to give memory back once the window has been in the background for a moment.
fn frugal(app: AppHandle, focused: bool) {
    let set = |app: &AppHandle, low: bool| if let Some(w) = app.get_webview_window("main") {
        let _ = w.with_webview(move |v| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::*;
            if let Ok(v) = v.controller().CoreWebView2().and_then(|c| windows_core::Interface::cast::<ICoreWebView2_19>(&c)) {
                let _ = v.SetMemoryUsageTargetLevel(if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL });
            }
        });
    };
    if focused { return set(&app, false) }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        let Some(w) = app.get_webview_window("main").filter(|w| !w.is_focused().unwrap_or(true)) else { return };
        set(&app, true);
        if w.is_minimized().unwrap_or(false) { sleep(&w) }
    });
}
/// The page of a minimized window stands still, so it needs hardly any memory while a game runs.
static ASLEEP: AtomicBool = AtomicBool::new(false);
fn sleep(w: &WebviewWindow) {
    let window = w.clone();
    let _ = w.with_webview(move |v| unsafe {
        use webview2_com::{Microsoft::Web::WebView2::Win32::*, TrySuspendCompletedHandler};
        if !window.is_minimized().unwrap_or(false) { return } // opened again in the meantime
        let c = v.controller();
        if let Ok(page) = c.CoreWebView2().and_then(|p| windows_core::Interface::cast::<ICoreWebView2_3>(&p)) {
            ASLEEP.store(true, Ordering::Relaxed);
            let _ = c.SetIsVisible(false);
            let mut browser = 0;
            let _ = page.BrowserProcessId(&mut browser);
            let _ = page.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(move |_, asleep| {
                if asleep && browser != 0 { std::thread::spawn(move || sys::trim_family(browser)); }
                Ok(())
            })));
        }
    });
}
fn wake(w: &WebviewWindow) {
    if ASLEEP.swap(false, Ordering::Relaxed) { let _ = w.with_webview(|v| unsafe { let _ = v.controller().SetIsVisible(true); }); }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--elevated") {
        std::process::exit(tweaks::elevated(&args[1..]));
    }
    let has = |x: &str| args.iter().any(|a| a == x);
    // Used by the uninstaller. "--goodbye" only removes what would keep acting without the app.
    if has("--goodbye") || has("--restore") {
        boost::restore();
        tweaks::set_autostart(false);
        rec::forget_screen_card();
        std::process::exit(if has("--restore") { let games = profile::reset_all(); let (windows, dns) = (tweaks::restore_all(), net::dns_set("back")); !(windows && games && dns) as i32 } else { 0 });
    }
    let (hidden, quit) = (has("--tray"), has("--quit"));
    if !quit && tauri::webview_version().is_err() {
        sys::tell("Slipstream, Windows'un WebView2 bileşenine ihtiyaç duyar ve bu bilgisayarda bulunamadı. Tamam'a basınca Microsoft'un indirme sayfası açılır. Kurduktan sonra Slipstream'i yeniden aç.",
            "Slipstream needs the WebView2 component of Windows, which is missing on this PC. Press OK to open Microsoft's download page. Start Slipstream again after installing it.");
        sys::shell("https://developer.microsoft.com/microsoft-edge/webview2/consumer/", "", None);
        std::process::exit(1);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| if args.iter().any(|a| a == "--quit") { app.exit(0) } else { open_window(app) }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![status, games, art, ready, first_open, files_start, files_state, files_find, files_biggest, open_path, ping, play, store_of, prefs_get, prefs_set, boost_set, boost_step, deals_load, deals_open, counter_allow, counter_preview, limit_start, limit_state,
            ram_apps, ram_clean, open_apps, close_app, tweaks_list, tweaks_set, tweaks_restore, startup_list, startup_set, cleanup,
            game_info, game_apply, game_tune, game_reset, fps_test, game_add, game_plan, catalog_list,
            rec_state, rec_toggle, rec_clip, rec_shot, screens, clips_list, clip_meta, clip_thumb, clip_strip, clip_rename, clip_delete,
            clip_export, export_progress, export_cancel, system_report, refresh_rate, shutdown_in, rec_folder_pick, security_check, net_talkers, ram_trim, drives, heat_run, heat_state, game_sizes, game_remove, net_scan, dns_set, repair_scan, repair_run, repair_state, open_page, health_scan, file_copies, notice_test, update_check, update_start, update_step, mics, sound_try, sound_levels, flush_dns, restore_point])
        .on_window_event(|w, e| if let WindowEvent::Focused(on) = e {
            if let Some(w) = w.app_handle().get_webview_window("main").filter(|_| *on) { wake(&w) }
            frugal(w.app_handle().clone(), *on);
        } else if let WindowEvent::Resized(_) = e {
            // A window can come back without getting the focus.
            if let Some(m) = w.app_handle().get_webview_window("main") { if m.is_minimized().unwrap_or(false) { frugal(w.app_handle().clone(), false) } else { wake(&m) } }
        } else if let WindowEvent::Destroyed = e {
            ASLEEP.store(false, Ordering::Relaxed);
            files::clear();
            // Hands back what the window needed. The small core keeps running in the tray.
            std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(3)); sys::trim(std::process::id()) });
        })
        .setup(move |app| {
            if quit { std::process::exit(0) } // no other copy was running
            boost::restore();
            // The program may have moved since the entry was written.
            if store::lock().flag("start") { tweaks::set_autostart(true); }
            std::thread::spawn(boost::watch);
            std::thread::spawn(counter::watch);
            std::thread::spawn(rec::supervise);
            std::thread::spawn(hotkey::run);
            let open = MenuItem::with_id(app, "open", "Slipstream", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Çıkış / Quit", true, None::<&str>)?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Slipstream")
                .menu(&Menu::with_items(app, &[&open, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| if e.id() == "quit" { app.exit(0) } else { open_window(app) })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        open_window(tray.app_handle());
                    }
                })
                .build(app)?;
            if !hidden { open_window(app.handle()) }
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            sys::tell(&format!("Slipstream açılamadı. Bilgisayarı yeniden başlatıp tekrar dene. Sürerse programı yeniden kur.\n\n{e}"),
                &format!("Slipstream couldn't start. Restart the PC and try again. If it keeps happening, reinstall the app.\n\n{e}"));
            std::process::exit(1)
        })
        .run(|_, e| {
            // Last window closed: its web engine is gone, the small core stays in the tray.
            match e {
                RunEvent::ExitRequested { code: None, api, .. } if store::lock().flag("tray") => api.prevent_exit(),
                RunEvent::Exit => { rec::shut_down(); counter::stop(); boost::off() }
                _ => {}
            }
        });
}
