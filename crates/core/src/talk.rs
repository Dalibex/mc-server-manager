//! How the app sends commands to a running server.

use std::{
    io::{self, Write},
    process::ChildStdin,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::{
    console::{self, SharedLog},
    docker::Docker,
    rcon::Rcon,
};

/// Some commands of large mods need time.
const SLOW_COMMAND: Duration = Duration::from_secs(60);
/// To write a large world to the disk.
const SLOW_SAVE: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
pub enum Talk {
    Console {
        input: Arc<Mutex<ChildStdin>>,
        log: SharedLog,
    },
    Rcon(Rcon),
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
                console::lock(log).push_command(command, "");
                let mut input = input.lock().unwrap_or_else(PoisonError::into_inner);
                input.write_all(format!("{command}\n").as_bytes())?;
                input.flush()?;
                Ok(String::new())
            }
            Self::Rcon(rcon) => rcon.run(command, limit),
            Self::Docker { docker, container } => docker
                .command(container, command, limit)
                .map_err(io::Error::other),
        }
    }

    /// Writes the whole world to the disk, and returns when it is there.
    fn save(&self) -> io::Result<()> {
        const COMMAND: &str = "save-all flush";
        // Before the text of a line there are brackets, so a player cannot write the same in the chat
        const SAVED: [&str; 2] = ["]: Saved the game", "]: Saved the world"];
        let Self::Console { log, .. } = self else {
            // The answer arrives when the world is saved
            return self.run_within(COMMAND, SLOW_SAVE).map(drop);
        };
        let first = console::lock(log).next();
        self.run(COMMAND)?;
        let start = Instant::now();
        while start.elapsed() < SLOW_SAVE {
            let log = console::lock(log);
            if SAVED.iter().any(|text| log.has_since(first, text)) {
                return Ok(());
            }
            drop(log);
            thread::sleep(Duration::from_millis(100));
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    /// Runs something while the server does not write in its world.
    pub fn while_saved<T>(
        &self,
        action: impl FnOnce() -> Result<T, WorkError>,
    ) -> Result<T, WorkError> {
        let cannot_save = |error: io::Error| WorkError::CannotSave(error.to_string());
        // Even if the answer is lost, the command can have arrived
        let saving = TurnSavingOn(self);
        self.run("save-off").map_err(cannot_save)?;
        self.save().map_err(cannot_save)?;
        let result = action();
        std::mem::forget(saving);
        self.turn_saving_on()
            .map_err(|error| WorkError::SavingIsOff(error.to_string()))?;
        result
    }

    fn turn_saving_on(&self) -> io::Result<()> {
        let mut attempts = 0;
        loop {
            attempts += 1;
            match self.run("save-on") {
                Ok(_) => return Ok(()),
                // The server has closed, so it has saved its world
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                Err(error) if attempts == 3 => return Err(error),
                Err(_) => thread::sleep(Duration::from_secs(1)),
            }
        }
    }
}

/// After an error, the server must save again too.
struct TurnSavingOn<'a>(&'a Talk);

impl Drop for TurnSavingOn<'_> {
    fn drop(&mut self) {
        let _ = self.0.turn_saving_on();
    }
}
