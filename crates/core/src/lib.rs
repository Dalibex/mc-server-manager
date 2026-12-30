//! Logic of the manager. It knows nothing about Tauri, so another front end can use it later.

mod compose;
mod detect;
mod docker;
mod ping;
mod properties;
mod status;

pub use detect::{Loader, Runtime, Server, scan};
pub use status::{Monitor, Reason, Status};
