//! Logic of the manager. It knows nothing about Tauri, so another front end can use it later.

mod compose;
mod console;
mod detect;
mod docker;
mod java;
pub mod json_file;
mod launch;
mod manager;
mod ping;
mod process;
mod properties;
mod rcon;
mod status;
mod version;

pub use console::ConsoleLines;
pub use detect::{Loader, Runtime, Server, scan};
pub use java::Java;
pub use launch::{
    LaunchOptions, LaunchSettings, Memory, MemorySource, accept_eula, options, save_settings,
};
pub use manager::{Closing, Control, Manager, ServerState, StartProblem, StartRequest};
pub use status::{Reason, Status};
