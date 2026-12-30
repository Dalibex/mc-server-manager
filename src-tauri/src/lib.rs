mod background;
mod settings;

use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use background::Background;
use mcsm_core::{
    Backup, ConsoleLines, DockerUsage, LaunchOptions, LaunchSettings, Manager, PlayerLists,
    Release, Server, ServerState, StartProblem, StartRequest, WorkError, json_file,
};
use settings::Settings;
use tauri::{AppHandle, Manager as _, RunEvent, State, WindowEvent, ipc::Channel};

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(folder.join("settings.json"))
}

#[tauri::command(async)]
fn load_settings(app: AppHandle) -> Result<Settings, String> {
    json_file::load(&settings_file(&app)?).map_err(|e| e.to_string())
}

/// Saves the folder only when it can be read, and returns its servers.
#[tauri::command(async)]
fn set_servers_folder(app: AppHandle, folder: PathBuf) -> Result<Vec<Server>, String> {
    let servers = mcsm_core::scan(&folder).map_err(|e| e.to_string())?;
    let file = settings_file(&app)?;
    let mut settings: Settings = json_file::load(&file).map_err(|e| e.to_string())?;
    settings.servers_folder = Some(folder);
    json_file::save(&file, &settings).map_err(|e| e.to_string())?;
    Ok(servers)
}

#[tauri::command(async)]
fn list_servers(folder: PathBuf) -> Result<Vec<Server>, String> {
    mcsm_core::scan(&folder).map_err(|e| e.to_string())
}

/// Returns one state for each server, in the same order.
#[tauri::command(async)]
fn server_states(manager: State<'_, Manager>, servers: Vec<Server>) -> Vec<ServerState> {
    manager.check(&servers)
}

#[tauri::command(async)]
fn launch_options(manager: State<'_, Manager>, server: Server) -> Result<LaunchOptions, String> {
    manager.launch_options(&server).map_err(|e| e.to_string())
}

/// Asks the Adoptium project for a Java that is enough for a server.
#[tauri::command(async)]
fn find_java(manager: State<'_, Manager>, needed: Option<u32>) -> Result<Option<Release>, String> {
    manager.find_java(needed).map_err(|e| e.to_string())
}

/// Downloads that Java, and tells how many bytes have arrived.
#[tauri::command(async)]
fn install_java(
    manager: State<'_, Manager>,
    needed: Option<u32>,
    progress: Channel<u64>,
) -> Result<(), String> {
    let release = manager.find_java(needed).map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn save_launch_settings(
    manager: State<'_, Manager>,
    server: Server,
    settings: LaunchSettings,
) -> Result<LaunchOptions, String> {
    mcsm_core::save_settings(&server.path, &settings).map_err(|e| e.to_string())?;
    manager.launch_options(&server).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn accept_eula(server: Server) -> Result<(), String> {
    mcsm_core::accept_eula(&server.path).map_err(|e| e.to_string())
}

/// Returns what the user has to solve first, or nothing if the server starts.
#[tauri::command(async)]
fn start_server(
    manager: State<'_, Manager>,
    server: Server,
    servers: Vec<Server>,
    request: StartRequest,
) -> Result<Option<StartProblem>, String> {
    manager
        .start(&server, &servers, &request)
        .map_err(|e| e.to_string())
}

/// Returns the new lines of the console, after the ones that the interface has.
#[tauri::command(async)]
fn console_lines(
    manager: State<'_, Manager>,
    server: Server,
    id: u64,
    number: u64,
) -> Result<ConsoleLines, String> {
    manager
        .console(&server, id, number)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn game_options(
    manager: State<'_, Manager>,
    server: Server,
) -> Result<BTreeMap<String, String>, String> {
    manager.game_options(&server).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn change_game_options(
    manager: State<'_, Manager>,
    server: Server,
    changes: BTreeMap<String, String>,
) -> Result<(), String> {
    manager
        .change_game_options(&server, &changes)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn player_lists(manager: State<'_, Manager>, server: Server) -> Result<PlayerLists, String> {
    manager.player_lists(&server).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn docker_usage(manager: State<'_, Manager>, server: Server) -> Result<DockerUsage, String> {
    manager.docker_usage(&server).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn list_backups(manager: State<'_, Manager>, server: Server) -> Result<Vec<Backup>, String> {
    manager.backups(&server).map_err(|e| e.to_string())
}

/// `server_states` tells how the backup or the restore continues.
#[tauri::command(async)]
fn back_up(manager: State<'_, Manager>, server: Server) -> Result<(), WorkError> {
    manager.back_up(&server, false)
}

#[tauri::command(async)]
fn restore_backup(
    manager: State<'_, Manager>,
    server: Server,
    file_name: String,
) -> Result<(), WorkError> {
    manager.restore(&server, &file_name)
}

#[tauri::command(async)]
fn delete_backup(
    manager: State<'_, Manager>,
    server: Server,
    file_name: String,
) -> Result<(), String> {
    manager
        .delete_backup(&server, &file_name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn forget_result(manager: State<'_, Manager>, server: Server) {
    manager.forget_result(&server);
}

#[tauri::command(async)]
fn send_command(
    manager: State<'_, Manager>,
    server: Server,
    command: String,
) -> Result<(), String> {
    manager.send(&server, &command).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn stop_server(manager: State<'_, Manager>, server: Server) -> Result<(), String> {
    manager.stop(&server).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn kill_server(manager: State<'_, Manager>, server: Server) -> Result<(), String> {
    manager.kill(&server).map_err(|e| e.to_string())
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
        .manage(Background::default())
        .invoke_handler(tauri::generate_handler![
            load_settings,
            set_servers_folder,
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
            docker_usage,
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
            background::watch_backups(app.handle().clone());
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
        .run(|app, event| {
            // Without a code, the reason is that the last window has closed
            if let RunEvent::ExitRequested {
                api, code: None, ..
            } = event
                && app.state::<Background>().is_active()
            {
                api.prevent_exit();
            }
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
                "usage": { "memoryMb": 900, "started": 5 },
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
