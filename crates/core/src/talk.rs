//! How the app sends commands to a running server.

use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::ChildStdin,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::{
    console::{self, SAVES_ALREADY_ON, SAVES_OFF, SAVES_ON, SharedLog},
    docker::Docker,
    files,
    rcon::{self, Rcon},
    status::started,
    version::numbers,
};

/// Some commands of large mods need time.
pub const SLOW_COMMAND: Duration = Duration::from_secs(60);
/// To write a large world to the disk.
const SLOW_SAVE: Duration = Duration::from_secs(5 * 60);

/// A server that closes stops listening some time before its process ends, and until then nobody
/// knows whether it closes or only fails.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });

const CLOSING: [&str; 2] = ["Stopping server", "Stopping the server"];

/// What the user wrote, as the server reads it.
pub fn command_of(text: &str) -> io::Result<&str> {
    let command = text.trim().trim_start_matches('/');
    if command.is_empty() || command.contains(['\n', '\r']) || command.starts_with('-') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(command)
}

/// The command that writes a text in the chat. `say` puts the names of the players in the place of
/// a word such as `@a`, and `tellraw` leaves the text as it is. Before 1.7.2, there is no `tellraw`.
pub fn chat(text: &str, version: Option<&str>) -> String {
    // A server with Docker can say `LATEST`
    let version = version.map(numbers).unwrap_or_default();
    let has_tellraw = version.is_empty() || version[..] >= [1, 7, 2][..];
    if text.contains('@') && has_tellraw {
        let text = serde_json::json!({ "text": format!("[Server] {text}") });
        format!("tellraw @a {text}")
    } else {
        format!("say {text}")
    }
}

#[derive(Clone)]
pub enum Talk {
    Console {
        input: Arc<Mutex<ChildStdin>>,
        log: SharedLog,
    },
    Rcon {
        rcon: Rcon,
        process: Option<u32>,
    },
    Docker {
        docker: Docker,
        container: String,
    },
}

/// Why a backup or a restore failed. The interface translates the codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "camelCase")]
pub enum WorkError {
    /// The server did not save its world, so there is no backup.
    CannotSave(String),
    /// Another server with the same world is open. The text is its name.
    WorldInUse(String),
    /// Without Docker, the app does not know whether the server is open.
    DockerClosed,
    /// Docker or the server opened, or somebody wrote in the world, during a work that needs all
    /// of them quiet.
    WorldChanged,
    /// The server does not save by itself since the backup. It is the most urgent one.
    SavingIsOff(String),
    DiskFull,
    Other(String),
}

impl From<io::Error> for WorkError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull => Self::DiskFull,
            _ => Self::Other(error.to_string()),
        }
    }
}

impl Talk {
    /// Sends a command. The answer is empty if it arrives in the console instead.
    pub fn run(&self, command: &str) -> io::Result<String> {
        self.run_within(command, SLOW_COMMAND)
    }

    fn run_within(&self, command: &str, limit: Duration) -> io::Result<String> {
        match self {
            Self::Console { input, log } => {
                console::lock(log).push(&format!("> {command}"));
                let mut input = input.lock().unwrap_or_else(PoisonError::into_inner);
                input.write_all(format!("{command}\n").as_bytes())?;
                input.flush()?;
                Ok(String::new())
            }
            Self::Rcon { rcon, .. } => rcon.run(command, limit),
            Self::Docker { docker, container } => docker
                .command(container, command, limit)
                .map_err(io::Error::other),
        }
    }

