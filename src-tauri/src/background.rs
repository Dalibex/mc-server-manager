//! What happens to the servers when the user closes the window.

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewWindowBuilder, Window, Wry,
    menu::{Menu, MenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use mcsm_core::{Closing, Manager as Servers, NeedsApp};

const TRAY: &str = "background";

/// The app has no window, but it keeps servers open or measures them.
#[derive(Default)]
pub struct Background {
    is_active: AtomicBool,
    /// The user wants the app in the hidden icons, also without servers.
    stays: AtomicBool,
    /// The icon says that a server of the app is open.
    shows_servers: AtomicBool,
    texts: Mutex<TrayTexts>,
    /// How many times the user has tried to close the window, and the last one that the page has
    /// noticed.
    questions: AtomicUsize,
    noticed: AtomicUsize,
    /// A double click on the icon asks twice for the window.
    opening: Mutex<()>,
}

impl Background {
    pub fn is_active(&self) -> bool {
        self.is_active.load(Ordering::SeqCst)
    }

    fn texts(&self) -> TrayTexts {
        let texts = self.texts.lock();
        texts.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Why Windows has to wait.
    #[cfg(windows)]
    pub fn shutdown_text(&self) -> String {
        self.texts().shutdown
    }
}

/// What the page asks before the window closes.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Question {
    /// The first time, the app says where it goes.
    Tray,
    #[serde(untagged)]
    Servers(NeedsApp),
}

/// The interface translates them when it opens, so that the app does not need it later.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayTexts {
    /// While a server of the app is open.
    server_is_on: String,
    open: String,
    stop_and_quit: String,
    quit: String,
    #[cfg_attr(not(windows), expect(dead_code, reason = "only Windows waits"))]
    shutdown: String,
}

impl Default for TrayTexts {
    fn default() -> Self {
        Self {
            server_is_on: "MC Server Manager".into(),
            open: "Open".into(),
            stop_and_quit: "Save and stop".into(),
            quit: "Close the app".into(),
            shutdown: "Saving the worlds of Minecraft. Wait a moment.".into(),
        }
    }
}

#[tauri::command(async)]
pub fn set_tray_texts(background: State<'_, Background>, texts: TrayTexts) {
    *background
        .texts
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = texts;
}

/// Closes the window, unless there are servers to decide about. It uses another thread because
/// the list of servers can be busy, and the window must not freeze.
pub fn ask_before_closing(window: Window) {
    thread::spawn(move || {
        let app = window.app_handle();
        let settings = crate::load_settings(app.clone()).unwrap_or_default();
        let stays = settings.preferences.stay_in_tray;
        if stays && !settings.knows_tray {
            return ask(&window, Question::Tray);
        }
        // Without the icon, the user decides as if the setting was off
        if stays && go_to_background(app, true).is_ok() {
            return;
        }
        let servers = window.state::<Servers>();
        if let Some(reason) = servers.needs_app() {
            return ask(&window, Question::Servers(reason));
        }
        // Docker can still be saving a world, so the app ends after that
        let _ = window.hide();
        servers.close_children();
        exit_after_the_servers(window.app_handle().clone(), Duration::from_millis(100));
    });
}

/// Asks in the page. If the page has failed, nobody can answer, and then the app goes to the hidden
/// icons: the servers stay open, and nothing is lost.
fn ask(window: &Window, question: Question) {
    const PATIENCE: Duration = Duration::from_secs(3);
    let background = window.state::<Background>();
    let this = background.questions.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = window.emit("ask-before-closing", question);
    thread::sleep(PATIENCE);
    if background.noticed.load(Ordering::SeqCst) < this {
        let _ = go_to_background(window.app_handle(), false);
    }
}

#[tauri::command]
pub fn closing_question_is_open(background: State<'_, Background>) {
    let last = background.questions.load(Ordering::SeqCst);
    background.noticed.store(last, Ordering::SeqCst);
}

/// Creates the automatic backups, also without a window.
pub fn watch_backups(app: AppHandle) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(60));
            app.state::<Servers>().back_up_on_time();
        }
    });
}

/// Measures the servers, also without a window, and keeps the result for the next time.
pub fn watch_usage(app: AppHandle) {
    const PAUSE: Duration = Duration::from_secs(5);
    /// Five minutes
    const SAVE_EVERY: u32 = 60;
    thread::spawn(move || {
        let servers = app.state::<Servers>();
        loop {
            for _ in 0..SAVE_EVERY {
                thread::sleep(PAUSE);
                servers.measure();
                refresh_tray(&app);
            }
            let _ = servers.save_usage();
        }
    });
}

