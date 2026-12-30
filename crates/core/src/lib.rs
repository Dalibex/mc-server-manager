//! Logic of the manager. It knows nothing about Tauri, so another front end can use it later.

mod compose;
mod detect;
mod properties;

pub use detect::{Loader, Runtime, Server, scan};