    /// Writes the whole world to the disk, and returns when it is there.
    ///
    /// Until Minecraft 1.12, another thread can still write the blocks after that answer. From 1.5, the
    /// game says before it that they are written. The result is whether nobody has to write anything.
    pub fn save(&self) -> io::Result<bool> {
        const COMMAND: &str = "save-all flush";
        const NEW: &str = "Saved the game";
        // The last one is from before Minecraft 1.3
        const SAVED: [&str; 3] = [NEW, "Saved the world", "Save complete"];
        const WRITTEN: [&str; 3] = [NEW, "Flushing completed", "commands.save.flushEnd"];
        const FAILED: [&str; 1] = ["Unable to save the game"];
        let failed = || io::Error::other(FAILED[0]);
        let Self::Console { log, .. } = self else {
            // The answer arrives when the world is saved
            let answer = self.run_within(COMMAND, SLOW_SAVE)?;
            let says = |texts: &[&str]| texts.iter().any(|text| answer.contains(text));
            return if says(&SAVED) {
                Ok(says(&WRITTEN))
            } else {
                Err(failed())
            };
        };
        let first = console::lock(log).next();
        self.run(COMMAND)?;
        let start = Instant::now();
        while start.elapsed() < SLOW_SAVE {
            let log = console::lock(log);
            if log.has_whole_message_since(first, &SAVED) {
                return Ok(log.has_whole_message_since(first, &WRITTEN));
            }
            if log.has_message_since(first, &FAILED) {
                return Err(failed());
            }
            if log.is_closed || log.has_message_since(first, &CLOSING) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            drop(log);
            thread::sleep(Duration::from_millis(100));
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    /// It changes when the server closes and opens again. Without a value, the app cannot tell.
    fn identity(&self) -> Option<String> {
        match self {
            // The app started it, and `turn_saving_on` notices when it closes
            Self::Console { .. } => Some(String::new()),
            Self::Rcon { process, .. } => {
                let time = process.and_then(started);
                Some(time.map_or_else(|| "closed".into(), |time| time.to_string()))
            }
            Self::Docker { docker, container } => (0..3).find_map(|attempt| {
                thread::sleep(Duration::from_secs(attempt));
                docker.started(container).ok()
            }),
        }
    }

    /// Runs something while the server does not write in its world. `marker` is a file that
    /// exists while the server does not save by itself, in case the app does not come back.
    ///
    /// With `CannotSave` or `WorldChanged`, the result of `action` is not good, because the server
    /// wrote its world in the middle.
    pub fn while_saved(
        &self,
        marker: &Path,
        action: impl FnOnce() -> Result<(), WorkError>,
    ) -> Result<(), WorkError> {
        let cannot_save = |error: io::Error| WorkError::CannotSave(error.to_string());
        let before = self.identity();
        let had_marker = marker.exists();
        files::replace(marker, "")?;
        // Even if the answer is lost, the command can have arrived
        let mut saving = TurnSavingOn {
            talk: self,
            marker,
            is_done: false,
        };
        if let Err(error) = self.turn_saving_off() {
            // The server saves as before, so there is nothing to repair
            saving.is_done = self.never_arrived(&error);
            if saving.is_done && !had_marker {
                let _ = fs::remove_file(marker);
            }
            return Err(cannot_save(error));
        }
        if !self.save().map_err(cannot_save)? {
            // Nobody can tell when the last block is written, and the backup would look good
            return Err(WorkError::CannotSave("code:savesLate".into()));
        }
        let result = action();
        saving.is_done = true;
        let was_off = self.turn_saving_on(marker);
        let after = self.identity();
        if before.is_none() || after.is_none() {
            // Docker can have closed, and the server with it. The marker stays if the server has
            // not answered, so the app tries again later.
            return Err(closed());
        }
        if before != after {
            // The new process saves by itself, even if it does not answer yet
            let _ = fs::remove_file(marker);
            return Err(closed());
        }
        let was_off = was_off?;
        result?;
        if !was_off {
            // Somebody turned it on in the game, and it can have saved since then
            return Err(WorkError::WorldChanged);
        }
        Ok(())
    }

    /// Lets the server save by itself again, and removes the marker. Returns whether it did not
    /// save by itself until now.
    fn turn_saving_on(&self, marker: &Path) -> Result<bool, WorkError> {
        self.try_saving_on(marker, 3, PATIENCE)
    }

    /// The same for a server that the app looks at again each minute, so one attempt is enough.
    pub fn repair_saving(&self, marker: &Path) -> Result<(), WorkError> {
        self.try_saving_on(marker, 1, Duration::ZERO).map(drop)
    }

    fn try_saving_on(
        &self,
        marker: &Path,
        least_attempts: u32,
        patience: Duration,
    ) -> Result<bool, WorkError> {
        let start = Instant::now();
        let mut attempts = 0;
        let result = loop {
            attempts += 1;
            match self.ask_to_save_again() {
                // If the first answer was lost, the order of the app was the one that did it
                Ok(was_off) => break Ok(was_off || attempts > 1),
                Err(error) if self.has_closed(&error) => break Err(closed()),
                Err(error) if attempts >= least_attempts && start.elapsed() >= patience => {
                    return Err(WorkError::SavingIsOff(error.to_string()));
                }
                Err(_) => thread::sleep(Duration::from_secs(1)),
            }
        };
        let _ = fs::remove_file(marker);
        result
    }

    /// Whether an error means that the server has not received a command.
    fn never_arrived(&self, error: &io::Error) -> bool {
        match self {
            Self::Console { .. } => false,
            Self::Rcon { .. } => rcon::never_arrived(error),
            Self::Docker { .. } => {
                let text = error.to_string().to_lowercase();
                ["connection refused", "is not running"]
                    .iter()
                    .any(|sign| text.contains(sign))
            }
        }
    }

    /// Whether an error means that the server is no longer there, or that it says that it closes.
    fn has_closed(&self, error: &io::Error) -> bool {
        match self {
            Self::Console { .. } => error.kind() == io::ErrorKind::BrokenPipe,
            Self::Rcon { process, .. } => process.and_then(started).is_none(),
            Self::Docker { .. } => error.to_string().contains("is not running"),
        }
    }
}

impl Talk {
    /// Returns when the game has read the order. The game runs its commands in turn, so an earlier
    /// save has ended then, and nobody takes its answer as the one of the next save.
    fn turn_saving_off(&self) -> io::Result<()> {
        const COMMAND: &str = "save-off";
        let Self::Console { log, .. } = self else {
            return self.run(COMMAND).map(drop);
        };
        let first = console::lock(log).next();
        self.run(COMMAND)?;
        let start = Instant::now();
        // A server with other words does not lose its backups because of them
        while start.elapsed() < SLOW_SAVE {
            let log = console::lock(log);
            if log.has_message_since(first, &SAVES_OFF) {
                break;
            }
            if log.is_closed || log.has_message_since(first, &CLOSING) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            drop(log);
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    /// A server that is closing accepts a command in its console, but it does not answer. Returns
    /// whether the server did not save by itself until now.
    fn ask_to_save_again(&self) -> io::Result<bool> {
        const COMMAND: &str = "save-on";
        let Self::Console { log, .. } = self else {
            return Ok(!self.run(COMMAND)?.contains(SAVES_ALREADY_ON));
        };
        let first = console::lock(log).next();
        self.run(COMMAND)?;
        let start = Instant::now();
        while start.elapsed() < SLOW_COMMAND {
            let log = console::lock(log);
            if log.has_message_since(first, &SAVES_ON) {
                return Ok(true);
            }
            if log.has_message_since(first, &[SAVES_ALREADY_ON]) {
                return Ok(false);
            }
            if log.is_closed || log.has_message_since(first, &CLOSING) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            drop(log);
            thread::sleep(Duration::from_millis(100));
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn closed() -> WorkError {
    WorkError::CannotSave("code:closed".into())
}

/// After an error, the server must save again too.
struct TurnSavingOn<'a> {
    talk: &'a Talk,
    marker: &'a Path,
    is_done: bool,
}

impl Drop for TurnSavingOn<'_> {
    fn drop(&mut self) {
        if !self.is_done {
            let _ = self.talk.turn_saving_on(self.marker);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_arrives_in_the_chat_as_the_user_wrote_it() {
        assert_eq!(chat("Hola a todos", None), "say Hola a todos");
        assert_eq!(chat("Hola @a", Some("1.6.4")), "say Hola @a");
        assert_eq!(chat("Hola @a", Some("LATEST")), chat("Hola @a", None));
        assert_eq!(
            chat(r#"Ask "Bob" or @a \ now"#, Some("1.7.10")),
            r#"tellraw @a {"text":"[Server] Ask \"Bob\" or @a \\ now"}"#
        );
    }
}
