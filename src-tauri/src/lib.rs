mod background;
mod settings;

use std::{
    collections::BTreeMap,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use background::Background;
use mcsm_core::{
    Backup, ConsoleLines, DockerUsage, KnownPlayer, LaunchOptions, LaunchSettings, Manager,
    PlayerLists, Release, Server, ServerState, Skins, StartProblem, StartRequest, UsageHistory,
    WorkError, json_file,
};
use serde::Serialize;
use settings::Settings;
use tauri::{
    AppHandle, Manager as _, RunEvent, State, WebviewWindow, WindowEvent,
    ipc::{Channel, Response},
};
use tauri_plugin_dialog::DialogExt;

/// The interface translates the codes. The system and Docker explain the other errors.
fn explain(error: io::Error) -> String {
    let code = match error.kind() {
        _ if error.get_ref().is_some() || error.raw_os_error().is_some() => None,
        ErrorKind::ResourceBusy => Some("busy"),
        ErrorKind::Unsupported => Some("unsupported"),
        ErrorKind::PermissionDenied => Some("denied"),
        ErrorKind::InvalidInput => Some("invalid"),
        ErrorKind::NotFound => Some("notFound"),
        ErrorKind::TimedOut => Some("timeout"),
        ErrorKind::BrokenPipe => Some("closed"),
        _ => None,
    };
    code.map_or_else(|| error.to_string(), |code| format!("code:{code}"))
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(folder.join("settings.json"))
}

#[tauri::command(async)]
fn load_settings(app: AppHandle) -> Result<Settings, String> {
    json_file::load(&settings_file(&app)?).map_err(explain)
}

/// Whether the app may ask Mojang for the skins of the players.
#[tauri::command(async)]
fn change_show_skins(app: AppHandle, show: bool) -> Result<(), String> {
    let file = settings_file(&app)?;
    let mut settings: Settings = json_file::load(&file).map_err(explain)?;
    settings.show_skins = show;
    json_file::save(&file, &settings).map_err(explain)
}

/// The servers that the core has found. The interface can only name one of them, so that an error
/// in it cannot start a program or write a file in another folder.
#[derive(Default)]
struct Known(Mutex<Vec<Server>>);

impl Known {
    fn replace(&self, servers: &[Server]) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = servers.to_vec();
    }

    fn get(&self, folder: &Path) -> Result<Server, String> {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let server = known.iter().find(|server| server.path == folder);
        server.cloned().ok_or_else(|| "code:notFound".into())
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
    known: State<'_, Known>,
) -> Result<Option<Chosen>, String> {
    let dialog = app.dialog().file().set_parent(&window);
    let Some(folder) = dialog.blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(|e| e.to_string())?;
    let servers = mcsm_core::scan(&folder).map_err(explain)?;
    let file = settings_file(&app)?;
    let mut settings: Settings = json_file::load(&file).map_err(explain)?;
    settings.servers_folder = Some(folder.clone());
    json_file::save(&file, &settings).map_err(explain)?;
    known.replace(&servers);
    Ok(Some(Chosen { folder, servers }))
}

/// Looks for the servers in the folder of the settings.
#[tauri::command(async)]
fn list_servers(app: AppHandle, known: State<'_, Known>) -> Result<Vec<Server>, String> {
    let settings: Settings = json_file::load(&settings_file(&app)?).map_err(explain)?;
    let servers = match settings.servers_folder {
        Some(folder) => mcsm_core::scan(&folder).map_err(explain)?,
        None => Vec::new(),
    };
    known.replace(&servers);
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

#[tauri::command(async)]
fn save_launch_settings(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
    settings: LaunchSettings,
) -> Result<LaunchOptions, String> {
    let server = known.get(&server)?;
    mcsm_core::save_settings(&server.path, &settings).map_err(explain)?;
    manager.launch_options(&server).map_err(explain)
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

#[tauri::command(async)]
fn player_lists(
    manager: State<'_, Manager>,
    known: State<'_, Known>,
    server: PathBuf,
) -> Result<PlayerLists, String> {
    let server = known.get(&server)?;
    manager.player_lists(&server).map_err(explain)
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
        let skin = if settings.show_skins {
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
async fn in_background<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| error.to_string())?
}

/// Returns the bytes of a PNG file, and none if the server has no icon.
#[tauri::command(async)]
fn server_icon(known: State<'_, Known>, server: PathBuf) -> Result<Response, String> {
    let server = known.get(&server)?;
    let data = server.data.ok_or("code:unsupported")?;
    let icon = mcsm_core::server_icon(&data).map_err(explain)?;
    Ok(Response::new(icon.unwrap_or_default()))
}

/// Opens `server.properties` in the text editor of the system.
#[tauri::command(async)]
fn open_game_options(known: State<'_, Known>, server: PathBuf) -> Result<(), String> {
    let server = known.get(&server)?;
    let data = server.data.ok_or("code:unsupported")?;
    mcsm_core::open_file(&data).map_err(explain)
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
        .manage(Manager::default())
        .manage(Known::default())
        .manage(Background::default())
        .invoke_handler(tauri::generate_handler![
            load_settings,
            change_show_skins,
            choose_folder,
            list_servers,
            server_states,
            launch_options,
            save_launch_settings,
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
            player_lists,
            known_players,
            online_players,
            player_skin,
            server_icon,
            open_game_options,
            docker_usage,
            usage_history,
            list_backups,
            back_up,
            restore_backup,
            delete_backup,
            forget_result,
            background::stop_and_exit,
            background::keep_in_background
        ])
        .setup(|app| {
            let folder = app.path().app_local_data_dir()?;
            app.state::<Manager>().set_java_folder(folder.join("java"));
            app.state::<Manager>()
                .set_usage_file(folder.join("usage.json"));
            app.manage(Skins::new(folder.join("skins")));
            background::watch_backups(app.handle().clone());
            background::watch_usage(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                background::ask_before_closing(window.clone());
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building the application")
        .run(|app, event| match event {
            // Without a code, the reason is that the last window has closed
            RunEvent::ExitRequested {
                api, code: None, ..
            } if app.state::<Background>().is_active() => api.prevent_exit(),
            RunEvent::Exit => {
                let _ = app.state::<Manager>().save_usage();
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use mcsm_core::{Control, Players, Reason, ServerState, StartProblem, Status, Usage};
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
            error: None,
            work: None,
            result: None,
        };
        assert_eq!(
            serde_json::to_value(state).unwrap(),
            json!({
                "state": "running",
                "port": 25566,
                "control": "console",
                "players": { "online": 1, "max": 5, "names": ["Ana"] },
                "usage": { "memoryMb": 900, "cpuPermille": 125, "limitMb": null, "started": 5 },
                "error": null,
                "work": null,
                "result": null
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
}
