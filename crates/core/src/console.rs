//! The text that a server writes, wherever it comes from.

use std::{
    collections::VecDeque,
    fs::File,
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
/// Every server is late right after it opens, so those delays say nothing.
const WARM_UP: Duration = Duration::from_secs(60);
/// How long a delay counts as a recent one. The texts of the interface say this time.
const RECENT: Duration = Duration::from_secs(10 * 60);
/// After a longer delay, the computer has slept, so its length says nothing. By default, the game ends
/// itself if it hangs for this long.
const LONGEST_DELAY_MS: u64 = 60_000;

/// What the game says about its own saves.
pub const SAVES_OFF: [&str; 5] = [
    "Automatic saving is now disabled",
    "Saving is already turned off",
    // Before Minecraft 1.13
    "Turned off world auto-saving",
    "Disabled level saving",
    "Disabling level saving",
];
pub const SAVES_ON: [&str; 4] = [
    "Automatic saving is now enabled",
    // Before Minecraft 1.13
    "Turned on world auto-saving",
    "Enabled level saving",
    "Enabling level saving",
];
pub const SAVES_ALREADY_ON: &str = "Saving is already turned on";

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
    /// When the server said that players can join.
    opened: Option<Instant>,
    /// When the game said each time that it was late, in the last minutes, and how many milliseconds,
    /// or zero if the computer has slept. Their lines can be gone.
    recent_delays: VecDeque<(Instant, u64)>,
    all_delays: u32,
    /// Since when the server does not save by itself.
    saves_off: Option<Instant>,
}

/// A program that copies the world also turns the saves off, and it needs some time.
const LONG_WITHOUT_SAVES: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 10 * 60 });

/// How many times the game has said that it cannot keep up. It says it when it is two seconds late,
/// and at most once every 15 seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delays {
    /// In the last 10 minutes.
    pub recent: u32,
    /// The longest of the recent ones, except when the computer has slept.
    pub longest_ms: u64,
    pub since_start: u32,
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
            opened: None,
            recent_delays: VecDeque::new(),
            all_delays: 0,
            saves_off: None,
        }
    }
}

impl Log {
    pub fn push(&mut self, line: &str) {
        self.push_at(line, Instant::now());
    }

    /// `now` is when the line arrived.
    pub(crate) fn push_at(&mut self, line: &str, now: Instant) {
        let line = without_colors(line);
        if is_noise(&line) {
            return;
        }
        if self.lines.len() == LINES {
            self.lines.pop_front();
            self.first += 1;
        }
        let says = |start| message(&line).is_some_and(|text| text.starts_with(start));
        self.has_opened_rcon |= says(RCON_IS_OPEN);
        self.has_loaded |= says(LOADED);
        if has_opened(&line) {
            self.opened.get_or_insert(now);
        } else if let Some(ms) = delay_of(&line)
            && self.has_warmed_up(now)
        {
            let length = if ms <= LONGEST_DELAY_MS { ms } else { 0 };
            self.recent_delays.retain(|(time, _)| is_recent(*time, now));
            self.recent_delays.push_back((now, length));
            self.all_delays = self.all_delays.saturating_add(1);
        }
        match saves_in(&line) {
            Some(true) => self.saves_off = None,
            Some(false) => {
                self.saves_off.get_or_insert(now);
            }
            None => {}
        }
        self.lines.push_back(line);
    }

    /// How often the game has been late. It is nothing until the server has been open for a minute,
    /// because nobody can tell before.
    pub fn delays(&self, now: Instant) -> Option<Delays> {
        if !self.has_warmed_up(now) {
            return None;
        }
        let recent = self.recent_delays.iter();
        let recent: Vec<_> = recent
            .filter(|(time, _)| is_recent(*time, now))
            .map(|(_, ms)| *ms)
            .collect();
        Some(Delays {
            recent: u32::try_from(recent.len()).unwrap_or(u32::MAX),
            longest_ms: recent.into_iter().max().unwrap_or_default(),
            since_start: self.all_delays,
        })
    }

