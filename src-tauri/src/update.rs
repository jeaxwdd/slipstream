//! Updates from jeaxtech.org. The site only names the newest version; the file itself is installed
//! only if it carries the signature made with the key that never leaves the developer's PC.
use crate::{boost, counter, rec};
use serde::Serialize;
use std::sync::{Mutex, atomic::{AtomicI32, Ordering::SeqCst}};
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

static FOUND: Mutex<Option<Update>> = Mutex::new(None);
/// -2 nothing running, -1 failed, 0 to 100 percent downloaded.
static STEP: AtomicI32 = AtomicI32::new(-2);

#[derive(Serialize)]
pub struct Offer { version: String, notes: String }
/// The newer version, if there is one. Err means the site did not answer.
pub async fn check(app: AppHandle) -> Result<Option<Offer>, String> {
    let updater = app.updater_builder().on_before_exit(|| { rec::shut_down(); counter::stop(); boost::off() }).build().map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let offer = found.as_ref().map(|u| Offer { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
    *FOUND.lock().unwrap() = found;
    Ok(offer)
}
pub fn step() -> i32 { STEP.load(SeqCst) }
/// Downloads, checks the signature and starts the installer, which closes this copy and opens the new one.
pub async fn install() {
    let Some(update) = FOUND.lock().unwrap().clone() else { return };
    if step() >= 0 { return }
    STEP.store(0, SeqCst);
    let mut have = 0;
    let done = update.download_and_install(|n, all| {
        have += n as u64;
        if let Some(all) = all.filter(|a| *a > 0) { STEP.store((have * 100 / all).min(100) as i32, SeqCst) }
    }, || STEP.store(100, SeqCst)).await;
    if done.is_err() { STEP.store(-1, SeqCst) }
}
