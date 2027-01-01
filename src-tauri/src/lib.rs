mod background;
mod settings;
#[cfg(windows)]
mod shutdown;
mod tray;
mod updates;
mod window;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use background::Background;
use mcsm_core::{
    Arrived, Backup, ComposeOptions, ConsoleLines, CrashReport, CreateError, DockerUsage,
    GameStone, GameVersions, IconPlace, Invitation, KnownPlayer, LaunchChanges, LaunchOptions,
    Link, Manager, NeedsApp, NewServer, Offer, Outside, Place, PlayHour, PlayerLists, PlayerTime,
    PortUser, Proposal, Release, Removal, Server, ServerState, ServerTasks, Skins, StartAgain,
    StartProblem, StartRequest, Task, UsageHistory, WorkError, WorldTimes, explain, json_file,
};
use serde::Serialize;
use settings::{PanelOrder, Preferences, Settings, Theme};
use tauri::{
    AppHandle, Manager as _, RunEvent, State, WebviewWindow, WindowEvent,
    ipc::{Channel, Response},
    window::Color,
};
use tauri_plugin_dialog::DialogExt;
use updates::Updates;

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(folder.join("settings.json"))
}

#[tauri::command(async)]
fn load_settings(app: AppHandle) -> Result<Settings, String> {
    json_file::load(&settings_file(&app)?).map_err(explain)
}

fn change_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    settings::change(&settings_file(app)?, change).map_err(explain)
}

/// The menus of the system and the color behind the page. The page follows them for the theme of the system.
fn apply_theme(app: &AppHandle, theme: Theme) {
    let theme = match theme {
        Theme::System => None,
        Theme::Dark => Some(tauri::Theme::Dark),
        Theme::Light => Some(tauri::Theme::Light),
    };
    app.set_theme(theme);
    for window in app.webview_windows().into_values() {
        if let Some(theme) = theme.or_else(|| window.theme().ok()) {
            paint_background(&window, theme);
        }
    }
}

/// The same color as `--color-panel` in `src/style.css`, with the usual main color. It shows before the page and around it.
fn paint_background(window: &WebviewWindow, theme: tauri::Theme) {
    let color = match theme {
        tauri::Theme::Light => Color(227, 225, 241, 255),
        _ => Color(35, 34, 46, 255),
    };
    let _ = window.set_background_color(Some(color));
}

#[tauri::command(async)]
fn save_preferences(app: AppHandle, preferences: Preferences) -> Result<(), String> {
    let theme = preferences.theme;
    let finds_updates = preferences.find_updates;
    let mut found_updates = finds_updates;
    change_settings(&app, |settings| {
        found_updates = settings.preferences.find_updates;
        settings.preferences = preferences;
    })?;
    if finds_updates != found_updates {
        app.state::<Updates>().change(&app);
    }
    apply_theme(&app, theme);
    Ok(())
}

#[tauri::command(async)]
fn save_panel(app: AppHandle, panel: PanelOrder) -> Result<(), String> {
    change_settings(&app, |settings| {
        let other = std::mem::take(&mut settings.panel.other);
        settings.panel = PanelOrder { other, ..panel };
    })
}

/// The servers that the core has found. The interface can only name one of them, so that an error
/// in it cannot start a program or write a file in another folder.
#[derive(Default)]
struct Known(Mutex<Vec<Server>>);

impl Known {
    fn replace(&self, servers: &[Server]) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = servers.to_vec();
    }

    /// The server is in the trash, and the page can take a moment to look again.
    fn forget(&self, folder: &Path) {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|server| server.path != folder);
    }

    fn get(&self, folder: &Path) -> Result<Server, String> {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let server = known.iter().find(|server| server.path == folder);
        server.cloned().ok_or_else(|| "code:notFound".into())
    }

    fn list(&self) -> Vec<Server> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn all(&self, folders: &[PathBuf]) -> Result<Vec<Server>, String> {
        folders.iter().map(|folder| self.get(folder)).collect()
    }
}

#[derive(Serialize)]
struct Chosen {
    folder: PathBuf,
    servers: Vec<Server>,
}

/// Asks the user for a folder. It saves the folder only when it can be read, and returns its
/// servers, or nothing if the user changes their mind.
#[tauri::command(async)]
fn choose_folder(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, Manager>,
    known: State<'_, Known>,
) -> Result<Option<Chosen>, String> {
    check_folder_can_change(&manager)?;
    let dialog = app.dialog().file().set_parent(&window);
    let Some(folder) = dialog.blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(|e| e.to_string())?;
    // Something can have begun while the user was choosing
    check_folder_can_change(&manager)?;
    use_folder(&app, &manager, &known, folder).map(Some)
}

fn check_folder_can_change(manager: &Manager) -> Result<(), String> {
    // The app has their consoles, so they must stay in the list. A new server must appear in it.
    if manager.needs_app() == Some(NeedsApp::Servers) || manager.is_creating() {
        return Err("code:busy".into());
    }
    Ok(())
}

