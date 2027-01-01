//! The new versions of the app: it looks for them on GitHub, downloads them and installs them.
//!
//! The installer replaces the app, so the app has to close. Its servers are its children, and they
//! would lose their console, so an update waits until none of them is open.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use mcsm_core::Manager as Servers;
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, State,
    async_runtime::block_on,
    utils::{config::BundleType, platform::bundle_type},
};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{background::Background, settings::Settings};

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

/// What the app knows about a new version. `T` is the version that is ready.
struct Found<T> {
    ready: Option<Arc<T>>,
    /// Why the last one could not be installed.
    failure: Option<String>,
    /// When the app looked, and how long it waits until the next time.
    last: Option<(SystemTime, Duration)>,
    /// How many times the user has changed the option. A download can take minutes, and it is of no
    /// use if they change it in the meantime.
    changes: usize,
}

impl<T> Default for Found<T> {
    fn default() -> Self {
        Self {
            ready: None,
            failure: None,
            last: None,
            changes: 0,
        }
    }
}

impl<T> Found<T> {
    /// It uses the clock of the computer, because the other one can stop while the computer sleeps.
    fn is_time(&self, now: SystemTime) -> bool {
        self.last.is_none_or(|(time, pause)| {
            // Somebody has moved the clock back
            now.duration_since(time)
                .map_or(true, |passed| passed >= pause)
        })
    }

    /// Keeps what a look has found. `changes` is from before it.
    fn arrive(&mut self, changes: usize, ready: Option<Arc<T>>, now: SystemTime, pause: Duration) {
        if self.changes == changes {
            let is_same = match (&self.ready, &ready) {
                (Some(before), Some(now)) => Arc::ptr_eq(before, now),
                _ => false,
            };
            // The error was about the version of before
            if !is_same {
                self.failure = None;
            }
            self.ready = ready;
            self.last = Some((now, pause));
        }
    }

    /// The user turned the option on or off, so the app has to look again or to forget.
    fn change(&mut self) {
        *self = Self {
            changes: self.changes + 1,
            ..Self::default()
        };
    }
}

#[derive(Default)]
pub struct Updates {
    found: Mutex<Found<Ready>>,
    is_installing: AtomicBool,
}

impl Updates {
    fn found(&self) -> MutexGuard<'_, Found<Ready>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The app is about to end, and the installer opens it again.
    pub fn is_installing(&self) -> bool {
        self.is_installing.load(Ordering::SeqCst)
    }

    /// The user has turned the option on or off.
    pub fn change(&self, app: &AppHandle) {
        self.found().change();
        tell_the_page(app);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    current: String,
    /// The version that is ready.
    next: Option<String>,
    is_installing: bool,
    failure: Option<String>,
}

#[tauri::command]
pub fn update_status(app: AppHandle, updates: State<'_, Updates>) -> UpdateStatus {
    let found = updates.found();
    UpdateStatus {
        current: app.package_info().version.to_string(),
        next: found
            .ready
            .as_ref()
            .map(|ready| ready.update.version.clone()),
        is_installing: updates.is_installing(),
        failure: found.failure.clone(),
    }
}

/// It only returns with an error, because the app ends and opens again.
#[tauri::command(async)]
pub fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app, Who::User)
}

fn tell_the_page(app: &AppHandle) {
    let _ = app.emit("update-changed", ());
}

pub fn watch(app: AppHandle) {
    // An app that our installers did not put here, such as the one of a contributor, is not ours to
    // replace
    let is_ours = matches!(bundle_type(), Some(BundleType::Nsis | BundleType::Deb));
    if tauri::is_dev() || !is_ours {
        return;
    }
    thread::spawn(move || {
        let opened = Instant::now();
        loop {
            // Without the settings, nobody knows whether the user wants it
            if let Ok(settings) = crate::load_settings(app.clone())
                && settings.preferences.find_updates
                && app.state::<Updates>().found().is_time(SystemTime::now())
            {
                look(&app);
                if may_install_alone(&app, opened) {
                    // The page says what went wrong, and its button tries again
                    let _ = install(&app, Who::App);
                }
            }
            thread::sleep(Duration::from_secs(60));
        }
    });
}

/// Downloads a new version if there is one.
fn look(app: &AppHandle) {
    let updates = app.state::<Updates>();
    let (changes, before) = {
        let found = updates.found();
        (found.changes, found.ready.clone())
    };
    let (ready, pause) = match download(app, before.as_deref()) {
        Ok(Answer::New(ready)) => (Some(ready), EVERY),
        Ok(Answer::Same) => (before, EVERY),
        // A release can also disappear, because it was bad
        Ok(Answer::Nothing) => (None, EVERY),
        Err(_) => (before, AFTER_AN_ERROR),
    };
    updates
        .found()
        .arrive(changes, ready, SystemTime::now(), pause);
    tell_the_page(app);
}

