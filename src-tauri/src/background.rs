//! What happens to the servers when the user closes the window.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use mcsm_core::{Closing, Manager as Servers, NeedsApp, StartRequest, Status, WantedStart};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewWindowBuilder, Window,
    image::Image,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::tray::{self, Action, Entry, Losses, TrayTexts};

const TRAY: &str = "background";

/// The app has no window, but it keeps servers open or measures them.
#[derive(Default)]
pub struct Background {
    is_active: AtomicBool,
    /// The user wants the app in the hidden icons, also without servers.
    stays: AtomicBool,
    texts: Mutex<TrayTexts>,
    /// What the menu of the icon says, and whether it has servers of the app.
    shown: Mutex<Option<(Vec<Entry>, bool)>>,
    /// The menu has to look at the servers soon.
    is_wanted: AtomicBool,
    /// How the last save from the icon went, for each server, and when.
    saved: Mutex<HashMap<PathBuf, (bool, Instant)>>,
    /// The servers that could not start without the user, in turn.
    wanted_starts: Mutex<Vec<WantedStart>>,
    /// How many times the user has tried to close the window, and the last one that the page has
    /// noticed.
    questions: AtomicUsize,
    noticed: AtomicUsize,
    /// The window opens or closes. A double click on the icon asks twice for it.
    opening: Mutex<()>,
    /// The page has changes without saving. Then the window only hides, and the app asks before it
    /// ends.
    page_has_drafts: AtomicBool,
    /// The page shows an error or a question. The window only hides, but nothing is lost if the app
    /// ends.
    page_has_problem: AtomicBool,
    /// A server closes to start again, and only the page knows it. The window only hides, and the
    /// app must not end before.
    page_is_working: AtomicBool,
    /// It does so because a server starts or stops, and not only because the app creates one.
    page_is_restarting: AtomicBool,
    /// When the window closed for the last time. The user has seen what failed before.
    closed_at: Mutex<Option<Instant>>,
    /// It grows with each icon, because a slow look at the servers can end when there is a new one.
    icons: AtomicUsize,
}

impl Background {
    pub fn is_active(&self) -> bool {
        self.is_active.load(Ordering::SeqCst)
    }

    fn texts(&self) -> TrayTexts {
        let texts = self.texts.lock();
        texts.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether the window has to stay, although hidden.
    pub fn page_has_something(&self) -> bool {
        self.would_lose_something() || self.page_has_problem.load(Ordering::SeqCst)
    }

    /// Whether something would be lost with the app.
    pub fn would_lose_something(&self) -> bool {
        self.page_has_drafts.load(Ordering::SeqCst) || self.page_is_working.load(Ordering::SeqCst)
    }

    /// Whether the app must not close by itself now: nobody would see it, or the page is in use.
    pub fn needs_its_page(&self) -> bool {
        self.is_active() || self.page_has_something()
    }

    /// Whether an order of the user has failed since the window closed, so nobody has read the
    /// reason.
    fn has_unread_failure(&self, servers: &Servers) -> bool {
        let closed_at = *self
            .closed_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        closed_at.is_some_and(|moment| servers.has_failed_order_since(moment))
    }

    /// The window has to ask or to explain something about the start of a server.
    fn want_start(&self, wanted: WantedStart) {
        let list = self.wanted_starts.lock();
        let mut list = list.unwrap_or_else(PoisonError::into_inner);
        // The user only has to answer once for each server
        list.retain(|one| one.server != wanted.server);
        list.push(wanted);
    }

    fn next_wanted_start(&self) -> Option<WantedStart> {
        let list = self.wanted_starts.lock();
        let mut list = list.unwrap_or_else(PoisonError::into_inner);
        (!list.is_empty()).then(|| list.remove(0))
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
    /// The page has changes without saving.
    Unsaved,
    #[serde(untagged)]
    Servers(NeedsApp),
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
        if stays && go_to_background(app, true, Page::Works).is_ok() {
            return;
        }
        let servers = window.state::<Servers>();
        if let Some(reason) = servers.needs_app() {
            return ask(&window, Question::Servers(reason));
        }
        // A container is about to start again. The app ends after that, from the hidden icons.
        let background = window.state::<Background>();
        if background.page_is_working.load(Ordering::SeqCst)
            && go_to_background(app, false, Page::Works).is_ok()
        {
            return;
        }
        if background.page_has_drafts.load(Ordering::SeqCst) {
            return ask(&window, Question::Unsaved);
        }
        // A backup, a restore or Docker goes on. The app ends after that, and meanwhile the user can
        // see the icon.
        if servers.has_work() {
            if go_to_background(app, false, Page::Works).is_ok() {
                return;
            }
        } else {
            let _ = window.hide();
        }
        servers.close_children();
        exit_after_the_servers(window.app_handle().clone(), Duration::from_millis(100));
    });
}

