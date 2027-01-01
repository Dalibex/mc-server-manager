//! The text that a server writes, wherever it comes from.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::process::hide_window;

/// The lines that the app keeps for each server.
const LINES: usize = 2000;
/// The game writes it only if nobody else has the port.
const RCON_IS_OPEN: &str = "RCON running on";
/// The game writes it when players can join.
pub const LOADED: &str = "Done (";
/// The end of a large log file is enough.
const FILE_BYTES: u64 = 256 * 1024;

/// The last lines of one console. Each line has a number, so that the interface asks only for
/// the new ones.
#[derive(Debug)]
pub struct Log {
    /// It tells one console from the next one of the same server.
    id: u64,
    lines: VecDeque<String>,
    /// The number of the first line that is still here.
    first: u64,
    /// The server said that its remote console is open. That line can be gone after a while.
    pub has_opened_rcon: bool,
    /// The server has loaded its world. That line can be gone too.
    pub has_loaded: bool,
    /// The process has ended, so nobody writes here any more.
    pub is_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConsoleLines {
    /// With a different number, the lines replace the earlier ones.
    pub id: u64,
    pub lines: Vec<String>,
    /// The number to ask with the next time.
    pub next: u64,
}

pub type SharedLog = Arc<Mutex<Log>>;

pub fn lock(log: &SharedLog) -> MutexGuard<'_, Log> {
    log.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for Log {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            lines: VecDeque::new(),
            first: 0,
            has_opened_rcon: false,
            has_loaded: false,
            is_closed: false,
        }
    }
}

impl Log {
    pub fn push(&mut self, line: &str) {
        if self.lines.len() == LINES {
            self.lines.pop_front();
            self.first += 1;
        }
        let line = without_colors(line);
        let says = |start| message(&line).is_some_and(|text| text.starts_with(start));
        self.has_opened_rcon |= says(RCON_IS_OPEN);
        self.has_loaded |= says(LOADED);
        self.lines.push_back(line);
    }

    pub fn since(&self, id: u64, number: u64) -> ConsoleLines {
        let number = if id == self.id { number } else { 0 };
        let skipped = usize::try_from(number.saturating_sub(self.first)).unwrap_or(usize::MAX);
        ConsoleLines {
            id: self.id,
            lines: self.lines.iter().skip(skipped).cloned().collect(),
            next: self.next(),
        }
    }

    pub fn next(&self) -> u64 {
        self.first + self.lines.len() as u64
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// Whether the server has written one of the messages from that number on. Before a message
    /// there are brackets, and a player cannot write in the same place.
    pub fn has_message_since(&self, number: u64, messages: &[&str]) -> bool {
        let skipped = usize::try_from(number.saturating_sub(self.first)).unwrap_or(usize::MAX);
        let mut lines = self.lines.iter().skip(skipped);
        lines.any(|line| {
            message(line).is_some_and(|text| messages.iter().any(|one| text.starts_with(one)))
        })
    }
}

/// What the server says in a line, without the brackets before it.
pub fn message(line: &str) -> Option<&str> {
    line.split_once("]: ").map(|(_, message)| message)
}

/// Reads a stream until it ends. A program stops when nobody reads its output.
pub fn follow(stream: Option<impl Read + Send + 'static>, log: &SharedLog) -> JoinHandle<()> {
    let log = Arc::clone(log);
    thread::spawn(move || {
        let Some(stream) = stream else { return };
        let mut stream = BufReader::new(stream);
        let mut line = Vec::new();
        while matches!(stream.read_until(b'\n', &mut line), Ok(length) if length > 0) {
            lock(&log).push(&String::from_utf8_lossy(&line));
            line.clear();
        }
    })
}

/// The output of `docker logs`, while the interface shows it.
pub struct DockerLog {
    process: Child,
    pub log: SharedLog,
    pub used: Instant,
    opened: Instant,
}

impl DockerLog {
    pub fn open(mut command: Command) -> io::Result<Self> {
        hide_window(&mut command);
        let mut process = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let log = SharedLog::default();
        follow(process.stdout.take(), &log);
        follow(process.stderr.take(), &log);
        Ok(Self {
            process,
            log,
            used: Instant::now(),
            opened: Instant::now(),
        })
    }

    /// Docker closes it when the container stops. The app waits a moment before it opens it
    /// again, so that a Docker that fails does not make it start many processes.
    pub fn can_open_again(&mut self) -> bool {
        self.opened.elapsed() > Duration::from_secs(3)
            && !matches!(self.process.try_wait(), Ok(None))
    }
}

impl Drop for DockerLog {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The `logs/latest.log` file of a server that another program started, or that is closed.
#[derive(Debug)]
pub struct LogFile {
    file: PathBuf,
    /// The beginning of the file. The server writes another file each time that it starts.
    start: Vec<u8>,
    offset: u64,
    unfinished: Vec<u8>,
    pub log: Log,
}

impl LogFile {
    pub fn new(data: &Path) -> Self {
        Self {
            file: data.join("logs/latest.log"),
            start: Vec::new(),
            offset: 0,
            unfinished: Vec::new(),
            log: Log::default(),
        }
    }