    /// Whether the server does not save by itself since some minutes ago, because somebody told it so.
    pub fn saves_are_off(&self, now: Instant) -> bool {
        self.saves_off
            .is_some_and(|time| now.saturating_duration_since(time) >= LONG_WITHOUT_SAVES)
    }

    fn has_warmed_up(&self, now: Instant) -> bool {
        self.opened
            .is_some_and(|time| now.saturating_duration_since(time) >= WARM_UP)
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

    /// Whether the server has written something that begins with one of the messages, from that number
    /// on. Before a message there are brackets, and a player cannot write in the same place.
    pub fn has_message_since(&self, number: u64, messages: &[&str]) -> bool {
        self.messages_since(number)
            .any(|text| messages.iter().any(|one| text.starts_with(one)))
    }

    /// The same, for messages with nothing more. Without account check, the name of a player can have
    /// any words, and the server writes it at the beginning when they come in.
    pub fn has_whole_message_since(&self, number: u64, messages: &[&str]) -> bool {
        self.messages_since(number)
            .any(|text| messages.contains(&text.trim_end_matches('.')))
    }

    fn messages_since(&self, number: u64) -> impl Iterator<Item = &str> {
        let skipped = usize::try_from(number.saturating_sub(self.first)).unwrap_or(usize::MAX);
        let lines = self.lines.iter().skip(skipped);
        lines.filter_map(|line| message(line))
    }
}

/// What the server says in a line, without the brackets before it. From Minecraft 26.3, it also says
/// that the message is not of a player.
pub fn message(line: &str) -> Option<&str> {
    old_message(line).or_else(|| {
        let (_, message) = line.split_once("]: ")?;
        Some(message.strip_prefix("System chat: ").unwrap_or(message))
    })
}

/// Before 1.7, a line is `2013-06-28 12:00:00 [INFO] message`. Until 1.2, the answer to a command
/// also says who wrote it.
fn old_message(line: &str) -> Option<&str> {
    const DATE: &[u8] = b"0000-00-00 00:00:00 ";
    let (date, rest) = line.split_at_checked(DATE.len())?;
    let is_date = date.bytes().zip(DATE).all(|(letter, shape)| match shape {
        b'0' => letter.is_ascii_digit(),
        _ => letter == *shape,
    });
    let (level, message) = rest.strip_prefix('[')?.split_once("] ")?;
    let is_level = level.bytes().all(|letter| letter.is_ascii_uppercase());
    (is_date && is_level).then(|| message.strip_prefix("CONSOLE: ").unwrap_or(message))
}

/// Whether a server from before 1.7 wrote the line.
pub fn is_old(line: &str) -> bool {
    old_message(line).is_some()
}

/// A command that the user writes begins with something else.
pub fn is_of_server(line: &str) -> bool {
    line.starts_with('[') || is_old(line)
}

/// What a server from before 1.7 says each time that the app asks for its status. For a player, it
/// has a name in the place of the address.
fn is_noise(line: &str) -> bool {
    old_message(line).is_some_and(|text| {
        text == "Reached end of stream for /127.0.0.1"
            || (text.starts_with("/127.0.0.1:") && text.ends_with(" lost connection"))
    })
}

/// Whether a line of the server is `Done (12.345s)! For help, type "help"`, which it writes when
/// players can join.
fn has_opened(line: &str) -> bool {
    is_of_server(line)
        && message(line).is_some_and(|text| text.starts_with("Done (") && text.contains("For help"))
}

/// How late the game says that it is, in milliseconds, in a line such as `[12:00:00] [Server
/// thread/WARN]: Can't keep up! Is the server overloaded? Running 2345ms or 46 ticks behind`. Before
/// Minecraft 1.13 it has other words.
///
/// The chat is never a warning, and a command that the user writes does not begin with a bracket.
/// Other warnings begin with the name of a player or of a boat, which can have any words, so the
/// whole message has to be right.
fn delay_of(line: &str) -> Option<u64> {
    // Before 1.7, it does not say how long
    if old_message(line).is_some_and(|text| text.starts_with("Can't keep up!")) {
        return Some(0);
    }
    const NEW: &str = "Can't keep up! Is the server overloaded? Running ";
    const OLD: &str =
        "Can't keep up! Did the system time change, or is the server overloaded? Running ";
    let (before, text) = line.strip_prefix('[')?.split_once("]: ")?;
    let (time, ticks) = if let Some(rest) = text.strip_prefix(NEW) {
        rest.strip_suffix(" ticks behind")?.split_once("ms or ")?
    } else {
        let rest = text.strip_prefix(OLD)?.strip_suffix(" tick(s)")?;
        rest.split_once("ms behind, skipping ")?
    };
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_right = before.contains("WARN") && is_number(time) && is_number(ticks);
    is_right.then(|| time.parse().ok())?
}

/// Whether the server saves by itself from this line on, if the line says it. For a command that
/// somebody writes in the game, the line is `[Ana: Automatic saving is now disabled]`. The chat has the
/// name in another place, and a name has no brackets.
fn saves_in(line: &str) -> Option<bool> {
    let text = message(line).filter(|_| is_of_server(line))?;
    let of_somebody = text
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']')?.split_once(": "))
        .filter(|(name, _)| !name.contains(['[', ']']));
    let text = of_somebody.map_or(text, |(_, text)| text);
    let is_one_of = |messages: &[&str]| messages.iter().any(|one| text.starts_with(one));
    if is_one_of(&SAVES_OFF) {
        return Some(false);
    }
    (is_one_of(&SAVES_ON) || is_one_of(&[SAVES_ALREADY_ON])).then_some(true)
}