/// Asks in the page. If the page has failed, nobody can answer, and then the app goes to the hidden
/// icons: the servers stay open, and nothing is lost.
fn ask(window: &Window, question: Question) {
    let app = window.app_handle();
    // The taskbar can also close a minimized window, and nobody would see the question
    let _ = window.unminimize();
    let _ = window.set_focus();
    if !page_answers(app, "ask-before-closing", Some(question)) {
        let _ = go_to_background(app, false, Page::HasFailed);
    }
}

/// Sends an event, and returns whether the page has noticed it.
fn page_answers(app: &AppHandle, event: &str, question: Option<Question>) -> bool {
    const PATIENCE: Duration = Duration::from_secs(3);
    let background = app.state::<Background>();
    let this = background.questions.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit(event, question);
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if background.noticed.load(Ordering::SeqCst) >= this {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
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

/// Measures the servers and does their tasks, also without a window, and keeps the result for the
/// next time. The players
/// come from the checks of the page, of `watch_backups` and of the tray.
pub fn watch_servers(app: AppHandle) {
    const PAUSE: Duration = Duration::from_secs(5);
    /// Five minutes
    const SAVE_EVERY: u32 = 60;
    thread::spawn(move || {
        let servers = app.state::<Servers>();
        loop {
            for _ in 0..SAVE_EVERY {
                thread::sleep(PAUSE);
                servers.measure();
                run_tasks(&app);
            }
            let _ = servers.save_usage();
            let _ = servers.save_play_hours();
            let _ = servers.save_task_log();
        }
    });
}

/// Does the tasks of the servers whose hour has come. If a server needs an answer to start again, the
/// window opens with the question, as after a start from the menu.
fn run_tasks(app: &AppHandle) {
    let background = app.state::<Background>();
    let texts = background.texts().chat();
    let stuck = app.state::<Servers>().run_tasks(SystemTime::now(), &texts);
    if stuck.is_empty() {
        return;
    }
    for wanted in stuck {
        background.want_start(wanted);
    }
    open_window(app);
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
    let saved = if stays {
        crate::change_settings(&app, |settings| settings.knows_tray = true)
    } else {
        Ok(())
    };
    go_to_background(&app, stays, Page::Works)?;
    if let Err(error) = saved {
        // The file of the settings is damaged, which is not a reason to stay in the window
        let texts = app.state::<Background>().texts();
        let text = format!("{}\n{}", texts.failed, texts.explain(&error));
        thread::spawn(move || ask_from_tray(&app, text, None));
    }
    Ok(())
}

/// The page says whether the window can close without losing something.
#[tauri::command(async)]
pub fn keep_page(
    app: AppHandle,
    background: State<'_, Background>,
    has_drafts: bool,
    has_problem: bool,
    is_working: bool,
    is_restarting: bool,
) {
    let _opening = background.opening.lock();
    // The window has closed while its page said this
    if app.webview_windows().is_empty() {
        return;
    }
    background
        .page_has_drafts
        .store(has_drafts, Ordering::SeqCst);
    background
        .page_has_problem
        .store(has_problem, Ordering::SeqCst);
    background
        .page_is_working
        .store(is_working, Ordering::SeqCst);
    background
        .page_is_restarting
        .store(is_restarting, Ordering::SeqCst);
    if !background.page_has_something() && background.is_active() {
        // It has ended while nobody could see it
        close_windows(&app);
    }
}

/// Returns when the windows are gone, because `destroy` only asks for it. Until then the app would
/// find them, and show one that is about to disappear. Call it with `opening`, and never from the
/// main thread, which is the one that closes them.
fn close_windows(app: &AppHandle) {
    const PATIENCE: Duration = Duration::from_secs(5);
    for window in app.webview_windows().into_values() {
        let _ = window.destroy();
    }
    let start = Instant::now();
    while !app.webview_windows().is_empty() && start.elapsed() < PATIENCE {
        thread::sleep(Duration::from_millis(10));
    }
}

#[derive(PartialEq)]
enum Page {
    Works,
    HasFailed,
}

/// `stays` is for an app that goes on also when its servers close.
fn go_to_background(app: &AppHandle, stays: bool, page: Page) -> Result<(), String> {
    let background = app.state::<Background>();
    let _opening = background.opening.lock();
    // The user can press the button twice
    if background.is_active() {
        return Ok(());
    }
    let closed_at = Instant::now();
    *background
        .closed_at
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(closed_at);
    background.stays.store(stays, Ordering::SeqCst);
    background.is_active.store(true, Ordering::SeqCst);
    if let Err(error) = add_tray(app) {
        background.is_active.store(false, Ordering::SeqCst);
        return Err(error.to_string());
    }
    // A page that does not answer would come back in the same state
    if page == Page::Works
        && background.page_has_something()
        && page_answers(app, "page-check", None)
    {
        for window in app.webview_windows().into_values() {
            window.hide().map_err(|e| e.to_string())?;
        }
    } else {
        background.page_has_drafts.store(false, Ordering::SeqCst);
        background.page_has_problem.store(false, Ordering::SeqCst);
        background.page_is_working.store(false, Ordering::SeqCst);
        background.page_is_restarting.store(false, Ordering::SeqCst);
        close_windows(app);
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
            background.is_active()
                && !background.stays.load(Ordering::SeqCst)
                && !background.would_lose_something()
        };
        let is_in_background = || {
            let background = app.state::<Background>();
            background.is_active() && !background.stays.load(Ordering::SeqCst)
        };
        while is_in_background() {
            let servers = app.state::<Servers>();
            match servers.close_if_empty(closed_at, wants_to_close) {
                Closing::Done => return app.exit(0),
                Closing::Failed => return show_window(app.clone()),
                Closing::Cancelled | Closing::Waiting => {}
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
                Closing::Cancelled => {
                    // The page must not promise that the app is about to end
                    let _ = app.emit("closing-cancelled", ());
                    return;
                }
                Closing::Waiting => thread::sleep(pause),
                Closing::Failed => {
                    let _ = app.emit("closing-cancelled", ());
                    return show_window(app.clone());
                }
                Closing::Done => return app.exit(0),
            }
        }
    });
}