fn use_folder(
    app: &AppHandle,
    manager: &Manager,
    known: &Known,
    folder: PathBuf,
) -> Result<Chosen, String> {
    let servers = mcsm_core::scan(&folder).map_err(explain)?;
    change_settings(app, |settings| {
        settings.servers_folder = Some(folder.clone());
    })?;
    known.replace(&servers);
    manager.set_servers(&servers);
    Ok(Chosen { folder, servers })
}

/// The folders for the servers that the app can create.
#[tauri::command(async)]
fn servers_folders() -> Vec<Offer> {
    mcsm_core::servers_folders()
}

/// Creates one of those folders and uses it. If it is already there, the app shows its servers.
#[tauri::command(async)]
fn create_servers_folder(
    app: AppHandle,
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    place: Place,
) -> Result<Chosen, String> {
    check_folder_can_change(&manager)?;
    let folder = mcsm_core::create_servers_folder(place).map_err(explain)?;
    use_folder(&app, &manager, &known, folder)
}

/// Looks for the servers in the folder of the settings.
#[tauri::command(async)]
fn list_servers(
    app: AppHandle,
    manager: State<'_, Manager>,
    known: State<'_, Known>,
) -> Result<Vec<Server>, String> {
    let settings: Settings = json_file::load(&settings_file(&app)?).map_err(explain)?;
    let servers = match settings.servers_folder {
        Some(folder) => mcsm_core::scan(&folder).map_err(explain)?,
        None => Vec::new(),
    };
    known.replace(&servers);
    manager.set_servers(&servers);
    Ok(servers)
}

/// Returns one state for each server, in the same order.
#[tauri::command(async)]
fn server_states(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    servers: Vec<PathBuf>,
) -> Result<Vec<ServerState>, String> {
    let servers = known.all(&servers)?;
    Ok(manager.check(&servers))
}