    /// Reads what the server has written since the last time.
    pub fn update(&mut self) -> io::Result<()> {
        let mut file = match fs::metadata(&self.file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            // A pipe would wait for ever
            Ok(metadata) if !metadata.is_file() => return Ok(()),
            _ => File::open(&self.file)?,
        };
        let length = file.metadata()?.len();
        let mut start = Vec::new();
        file.by_ref().take(200).read_to_end(&mut start)?;
        if length < self.offset || !start.starts_with(&self.start) {
            self.log = Log::default();
            self.offset = 0;
            self.unfinished.clear();
        }
        self.start = start;
        let is_first_line_cut = self.offset == 0 && length > FILE_BYTES;
        if is_first_line_cut {
            self.offset = length - FILE_BYTES;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let read = file.take(FILE_BYTES).read_to_end(&mut self.unfinished)?;
        self.offset += read as u64;
        let mut lines = self.unfinished.split_inclusive(|byte| *byte == b'\n');
        if is_first_line_cut {
            lines.next();
        }
        let mut rest = Vec::new();
        for line in lines {
            if line.ends_with(b"\n") {
                self.log.push(&String::from_utf8_lossy(line));
            } else {
                rest = line.to_vec();
            }
        }
        self.unfinished = rest;
        Ok(())
    }
}

/// Removes the color codes of a terminal and of the game, and the end of the line.
pub fn without_colors(line: &str) -> String {
    let mut clean = String::with_capacity(line.len());
    let mut letters = line.trim_end().chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' => {
                if letters.next_if_eq(&'[').is_some() {
                    // The code ends with a letter
                    for letter in letters.by_ref() {
                        if letter.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
            }
            '§' => {
                letters.next();
            }
            '\r' => {}
            letter => clean.push(letter),
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, OpenOptions},
        io::Write,
    };

    use super::*;

    #[test]
    fn gives_only_the_new_lines() {
        let mut log = Log::default();
        log.push("one\r\n");
        log.push("\u{1b}[33;1mtwo\u{1b}[m §6gold");
        let all = log.since(0, 0);
        assert_eq!(all.lines, ["one", "two gold"]);
        assert!(!log.has_opened_rcon);
        log.push("[12:00:00] [Server thread/INFO]: <Ana> ]: RCON running on 0.0.0.0:25575");
        assert!(!log.has_opened_rcon);
        log.push("[12:00:00] [Server thread/INFO]: RCON running on 0.0.0.0:25575");
        assert!(log.has_opened_rcon);
        let all = log.since(0, 0);
        log.push("> list");
        log.push("There are 0 players");
        let new = log.since(all.id, all.next);
        assert_eq!(new.lines, ["> list", "There are 0 players"]);
        assert!(log.since(new.id, new.next).lines.is_empty());

        for number in 0..LINES {
            log.push(&number.to_string());
        }
        let late = log.since(new.id, new.next);
        assert_eq!(late.lines.len(), LINES);
        assert_eq!(late.lines[0], "0");
        // Another console of the same server
        assert_eq!(Log::default().since(new.id, new.next).next, 0);
    }

    #[test]
    fn follows_the_file_of_a_server_and_notices_a_new_one() {
        let data = tempfile::tempdir().unwrap();
        let mut file = LogFile::new(data.path());
        file.update().unwrap();
        assert!(file.log.since(0, 0).lines.is_empty());

        fs::create_dir(data.path().join("logs")).unwrap();
        let path = data.path().join("logs/latest.log");
        fs::write(&path, "[10:00] start\n[10:01] half").unwrap();
        file.update().unwrap();
        let first = file.log.since(0, 0);
        assert_eq!(first.lines, ["[10:00] start"]);
        let mut append = OpenOptions::new().append(true).open(&path).unwrap();
        append.write_all(b" a line\n").unwrap();
        file.update().unwrap();
        let more = file.log.since(first.id, first.next);
        assert_eq!(more.lines, ["[10:01] half a line"]);

        // The new file can be longer than what the app had read
        fs::write(&path, "[11:00] start\n".repeat(20)).unwrap();
        file.update().unwrap();
        let new = file.log.since(more.id, more.next);
        assert_ne!(new.id, more.id);
        assert_eq!(new.lines.len(), 20);

        // Only the end of a large file, without half a line
        let long = format!("{}\n", "x".repeat(99)).repeat(5000);
        fs::write(&path, long).unwrap();
        file.update().unwrap();
        let end = file.log.since(0, 0);
        assert_eq!(end.lines.len(), LINES);
        assert!(end.lines.iter().all(|line| line.len() == 99));
    }
}
