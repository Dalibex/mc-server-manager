//! What happens to the servers when the user closes the window.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use serde::Deserialize;
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewWindowBuilder, Window,
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use mcsm_core::{Closing, Manager as Servers};

const TRAY: &str = "background";

/// The app has no window, but it keeps servers open.
#[derive(Default)]
pub struct Background {
    is_active: AtomicBool,
    /// A double click on the icon asks twice for the window.
    opening: Mutex<()>,
}

impl Background {
    pub fn is_active(&self) -> bool {
        self.is_active.load(Ordering::SeqCst)
    }
}

/// The interface translates them.
#[derive(Deserialize)]
pub struct TrayTexts {
    tooltip: String,
    open: String,
    quit: String,
}

/// Closes the window, unless there are servers to decide about. It uses another thread because
/// the list of servers can be busy, and the window must not freeze.
pub fn ask_before_closing(window: Window) {
    thread::spawn(move || {
        let servers = window.state::<Servers>();
        if let Some(reason) = servers.needs_app() {
            let _ = window.emit("ask-before-closing", reason);
            return;
        }
        // Docker can still be saving a world, so the app ends after that
        let _ = window.hide();
        servers.close_children();
        exit_after_the_servers(window.app_handle().clone(), Duration::from_millis(100));
    });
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

/// Closes the window and leaves an icon next to the clock while a server is open.
#[tauri::command(async)]
pub fn keep_in_background(
    app: AppHandle,
    background: State<'_, Background>,
    texts: TrayTexts,
) -> Result<(), String> {
    // The user can press the button twice
    if background.is_active.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    if let Err(error) = add_tray(&app, &texts) {
        background.is_active.store(false, Ordering::SeqCst);
        return Err(error.to_string());
    }
    for window in app.webview_windows().into_values() {
        window.destroy().map_err(|e| e.to_string())?;
    }
    // Without servers or a window, the app has nothing to do
    thread::spawn(move || {
        while app.state::<Background>().is_active() {
            let wants_to_close = || app.state::<Background>().is_active();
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

fn add_tray(app: &AppHandle, texts: &TrayTexts) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app)
        .text("open", &texts.open)
        .text("quit", &texts.quit)
        .build()?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip(&texts.tooltip)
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
            app.remove_tray_by_id(TRAY);
        } else {
            // Without a window, the icon is the only way back
            background.is_active.store(true, Ordering::SeqCst);
        }
    });
}