enum Answer {
    Nothing,
    /// The one that is ready.
    Same,
    New(Arc<Ready>),
}

/// The library checks the signature of the file.
fn download(app: &AppHandle, before: Option<&Ready>) -> tauri_plugin_updater::Result<Answer> {
    const PATIENCE: Duration = Duration::from_secs(30);
    const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(10 * 60);
    let updater = app
        .updater_builder()
        .timeout(PATIENCE)
        // The usual one hides the window and lets another copy of the app open. If the installer
        // cannot begin, this app has to go on as it was.
        .on_before_exit(|| {})
        .build()?;
    let Some(mut update) = block_on(updater.check())? else {
        return Ok(Answer::Nothing);
    };
    if before.is_some_and(|ready| ready.update.version == update.version) {
        return Ok(Answer::Same);
    }
    update.timeout = Some(DOWNLOAD_PATIENCE);
    let file = block_on(update.download(|_, _| {}, || {}))?;
    Ok(Answer::New(Arc::new(Ready { update, file })))
}

/// Whether to install a version that arrived right after the app opened, before the user does
/// anything.
fn may_install_alone(app: &AppHandle, opened: Instant) -> bool {
    let ready = app.state::<Updates>().found().ready.clone();
    // The user can have changed the settings during the download
    let (Some(ready), Ok(settings)) = (ready, crate::load_settings(app.clone())) else {
        return false;
    };
    // On Linux, the system asks for the password
    cfg!(windows)
        && is_good_moment(opened.elapsed(), &settings, &ready.update.version)
        && !app.state::<Background>().needs_its_page()
}

/// If an installer fails, the old version stays, and it must not try for ever.
fn is_good_moment(since_open: Duration, settings: &Settings, version: &str) -> bool {
    since_open < JUST_OPENED
        && settings.preferences.find_updates
        && settings.tried_update.as_deref() != Some(version)
}

#[derive(PartialEq)]
enum Who {
    User,
    App,
}

fn install(app: &AppHandle, who: Who) -> Result<(), String> {
    let updates = app.state::<Updates>();
    let servers = app.state::<Servers>();
    let ready = updates.found().ready.clone().ok_or("code:notFound")?;
    if app.state::<Background>().would_lose_something() || !servers.close_for_update() {
        return Err("code:busy".into());
    }
    updates.found().failure = None;
    updates.is_installing.store(true, Ordering::SeqCst);
    tell_the_page(app);
    // On Windows, the app ends here if all goes well
    let result = replace_app(app, &ready, who);
    if result.is_ok() {
        app.restart();
    }
    servers.cancel_update();
    updates.found().failure = result.as_ref().err().cloned();
    updates.is_installing.store(false, Ordering::SeqCst);
    tell_the_page(app);
    result
}

fn replace_app(app: &AppHandle, ready: &Ready, who: Who) -> Result<(), String> {
    /// The page says what happens before the window goes away.
    const TIME_TO_READ: Duration = Duration::from_millis(1500);
    let servers = app.state::<Servers>();
    let _ = servers.save_usage();
    let _ = servers.save_play_hours();
    let _ = servers.save_task_log();
    thread::sleep(TIME_TO_READ);
    if !servers.can_still_update() {
        return Err("code:busy".into());
    }
    let saved = crate::change_settings(app, |settings| {
        settings.tried_update = Some(ready.update.version.clone());
    });
    // Without that, it could try again each time that it opens
    if who == Who::App {
        saved?;
    }
    run_installer(app, ready)
}

#[cfg(not(target_os = "linux"))]
fn run_installer(_: &AppHandle, ready: &Ready) -> Result<(), String> {
    ready
        .update
        .install(&ready.file)
        .map_err(|error| error.to_string())
}

/// The library looks for the password in several ways. If the user says no to the first one, it asks
/// again, and at the end in the terminal that opened the app, where nobody looks. This asks once.
#[cfg(target_os = "linux")]
fn run_installer(app: &AppHandle, ready: &Ready) -> Result<(), String> {
    let folder = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    let file = folder.join("update.deb");
    let result = std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&file, &ready.file))
        .map_err(crate::explain)
        .and_then(|()| install_package("pkexec".as_ref(), &file));
    let _ = std::fs::remove_file(&file);
    result
}