fn is_recent(time: Instant, now: Instant) -> bool {
    now.saturating_duration_since(time) <= RECENT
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

/// The file with the log of a server that another program started, or that is closed.
#[derive(Debug)]
pub struct LogFile {
    data: PathBuf,
    /// The beginning of the file. Since 1.7, the server writes another file each time that it starts.
    start: Vec<u8>,
    offset: u64,
    unfinished: Vec<u8>,
    pub log: Log,
}

impl LogFile {
    pub fn new(data: &Path) -> Self {
        Self {
            data: data.to_owned(),
            start: Vec::new(),
            offset: 0,
            unfinished: Vec::new(),
            log: Log::default(),
        }
    }

    /// Reads what the server has written since the last time.
    pub fn update(&mut self) -> io::Result<()> {
        // The second one is from before 1.7, and stays there after an update
        let names = ["logs/latest.log", "server.log"];
        let mut files = names.map(|name| self.data.join(name)).into_iter();
        let Some(path) = files.find(|file| file.exists()) else {
            return Ok(());
        };
        // A pipe would wait for ever
        if !path.is_file() {
            return Ok(());
        }
        let mut file = File::open(path)?;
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
    fn knows_when_an_old_server_opens_saves_and_goes_late() {
        const DATE: &str = "2027-01-01 00:36:42";
        assert!(has_opened(&format!(
            "{DATE} [INFO] Done (2,546s)! For help, type \"help\""
        )));
        assert!(!has_opened(&format!(
            "{DATE} [INFO] <Ana> Done (1s)! For help"
        )));
        let saves = |text: &str| saves_in(&format!("{DATE} [INFO] {text}"));
        assert_eq!(saves("Turned off world auto-saving"), Some(false));
        assert_eq!(saves("CONSOLE: Enabling level saving.."), Some(true));
        assert_eq!(saves("<Ana> Turned off world auto-saving"), None);
        // It does not say how long
        let late = "Can't keep up! Did the system time change, or is the server overloaded?";
        assert_eq!(delay_of(&format!("{DATE} [WARNING] {late}")), Some(0));
        assert_eq!(delay_of(&format!("{DATE} [INFO] <Ana> {late}")), None);
    }

    #[test]
    fn understands_the_lines_of_an_old_server() {
        let mut log = Log::default();
        let says = |line: &str, message: &str| {
            let mut log = Log::default();
            log.push(line);
            log.has_message_since(0, &[message])
        };
        assert!(says(
            "2027-01-01 00:36:35 [INFO] Done (2,546s)! For help",
            "Done ("
        ));
        assert!(says(
            "2027-01-01 00:36:42 [INFO] CONSOLE: Save complete.",
            "Save complete"
        ));
        assert!(says(
            "[00:36:42] [Server thread/INFO]: Saved the world",
            "Saved the world"
        ));
        // A player cannot speak for the server
        for line in [
            "2027-01-01 00:36:42 [INFO] <Ana> ]: Saved the world",
            "2027-01-01 00:36:42 [INFO] <Ana> [INFO] Saved the world",
            "2027-01-01 00:36:42 [INFO] <Ana> CONSOLE: Saved the world",
            "ñandú 2027-01-01 00:36 [INFO] Saved the world",
        ] {
            assert!(!says(line, "Saved the world"), "{line}");
        }

        let mut named = Log::default();
        named.push("[00:36:42] [Server thread/INFO]: Saved the world[/1.2.3.4:5] logged in");
        assert!(!named.has_whole_message_since(0, &["Saved the world"]));
        named.push("2027-01-01 00:36:42 [INFO] CONSOLE: Save complete.");
        assert!(named.has_whole_message_since(0, &["Saved the world", "Save complete"]));

        log.push("2027-01-01 00:36:42 [SEVERE] Reached end of stream for /127.0.0.1");
        log.push("2027-01-01 00:36:42 [INFO] /127.0.0.1:56584 lost connection");
        assert_eq!(log.iter().count(), 0);
        log.push("2027-01-01 00:36:42 [SEVERE] Reached end of stream for /192.168.1.5");
        log.push("2027-01-01 00:36:42 [INFO] Ana lost connection: disconnect.quitting");
        assert_eq!(log.iter().count(), 2);
    }

    #[test]
    fn understands_the_answers_of_every_version() {
        const SAVED: [&str; 1] = ["Saved the game"];
        let says = |line: &str| {
            let mut log = Log::default();
            log.push(line);
            log.has_message_since(0, &SAVED)
        };
        // The second one is from Minecraft 26.3
        assert!(says("[12:00:00] [Server thread/INFO]: Saved the game"));
        assert!(says(
            "[12:00:00] [Server thread/INFO]: System chat: Saved the game"
        ));
        for line in [
            "[12:00:00] [Server thread/INFO]: <Ana> System chat: Saved the game",
            "[12:00:00] [Server thread/INFO]: [Not Secure] [Server] System chat: Saved the game",
        ] {
            assert!(!says(line), "{line}");
        }
    }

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

    const OPEN: &str = r#"[12:00:00] [Server thread/INFO]: Done (12.345s)! For help, type "help""#;
    const DELAY: &str = "[12:00:00] [Server thread/WARN]: Can't keep up! Is the server overloaded? \
                         Running 2345ms or 46 ticks behind";

    /// A log with a server that has been open since `start`.
    fn open_log(start: Instant) -> Log {
        let mut log = Log::default();
        log.push_at(OPEN, start);
        log
    }

    fn counts(log: &Log, now: Instant) -> Option<(u32, u32)> {
        let delays = log.delays(now)?;
        Some((delays.recent, delays.since_start))
    }

    #[test]
    fn counts_the_delays_of_the_last_minutes_and_since_the_start() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut log = open_log(start);
        assert_eq!(counts(&log, after(60)), Some((0, 0)));
        log.push_at(DELAY, after(100));
        log.push_at(DELAY, after(130));
        assert_eq!(counts(&log, after(130)), Some((2, 2)));
        // Ten minutes after each one
        assert_eq!(counts(&log, after(700)), Some((2, 2)));
        assert_eq!(counts(&log, after(701)), Some((1, 2)));
        assert_eq!(counts(&log, after(731)), Some((0, 2)));
        log.push_at(DELAY, after(900));
        assert_eq!(counts(&log, after(900)), Some((1, 3)));
        assert_eq!(log.recent_delays.len(), 1, "it forgets the old ones");

        // The console only keeps the last lines
        for _ in 0..LINES {
            log.push_at(
                "[12:00:00] [Server thread/INFO]: Ana joined the game",
                after(901),
            );
        }
        assert_eq!(counts(&log, after(901)), Some((1, 3)));
    }

    #[test]
    fn the_first_minute_of_a_server_does_not_count() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut log = Log::default();
        // A large modpack can need minutes to open
        log.push_at("[12:00:00] [main/INFO]: Loading 250 mods", start);
        assert_eq!(counts(&log, after(300)), None);
        log.push_at(OPEN, after(300));
        log.push_at(DELAY, after(301));
        log.push_at(DELAY, after(359));
        assert_eq!(counts(&log, after(359)), None);
        assert_eq!(counts(&log, after(360)), Some((0, 0)));
        log.push_at(DELAY, after(360));
        assert_eq!(counts(&log, after(360)), Some((1, 1)));
    }

    #[test]
    fn the_delay_of_a_computer_that_slept_is_not_a_long_one() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut log = open_log(start);
        let longest = |log: &Log, now| log.delays(now).unwrap().longest_ms;
        assert_eq!(longest(&log, after(60)), 0);
        for (ms, time) in [(2345, 100), (12_000, 130), (2500, 160)] {
            log.push_at(&DELAY.replace("2345", &ms.to_string()), after(time));
        }
        assert_eq!(longest(&log, after(160)), 12_000);
        assert_eq!(longest(&log, after(731)), 2500, "the long one is old");
        assert_eq!(counts(&log, after(160)), Some((3, 3)));

        log.push_at(&DELAY.replace("2345", "60000"), after(800));
        assert_eq!(longest(&log, after(800)), 60_000);
        log.push_at(&DELAY.replace("2345", "60001"), after(900));
        log.push_at(&DELAY.replace("2345", "28800000"), after(930));
        assert_eq!(longest(&log, after(930)), 60_000);
        // The players noticed them anyway
        assert_eq!(counts(&log, after(930)), Some((3, 6)));
        assert_eq!(longest(&log, after(1500)), 0);
        assert_eq!(counts(&log, after(1500)), Some((2, 6)));
    }

    #[test]
    fn notices_that_somebody_turned_the_saves_off() {
        const OFF: &str = "[12:00:00] [Server thread/INFO]: Automatic saving is now disabled";
        const ON: &str = "[12:00:00] [Server thread/INFO]: Automatic saving is now enabled";
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut log = Log::default();
        assert!(!log.saves_are_off(after(1000)));
        log.push_at(OFF, after(1000));
        assert!(!log.saves_are_off(after(1000)));
        assert!(!log.saves_are_off(after(1002)), "a copy needs some time");
        assert!(log.saves_are_off(after(1003)));
        // Another order does not make it recent
        let again = "[12:00:00] [Server thread/INFO]: Saving is already turned off";
        log.push_at(again, after(1010));
        assert!(log.saves_are_off(after(1010)));
        log.push_at(ON, after(1011));
        assert!(!log.saves_are_off(after(5000)));

        for off in [
            // An operator in the game, and a script
            "[12:00:00] [Server thread/INFO]: [Ana: Automatic saving is now disabled]",
            "[12:00:00 INFO]: [Rcon: Automatic saving is now disabled]",
            "[12:00:00] [Server thread/INFO]: Turned off world auto-saving",
        ] {
            let mut log = Log::default();
            log.push_at(off, start);
            assert!(log.saves_are_off(after(3)), "{off}");
            // Nobody in the chat can turn them on again
            for chat in [
                "[12:00:00] [Server thread/INFO]: <Ana> Automatic saving is now enabled",
                "[12:00:00] [Server thread/INFO]: [Ana] Automatic saving is now enabled",
                "[12:00:00] [Server thread/INFO]: [Admin] Ana: Automatic saving is now enabled]",
                "> say ]: Automatic saving is now enabled",
            ] {
                log.push_at(chat, start);
                assert!(log.saves_are_off(after(3)), "{chat}");
            }
            log.push_at(
                "[12:00:00 INFO]: [Leo: Automatic saving is now enabled]",
                start,
            );
            assert!(!log.saves_are_off(after(3)));
        }
        let mut log = Log::default();
        for chat in [
            "[12:00:00] [Server thread/INFO]: <Ana> Automatic saving is now disabled",
            "[12:00:00] [Server thread/INFO]: [Ana] [x: Automatic saving is now disabled]",
            "> say ]: Automatic saving is now disabled",
        ] {
            log.push_at(chat, start);
            assert!(!log.saves_are_off(after(1000)), "{chat}");
        }
    }

    #[test]
    fn knows_a_delay_in_each_type_of_server_and_never_in_the_chat() {
        const TEXT: &str =
            "Can't keep up! Is the server overloaded? Running 2345ms or 46 ticks behind";
        for line in [
            DELAY.to_owned(),
            format!("[12:00:00 WARN]: {TEXT}"),
            format!("[31Dec2026 12:00:00.123] [Server thread/WARN] [net.minecraft.server.MinecraftServer/]: {TEXT}"),
            format!("\u{1b}[33m[12:00:00 WARN]: {TEXT}\u{1b}[m\r\n"),
            "[12:00:00] [Server thread/WARN]: Can't keep up! Did the system time change, or is the \
             server overloaded? Running 2345ms behind, skipping 46 tick(s)"
                .to_owned(),
        ] {
            assert_eq!(delay_of(&without_colors(&line)), Some(2345), "{line}");
        }
        for line in [
            format!("[12:00:00] [Server thread/INFO]: <Ana> {TEXT}"),
            format!("[12:00:00] [Server thread/INFO]: [Not Secure] <Ana> {TEXT}"),
            format!("[12:00:00] [Server thread/INFO]: <Ana> [Server thread/WARN]: {TEXT}"),
            format!("[12:00:00] [Server thread/INFO]: [Server] {TEXT}"),
            format!("[12:00:00] [Server thread/INFO]: [Rcon] {TEXT}"),
            format!("[12:00:00] [Server thread/INFO]: * Ana {TEXT}"),
            // A plugin can write the chat without the name
            format!("[12:00:00] [Async Chat Thread - #1/INFO]: {TEXT}"),
            format!("> say [Server thread/WARN]: {TEXT}"),
            TEXT.to_owned(),
            "[12:00:00] [Server thread/WARN]: Can't keep up!".to_owned(),
            // The name of a boat, in a warning about its speed
            format!(
                "[12:00:00] [Server thread/WARN]: {TEXT} (vehicle of Ana) moved too quickly! 9,0,0"
            ),
            "[12:00:00] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running \
             (vehicle of Ana) moved too quickly! 9.0,0.0,0.0"
                .to_owned(),
            "[12:00:00] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running \
             fastms or 46 ticks behind"
                .to_owned(),
            format!("[12:00:00] [Server thread/WARN]: Boat {TEXT}"),
        ] {
            assert_eq!(delay_of(&without_colors(&line)), None, "{line}");
        }
        for line in [
            "[12:00:00] [Server thread/INFO]: <Ana> Done (1.0s)! For help",
            "[12:00:00] [Server thread/INFO]: Done preparing level \"world\" (1.2s)",
            "[12:00:00] [main/INFO]: Done (250 mods)",
            "> say ]: Done (1.0s)! For help",
        ] {
            assert!(!has_opened(line), "{line}");
        }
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