fn has_servers(app: &AppHandle) -> bool {
    app.state::<Servers>().needs_app() == Some(NeedsApp::Servers)
}

/// Follows the servers while the icon is there. It looks more often while something changes.
pub fn watch_tray(app: AppHandle) {
    const PAUSE: Duration = Duration::from_secs(2);
    const QUIET_TURNS: u32 = 5;
    thread::spawn(move || {
        let background = app.state::<Background>();
        let mut turn = 0;
        loop {
            thread::sleep(PAUSE);
            turn += 1;
            // Docker can say no after the page has given its order and closed
            if background.is_active() && background.has_unread_failure(&app.state::<Servers>()) {
                show_window(app.clone());
                continue;
            }
            let is_wanted = background.is_wanted.swap(false, Ordering::SeqCst);
            if background.is_active() && (is_wanted || turn >= QUIET_TURNS) {
                turn = 0;
                refresh_tray(&app);
            }
        }
    });
}

/// What the menu shows now.
fn read_entries(app: &AppHandle) -> Vec<Entry> {
    let servers = app.state::<crate::Known>().list();
    let states = app.state::<Servers>().check(&servers);
    let background = app.state::<Background>();
    let is_changing = states.iter().any(|state| {
        state.work.is_some() || matches!(state.status, Status::Starting | Status::Stopping(_))
    });
    if is_changing {
        background.is_wanted.store(true, Ordering::SeqCst);
    }
    // It was true at that moment, and the world goes on
    const RECENT: Duration = Duration::from_secs(60);
    let mut saved = background
        .saved
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    saved.retain(|_, (_, time)| time.elapsed() < RECENT);
    let saved = saved
        .iter()
        .map(|(server, (is_good, _))| (server.clone(), *is_good))
        .collect();
    tray::entries(&servers, &states, &saved, &background.texts())
}