/// `pkexec` opens the window of the system for the password.
#[cfg(target_os = "linux")]
fn install_package(pkexec: &std::path::Path, file: &std::path::Path) -> Result<(), String> {
    use std::process::{Command, Stdio};

    let refused = || "code:noPermission".to_owned();
    let answer = Command::new(pkexec)
        .args(["dpkg", "--install"])
        .arg(file)
        .stdin(Stdio::null())
        .output();
    let answer = match answer {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(refused()),
        answer => answer.map_err(crate::explain)?,
    };
    match answer.status.code() {
        Some(0) => Ok(()),
        // The user closed the window, or may not do it
        Some(126 | 127) => Err(refused()),
        _ => Err(String::from_utf8_lossy(&answer.stderr).trim().to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Preferences;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    fn found(last: Option<(SystemTime, Duration)>) -> Found<&'static str> {
        Found {
            last,
            ..Found::default()
        }
    }

    #[test]
    fn looks_when_it_opens_and_then_once_a_day() {
        let now = SystemTime::now();
        assert!(found(None).is_time(now));
        assert!(!found(Some((now - 23 * HOUR, EVERY))).is_time(now));
        assert!(found(Some((now - 24 * HOUR, EVERY))).is_time(now));
        assert!(found(Some((now - HOUR, AFTER_AN_ERROR))).is_time(now));
        // The clock was wrong the last time
        assert!(found(Some((now + 48 * HOUR, EVERY))).is_time(now));
    }

    #[test]
    fn a_download_is_of_no_use_after_the_user_changes_the_option() {
        let now = SystemTime::now();
        let mut found = found(None);
        let changes = found.changes;
        // The user turns it off while the file arrives
        found.change();
        found.arrive(changes, Some(Arc::new("0.3.0")), now, EVERY);
        assert_eq!(found.ready, None);
        // When they turn it on again, the app looks at once
        assert!(found.is_time(now));

        found.arrive(found.changes, Some(Arc::new("0.3.0")), now, EVERY);
        assert_eq!(found.ready.as_deref(), Some(&"0.3.0"));
        assert!(!found.is_time(now));
        found.change();
        assert_eq!(found.ready, None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn asks_once_for_the_password_and_says_why_it_failed() {
        use std::{fs, os::unix::fs::PermissionsExt, path::Path};

        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("pkexec");
        let run = |script: &str| {
            fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            install_package(&program, Path::new("/tmp/the update.deb"))
        };
        assert_eq!(
            run(r#"[ "$1 $2 $3" = "dpkg --install /tmp/the update.deb" ]"#),
            Ok(())
        );
        let refused = Err("code:noPermission".to_owned());
        assert_eq!(run("exit 126"), refused);
        assert_eq!(run("exit 127"), refused);
        // It cannot read from the terminal, so it does not wait for ever
        assert_eq!(run("read answer || exit 126"), refused);
        assert_eq!(run("echo broken >&2; exit 1"), Err("broken".to_owned()));
        let missing = install_package(Path::new("/missing/pkexec"), Path::new("file"));
        assert_eq!(missing, refused);
    }

    #[test]
    fn an_error_goes_away_with_its_version() {
        let now = SystemTime::now();
        let mut found = found(None);
        let first = Arc::new("0.4.0");
        found.arrive(0, Some(first.clone()), now, EVERY);
        found.failure = Some("blocked".into());
        // The app looks again, and it is still the last one
        found.arrive(0, Some(first), now, EVERY);
        assert!(found.failure.is_some());
        found.arrive(0, Some(Arc::new("0.4.1")), now, EVERY);
        assert_eq!(found.failure, None);
    }

    #[test]
    fn installs_alone_only_right_after_it_opens_and_once() {
        let settings = |tried: Option<&str>, find_updates| Settings {
            tried_update: tried.map(Into::into),
            preferences: Preferences {
                find_updates,
                ..Preferences::default()
            },
            ..Settings::default()
        };
        let soon = Duration::from_secs(5);
        assert!(is_good_moment(soon, &settings(None, true), "0.3.0"));
        assert!(is_good_moment(
            soon,
            &settings(Some("0.2.1"), true),
            "0.3.0"
        ));
        assert!(!is_good_moment(
            soon,
            &settings(Some("0.3.0"), true),
            "0.3.0"
        ));
        assert!(!is_good_moment(JUST_OPENED, &settings(None, true), "0.3.0"));
        assert!(!is_good_moment(soon, &settings(None, false), "0.3.0"));
    }
}
