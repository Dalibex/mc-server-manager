//! What happens to the servers when the user closes the window.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use serde::Deserialize;
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewWindowBuilder, Window,
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use mcsm_core::Closing;

use crate::{Shared, lock};

const TRAY: &str = "background";

/// The app has no window, but it keeps servers open.
#[derive(Default)]
pub struct Background(AtomicBool);

impl Background {
    pub fn is_active(&self) -> bool {
        self.0.load(Ordering::SeqCst)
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
        if lock(&window.state::<Shared>()).has_children() {
            let _ = window.emit("ask-before-closing", ());
        } else {
            let _ = window.destroy();
        }
    });
}

/// Saves and closes the servers of the app, and then closes the app. A new start cancels it.
#[tauri::command(async)]
pub fn stop_and_exit(app: AppHandle, manager: State<'_, Shared>) {
    lock(&manager).close_children();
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
    if background.0.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    if let Err(error) = add_tray(&app, &texts) {
        background.0.store(false, Ordering::SeqCst);
        return Err(error.to_string());
    }
    for window in app.webview_windows().into_values() {
        window.destroy().map_err(|e| e.to_string())?;
    }
    // Without servers or a window, the app has nothing to do
    thread::spawn(move || {
        while app.state::<Background>().is_active() {
            let manager = app.state::<Shared>();
            let mut manager = lock(&manager);
            // `open_window` also needs the lock, so the app cannot end under a new window
            if app.state::<Background>().is_active() && !manager.has_children() {
                manager.close_children();
                if manager.closing() == Closing::Done {
                    app.exit(0);
                    return;
                }
            }
            drop(manager);
            thread::sleep(Duration::from_secs(2));
        }
    });
    Ok(())
}

fn exit_after_the_servers(app: AppHandle, pause: Duration) {
    thread::spawn(move || {
        loop {
            let closing = lock(&app.state::<Shared>()).closing();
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
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
            return;
        }
        let Some(config) = app.config().app.windows.first() else {
            return;
        };
        let background = app.state::<Background>();
        let manager = app.state::<Shared>();
        let guard = lock(&manager);
        background.0.store(false, Ordering::SeqCst);
        drop(guard);
        let window = WebviewWindowBuilder::from_config(&app, config).and_then(|w| w.build());
        if window.is_ok() {
            app.remove_tray_by_id(TRAY);
        } else {
            // Without a window, the icon is the only way back
            background.0.store(true, Ordering::SeqCst);
        }
    });
}