/// Windows can show the menu while it changes, so it only changes when it says something new.
fn refresh_tray(app: &AppHandle) {
    let background = app.state::<Background>();
    let icons = background.icons.load(Ordering::SeqCst);
    let now = (read_entries(app), has_servers(app));
    let Some(icon) = app.tray_by_id(TRAY) else {
        return;
    };
    let mut shown = background
        .shown
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // Another icon has come in the meantime, and it does not have this menu
    if background.icons.load(Ordering::SeqCst) != icons {
        background.is_wanted.store(true, Ordering::SeqCst);
        return;
    }
    if shown.as_ref() == Some(&now) {
        return;
    }
    let (entries, has_servers) = &now;
    let texts = background.texts();
    if let Ok(menu) = tray::menu(app, entries, &texts, *has_servers) {
        let _ = icon.set_menu(Some(menu));
        let _ = icon.set_tooltip(Some(tooltip(&texts, *has_servers)));
        let _ = icon.set_icon(tray_icon(app, entries));
        *shown = Some(now);
    }
}

fn tooltip(texts: &TrayTexts, has_servers: bool) -> &str {
    if has_servers {
        &texts.server_is_on
    } else {
        "MC Server Manager"
    }
}

/// The icon of the app, with the color of the servers that are not stopped.
fn tray_icon(app: &AppHandle, entries: &[Entry]) -> Option<Image<'static>> {
    Some(tray::icon(
        app.default_window_icon()?,
        tray::main_light(entries),
    ))
}

fn add_tray(app: &AppHandle) -> tauri::Result<()> {
    let background = app.state::<Background>();
    let texts = background.texts();
    let has_servers = has_servers(app);
    // The states can take some seconds, and the window must close now. They come right after.
    let menu = tray::menu(app, &[], &texts, has_servers)?;
    background.icons.fetch_add(1, Ordering::SeqCst);
    *background
        .shown
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    background.is_wanted.store(true, Ordering::SeqCst);
    let mut icon = TrayIconBuilder::with_id(TRAY)
        .tooltip(tooltip(&texts, has_servers))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|icon, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => open_window(icon.app_handle()),
            // The user is about to open the menu
            TrayIconEvent::Enter { .. } => {
                let background = icon.app_handle().state::<Background>();
                background.is_wanted.store(true, Ordering::SeqCst);
            }
            _ => {}
        });
    if let Some(picture) = tray_icon(app, &[]) {
        icon = icon.icon(picture);
    }
    icon.build(app)?;
    Ok(())
}

/// The user has pressed an entry of the menu. The app listens once, because Tauri keeps what each
/// icon adds, also after the icon has gone, and then every press would count twice.
pub fn press(app: &AppHandle, id: &str) {
    let (app, id) = (app.clone(), id.to_owned());
    // The servers can be busy, and the questions wait for the user
    thread::spawn(move || match id.as_str() {
        "open" => open_window(&app),
        "quit" => quit(&app),
        _ => {
            if let Some((action, server)) = Action::of(&id) {
                run_action(&app, action, &server);
            }
        }
    });
}

/// A question or an error of the icon, which has no window. It returns whether the user agrees.
fn ask_from_tray(app: &AppHandle, text: String, agree: Option<String>) -> bool {
    let texts = app.state::<Background>().texts();
    let message = app.dialog().message(text).title("MC Server Manager");
    match agree {
        Some(agree) => message
            .kind(MessageDialogKind::Info)
            .buttons(MessageDialogButtons::OkCancelCustom(agree, texts.cancel))
            .blocking_show(),
        None => message.kind(MessageDialogKind::Warning).blocking_show(),
    }
}