#[tauri::command(async)]
fn launch_options(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<LaunchOptions, String> {
    let server = known.get(&server)?;
    manager.launch_options(&server).map_err(explain)
}

/// The memory and the port for a new server.
#[tauri::command(async)]
fn propose_server(known: State<'_, Known>) -> Result<Proposal, String> {
    mcsm_core::propose(&known.list()).map_err(explain)
}

/// Asks Mojang for the versions of the game.
#[tauri::command]
async fn game_versions() -> Result<GameVersions, CreateError> {
    in_background(mcsm_core::game_versions).await
}

fn servers_folder(app: &AppHandle) -> Result<PathBuf, CreateError> {
    let settings: Settings = json_file::load(&settings_file(app)?).map_err(explain)?;
    settings.servers_folder.ok_or(CreateError::NoFolder)
}

/// Returns where a new server with that name goes, or why it cannot have it.
#[tauri::command(async)]
fn check_server_name(app: AppHandle, name: String) -> Result<PathBuf, CreateError> {
    mcsm_core::check_name(&servers_folder(&app)?, &name)
}

#[tauri::command(async)]
fn port_user(known: State<'_, Known>, port: u16) -> PortUser {
    mcsm_core::port_user(port, &known.list())
}

/// Creates a server in the folder of the settings, and tells how much of the game has arrived. It
/// returns the path of the server. The page has to ask for the list again, to use it.
#[tauri::command]
async fn create_server(
    app: AppHandle,
    plan: NewServer,
    progress: Channel<Arrived>,
) -> Result<PathBuf, CreateError> {
    in_background(move || {
        let folder = servers_folder(&app)?;
        let mut last = None;
        app.state::<Manager>()
            .create_server(&folder, &plan, &mut |now| {
                // The interface does not need every block
                let is_recent = |time: Instant| time.elapsed() < Duration::from_millis(100);
                if now.done == now.size || !last.is_some_and(is_recent) {
                    last = Some(Instant::now());
                    let _ = progress.send(now);
                }
            })
    })
    .await
}

/// Returns whether there was a creation to cancel, because the order can arrive before it begins. It
/// ends some moments later, with an error that says that it is cancelled.
#[tauri::command(async)]
fn cancel_creation(manager: State<'_, Manager>) -> bool {
    manager.cancel_creation()
}

/// Asks the Adoptium project for a Java that is enough for a server.
#[tauri::command(async)]
fn find_java(manager: State<'_, Manager>, needed: Option<u32>) -> Result<Option<Release>, String> {
    manager.find_java(needed).map_err(explain)
}

/// Downloads that Java, and tells how many bytes have arrived.
#[tauri::command(async)]
fn install_java(
    manager: State<'_, Manager>,
    needed: Option<u32>,
    progress: Channel<u64>,
) -> Result<(), String> {
    let release = manager.find_java(needed).map_err(explain)?;
    let release = release.ok_or("there is no Java for this computer")?;
    let mut last = Instant::now();
    manager
        .install_java(&release, &mut |done| {
            // The interface does not need every block
            if last.elapsed() > Duration::from_millis(100) {
                last = Instant::now();
                let _ = progress.send(done);
            }
        })
        .map_err(explain)
}

/// Changes only what `changes` has, because other parts of the page can save at the same time.
#[tauri::command(async)]
fn save_launch_settings(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    changes: LaunchChanges,
) -> Result<LaunchOptions, String> {
    let server = known.get(&server)?;
    mcsm_core::save_settings(&server.path, &changes).map_err(explain)?;
    manager.launch_options(&server).map_err(explain)
}

/// The tasks of a server and how they went, and whether the app starts it again.
#[tauri::command(async)]
fn server_tasks(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<ServerTasks, String> {
    manager.tasks(&known.get(&server)?).map_err(explain)
}

/// Adds a task if its `id` is empty, or changes the one that has it.
#[tauri::command(async)]
fn save_task(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    task: Task,
) -> Result<ServerTasks, String> {
    let server = known.get(&server)?;
    manager.save_task(&server, &task).map_err(explain)
}

#[tauri::command(async)]
fn delete_task(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    id: String,
) -> Result<ServerTasks, String> {
    let server = known.get(&server)?;
    manager.delete_task(&server, &id).map_err(explain)
}

#[tauri::command(async)]
fn save_start_again(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    start_again: StartAgain,
) -> Result<ServerTasks, String> {
    let server = known.get(&server)?;
    manager
        .save_start_again(&server, &start_again)
        .map_err(explain)
}

#[tauri::command(async)]
fn accept_eula(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    let server = known.get(&server)?;
    mcsm_core::accept_eula(&server.path).map_err(explain)
}

/// Returns what the user has to solve first, or nothing if the server starts.
#[tauri::command(async)]
fn start_server(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    servers: Vec<PathBuf>,
    request: StartRequest,
) -> Result<Option<StartProblem>, String> {
    let server = known.get(&server)?;
    let servers = known.all(&servers)?;
    manager.start(&server, &servers, &request).map_err(explain)
}

/// Returns the new lines of the console, after the ones that the interface has.
#[tauri::command(async)]
fn console_lines(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    id: u64,
    number: u64,
) -> Result<ConsoleLines, String> {
    let server = known.get(&server)?;
    manager.console(&server, id, number).map_err(explain)
}

#[tauri::command(async)]
fn game_options(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<BTreeMap<String, String>, String> {
    let server = known.get(&server)?;
    manager.game_options(&server).map_err(explain)
}

#[tauri::command(async)]
fn change_game_options(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    changes: BTreeMap<String, String>,
) -> Result<(), String> {
    let server = known.get(&server)?;
    manager
        .change_game_options(&server, &changes)
        .map_err(explain)
}

/// The options of a server with Docker, in its Compose file.
#[tauri::command(async)]
fn compose_options(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<ComposeOptions, String> {
    let server = known.get(&server)?;
    manager.compose_options(&server).map_err(explain)
}

/// The stamp comes from `compose_options`, and says which text of the file the user saw.
#[tauri::command(async)]
fn change_compose_options(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    stamp: String,
    changes: BTreeMap<String, String>,
) -> Result<(), String> {
    let server = known.get(&server)?;
    manager
        .change_compose_options(&server, &stamp, &changes)
        .map_err(explain)
}

#[tauri::command(async)]
fn player_lists(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<PlayerLists, String> {
    let server = known.get(&server)?;
    manager.player_lists(&server).map_err(explain)
}

/// Only for a closed server without Docker. Mojang can need seconds to say who the player is.
#[tauri::command]
async fn add_to_whitelist(app: AppHandle, server: PathBuf, name: String) -> Result<(), String> {
    in_background(move || {
        let server = app.state::<Known>().get(&server)?;
        let manager = app.state::<Manager>();
        manager
            .add_to_whitelist(&server, &name, &app.state::<Skins>())
            .map_err(explain)
    })
    .await
}

/// Only for a closed server without Docker.
#[tauri::command(async)]
fn remove_from_whitelist(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    name: String,
) -> Result<(), String> {
    let server = known.get(&server)?;
    manager
        .remove_from_whitelist(&server, &name)
        .map_err(explain)
}

#[tauri::command(async)]
fn known_players(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Vec<KnownPlayer>, String> {
    let server = known.get(&server)?;
    manager.known_players(&server).map_err(explain)
}

/// How long each player has played in the world of a server.
#[tauri::command(async)]
fn player_times(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Vec<PlayerTime>, String> {
    let server = known.get(&server)?;
    manager.player_times(&server).map_err(explain)
}

/// How many players a server had in each hour of the last four weeks.
#[tauri::command(async)]
fn play_hours(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Vec<PlayHour>, String> {
    Ok(manager.play_hours(&known.get(&server)?))
}

/// Returns the connected players, or nothing if the app cannot ask the server without writing in
/// its console.
#[tauri::command]
async fn online_players(
    app: AppHandle,
    server: PathBuf,
) -> Result<Option<Vec<KnownPlayer>>, String> {
    in_background(move || {
        let server = app.state::<Known>().get(&server)?;
        let manager = app.state::<Manager>();
        manager.online_players(&server).map_err(explain)
    })
    .await
}

/// Returns the bytes of a PNG file, and none if the player has no skin or the user turned them
/// off.
#[tauri::command]
async fn player_skin(
    app: AppHandle,
    name: String,
    uuid: Option<String>,
) -> Result<Response, String> {
    in_background(move || {
        let settings: Settings = json_file::load(&settings_file(&app)?).map_err(explain)?;
        let skin = if settings.preferences.show_skins {
            let skins = app.state::<Skins>();
            skins.get(&name, uuid.as_deref()).map_err(explain)?
        } else {
            None
        };
        Ok(Response::new(skin.unwrap_or_default()))
    })
    .await
}

/// For what can wait for a long time. The other commands share a few threads, one for each
/// processor, and the window stops if all of them wait.
async fn in_background<T: Send + 'static, E: From<String> + Send + 'static>(
    task: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, E> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| error.to_string())?
}

/// Returns the bytes of a PNG file, and none if the server has no icon.
#[tauri::command(async)]
fn server_icon(
    known: State<'_, Known>,
    server: PathBuf,
    place: IconPlace,
) -> Result<Response, String> {
    let server = known.get(&server)?;
    let data = server.data.ok_or("code:unsupported")?;
    let icon = mcsm_core::server_icon(&data, place).map_err(explain)?;
    Ok(Response::new(icon.unwrap_or_default()))
}

/// The items of the Minecraft on this computer, or an empty answer if there is none. First comes
/// the length of a JSON text in four bytes, then the text, and then the PNG files one after another.
#[tauri::command(async)]
fn game_items(language: String) -> Result<Response, String> {
    let Some(found) = mcsm_core::game_items(&language).map_err(explain)? else {
        return Ok(Response::new(Vec::new()));
    };
    let sizes: Vec<_> = found.pictures.iter().map(Vec::len).collect();
    let index = serde_json::json!({ "items": found.items, "sizes": sizes }).to_string();
    let length = u32::try_from(index.len()).map_err(|error| error.to_string())?;
    let mut answer = length.to_le_bytes().to_vec();
    answer.extend(index.into_bytes());
    answer.extend(found.pictures.concat());
    Ok(Response::new(answer))
}

/// Returns the bytes of a PNG file, and none without the game.
#[tauri::command(async)]
fn game_stone(stone: GameStone) -> Result<Response, String> {
    let picture = mcsm_core::game_stone(stone).map_err(explain)?;
    Ok(Response::new(picture.unwrap_or_default()))
}

/// The interface makes the PNG file, of 64 by 64, from the image that the user chooses.
#[tauri::command(async)]
fn save_server_icon(known: State<'_, Known>, server: PathBuf, icon: Vec<u8>) -> Result<(), String> {
    let data = known.get(&server)?.data.ok_or("code:unsupported")?;
    mcsm_core::save_server_icon(&data, &icon).map_err(explain)
}

#[tauri::command(async)]
fn remove_server_icon(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    let data = known.get(&server)?.data.ok_or("code:unsupported")?;
    mcsm_core::remove_server_icon(&data).map_err(explain)
}

/// Returns the bytes of a PNG file, and none if the user has not chosen a banner.
#[tauri::command(async)]
fn server_banner(known: State<'_, Known>, server: PathBuf) -> Result<Response, String> {
    let banner = mcsm_core::server_banner(&known.get(&server)?.path).map_err(explain)?;
    Ok(Response::new(banner.unwrap_or_default()))
}

/// The interface makes the PNG file, of 1024 by 512, from the image that the user chooses.
#[tauri::command(async)]
fn save_server_banner(
    known: State<'_, Known>,
    server: PathBuf,
    banner: Vec<u8>,
) -> Result<(), String> {
    mcsm_core::save_server_banner(&known.get(&server)?.path, &banner).map_err(explain)
}

#[tauri::command(async)]
fn remove_server_banner(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    mcsm_core::remove_server_banner(&known.get(&server)?.path).map_err(explain)
}

/// The names of the landscapes of the Minecraft on this computer.
#[tauri::command(async)]
fn game_views() -> Result<Vec<String>, String> {
    mcsm_core::game_views().map_err(explain)
}

/// Returns the bytes of a PNG file, and none if that landscape is not there any more.
#[tauri::command(async)]
fn game_view(name: String) -> Result<Response, String> {
    let view = mcsm_core::game_view(&name).map_err(explain)?;
    Ok(Response::new(view.unwrap_or_default()))
}

/// Opens `server.properties` in the text editor of the system.
#[tauri::command(async)]
fn open_game_options(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    let server = known.get(&server)?;
    let data = server.data.ok_or("code:unsupported")?;
    mcsm_core::open_file(&data).map_err(explain)
}

/// Opens the Compose file of the server in the text editor of the system.
#[tauri::command(async)]
fn open_compose_file(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    mcsm_core::open_compose_file(&known.get(&server)?.path).map_err(explain)
}

/// How long the world of a server has run, and when it closed.
#[tauri::command(async)]
fn world_times(known: State<'_, Known>, server: PathBuf) -> Result<Option<WorldTimes>, String> {
    let data = known.get(&server)?.data.ok_or("code:unsupported")?;
    mcsm_core::world_times(&data).map_err(explain)
}

/// Opens the folder of the server in the file manager of the system.
#[tauri::command(async)]
fn open_folder(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    mcsm_core::open_folder(&known.get(&server)?.path).map_err(explain)
}

/// Why a server closed by itself, or nothing if it did not or the user has opened it again.
#[tauri::command(async)]
fn crash_report(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Option<CrashReport>, String> {
    Ok(manager.crash_report(&known.get(&server)?))
}

/// Opens the folder with the mods of the server in the file manager of the system.
#[tauri::command(async)]
fn open_mods(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    let data = known.get(&server)?.data.ok_or("code:unsupported")?;
    mcsm_core::open_mods(&data).map_err(explain)
}

/// What goes with a server, for the question before.
#[tauri::command(async)]
fn server_removal(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Removal, String> {
    manager.removal(&known.get(&server)?).map_err(explain)
}

/// Sends a closed server to the trash of the system. `name` must be
/// the one of that server.
#[tauri::command(async)]
fn remove_server(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    name: String,
) -> Result<(), WorkError> {
    let server = known.get(&server).map_err(WorkError::Other)?;
    manager.remove(&server, &name)?;
    known.forget(&server.path);
    Ok(())
}

/// Opens a page of the internet in the browser of the user. The core has the list of them.
#[tauri::command(async)]
fn open_link(link: Link) -> Result<(), String> {
    mcsm_core::open_link(link).map_err(explain)
}

/// Opens the page of the router of this computer in the browser of the user.
#[tauri::command(async)]
fn open_router(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<(), String> {
    manager.open_router(&known.get(&server)?).map_err(explain)
}

/// The addresses of this computer for the people who want to join a server.
#[tauri::command(async)]
fn invitation(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Invitation, String> {
    Ok(manager.invitation(&known.get(&server)?))
}

/// Asks services on the internet whether a server answers from outside. They receive the public
/// address of this computer, so the interface says it before the user presses the button.
#[tauri::command]
async fn check_from_outside(app: AppHandle, server: PathBuf) -> Result<Outside, String> {
    in_background(move || {
        let server = app.state::<Known>().get(&server)?;
        let manager = app.state::<Manager>();
        manager.check_from_outside(&server).map_err(explain)
    })
    .await
}

#[tauri::command(async)]
fn docker_usage(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<DockerUsage, String> {
    let server = known.get(&server)?;
    manager.docker_usage(&server).map_err(explain)
}

/// What a server used in the last minutes, also before the app opened.
#[tauri::command(async)]
fn usage_history(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    minutes: u64,
) -> Result<UsageHistory, String> {
    Ok(manager.usage_history(&known.get(&server)?, minutes))
}

#[tauri::command(async)]
fn list_backups(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<Vec<Backup>, String> {
    let server = known.get(&server)?;
    manager.backups(&server).map_err(explain)
}

/// `server_states` tells how the backup or the restore continues.
#[tauri::command(async)]
fn back_up(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<(), WorkError> {
    let server = known.get(&server).map_err(WorkError::Other)?;
    manager.back_up(&server, false)
}

#[tauri::command(async)]
fn restore_backup(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    file_name: String,
) -> Result<(), WorkError> {
    let server = known.get(&server).map_err(WorkError::Other)?;
    manager.restore(&server, &file_name)
}

#[tauri::command(async)]
fn delete_backup(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    file_name: String,
) -> Result<(), String> {
    let server = known.get(&server)?;
    manager.delete_backup(&server, &file_name).map_err(explain)
}

#[tauri::command(async)]
fn forget_result(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<(), String> {
    manager.forget_result(&known.get(&server)?);
    Ok(())
}

/// The user knows that the app has started the server again.
#[tauri::command(async)]
fn forget_recovery(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<(), String> {
    manager.forget_recovery(&known.get(&server)?);
    Ok(())
}

/// Returns the answer, or nothing if it arrives in the console.
#[tauri::command]
async fn send_command(
    app: AppHandle,
    server: PathBuf,
    command: String,
) -> Result<Option<String>, String> {
    in_background(move || {
        let server = app.state::<Known>().get(&server)?;
        let manager = app.state::<Manager>();
        manager.send(&server, &command).map_err(explain)
    })
    .await
}

#[tauri::command(async)]
fn stop_server(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<(), String> {
    let server = known.get(&server)?;
    manager.stop(&server).map_err(explain)
}

#[tauri::command(async)]
fn kill_server(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<(), String> {
    let server = known.get(&server)?;
    manager.kill(&server).map_err(explain)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // It must be the first plugin
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            background::open_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Manager::default())
        .manage(Known::default())
        .manage(Background::default())
        .manage(Updates::default())
        .invoke_handler(tauri::generate_handler![
            load_settings,
            save_preferences,
            save_panel,
            choose_folder,
            servers_folders,
            create_servers_folder,
            list_servers,
            game_versions,
            propose_server,
            check_server_name,
            port_user,
            create_server,
            cancel_creation,
            server_states,
            launch_options,
            save_launch_settings,
            server_tasks,
            save_task,
            delete_task,
            save_start_again,
            find_java,
            install_java,
            accept_eula,
            start_server,
            stop_server,
            kill_server,
            console_lines,
            send_command,
            game_options,
            change_game_options,
            compose_options,
            change_compose_options,
            player_lists,
            add_to_whitelist,
            remove_from_whitelist,
            known_players,
            player_times,
            play_hours,
            online_players,
            player_skin,
            server_icon,
            save_server_icon,
            remove_server_icon,
            game_items,
            game_stone,
            server_banner,
            save_server_banner,
            remove_server_banner,
            game_views,
            game_view,
            open_game_options,
            open_compose_file,
            open_folder,
            open_link,
            open_router,
            server_removal,
            remove_server,
            invitation,
            check_from_outside,
            world_times,
            crash_report,
            open_mods,
            docker_usage,
            usage_history,
            list_backups,
            back_up,
            restore_backup,
            delete_backup,
            forget_result,
            forget_recovery,
            background::stop_and_exit,
            background::keep_in_background,
            background::closing_question_is_open,
            background::take_wanted_start,
            background::keep_page,
            background::show_window,
            background::set_tray_texts,
            updates::update_status,
            updates::install_update
        ])
        .setup(|app| {
            let folder = app.path().app_local_data_dir()?;
            app.state::<Manager>().set_java_folder(folder.join("java"));
            app.state::<Manager>()
                .set_usage_file(folder.join("usage.json"));
            app.state::<Manager>()
                .set_play_hours_file(folder.join("play-hours.json"));
            app.state::<Manager>()
                .set_task_file(folder.join("tasks.json"));
            app.manage(Skins::new(folder.join("skins")));
            background::watch_backups(app.handle().clone());
            background::watch_servers(app.handle().clone());
            background::watch_tray(app.handle().clone());
            updates::watch(app.handle().clone());
            #[cfg(windows)]
            shutdown::watch(app.handle().clone());
            let preferences = load_settings(app.handle().clone())
                .unwrap_or_default()
                .preferences;
            #[cfg(windows)]
            app.manage(window::Graphics {
                use_card: preferences.hardware_acceleration,
            });
            window::open_first(app.handle())?;
            apply_theme(app.handle(), preferences.theme);
            Ok(())
        })
        .on_menu_event(|app, event| background::press(app, event.id().as_ref()))
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                // The app ends by itself in a moment, and opens again. On Linux, it can wait for a
                // password for a long time.
                if !(cfg!(windows) && window.state::<Updates>().is_installing()) {
                    background::ask_before_closing(window.clone());
                }
            }
            // The system changed, or the user chose another theme
            WindowEvent::ThemeChanged(theme) => {
                if let Some(window) = window.get_webview_window(window.label()) {
                    paint_background(&window, *theme);
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building the application")
        .run(|app, event| match event {
            // Without a code, the reason is that the last window has closed
            RunEvent::ExitRequested {
                api, code: None, ..
            } if app.state::<Background>().is_active()
                || app.state::<Manager>().needs_app().is_some()
                || app.state::<Manager>().has_work() =>
            {
                api.prevent_exit();
            }
            RunEvent::Exit => {
                /// When the computer turns off, Windows waits for 5 seconds.
                const PATIENCE: Duration = Duration::from_secs(4);
                let manager = app.state::<Manager>();
                let _ = manager.save_usage();
                let _ = manager.save_play_hours();
                let _ = manager.save_task_log();
                // Only a shutdown arrives here with one, because the app waits for it in the others
                manager.end_creation(PATIENCE);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use mcsm_core::{
        Action, BackupSettings, ComposeOption, ComposeOptions, Control, CrashCause, CrashReport,
        Delays, FailedMod, Home, Invitation, ModProblem, ModProblemKind, Obstacle, Outcome,
        Outside, OutsideResult, PlayHour, PlayerTime, Players, Progress, Reach, Reason, Recovered,
        Run, ServerState, ServerTasks, StartAgain, StartProblem, StartRequest, Status, Task,
        TaskState, Usage, Visit, WantedStart,
    };
    use serde_json::json;

    /// `src/api.ts` repeats these shapes by hand.
    #[test]
    fn the_interface_can_read_every_kind_of_status() {
        for (status, shape) in [
            (Status::Running, json!({ "state": "running" })),
            (
                Status::Stopped(None),
                json!({ "state": "stopped", "reason": null }),
            ),
            (
                Status::Stopped(Some(Reason::DockerStopped)),
                json!({ "state": "stopped", "reason": { "code": "dockerStopped" } }),
            ),
            (
                Status::Unknown(Reason::Other("text".into())),
                json!({ "state": "unknown", "reason": { "code": "other", "detail": "text" } }),
            ),
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), shape);
        }
        let state = ServerState {
            status: Status::Running,
            port: Some(25566),
            control: Control::Console,
            players: Some(Players {
                online: 1,
                max: 5,
                names: vec!["Ana".into()],
            }),
            usage: Some(Usage {
                memory_mb: 900,
                cpu_permille: Some(125),
                limit_mb: None,
                started: 5,
            }),
            delays: Some(Delays {
                recent: 2,
                longest_ms: 2345,
                since_start: 3,
            }),
            visits: vec![Visit {
                name: "Ana".into(),
                since: 5,
                is_at_least: true,
            }],
            saving_is_off: true,
            error: None,
            work: None,
            result: None,
            will_start: false,
            recovered: Some(Recovered {
                closed: 6,
                times: 2,
                lines: "one".into(),
            }),
        };
        assert_eq!(
            serde_json::to_value(state).unwrap(),
            json!({
                "state": "running",
                "port": 25566,
                "control": "console",
                "players": { "online": 1, "max": 5, "names": ["Ana"] },
                "usage": { "memoryMb": 900, "cpuPermille": 125, "limitMb": null, "started": 5 },
                "delays": { "recent": 2, "longestMs": 2345, "sinceStart": 3 },
                "visits": [{ "name": "Ana", "since": 5, "isAtLeast": true }],
                "savingIsOff": true,
                "error": null,
                "work": null,
                "result": null,
                "willStart": false,
                "recovered": { "closed": 6, "times": 2, "lines": "one" }
            })
        );
        let task = TaskState {
            task: Task {
                id: "a".into(),
                is_on: true,
                days: vec![1],
                hour: 5,
                minute: 0,
                action: Action::Restart {
                    warn_minutes: 10,
                    waits_for_players: true,
                },
            },
            last: Some(Run {
                time: 9,
                outcome: Outcome::Failed("code:busy".into()),
            }),
            now: Some(Progress::Waiting { until: 7 }),
        };
        assert_eq!(
            serde_json::to_value(ServerTasks {
                tasks: vec![task],
                unknown: 0,
                start_again: StartAgain::default(),
                has_given_up: false,
                backups: BackupSettings::default(),
            })
            .unwrap(),
            json!({
                "tasks": [{
                    "id": "a", "isOn": true, "days": [1], "hour": 5, "minute": 0,
                    "kind": "restart", "warnMinutes": 10, "waitsForPlayers": true,
                    "last": { "time": 9, "outcome": { "code": "failed", "detail": "code:busy" } },
                    "now": { "state": "waiting", "until": 7 }
                }],
                "unknown": 0,
                "startAgain": { "isOn": false, "times": 3 },
                "hasGivenUp": false,
                "backups": { "everyMinutes": null, "keep": 10 }
            })
        );
        let wanted = WantedStart {
            server: "mc".into(),
            request: StartRequest {
                port: Some(25570),
                allow_low_memory: true,
                ..Default::default()
            },
        };
        assert_eq!(
            serde_json::to_value(wanted).unwrap(),
            json!({
                "server": "mc",
                "request": {
                    "port": 25570,
                    "allowLowMemory": true,
                    "allowHiddenJava": false,
                    "isRetry": false
                }
            })
        );
        let problem = StartProblem::LowMemory {
            needed_mb: 2,
            free_mb: 1,
        };
        assert_eq!(
            serde_json::to_value(problem).unwrap(),
            json!({ "kind": "lowMemory", "neededMb": 2, "freeMb": 1 })
        );
    }

    #[test]
    fn the_interface_can_read_why_a_server_closed() {
        let name = String::from("Create");
        let other = String::from("Flywheel");
        for (kind, shape) in [
            (ModProblemKind::Missing, "missing"),
            (ModProblemKind::Platform, "platform"),
            (ModProblemKind::Conflict, "conflict"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), shape);
        }
        let kind = ModProblemKind::WrongVersion;
        for (cause, shape) in [
            (CrashCause::OutOfMemory, json!({ "kind": "outOfMemory" })),
            (
                CrashCause::NoFreeMemory {
                    may_need_64_bits: true,
                },
                json!({ "kind": "noFreeMemory", "mayNeed64Bits": true }),
            ),
            (
                CrashCause::NewJava { needed: None },
                json!({ "kind": "newJava", "needed": null }),
            ),
            (CrashCause::PortInUse, json!({ "kind": "portInUse" })),
            (CrashCause::WrongAddress, json!({ "kind": "wrongAddress" })),
            (CrashCause::PortDenied, json!({ "kind": "portDenied" })),
            (CrashCause::WorldInUse, json!({ "kind": "worldInUse" })),
            (
                CrashCause::ClientMod {
                    mods: Vec::new(),
                    is_sure: false,
                },
                json!({ "kind": "clientMod", "mods": [], "isSure": false }),
            ),
            (
                CrashCause::DuplicateMod {
                    name: "create".into(),
                    files: vec!["a.jar".into()],
                },
                json!({ "kind": "duplicateMod", "name": "create", "files": ["a.jar"] }),
            ),
            (CrashCause::DamagedWorld, json!({ "kind": "damagedWorld" })),
            (
                CrashCause::OldJava { needed: Some(21) },
                json!({ "kind": "oldJava", "needed": 21 }),
            ),
            (
                CrashCause::SlowTick { seconds: None },
                json!({ "kind": "slowTick", "seconds": null }),
            ),
            (
                CrashCause::Unknown { description: None },
                json!({ "kind": "unknown", "description": null }),
            ),
            (
                CrashCause::Mods {
                    mods: vec![FailedMod {
                        name: name.clone(),
                        file: None,
                    }],
                    is_sure: true,
                },
                json!({ "kind": "mods", "mods": [{ "name": "Create", "file": null }], "isSure": true }),
            ),
            (
                CrashCause::IncompatibleMods {
                    problems: vec![ModProblem { name, other, kind }],
                },
                json!({
                    "kind": "incompatibleMods",
                    "problems": [{ "name": "Create", "other": "Flywheel", "kind": "wrongVersion" }]
                }),
            ),
        ] {
            assert_eq!(serde_json::to_value(cause).unwrap(), shape);
        }
        let report = CrashReport {
            cause: CrashCause::OutOfMemory,
            closed: 9,
            ran: 5,
            saved: None,
            may_have_lost_changes: true,
            text: "text".into(),
        };
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            json!({
                "cause": { "kind": "outOfMemory" },
                "closed": 9,
                "ran": 5,
                "saved": null,
                "mayHaveLostChanges": true,
                "text": "text"
            })
        );
    }

    #[test]
    fn the_interface_can_read_the_options_of_a_compose_file() {
        let option = |value: Option<&str>, obstacle| ComposeOption {
            value: value.map(str::to_owned),
            obstacle,
        };
        let options = ComposeOptions {
            stamp: "a1".into(),
            kind: option(Some("PAPER"), None),
            version: option(None, Some(Obstacle::Variable)),
            options: [
                ("MOTD", option(Some("Hi"), Some(Obstacle::Shape))),
                ("PVP", option(None, Some(Obstacle::Elsewhere))),
                (
                    "MEMORY",
                    option(Some("4G"), Some(Obstacle::Overruled("MAX_MEMORY"))),
                ),
            ]
            .into(),
        };
        assert_eq!(
            serde_json::to_value(options).unwrap(),
            json!({
                "stamp": "a1",
                "kind": { "value": "PAPER", "obstacle": null },
                "version": { "value": null, "obstacle": { "code": "variable" } },
                "options": {
                    "MOTD": { "value": "Hi", "obstacle": { "code": "shape" } },
                    "PVP": { "value": null, "obstacle": { "code": "elsewhere" } },
                    "MEMORY": {
                        "value": "4G",
                        "obstacle": { "code": "overruled", "detail": "MAX_MEMORY" }
                    }
                }
            })
        );
    }

    #[test]
    fn the_interface_can_read_who_plays_and_when() {
        let hour = PlayHour {
            hour: 500_000,
            minutes: 60,
            player_minutes: 90,
        };
        assert_eq!(
            serde_json::to_value(hour).unwrap(),
            json!({ "hour": 500_000, "minutes": 60, "playerMinutes": 90 })
        );
        let time = PlayerTime {
            name: None,
            uuid: "1".into(),
            played: 61,
            last_seen: Some(5),
        };
        assert_eq!(
            serde_json::to_value(time).unwrap(),
            json!({ "name": null, "uuid": "1", "played": 61, "lastSeen": 5 })
        );
    }

    #[test]
    fn the_interface_can_read_an_invitation() {
        let invitation = Invitation {
            homes: vec![Home {
                name: "Ethernet".into(),
                address: "192.168.1.20:25570".into(),
                computer: [192, 168, 1, 20].into(),
                router: [192, 168, 1, 1].into(),
            }],
            hamachi: None,
            vpn: false,
            port: Some(25570),
            reach: Reach::OnlyHere,
            only: Some([127, 0, 0, 1].into()),
        };
        assert_eq!(
            serde_json::to_value(invitation).unwrap(),
            json!({
                "homes": [{
                    "name": "Ethernet",
                    "address": "192.168.1.20:25570",
                    "computer": "192.168.1.20",
                    "router": "192.168.1.1"
                }],
                "hamachi": null,
                "vpn": false,
                "port": 25570,
                "reach": "onlyHere",
                "only": "127.0.0.1"
            })
        );
        for (reach, name) in [
            (Reach::Everyone, "everyone"),
            (Reach::Home, "home"),
            (Reach::Hamachi, "hamachi"),
            (Reach::Outside, "outside"),
            (Reach::Other, "other"),
            (Reach::Unknown, "unknown"),
        ] {
            assert_eq!(serde_json::to_value(reach).unwrap(), name);
        }
        let outside = Outside {
            result: OutsideResult::NoInternet,
            address: Some("203.0.113.7".into()),
            ipv6: false,
        };
        assert_eq!(
            serde_json::to_value(outside).unwrap(),
            json!({ "result": "noInternet", "address": "203.0.113.7", "ipv6": false })
        );
        for (result, name) in [
            (OutsideResult::Answers, "answers"),
            (OutsideResult::Another, "another"),
            (OutsideResult::Unsure, "unsure"),
            (OutsideResult::Silent, "silent"),
            (OutsideResult::Hidden, "hidden"),
            (OutsideResult::Unchecked, "unchecked"),
        ] {
            assert_eq!(serde_json::to_value(result).unwrap(), name);
        }
    }
}
