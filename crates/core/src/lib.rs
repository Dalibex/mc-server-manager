//! Logic of the manager. It knows nothing about Tauri, so another front end can use it later.

mod backup;
mod banner;
mod compose;
mod compose_options;
mod console;
mod crash;
mod detect;
mod docker;
mod download;
mod errors;
mod files;
mod game_assets;
mod game_items;
mod game_views;
mod history;
mod icon;
mod invite;
mod java;
mod java_download;
pub mod json_file;
mod launch;
mod log4shell;
mod manager;
mod network;
mod new_server;
mod old_games;
mod open;
mod options;
mod ping;
mod play_hours;
mod players;
mod png;
mod port;
mod process;
mod properties;
mod rcon;
mod redact;
mod servers_folder;
mod skins;
mod status;
mod talk;
mod tasks;
mod trash;
mod version;
mod visits;
mod whitelist;
mod world;

pub use backup::{Backup, Stage};
pub use banner::{remove_server_banner, save_server_banner, server_banner};
pub use compose_options::{ComposeOption, ComposeOptions, Obstacle};
pub use console::{ConsoleLines, Delays};
pub use crash::{CrashCause, CrashReport, FailedMod, ModProblem, ModProblemKind};
pub use detect::{Loader, Runtime, Server, scan};
pub use docker::DockerUsage;
pub use errors::explain;
pub use game_items::{GameItem, GameItems, GameStone, game_items, game_stone};
pub use game_views::{game_view, game_views};
pub use history::{Summary, UsageHistory, UsagePoint};
pub use icon::{IconPlace, remove_server_icon, save_server_icon, server_icon};
pub use invite::{Home, Invitation, Outside, OutsideResult, Reach};
pub use java::Java;
pub use java_download::Release;
pub use launch::{
    BackupSettings, LaunchChanges, LaunchOptions, LaunchSettings, Memory, MemorySource, Proposal,
    accept_eula, launch_options, propose, save_settings,
};
pub use log4shell::Log4Shell;
pub use manager::{
    ChatTexts, Closing, Control, Manager, NeedsApp, Recovered, Removal, ServerState, Shutdown,
    StartProblem, StartRequest, WantedStart, WorkKind, WorkResult, WorkState,
};
pub use network::Listens;
pub use new_server::{
    Arrived, CreateError, GameVersions, NameProblem, NewServer, check_name, game_versions,
};
pub use open::{Link, open_compose_file, open_file, open_folder, open_link, open_mods};
pub use options::PlayerLists;
pub use ping::Players;
pub use play_hours::PlayHour;
pub use players::{KnownPlayer, PlayerTime};
pub use port::{PortUser, port_user};
pub use servers_folder::{Offer, Place, create_servers_folder, servers_folders};
pub use skins::Skins;
pub use status::{Reason, Status, Usage};
pub use talk::WorkError;
pub use tasks::{Action, Outcome, Progress, Run, ServerTasks, StartAgain, Task, TaskState};
pub use visits::Visit;
pub use world::{WorldTimes, world_times};