fn quit(app: &AppHandle) {
    let background = app.state::<Background>();
    let texts = background.texts();
    let has_servers = has_servers(app);
    // The page is only hidden, and what it has would be lost
    let question = texts.quit_question(Losses {
        has_servers,
        is_creating: app.state::<Servers>().is_creating(),
        is_restarting: background.page_is_restarting.load(Ordering::SeqCst),
        has_drafts: background.page_has_drafts.load(Ordering::SeqCst),
    });
    let agree = if has_servers {
        texts.stop_and_quit
    } else {
        texts.quit
    };
    if question.is_some_and(|question| !ask_from_tray(app, question, Some(agree))) {
        return;
    }
    {
        let _opening = background.opening.lock();
        // A page that is only hidden could start a server again. If the user has opened the window
        // to look before the answer, it stays, because there is no icon.
        if background.is_active() {
            close_windows(app);
        }
    }
    stop_and_exit(app.clone(), app.state());
}

fn run_action(app: &AppHandle, action: Action, path: &Path) {
    let background = app.state::<Background>();
    let texts = background.texts();
    let Ok(server) = app.state::<crate::Known>().get(path) else {
        return;
    };
    let remember = |is_good: Option<bool>| {
        let mut saved = background
            .saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match is_good {
            Some(is_good) => saved.insert(server.path.clone(), (is_good, Instant::now())),
            None => saved.remove(&server.path),
        };
    };
    let servers = app.state::<Servers>();
    remember(None);
    let result = match action {
        Action::Start => {
            let all = app.state::<crate::Known>().list();
            match servers.start(&server, &all, &StartRequest::default()) {
                Ok(None) => Ok(()),
                Err(error) => Err(texts.explain(&crate::explain(error))),
                // The window has the question and its answers
                Ok(Some(_)) => {
                    background.want_start(WantedStart {
                        server: server.path.clone(),
                        request: StartRequest::default(),
                    });
                    open_window(app);
                    return;
                }
            }
        }
        Action::Save => {
            let result = servers.save_world(&server);
            remember(Some(result.is_ok()));
            result.map_err(|error| texts.explain_work(&error))
        }
        Action::BackUp => servers
            .back_up(&server, false)
            .map_err(|error| texts.explain_work(&error)),
        Action::Stop => {
            let question = texts.ask_stop.replace("{name}", &server.name);
            if !ask_from_tray(app, question, Some(texts.stop.clone())) {
                return;
            }
            servers
                .stop(&server)
                .map_err(|error| texts.explain(&crate::explain(error)))
        }
    };
    background.is_wanted.store(true, Ordering::SeqCst);
    if let Err(error) = result {
        let text = format!("{}: {}\n{error}", server.name, texts.failed);
        ask_from_tray(app, text, None);
    }
}

/// The next server that the user wanted to start from the icon, or that a task has stopped, and that
/// needs an answer in the window.
#[tauri::command]
pub fn take_wanted_start(background: State<'_, Background>) -> Option<WantedStart> {
    background.next_wanted_start()
}

/// Shows the window, or creates it again after `keep_in_background`.
pub fn open_window(app: &AppHandle) {
    let app = app.clone();
    // On Windows, creating a window inside an event blocks the app
    thread::spawn(move || show_window(app));
}

/// The page has a question or an error, and nobody can see it. It returns when the window is open.
#[tauri::command(async)]
pub fn show_window(app: AppHandle) {
    {
        let background = app.state::<Background>();
        let servers = app.state::<Servers>();
        let _opening = background.opening.lock();
        if let Some(window) = app.get_webview_window("main") {
            servers.stay_open(|| background.is_active.store(false, Ordering::SeqCst));
            app.remove_tray_by_id(TRAY);
            // The page also looks for it when it opens
            let _ = window.emit("start-wanted", ());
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_asks_about_each_server_in_turn_and_once() {
        let background = Background::default();
        let want = |server: &str, port| {
            background.want_start(WantedStart {
                server: server.into(),
                request: StartRequest {
                    port,
                    ..Default::default()
                },
            });
        };
        want("one", None);
        want("two", None);
        want("three", None);
        // It has failed again, now with another port
        want("one", Some(25570));
        let next = || {
            let wanted = background.next_wanted_start()?;
            Some((wanted.server, wanted.request.port))
        };
        assert_eq!(next(), Some(("two".into(), None)));
        assert_eq!(next(), Some(("three".into(), None)));
        assert_eq!(next(), Some(("one".into(), Some(25570))));
        assert_eq!(next(), None);
    }
}
