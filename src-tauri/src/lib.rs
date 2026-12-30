mod settings;

use std::{path::PathBuf, sync::Mutex};

use mcsm_core::{Monitor, Server, Status};
use settings::Settings;
use tauri::{AppHandle, Manager, State};

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(folder.join("settings.json"))
}

#[tauri::command(async)]
fn load_settings(app: AppHandle) -> Result<Settings, String> {
    settings::load(&settings_file(&app)?).map_err(|e| e.to_string())
}

/// Saves the folder only when it can be read, and returns its servers.
#[tauri::command(async)]
fn set_servers_folder(app: AppHandle, folder: PathBuf) -> Result<Vec<Server>, String> {
    let servers = mcsm_core::scan(&folder).map_err(|e| e.to_string())?;
    let file = settings_file(&app)?;
    let mut settings = settings::load(&file).map_err(|e| e.to_string())?;
    settings.servers_folder = Some(folder);
    settings::save(&file, &settings).map_err(|e| e.to_string())?;
    Ok(servers)
}

#[tauri::command(async)]
fn list_servers(folder: PathBuf) -> Result<Vec<Server>, String> {
    mcsm_core::scan(&folder).map_err(|e| e.to_string())
}

/// Returns one status for each server, in the same order.
#[tauri::command(async)]
fn server_statuses(
    monitor: State<'_, Mutex<Monitor>>,
    servers: Vec<Server>,
) -> Result<Vec<Status>, String> {
    let mut monitor = monitor.lock().map_err(|e| e.to_string())?;
    Ok(monitor.check(&servers))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(Monitor::default()))
        .invoke_handler(tauri::generate_handler![
            load_settings,
            set_servers_folder,
            list_servers,
            server_statuses
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use mcsm_core::{Reason, Status};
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
    }
}
