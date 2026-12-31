//! Logic of the manager. It knows nothing about Tauri, so another front end can use it later.

mod backup;
mod compose;
mod console;
mod detect;
mod docker;
mod files;
mod game_items;
mod history;
mod icon;
mod java;
mod java_download;
pub mod json_file;
mod launch;
mod manager;
mod open;
mod options;
mod ping;
mod players;
mod png;
mod port;
mod process;
mod properties;
mod rcon;
mod skins;
mod status;
mod talk;
mod version;
mod world;

pub use backup::{Backup, Stage};
pub use console::ConsoleLines;
pub use detect::{Loader, Runtime, Server, scan};
pub use docker::DockerUsage;
pub use game_items::{GameItem, GameItems, game_items};
pub use history::{Summary, UsageHistory, UsagePoint};
pub use icon::{IconPlace, remove_server_icon, save_server_icon, server_icon};
pub use java::Java;
pub use java_download::Release;
pub use launch::{
    BackupSettings, LaunchOptions, LaunchSettings, Memory, MemorySource, accept_eula,
    launch_options, save_settings,
};
pub use manager::{
    Closing, Control, Manager, NeedsApp, ServerState, Shutdown, StartProblem, StartRequest,
    WorkKind, WorkResult, WorkState,
};
pub use open::{open_file, open_folder};
pub use options::PlayerLists;
pub use ping::Players;
pub use players::KnownPlayer;
pub use skins::Skins;
pub use status::{Reason, Status, Usage};
pub use talk::WorkError;
pub use world::{WorldTimes, world_times};
