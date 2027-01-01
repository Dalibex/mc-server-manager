//! The errors of the system in words that the interface can translate.

use std::io::{self, ErrorKind};

/// The interface translates the codes. The system and Docker explain the other errors.
pub fn explain(error: io::Error) -> String {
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
