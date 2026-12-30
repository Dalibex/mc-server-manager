mod settings;

use std::path::PathBuf;

use mcsm_core::Server;
use settings::Settings;
use tauri::{AppHandle, Manager};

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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            load_settings,
            set_servers_folder,
            list_servers
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
