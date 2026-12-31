//! The new versions of the app: it looks for them on GitHub, downloads them and installs them.
//!
//! The installer replaces the app, so the app has to close. Its servers are its children, and they
//! would lose their console, so an update waits until none of them is open.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use mcsm_core::Manager as Servers;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, async_runtime::block_on};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::background::Background;

/// The app looks when it opens, and then once a day.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Without a connection, for example.
const AFTER_AN_ERROR: Duration = Duration::from_secs(60 * 60);
/// After this, the user is already doing something, and the app must not close by itself.
const JUST_OPENED: Duration = Duration::from_secs(60);

/// A version that is on this computer, and whose signature is good.
struct Ready {
    update: Update,
    file: Vec<u8>,
}

#[derive(Default)]
pub struct Updates {
    ready: Mutex<Option<Arc<Ready>>>,
    is_installing: AtomicBool,
}

impl Updates {
    fn ready(&self) -> Option<Arc<Ready>> {
        let ready = self.ready.lock();
        ready.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set(&self, app: &AppHandle, ready: Option<Ready>) {
        *self.ready.lock().unwrap_or_else(PoisonError::into_inner) = ready.map(Arc::new);
        tell_the_page(app);
    }

    /// The user does not want updates any more.
    pub fn forget(&self, app: &AppHandle) {
        if self.ready().is_some() {
            self.set(app, None);
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    current: String,
    /// The version that is ready.
    next: Option<String>,
    is_installing: bool,
}

#[tauri::command]
pub fn update_status(app: AppHandle, updates: State<'_, Updates>) -> UpdateStatus {
    UpdateStatus {
        current: app.package_info().version.to_string(),
        next: updates.ready().map(|ready| ready.update.version.clone()),
        is_installing: updates.is_installing.load(Ordering::SeqCst),
    }
}

/// It only returns with an error, because the app ends and opens again.
#[tauri::command(async)]
pub fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app)
}

fn tell_the_page(app: &AppHandle) {
    let _ = app.emit("update-changed", ());
}

pub fn watch(app: AppHandle) {
    // `pnpm tauri dev` has no installer to replace
    if tauri::is_dev() {
        return;
    }
    thread::spawn(move || {
        let opened = Instant::now();
        let mut last = None;
        loop {
            let settings = crate::load_settings(app.clone()).unwrap_or_default();
            if !settings.preferences.find_updates {
                // It looks at once if the user changes their mind
                last = None;
            } else if is_due(last, SystemTime::now()) {
                let result = look(&app);
                let pause = if result.is_ok() {
                    EVERY
                } else {
                    AFTER_AN_ERROR
                };
                last = Some((SystemTime::now(), pause));
                install_alone(&app, opened, settings.tried_update.as_deref());
            }
            thread::sleep(Duration::from_secs(60));
        }
    });
}

/// It uses the clock of the computer, because the other one can stop while the computer sleeps.
fn is_due(last: Option<(SystemTime, Duration)>, now: SystemTime) -> bool {
    last.is_none_or(|(time, pause)| {
        // Somebody has moved the clock back
        now.duration_since(time)
            .map_or(true, |passed| passed >= pause)
    })
}

/// Downloads a new version if there is one. The library checks its signature.
fn look(app: &AppHandle) -> tauri_plugin_updater::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(30);
    const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(10 * 60);
    let updater = app.updater_builder().timeout(PATIENCE).build()?;
    let Some(mut update) = block_on(updater.check())? else {
        return Ok(());
    };
    let updates = app.state::<Updates>();
    if updates
        .ready()
        .is_some_and(|ready| ready.update.version == update.version)
    {
        return Ok(());
    }
    update.timeout = Some(DOWNLOAD_PATIENCE);
    let file = block_on(update.download(|_, _| {}, || {}))?;
    updates.set(app, Some(Ready { update, file }));
    Ok(())
}

/// Installs a version that arrived right after the app opened, before the user does anything.
fn install_alone(app: &AppHandle, opened: Instant, tried: Option<&str>) {
    let Some(ready) = app.state::<Updates>().ready() else {
        return;
    };
    // On Linux, the system asks for the password
    if cfg!(windows)
        && is_good_moment(opened.elapsed(), tried, &ready.update.version)
        && !app.state::<Background>().needs_its_page()
    {
        // The page keeps the button, so the user can still do it
        let _ = install(app);
    }
}

/// If an installer fails, the old version opens again, and it must not try for ever.
fn is_good_moment(since_open: Duration, tried: Option<&str>, version: &str) -> bool {
    since_open < JUST_OPENED && tried != Some(version)
}

fn install(app: &AppHandle) -> Result<(), String> {
    /// The page says what happens before the window goes away.
    const TIME_TO_READ: Duration = Duration::from_millis(1500);
    let updates = app.state::<Updates>();
    let servers = app.state::<Servers>();
    let ready = updates.ready().ok_or("code:notFound")?;
    if app.state::<Background>().would_lose_something() || !servers.close_for_update() {
        return Err("code:busy".into());
    }
    updates.is_installing.store(true, Ordering::SeqCst);
    tell_the_page(app);
    let _ = crate::change_settings(app, |settings| {
        settings.tried_update = Some(ready.update.version.clone());
    });
    let _ = servers.save_usage();
    thread::sleep(TIME_TO_READ);
    // On Windows, the app ends here
    let result = ready.update.install(&ready.file);
    if result.is_ok() {
        app.restart();
    }
    servers.cancel_update();
    updates.is_installing.store(false, Ordering::SeqCst);
    tell_the_page(app);
    result.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_when_it_opens_and_then_once_a_day() {
        let now = SystemTime::now();
        assert!(is_due(None, now));
        let hour = Duration::from_secs(60 * 60);
        assert!(!is_due(Some((now - 23 * hour, EVERY)), now));
        assert!(is_due(Some((now - 24 * hour, EVERY)), now));
        assert!(is_due(Some((now - hour, AFTER_AN_ERROR)), now));
        // The clock was wrong the last time
        assert!(is_due(Some((now + 48 * hour, EVERY)), now));
    }

    #[test]
    fn installs_alone_only_right_after_it_opens_and_once() {
        let soon = Duration::from_secs(5);
        assert!(is_good_moment(soon, None, "0.3.0"));
        assert!(is_good_moment(soon, Some("0.2.1"), "0.3.0"));
        assert!(!is_good_moment(soon, Some("0.3.0"), "0.3.0"));
        assert!(!is_good_moment(JUST_OPENED, None, "0.3.0"));
    }
}
