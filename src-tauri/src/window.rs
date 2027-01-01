//! The window of the app. It can close while the servers go on, and open again later.

use std::{thread, time::Duration};

use tauri::{AppHandle, Error, Manager, WebviewWindow, WebviewWindowBuilder};

/// The first window is there. Until then, a second start of the app would make another one, because
/// Tauri does not know the first one yet.
pub struct HasOpened;

/// Whether the page can use the graphics card. Every window of a run shares one browser and must
/// ask for the same, so a change of the user waits until the app opens again.
#[cfg(windows)]
pub struct Graphics {
    pub use_card: bool,
}

/// The first part is what Tauri gives on its own, and it is lost when there is something more.
#[cfg(windows)]
const WITHOUT_CARD: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu";

/// The browser of the last run can need a moment to end, and one with other arguments cannot use the
/// same folder meanwhile.
pub fn open_first(app: &AppHandle) -> tauri::Result<()> {
    const TRIES: u32 = 12;
    const PAUSE: Duration = Duration::from_millis(250);
    let mut opened = open(app);
    for _ in 1..TRIES {
        if opened.is_ok() {
            break;
        }
        thread::sleep(PAUSE);
        opened = open(app);
    }
    opened?;
    app.manage(HasOpened);
    Ok(())
}

pub fn open(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let windows = &app.config().app.windows;
    let config = windows.first().ok_or(Error::WindowNotFound)?;
    let window = WebviewWindowBuilder::from_config(app, config)?;
    #[cfg(windows)]
    let window = if app.state::<Graphics>().use_card {
        window
    } else {
        window.additional_browser_args(WITHOUT_CARD)
    };
    window.build()
}