/// Saves and closes the servers of the app, and then closes the app. A new start cancels it.
#[tauri::command(async)]
pub fn stop_and_exit(app: AppHandle, manager: State<'_, Servers>) {
    manager.close_children();
    exit_after_the_servers(app, Duration::from_millis(500));
}

/// Closes the window and leaves the icon. With `stays`, it goes on also without servers, and the
/// user has read where to find it.
#[tauri::command(async)]
pub fn keep_in_background(app: AppHandle, stays: bool) -> Result<(), String> {
    if stays {
        crate::change_settings(&app, |settings| settings.knows_tray = true)?;
    }
    go_to_background(&app, stays)
}

/// `stays` is for an app that goes on also when its servers close.
fn go_to_background(app: &AppHandle, stays: bool) -> Result<(), String> {
    let background = app.state::<Background>();
    // The user can press the button twice
    if background.is_active.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    if let Err(error) = add_tray(app) {
        background.is_active.store(false, Ordering::SeqCst);
        return Err(error.to_string());
    }
    background.stays.store(stays, Ordering::SeqCst);
    for window in app.webview_windows().into_values() {
        window.destroy().map_err(|e| e.to_string())?;
    }
    if stays {
        return Ok(());
    }
    // Without servers or a window, the app has nothing to do
    let app = app.clone();
    thread::spawn(move || {
        // The user can open the window, change the option and close it again in the meantime
        let wants_to_close = || {
            let background = app.state::<Background>();
            background.is_active() && !background.stays.load(Ordering::SeqCst)
        };
        while wants_to_close() {
            if app.state::<Servers>().close_if_empty(wants_to_close) {
                return app.exit(0);
            }
            thread::sleep(Duration::from_secs(2));
        }
    });
    Ok(())
}

fn exit_after_the_servers(app: AppHandle, pause: Duration) {
    thread::spawn(move || {
        loop {
            let closing = app.state::<Servers>().closing();
            match closing {
                Closing::Cancelled => return,
                Closing::Waiting => thread::sleep(pause),
                Closing::Done => return app.exit(0),
            }
        }
    });
}

fn has_servers(app: &AppHandle) -> bool {
    app.state::<Servers>().needs_app() == Some(NeedsApp::Servers)
}

/// What the icon says, and its menu.
fn tray_look(app: &AppHandle, has_servers: bool) -> tauri::Result<(String, Menu<Wry>)> {
    let background = app.state::<Background>();
    let texts = background.texts();
    let (tooltip, quit) = if has_servers {
        (texts.server_is_on, texts.stop_and_quit)
    } else {
        ("MC Server Manager".to_owned(), texts.quit)
    };
    let menu = MenuBuilder::new(app)
        .text("open", texts.open)
        .text("quit", quit)
        .build()?;
    background
        .shows_servers
        .store(has_servers, Ordering::SeqCst);
    Ok((tooltip, menu))
}

/// The last server can close while the app stays in the hidden icons.
fn refresh_tray(app: &AppHandle) {
    let background = app.state::<Background>();
    let Some(tray) = app.tray_by_id(TRAY) else {
        return;
    };
    let has_servers = has_servers(app);
    if has_servers == background.shows_servers.load(Ordering::SeqCst) {
        return;
    }
    if let Ok((tooltip, menu)) = tray_look(app, has_servers) {
        let _ = tray.set_tooltip(Some(tooltip));
        let _ = tray.set_menu(Some(menu));
    }
}

fn add_tray(app: &AppHandle) -> tauri::Result<()> {
    let (tooltip, menu) = tray_look(app, has_servers(app))?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open_window(app),
            "quit" => {
                let app = app.clone();
                // The list of servers can be busy
                thread::spawn(move || stop_and_exit(app.clone(), app.state()));
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                open_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Shows the window, or creates it again after `keep_in_background`.
pub fn open_window(app: &AppHandle) {
    let app = app.clone();
    // On Windows, creating a window inside an event blocks the app
    thread::spawn(move || {
        let background = app.state::<Background>();
        let servers = app.state::<Servers>();
        let _opening = background.opening.lock();
        if let Some(window) = app.get_webview_window("main") {
            servers.stay_open(|| {});
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            return;
        }
        let Some(config) = app.config().app.windows.first() else {
            return;
        };
        servers.stay_open(|| background.is_active.store(false, Ordering::SeqCst));
        let window = WebviewWindowBuilder::from_config(&app, config).and_then(|w| w.build());
        if window.is_ok() {
            // The new window has the color of the dark theme
            if let Ok(settings) = crate::load_settings(app.clone()) {
                crate::apply_theme(&app, settings.preferences.theme);
            }
            app.remove_tray_by_id(TRAY);
        } else {
            // Without a window, the icon is the only way back
            background.is_active.store(true, Ordering::SeqCst);
        }
    });
}
