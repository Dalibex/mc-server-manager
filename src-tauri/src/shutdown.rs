//! What happens to the servers when Windows shuts down or the user signs out.
//!
//! Windows asks every window first, and waits for the answer. This module answers when the servers
//! have saved their worlds. On Linux the system asks each process to end, and Java then lets the
//! game save.

use std::{
    ptr::{null, null_mut},
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use mcsm_core::{Manager as Servers, Shutdown};
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, COLOR_WINDOW, DEFAULT_GUI_FONT, DT_CENTER, DT_WORDBREAK, DrawTextW, EndPaint,
        GetStockObject, HBRUSH, PAINTSTRUCT, SelectObject,
    },
    System::{
        LibraryLoader::GetModuleHandleW,
        Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy},
        Threading::SetProcessShutdownParameters,
    },
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
        GetSystemMetrics, HWND_TOPMOST, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SM_CXSCREEN,
        SM_CYSCREEN, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow, WM_CLOSE,
        WM_ENDSESSION, WM_PAINT, WM_QUERYENDSESSION, WNDCLASSW, WS_BORDER, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP,
    },
};

use crate::background::Background;

static APP: OnceLock<AppHandle> = OnceLock::new();
/// The user has cancelled the shutdown while the app was waiting for the servers.
static IS_CANCELLED: AtomicBool = AtomicBool::new(false);
/// The shutdown that Windows has asked about. It has not said yet whether it goes on.
static ASKED: Mutex<Option<Shutdown>> = Mutex::new(None);

const CLASS: &str = "mcsm-shutdown";
/// Where the window waits. Windows does not let an app without a visible window ask for time, so
/// this one is always visible, with one pixel out of the screen.
const HIDDEN: (i32, i32, i32, i32) = (-32000, -32000, 1, 1);
const SHOWN: (i32, i32) = (460, 96);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Listens to Windows while the app is open, also without its window.
pub fn watch(app: AppHandle) {
    if APP.set(app).is_err() {
        return;
    }
    thread::spawn(|| {
        let (class, title) = (wide(CLASS), wide("MC Server Manager"));
        // SAFETY: the texts live until the thread ends, and only this thread uses the window
        unsafe {
            // Before the usual programs, so that the servers are still open
            SetProcessShutdownParameters(0x3ff, 0);
            let instance = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(answer),
                hInstance: instance,
                hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            });
            let (x, y, width, height) = HIDDEN;
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_BORDER,
                x,
                y,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                return;
            }
            ShowWindow(window, SW_SHOWNOACTIVATE);
            let mut message = MSG::default();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    });
}

extern "system" fn answer(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    match message {
        WM_QUERYENDSESSION => {
            save_everything(window);
            1
        }
        WM_ENDSESSION => {
            // The user cancelled it, or another program did
            if first == 0 {
                IS_CANCELLED.store(true, Ordering::SeqCst);
                if let Some(app) = APP.get() {
                    app.state::<Servers>().cancel_shutdown();
                }
                hide(window);
            } else {
                discard_new_server();
            }
            0
        }
        // Another program can ask every window to close. Without this one, Windows would not wait.
        WM_CLOSE => 0,
        WM_PAINT => {
            paint(window);
            0
        }
        // SAFETY: Windows gives these values to this function
        _ => unsafe { DefWindowProcW(window, message, first, second) },
    }
}

fn text() -> Vec<u16> {
    let text = APP
        .get()
        .map(|app| app.state::<Background>().shutdown_text());
    wide(&text.unwrap_or_default())
}

/// Returns when the worlds are on the disk. Nothing can start until Windows says whether it goes on
/// with the shutdown, which it always does after this answer. Meanwhile, Windows shows the reason, and the user can
/// decide not to wait.
fn save_everything(window: HWND) {
    let Some(app) = APP.get() else { return };
    let servers = app.state::<Servers>();
    IS_CANCELLED.store(false, Ordering::SeqCst);
    let mut shutdown = servers.begin_shutdown();
    if servers.is_ending(&mut shutdown) {
        wait_for_the_worlds(window, &servers, &mut shutdown);
    }
    // Windows can cancel it during the wait, so nobody may hold this one before
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(shutdown);
}

/// The computer turns off for sure, so the server that the app creates now has no time to arrive.
/// This gives it time to delete its folder. Before this moment, the user could still change their
/// mind.
fn discard_new_server() {
    /// Windows ends an app that needs 5 seconds.
    const PATIENCE: Duration = Duration::from_secs(4);
    let asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner).take();
    let (Some(app), Some(mut shutdown)) = (APP.get(), asked) else {
        return;
    };
    let servers = app.state::<Servers>();
    if !servers.cancel_creation() {
        return;
    }
    let start = Instant::now();
    while servers.is_ending(&mut shutdown) && start.elapsed() < PATIENCE {
        thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_the_worlds(window: HWND, servers: &Servers, shutdown: &mut Shutdown) {
    let reason = text();
    // SAFETY: `window` belongs to this thread, and the texts live longer than the calls
    unsafe {
        ShutdownBlockReasonCreate(window, reason.as_ptr());
        let (width, height) = SHOWN;
        let x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;
        SetWindowPos(window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE);
        while !IS_CANCELLED.load(Ordering::SeqCst) && servers.is_ending(shutdown) {
            let mut message = MSG::default();
            // Only to paint. Windows also gives here the answer of the user, if they cancel.
            while PeekMessageW(&mut message, window, WM_PAINT, WM_PAINT, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
            thread::sleep(Duration::from_millis(100));
        }
        ShutdownBlockReasonDestroy(window);
    }
    hide(window);
}

fn hide(window: HWND) {
    let (x, y, width, height) = HIDDEN;
    // SAFETY: `window` belongs to this thread
    unsafe { SetWindowPos(window, null_mut(), x, y, width, height, SWP_NOACTIVATE) };
}

fn paint(window: HWND) {
    let text = text();
    // SAFETY: `window` belongs to this thread, and `EndPaint` follows `BeginPaint`
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let context = BeginPaint(window, &mut paint);
        let mut area = RECT::default();
        GetClientRect(window, &mut area);
        area.top += 28;
        area.left += 16;
        area.right -= 16;
        SelectObject(context, GetStockObject(DEFAULT_GUI_FONT));
        DrawTextW(
            context,
            text.as_ptr(),
            -1,
            &mut area,
            DT_CENTER | DT_WORDBREAK,
        );
        EndPaint(window, &paint);
    }
}
