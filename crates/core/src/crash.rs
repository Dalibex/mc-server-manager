//! Explains why a server closed by itself. It reads the report that the game or its loader wrote
//! and the end of the console. Players choose names and commands that appear in both, so a cause only
//! counts where the game or Java writes it: at the start of an error. Mods of strangers write there
//! too, so their text only becomes names, and the name of a file only counts if it is in `mods`.

use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::{
    Loader, Server,
    console::{LOADED, is_of_server, is_old, message, without_colors},
    files,
    redact::redact,
    world,
};

/// The report of a pack with 400 mods has about half a megabyte.
const LARGEST_REPORT: u64 = 2 << 20;
/// The file of a mod that says its name.
const LARGEST_DESCRIPTION: u64 = 1 << 20;
/// Every report of the game and of the loaders has it at the start.
const TITLE: &str = "Crash Report ----";
/// After this line there are details, and no longer what failed.
const DETAILS: &str = "A detailed walkthrough of the error";
/// The lines of the console that go with the text to share.
const SHARED_LINES: usize = 100;
/// The date of a file can be rounded up to the next two seconds.
const DATE_STEP: Duration = Duration::from_secs(2);
/// A server can go on after a report. Without another sign of its end, an older one is not the cause.
const NEAR_THE_END: Duration = Duration::from_secs(5 * 60);
/// The messages before the one of a frozen server that belong to the same moment.
const NEAR_MESSAGES: usize = 10;
const MOST_MODS: usize = 5;
const MOST_PROBLEMS: usize = 10;
const MOST_CLASSES: usize = 200;
const LONGEST_NAME: usize = 80;
const LONGEST_DESCRIPTION: usize = 200;
/// The parts that every server has. Their name in a report says nothing.
const PLATFORM: [&str; 5] = ["minecraft", "forge", "neoforge", "fabricloader", "java"];
/// The game writes it when it fails, and then it saves and closes like after `stop`, also with the
/// same exit code.
const CRASH: &str = "Encountered an unexpected exception";
/// The errors after which the server closes.
const LAST_ERRORS: [&str; 9] = [
    CRASH,
    "Failed to start the minecraft server",
    "Failed to start Minecraft",
    "Failed to load world data from ",
    "Incompatible mods found!",
    "Missing or unsupported mandatory dependencies",
    "Unsupported installed optional dependencies",
    "A single server tick took ",
    "The server has stopped responding!",
];
/// The same, in what Java writes without a level. The errors of the other threads do not close it.
const LAST_ERRORS_OF_JAVA: [&str; 7] = [
    "Exception in thread \"main\"",
    "Exception in thread \"ServerMain\"",
    "Exception in thread \"Server thread\"",
    "Error: ",
    "Error occurred during initialization of VM",
    "Terminating due to java.lang.OutOfMemoryError",
    NO_FREE_MEMORY,
];
const NO_FREE_MEMORY: &str = "# There is insufficient memory for the Java Runtime";
/// What the game says while it closes.
const CLOSING: [&str; 5] = [
    "Stopping",
    "Saving",
    "ThreadedAnvilChunkStorage",
    "Closing Server",
    "Thread RCON Listener stopped",
];

/// One run of a server that closed by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub started: SystemTime,
    /// When the app saw that it had closed, which can be some seconds later.
    pub noticed: SystemTime,
    /// It finished loading, so what only fails at the start is not the cause.
    pub was_ready: bool,
}

/// Why a server closed by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    pub cause: CrashCause,
    /// In seconds since 1970.
    pub closed: u64,
    /// How many seconds it was open.
    pub ran: u64,
    /// When the game last wrote the world, in seconds since 1970.
    pub saved: Option<u64>,
    /// The world was open, and the game did not write it at the end.
    pub may_have_lost_changes: bool,
    /// The report and the end of the console for somebody who can help, without what is private.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CrashCause {
    OutOfMemory,
    /// The computer has less free memory than the server wants.
    NoFreeMemory {
        /// A Java of 32 bits says the same when the computer has enough.
        may_need_64_bits: bool,
    },
    Mods {
        mods: Vec<FailedMod>,
        /// There is only one, and the text says that it failed. Otherwise it is a guess.
        is_sure: bool,
    },
    /// It uses a part of the game that a server does not have.
    ClientMod {
        /// Nothing if the app does not know which one it is.
        mods: Vec<FailedMod>,
        is_sure: bool,
    },
    DuplicateMod {
        name: String,
        /// The names of its files, only the ones in `mods`.
        files: Vec<String>,
    },
    /// Some mods are missing, or do not work together.
    IncompatibleMods {
        problems: Vec<ModProblem>,
    },
    OldJava {
        needed: Option<u32>,
    },
    /// A mod does not work with a Java as new as the one of the server.
    NewJava {
        needed: Option<u32>,
    },
    PortInUse,
    /// The option `server-ip` has an address of another computer.
    WrongAddress,
    /// The system does not let the server open its port.
    PortDenied,
    DamagedWorld,
    /// Another process has the world open.
    WorldInUse,
    /// The game closes the server if it does not answer for a minute.
    SlowTick {
        seconds: Option<u32>,
    },
    Unknown {
        /// What the report or the console says about it.
        description: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedMod {
    /// Its name, or its identifier if the app does not know more.
    pub name: String,
    /// The name of its file, only if it is in `mods`.
    pub file: Option<String>,
}

/// What a mod says about another one, or about the game, Java or its loader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModProblem {
    pub name: String,
    pub other: String,
    pub kind: ModProblemKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModProblemKind {
    Missing,
    WrongVersion,
    /// It is for another version of the game or of its loader.
    Platform,
    Conflict,
}

/// Looks for the cause of the end of a run. `console` has its last lines.
pub fn explain(server: &Server, run: &Run, console: &[String]) -> CrashReport {
    let data = server.data.as_deref().unwrap_or(&server.path);
    let report = newest_report(data, run);
    let saved = world::last_save(data);
    // A quiet server can save its world hours after its last line
    let dates = [
        last_line(data, run),
        report.as_ref().map(|(date, _)| *date),
        saved.and_then(|saved| UNIX_EPOCH.checked_add(Duration::from_secs(saved))),
    ];
    let last = dates.into_iter().flatten().filter(|date| run.wrote(*date));
    let last_date = last.max().unwrap_or(run.noticed).min(run.noticed);
    let ran = last_date.duration_since(run.started).unwrap_or_default();
    let closed = last_date.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (blocks, is_ready) = since_ready(run, console);
    let has_end = blocks.iter().any(|block| block.is_last(is_ready));
    let report = report.filter(|(date, _)| {
        let age = last_date.duration_since(*date).unwrap_or_default();
        !is_ready || has_end || age <= NEAR_THE_END
    });
    let report = report.map(|(_, text)| text);
    let evidence = Evidence::new(data, report.as_deref(), blocks, is_ready);
    CrashReport {
        cause: evidence.cause(),
        closed: closed.as_secs(),
        ran: ran.as_secs(),
        saved,
        may_have_lost_changes: run.was_ready && !has_final_save(console),
        text: shared_text(server, report.as_deref(), console),
    }
}

/// Whether a line of the console says that the game failed.
pub fn is_crash(line: &str) -> bool {
    let Some((Level::Error, text)) = header(line) else {
        return false;
    };
    // Before 1.7, it also says the class of the error
    let class = text.strip_prefix(CRASH).filter(|_| is_old(line));
    text == CRASH
        || class.is_some_and(|class| class.trim_start().chars().all(char::is_alphanumeric))
}

/// Whether the game wrote all its worlds at the end. A backup makes it write the same line before.
fn has_final_save(console: &[String]) -> bool {
    let says = |line: &String, text| header(line) == Some((Level::Normal, text));
    let end = console
        .iter()
        .rposition(|line| says(line, "Stopping server"));
    end.is_some_and(|end| {
        let saved = "ThreadedAnvilChunkStorage: All dimensions are saved";
        console[end..].iter().any(|line| says(line, saved))
    })
}

impl Run {
    /// Whether a file is from this run, so that an old report never explains a new failure.
    fn wrote(&self, date: SystemTime) -> bool {
        self.started <= date && date <= self.noticed + DATE_STEP
    }
}

/// A folder inside a folder of the server. A link could lead out of it.
fn own_folder(data: &Path, name: &str) -> Option<PathBuf> {
    let folder = data.join(name);
    let metadata = fs::symlink_metadata(&folder).ok()?;
    metadata.is_dir().then_some(folder)
}

/// The date of a file, if it is not a link.
fn date_of(file: &Path) -> Option<SystemTime> {
    let metadata = fs::symlink_metadata(file).ok()?;
    metadata.is_file().then(|| metadata.modified().ok())?
}

/// When the server wrote its last line. One that fails very early writes no log, and the file is
/// still the one of the last time.
fn last_line(data: &Path, run: &Run) -> Option<SystemTime> {
    let date = date_of(&own_folder(data, "logs")?.join("latest.log"))?;
    run.wrote(date).then_some(date)
}

/// The last report of a run and its date. A mod can write in it bytes that are no text.
fn newest_report(data: &Path, run: &Run) -> Option<(SystemTime, String)> {
    let folder = own_folder(data, "crash-reports")?;
    let (date, file) = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("crash-") && name.ends_with(".txt")
        })
        .filter_map(|entry| Some((date_of(&entry.path())?, entry.path())))
        .filter(|(date, _)| run.wrote(*date))
        .max()?;
    let bytes = files::read(&file, LARGEST_REPORT).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let clean: String = text
        .lines()
        .map(|line| without_colors(line) + "\n")
        .collect();
    clean.contains(TITLE).then_some((date, clean))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    /// Also what players say.
    Normal,
    Warning,
    Error,
}

/// The level of a line of the log and what it says. Without the brackets, it is a line below another
/// one, or Java wrote it.
fn header(line: &str) -> Option<(Level, &str)> {
    let text = message(line).filter(|_| is_of_server(line))?;
    let header = &line[..line.len() - text.len()];
    let level = header.split(['[', ']', '/', ' ']).find_map(|word| {
        Some(match word {
            "INFO" | "DEBUG" | "TRACE" => Level::Normal,
            "WARN" | "WARNING" => Level::Warning,
            "ERROR" | "FATAL" | "SEVERE" => Level::Error,
            _ => return None,
        })
    });
    Some((level.unwrap_or(Level::Normal), text))
}

/// What the server writes at once: a message, and the lines below it.
struct Block<'a> {
    /// Nothing if Java wrote it.
    level: Option<Level>,
    /// The first one is the message, without its brackets.
    lines: Vec<&'a str>,
}

/// What an error means.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sign {
    OutOfMemory,
    NoFreeMemory {
        may_need_64_bits: bool,
    },
    OldJava(Option<u32>),
    NewJava(Option<u32>),
    SlowTick(Option<u32>),
    /// With a copy, the game tries to read it, and can go on.
    DamagedWorld {
        has_copy: bool,
    },
    WorldInUse,
    Problems(Vec<ModProblem>),
    Duplicate {
        name: String,
        files: Vec<String>,
    },
    /// The text says which mod failed.
    Blamed(Suspect),
    ClientMod,
    /// The app does not know it, but its text is clear.
    Said(String),
}

/// The console since the server was ready, or all of it if it never was. A server goes on after many
/// errors of its start.
fn since_ready<'a>(run: &Run, console: &'a [String]) -> (Vec<Block<'a>>, bool) {
    let is_loaded = |line: &String| {
        header(line).is_some_and(|(level, text)| level == Level::Normal && text.starts_with(LOADED))
    };
    let ready = console.iter().rposition(is_loaded);
    let start = ready.map_or(0, |ready| ready + 1);
    (blocks(&console[start..]), run.was_ready || ready.is_some())
}

fn blocks(console: &[String]) -> Vec<Block<'_>> {
    let mut blocks: Vec<Block> = Vec::new();
    for line in console {
        let is_of_java = LAST_ERRORS_OF_JAVA
            .iter()
            .chain(&["Exception in thread ", "Exception: "])
            .any(|start| line.starts_with(start));
        match (header(line), blocks.last_mut()) {
            (Some((level, text)), _) => blocks.push(Block {
                level: Some(level),
                lines: vec![text],
            }),
            (None, Some(last)) if !is_of_java => last.lines.push(line),
            _ => blocks.push(Block {
                level: None,
                lines: vec![line],
            }),
        }
    }
    blocks
}

impl<'a> Block<'a> {
    fn message(&self) -> &'a str {
        self.lines.first().copied().unwrap_or_default()
    }

    /// Only here the game and Java say what failed. In the others, a player can choose the text.
    fn has_error_message(&self) -> bool {
        matches!(self.level, None | Some(Level::Error))
    }

    /// The lines at the start of the page, because the others say where the error was. Only the
    /// launcher of Java writes the error itself further in.
    fn error_lines(&self) -> impl DoubleEndedIterator<Item = &'a str> {
        let is_launcher = self.level.is_none() && self.message().starts_with("Error: ");
        let skipped = usize::from(!self.has_error_message());
        let lines = self.lines.iter().skip(skipped);
        lines
            .map(move |line| if is_launcher { line.trim_start() } else { line })
            .filter(|line| !line.starts_with(char::is_whitespace))
    }

    /// The errors of Java, first the deepest one, which is the reason of the others.
    fn errors(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let lines = self.error_lines().rev();
        lines.flat_map(|line| errors_in(line).into_iter().rev())
    }

    fn is_error(&self) -> bool {
        self.has_error_message() || self.errors().next().is_some()
    }

    /// Whether the server closes after it.
    fn is_last(&self, is_ready: bool) -> bool {
        let starts = |all: &[&str]| all.iter().any(|start| self.message().starts_with(start));
        match self.level {
            None => starts(&LAST_ERRORS_OF_JAVA),
            Some(Level::Error) => starts(&LAST_ERRORS),
            // While the server runs, a player can choose this text for a horse
            _ => !is_ready && starts(&["Failed to load datapacks, can't proceed"]),
        }
    }

    fn sign(&self) -> Option<Sign> {
        let has = |start: &str| self.lines.iter().any(|line| line.starts_with(start));
        if self.level.is_none() {
            let may_need_64_bits = has("Could not reserve enough space for");
            if may_need_64_bits || has(NO_FREE_MEMORY) {
                return Some(Sign::NoFreeMemory { may_need_64_bits });
            }
        }
        let mut errors = self.errors();
        let sign = errors.find_map(|(class, text)| error_sign(class, text, &self.lines));
        let text = self.message();
        sign.or_else(|| {
            self.has_error_message()
                .then(|| text_sign(text, &self.lines))?
        })
    }

    /// The mod that the text names, also if a deeper error says more.
    fn blamed(&self) -> Option<Suspect> {
        let messages = self.errors().map(|(_, text)| text);
        let own = self.has_error_message().then(|| self.message());
        messages.chain(own).find_map(blamed)
    }
}

/// The names of the errors at the start of a line, each one with what it says. A line can have
/// several: `java.lang.RuntimeException: java.lang.OutOfMemoryError: Java heap space`.
fn errors_in(line: &str) -> Vec<(&str, &str)> {
    let line = line.strip_prefix("Caused by: ").unwrap_or(line);
    let mut text = ["Exception: ", "Terminating due to "]
        .iter()
        .find_map(|start| line.strip_prefix(start))
        .unwrap_or(line);
    if let Some(thread) = text.strip_prefix("Exception in thread \"") {
        text = thread.split_once("\" ").map_or("", |(_, text)| text);
    }
    let mut errors = Vec::new();
    loop {
        let end = text.find([':', ' ']).unwrap_or(text.len());
        let (class, rest) = text.split_at(end);
        let is_part = |letter: char| letter.is_ascii_alphanumeric() || "._$".contains(letter);
        let is_class = class.contains('.')
            && class.chars().all(is_part)
            && ["Exception", "Error", "Throwable"]
                .iter()
                .any(|end| class.ends_with(end));
        let rest = rest.trim_start();
        let is_whole = rest.is_empty()
            || rest.starts_with(':')
            || rest.starts_with("thrown from the UncaughtExceptionHandler");
        if !is_class || !is_whole {
            return errors;
        }
        text = rest.strip_prefix(':').unwrap_or_default().trim_start();
        errors.push((class, text));
    }
}

/// What an error of Java means. `lines` are all the ones that came with it.
fn error_sign(class: &str, text: &str, lines: &[&str]) -> Option<Sign> {
    /// More memory for the server would not help with these ones.
    const OTHER_MEMORY: [&str; 4] = [
        "native thread",
        "Metaspace",
        "Compressed class space",
        "Requested array size",
    ];
    match class {
        "java.lang.OutOfMemoryError" => {
            let is_other = OTHER_MEMORY.iter().any(|other| text.contains(other));
            (!is_other).then_some(Sign::OutOfMemory)
        }
        "java.lang.UnsupportedClassVersionError" => Some(Sign::OldJava(needed_java(text))),
        "java.lang.Error" if text == "Watchdog" => Some(Sign::SlowTick(None)),
        _ => text_sign(text, lines),
    }
}

/// What a message of the game means.
fn text_sign(text: &str, lines: &[&str]) -> Option<Sign> {
    const PROBLEMS: [&str; 5] = [
        "Incompatible mods found!",
        "Some of your mods are incompatible",
        "Mod resolution encountered an incompatible mod set",
        "Missing or unsupported mandatory dependencies",
        "Unsupported installed optional dependencies",
    ];
    let starts = |start: &str| text.starts_with(start);
    if starts("The server has stopped responding!") {
        return Some(Sign::SlowTick(None));
    }
    if let Some(time) = [
        "A single server tick took ",
        "ServerHangWatchdog detected that a single server tick took ",
    ]
    .iter()
    .find_map(|start| text.strip_prefix(start))
    {
        // The limit can be of less than one second
        return Some(Sign::SlowTick(whole_number(time).filter(|time| *time > 0)));
    }
    if starts("Exception reading ")
        && (text.ends_with("level.dat") || text.ends_with("level.dat_old"))
    {
        let has_copy = text.ends_with("level.dat");
        return Some(Sign::DamagedWorld { has_copy });
    }
    if starts("Failed to load level")
        || (starts("Failed to load world data from ")
            && text.contains("World files may be corrupted"))
    {
        return Some(Sign::DamagedWorld { has_copy: false });
    }
    if starts("Unable to read or access folder where game worlds are saved!") {
        return Some(Sign::Said(text.to_owned()));
    }
    if text.ends_with("session.lock: already locked (possibly by other Minecraft instance?)") {
        return Some(Sign::WorldInUse);
    }
    if PROBLEMS.iter().any(|start| starts(start)) {
        return Some(problems_in(lines));
    }
    if starts("Found duplicate mods") {
        return lines.iter().find_map(|line| listed_twice(line));
    }
    if is_for_the_game(text) {
        return Some(Sign::ClientMod);
    }
    blamed(text).map(Sign::Blamed)
}

/// The class is from a part of the game that a server does not have.
fn is_for_the_game(text: &str) -> bool {
    (text.starts_with("Attempted to load class ")
        && text.ends_with("for invalid dist DEDICATED_SERVER"))
        || (text.starts_with("Cannot load class ") && text.ends_with("in environment type SERVER"))
}

/// The Java for a class of `class file version 65.0`. The ones of Java 1 have the version 45.
fn needed_java(line: &str) -> Option<u32> {
    let (_, version) = line.split_once("class file version ")?;
    whole_number(version)?.checked_sub(44)
}

/// The number at the start of a text, without its decimals.
fn whole_number(text: &str) -> Option<u32> {
    let end = text.find(|letter: char| !letter.is_ascii_digit());
    text[..end.unwrap_or(text.len())].parse().ok()
}

/// Everything that can say why a server closed.
struct Evidence<'a> {
    report: Vec<&'a str>,
    /// The error of the report. In the details below it there are names of the players.
    error: Block<'a>,
    /// The result of `since_ready`.
    console: Vec<Block<'a>>,
    is_ready: bool,
    mods: ModsFolder,
}

impl<'a> Evidence<'a> {
    fn new(data: &Path, report: Option<&'a str>, console: Vec<Block<'a>>, is_ready: bool) -> Self {
        let report: Vec<&str> = report.unwrap_or_default().lines().collect();
        let details = report.iter().position(|line| line.starts_with(DETAILS));
        let error = Block {
            level: None,
            lines: report[..details.unwrap_or(report.len())].to_vec(),
        };
        Self {
            report,
            error,
            console,
            is_ready,
            mods: ModsFolder::of(data),
        }
    }

    fn cause(&self) -> CrashCause {
        self.closed_port()
            .or_else(|| self.of_the_report())
            .or_else(|| self.of_the_console())
            .or_else(|| self.guess())
            .unwrap_or_else(|| {
                let mut lines = self.error.lines.iter();
                let text = lines.find_map(|line| line.strip_prefix("Description:"));
                unknown(text.unwrap_or_default())
            })
    }

    /// The game always closes when it cannot open its port, and the report does not say it.
    fn closed_port(&self) -> Option<CrashCause> {
        /// Linux writes the reason in the language of the user.
        const REASONS: [(&str, CrashCause); 6] = [
            ("Address already in use", CrashCause::PortInUse),
            ("ya se está usando", CrashCause::PortInUse),
            ("Cannot assign requested address", CrashCause::WrongAddress),
            ("No se puede asignar la dirección", CrashCause::WrongAddress),
            ("Permission denied", CrashCause::PortDenied),
            ("Permiso denegado", CrashCause::PortDenied),
        ];
        if self.is_ready {
            return None;
        }
        let is_it = |block: &Block| {
            block.level != Some(Level::Normal) && block.message() == "**** FAILED TO BIND TO PORT!"
        };
        let start = self.console.iter().position(is_it)?;
        let mut after = self.console[start..].iter();
        let reason = after.find_map(|block| block.message().strip_prefix("The exception was: "));
        let reason = reason.unwrap_or_default();
        let known = REASONS.iter().find(|(text, _)| reason.contains(text));
        Some(known.map_or_else(|| unknown(reason), |(_, cause)| cause.clone()))
    }

    fn of_the_report(&self) -> Option<CrashCause> {
        if let Some(sign) = self.error.sign() {
            return self.cause_of(sign, &self.error);
        }
        let sections = sections(&self.report);
        let mut problems = Vec::new();
        for problem in sections
            .iter()
            .filter_map(|section| section.problem.clone())
        {
            add_problem(&mut problems, problem);
        }
        if !problems.is_empty() {
            return Some(CrashCause::IncompatibleMods { problems });
        }
        // Before the platform goes away, because it can be the one that failed
        let failed: HashSet<_> = sections
            .iter()
            .map(|one| (&one.failed.id, &one.failed.file))
            .collect();
        let is_alone = failed.len() == 1;
        let signs = || sections.iter().filter_map(|section| section.sign.clone());
        let is_client = signs().any(|sign| sign == Sign::ClientMod);
        if let Some(sign) = signs().find(|sign| *sign != Sign::ClientMod) {
            return self.cause_of(sign, &self.error);
        }
        let suspects = sections.into_iter().filter(|section| {
            // The others failed for another reason
            !is_client || section.sign == Some(Sign::ClientMod)
        });
        let mods = self.recognize(suspects.map(|section| section.failed).collect());
        let is_sure = is_alone && mods.len() == 1;
        if is_client {
            return Some(CrashCause::ClientMod { mods, is_sure });
        }
        (!mods.is_empty()).then_some(CrashCause::Mods { mods, is_sure })
    }

    /// Looks at the error that closed the server. Before it there can be others that it survived.
    fn of_the_console(&self) -> Option<CrashCause> {
        let blocks = &self.console;
        let is_last = |block: &Block| block.is_last(self.is_ready);
        if let Some(index) = blocks.iter().rposition(is_last) {
            let end = &blocks[index];
            if let Some(sign) = end.sign() {
                return self.cause_of(sign, end);
            }
            if self.is_ready {
                return None;
            }
            // The last error of a start can only say that it failed
            return self.look_back(&blocks[..index], end.errors().next());
        }
        let index = blocks.iter().rposition(Block::is_error)?;
        let is_closing = |block: &Block| {
            block.level == Some(Level::Normal)
                && CLOSING
                    .iter()
                    .any(|start| block.message().starts_with(start))
        };
        // The server went on after an old error
        if self.is_ready && !blocks[index + 1..].iter().all(is_closing) {
            return None;
        }
        let end = &blocks[index];
        if end.level.is_none()
            && let Some(sign) = end.sign()
        {
            return self.cause_of(sign, end);
        }
        // The server can have survived an error of its log, and ended for a reason that nobody wrote
        let start = if self.is_ready { index } else { 0 };
        self.look_back(&blocks[start..=index], None)
    }

    /// Looks for the last error that a server does not survive. `end` is the one that closed it, if
    /// the app knows it. A mod is a guess, because the end does not name it.
    fn look_back(&self, blocks: &[Block], end: Option<(&str, &str)>) -> Option<CrashCause> {
        let errors = blocks.iter().rev().filter(|block| block.is_error());
        errors.into_iter().find_map(|block| {
            let sign = block.sign()?;
            let closes = match &sign {
                _ if block.is_last(self.is_ready) => true,
                // The game goes on with the copy, except if both have the same error
                Sign::DamagedWorld { has_copy: true } => {
                    end.is_some() && block.errors().next() == end
                }
                // A server can go on without a plugin
                Sign::OldJava(_) | Sign::ClientMod | Sign::Said(_) => false,
                _ => true,
            };
            let mut cause = closes.then(|| self.cause_of(sign, block))??;
            if let CrashCause::Mods { is_sure, .. } = &mut cause {
                *is_sure = false;
            }
            Some(cause)
        })
    }

    /// `block` has the error of the sign. A server that was ready has already loaded its world and
    /// its mods.
    fn cause_of(&self, sign: Sign, block: &Block) -> Option<CrashCause> {
        Some(match sign {
            Sign::OutOfMemory => CrashCause::OutOfMemory,
            Sign::NoFreeMemory { may_need_64_bits } => {
                CrashCause::NoFreeMemory { may_need_64_bits }
            }
            Sign::OldJava(needed) => CrashCause::OldJava { needed },
            Sign::SlowTick(seconds) => {
                let is_it = |block: &Block| matches!(block.sign(), Some(Sign::SlowTick(_)));
                let index = self.console.iter().rposition(is_it);
                // Without memory, Java stops the server for a long time before it fails
                let start = index.unwrap_or_default().saturating_sub(NEAR_MESSAGES);
                let mut before = self.console[start..index.unwrap_or_default()].iter();
                if before.any(|block| block.sign() == Some(Sign::OutOfMemory)) {
                    return Some(CrashCause::OutOfMemory);
                }
                // The report of new versions does not have the number
                let told = index.and_then(|index| self.console[index].sign());
                let told = told.and_then(|sign| match sign {
                    Sign::SlowTick(seconds) => seconds,
                    _ => None,
                });
                CrashCause::SlowTick {
                    seconds: seconds.or(told),
                }
            }
            Sign::ClientMod => {
                let mut mods = self.recognize(block.blamed().into_iter().collect());
                let is_sure = mods.len() == 1 && !self.is_ready;
                if mods.is_empty() {
                    mods.extend(self.mods.owner_of(&classes(&block.lines)));
                }
                if !self.is_ready {
                    return Some(CrashCause::ClientMod { mods, is_sure });
                }
                // It has worked until now, so it is a mod with an error
                if mods.is_empty() {
                    return None;
                }
                CrashCause::Mods { mods, is_sure }
            }
            Sign::Blamed(suspect) => {
                let mut suspects = Vec::new();
                if !self.is_ready {
                    // Several mods can fail in one start
                    suspects.extend(self.console.iter().filter_map(Block::blamed));
                }
                suspects.push(suspect);
                let mods = self.recognize(suspects);
                if mods.is_empty() {
                    return None;
                }
                let is_sure = mods.len() == 1;
                CrashCause::Mods { mods, is_sure }
            }
            _ if self.is_ready => return None,
            Sign::NewJava(needed) => CrashCause::NewJava { needed },
            Sign::DamagedWorld { .. } => CrashCause::DamagedWorld,
            Sign::WorldInUse => CrashCause::WorldInUse,
            Sign::Problems(problems) => CrashCause::IncompatibleMods { problems },
            Sign::Duplicate { name, files } => {
                let is_here = |file: &String| self.mods.files.contains(file);
                let files = files.into_iter().filter(is_here).collect();
                CrashCause::DuplicateMod { name, files }
            }
            Sign::Said(text) => unknown(&text),
        })
    }

    fn guess(&self) -> Option<CrashCause> {
        let mut mods = self.recognize(suspected_mods(&self.report));
        if mods.is_empty() {
            mods.extend(self.mods.owner_of(&classes(&self.error.lines)));
        }
        let is_sure = false;
        (!mods.is_empty()).then_some(CrashCause::Mods { mods, is_sure })
    }

    fn recognize(&self, suspects: Vec<Suspect>) -> Vec<FailedMod> {
        self.mods.recognize(suspects, &self.report)
    }
}

fn unknown(text: &str) -> CrashCause {
    let description = Some(short(&private(text), LONGEST_DESCRIPTION));
    CrashCause::Unknown {
        description: description.filter(|text| !text.is_empty()),
    }
}

/// What a text says about a mod. The name of the file can be any text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Suspect {
    id: Option<String>,
    name: Option<String>,
    file: Option<String>,
}

/// The part of a report of Forge or NeoForge about something that did not load.
#[derive(Default)]
struct Section {
    /// Nothing is known about it if the loader does not say which mod it is.
    failed: Suspect,
    /// It did not load because of another mod.
    problem: Option<ModProblem>,
    /// What its error means.
    sign: Option<Sign>,
}

fn sections(report: &[&str]) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut lines = report.iter().copied().peekable();
    let mut current: Option<Section> = None;
    while let Some(line) = lines.next() {
        if let Some(title) = line
            .strip_prefix("-- ")
            .and_then(|line| line.strip_suffix(" --"))
        {
            sections.extend(current.take());
            let id = title
                .strip_prefix("MOD ")
                .or_else(|| title.strip_prefix("Mod loading issue for: "));
            if id.is_some() || title == "NO MOD INFO AVAILABLE" || title == "Mod loading issue" {
                let mut section = Section::default();
                section.failed.id = id.map(str::to_owned);
                current = Some(section);
            }
            continue;
        }
        let (Some(section), Some((label, value))) = (&mut current, line.split_once(':')) else {
            continue;
        };
        let value = value.trim();
        match label.trim().to_ascii_lowercase().as_str() {
            "mod file" if section.failed.file.is_none() => {
                section.failed.file = Some(last_part(value).to_owned());
            }
            "failure message" => {
                let next = lines.peek().copied().unwrap_or_default();
                section.problem = needed_mod(value, next);
                section.sign = listed_twice(value);
                section.failed.name = name_with_id(value).map(|(name, _)| name.to_owned());
                // `File create.jar is not a valid mod file`
                let file = value
                    .strip_prefix("File ")
                    .and_then(|text| text.split_once(".jar "));
                if let Some((name, _)) = file {
                    section.failed.file = Some(last_part(name).to_owned() + ".jar");
                }
            }
            "exception message" if section.sign.is_none() => {
                let mut errors = errors_in(value).into_iter().rev();
                section.sign = errors.find_map(|(class, text)| error_sign(class, text, &[]));
            }
            _ => {}
        }
    }
    sections.extend(current);
    sections
}

/// The name of a file, from a path of any system.
fn last_part(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `Create (create) has failed to load correctly` has a name and an identifier.
fn name_with_id(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.split_once(" (")?;
    let (id, _) = rest.split_once(')')?;
    (is_id(id) && !name.is_empty()).then_some((name, id))
}

fn is_id(text: &str) -> bool {
    let is_part = |letter: char| letter.is_ascii_alphanumeric() || "_-.".contains(letter);
    !text.is_empty() && text.chars().all(is_part)
}

/// Reads `Mod artifacts requires curios 5.2.0 or above`, and the next line, which says
/// `Currently, curios is not installed`. Also `Mod oculus is incompatible with embeddium any`.
fn needed_mod(text: &str, next: &str) -> Option<ModProblem> {
    let text = text.strip_prefix("Mod ")?;
    let ((name, other), kind) = if let Some(parts) = text.split_once(" requires ") {
        let is_missing = next.contains("not installed");
        (parts, kind_of(is_missing))
    } else {
        let parts = text.split_once(" is incompatible with ")?;
        (parts, ModProblemKind::Conflict)
    };
    let other = other.split_whitespace().next()?;
    problem(name, (other, other), kind)
}

fn kind_of(is_missing: bool) -> ModProblemKind {
    if is_missing {
        ModProblemKind::Missing
    } else {
        ModProblemKind::WrongVersion
    }
}

/// `other` is a name and an identifier.
fn problem(name: &str, (other, id): (&str, &str), kind: ModProblemKind) -> Option<ModProblem> {
    let is_platform = kind != ModProblemKind::Conflict && PLATFORM.contains(&id);
    let kind = if is_platform {
        ModProblemKind::Platform
    } else {
        kind
    };
    let (name, other) = (short(name, LONGEST_NAME), short(other, LONGEST_NAME));
    let is_whole = !name.is_empty() && !other.is_empty();
    is_whole.then_some(ModProblem { name, other, kind })
}

fn add_problem(problems: &mut Vec<ModProblem>, problem: ModProblem) {
    if problems.len() < MOST_PROBLEMS && !problems.contains(&problem) {
        problems.push(problem);
    }
}

/// The mods that are missing or do not work together. Java can be what they miss.
fn problems_in(lines: &[&str]) -> Sign {
    let java: Vec<_> = lines
        .iter()
        .filter_map(|line| java_for_a_mod(line))
        .collect();
    let is_old = java.iter().filter(|(is_old, _)| *is_old).count();
    let needed = java.iter().filter_map(|(_, needed)| *needed);
    // If some need a newer one and others an older one, no Java is enough
    if !java.is_empty() && is_old == java.len() {
        return Sign::OldJava(needed.max());
    }
    if !java.is_empty() && is_old == 0 {
        return Sign::NewJava(needed.min());
    }
    let mut problems = Vec::new();
    for line in lines {
        if let Some(problem) = forge_problem(line).or_else(|| fabric_problem(line)) {
            add_problem(&mut problems, problem);
        }
    }
    Sign::Problems(problems)
}

/// The text between the quotes after a label.
fn quoted<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let (_, text) = line.split_once(label)?;
    text.split('\'').nth(1)
}

/// Reads `Mod ID: 'curios', Requested by: 'artifacts', Expected range: '[5.2.0,)', Actual version:
/// '[MISSING]'`.
fn forge_problem(line: &str) -> Option<ModProblem> {
    let is_missing = quoted(line, "Actual version:")? == "[MISSING]";
    let other = quoted(line, "Mod ID:")?;
    let name = quoted(line, "Requested by:")?;
    problem(name, (other, other), kind_of(is_missing))
}

/// Reads `- Mod 'Mod Menu' (modmenu) 7.2.2 requires any version of fabric-api, which is missing!`.
fn fabric_problem(line: &str) -> Option<ModProblem> {
    let text = line.trim_start().strip_prefix("- Mod ")?;
    let ((name, other), kind) = if let Some(parts) = text.split_once(" requires ") {
        let is_missing = parts.1.contains("which is missing");
        (parts, kind_of(is_missing))
    } else {
        let parts = text.split_once(" is incompatible with ")?;
        (parts, ModProblemKind::Conflict)
    };
    problem(fabric_mod(name).0, fabric_mod(other), kind)
}

/// Whether the Java of the server is too old for a mod, or else too new, and the main version that it
/// needs. Fabric writes `requires version 21 or later of 'OpenJDK 64-Bit Server VM' (java), but only
/// the wrong version is present: 17!`, and Forge the line of `forge_problem` with `Mod ID: 'java'`.
fn java_for_a_mod(line: &str) -> Option<(bool, Option<u32>)> {
    let (lowest, has_only_highest, actual) = if let Some((_, text)) = line.split_once(" requires ")
    {
        let (range, _) = text.split_once(" of ")?;
        if fabric_mod(text).1 != "java" {
            return None;
        }
        let has_only_highest = ["before ", "up to ", "earlier"]
            .iter()
            .any(|word| range.contains(word));
        let number = range.find(|letter: char| letter.is_ascii_digit());
        let number = number.and_then(|start| whole_number(&range[start..]));
        let actual = text.split_once("version is present: ");
        let actual = actual.and_then(|(_, text)| whole_number(text));
        (
            number.filter(|_| !has_only_highest),
            has_only_highest,
            actual,
        )
    } else {
        if quoted(line, "Mod ID:")? != "java" {
            return None;
        }
        let range = quoted(line, "Expected range:")?;
        let actual = quoted(line, "Actual version:").and_then(whole_number);
        let lowest = whole_number(range.trim_start_matches(['[', '(']));
        (lowest, range.starts_with("(,"), actual)
    };
    match (lowest, actual) {
        // It is above the lowest one, so it has to be above the highest one too
        (Some(lowest), Some(actual)) if actual > lowest => Some((false, Some(lowest))),
        (Some(lowest), _) => Some((true, Some(lowest))),
        (None, _) => has_only_highest.then_some((false, None)),
    }
}

/// The name and the identifier in `'Mod Menu' (modmenu) 7.2.2`, `version 0.90.0 or later of
/// fabric-api, which is missing!` or `{fabric-api @ [*]}`.
fn fabric_mod(text: &str) -> (&str, &str) {
    let ends = [", which is ", ", but "];
    let text = ends
        .iter()
        .find_map(|end| text.split_once(end))
        .map_or(text, |(text, _)| text);
    if let (Some(start), Some(end)) = (text.find('\''), text.rfind('\''))
        && start < end
    {
        let name = &text[start + 1..end];
        let id = text[end..].split(['(', ')']).nth(1);
        return (name, id.unwrap_or(name));
    }
    let name = text.rsplit(" of ").next().unwrap_or(text);
    let name = name.strip_prefix("mod ").unwrap_or(name);
    let name = name.trim_start_matches('{').split_whitespace().next();
    let name = name.unwrap_or_default();
    (name, name)
}

/// Reads `Mod create is present in multiple files: a.jar, b.jar`, or `Mod ID: 'create' from mod
/// files: a.jar, b.jar`.
fn listed_twice(line: &str) -> Option<Sign> {
    let line = line.trim_start();
    let (name, files) =
        if let Some((name, files)) = line.split_once(" is present in multiple files: ") {
            (name.strip_prefix("Mod ")?, files)
        } else {
            let (_, files) = line.split_once(" from mod files: ")?;
            (quoted(line, "Mod ID:")?, files)
        };
    let files = files
        .split(", ")
        .take(MOST_MODS)
        .map(|file| last_part(file.trim()));
    Some(Sign::Duplicate {
        name: short(name, LONGEST_NAME),
        files: files.map(str::to_owned).collect(),
    })
}

/// The mod that Fabric or Mixin names as the one that failed.
fn blamed(text: &str) -> Option<Suspect> {
    let id = if text.starts_with("Could not execute entrypoint stage ") {
        let (_, id) = text.split_once("due to errors, provided by '")?;
        id.split('\'').next()?
    } else if text.starts_with("Mixin [") && text.contains("FAILED during") {
        let (_, id) = text.split_once(" from mod ")?;
        id.split(']').next()?
    } else {
        let text = text.strip_prefix("Mixin apply for mod ")?;
        text.split_once(" failed")?.0
    };
    is_id(id).then(|| Suspect {
        id: Some(id.to_owned()),
        ..Suspect::default()
    })
}

/// The mods after `Suspected Mods:`, in the same line or each one in the next lines.
fn suspected_mods(report: &[&str]) -> Vec<Suspect> {
    let mut suspects = Vec::new();
    let mut lines = report.iter().map(|line| line.trim_start()).peekable();
    while let Some(line) = lines.next() {
        let Some(list) = ["Suspected Mods:", "Suspected Mod:"]
            .iter()
            .find_map(|label| line.strip_prefix(label))
        else {
            continue;
        };
        let mut names: Vec<&str> = list.split_inclusive("), ").collect();
        // Below each mod there are other lines about it
        while let Some(next) = lines.next_if(|next| !next.is_empty() && !next.starts_with("-- ")) {
            if let Some((name, _)) = next.split_once("), Version:") {
                names.push(name);
            } else if next.starts_with("Stacktrace:") {
                break;
            }
        }
        suspects.extend(names.into_iter().filter_map(|text| {
            // The name of a mod can have brackets too
            let (name, id) = text.trim_end_matches([')', ',', ' ']).rsplit_once(" (")?;
            is_id(id).then(|| Suspect {
                id: Some(id.to_owned()),
                name: Some(name.trim().to_owned()),
                file: None,
            })
        }));
    }
    suspects
}

/// The files of the classes in the stack trace of an error, first the ones of the deepest one.
fn classes(lines: &[&str]) -> Vec<String> {
    let mut blocks = vec![Vec::new()];
    for line in lines {
        if line.starts_with("Caused by:") {
            blocks.push(Vec::new());
        } else if let (Some(class), Some(block)) = (class_of(line), blocks.last_mut()) {
            block.push(class);
        }
    }
    let deepest_first = blocks.into_iter().rev().flatten();
    deepest_first.take(MOST_CLASSES).collect()
}

/// Reads `at TRANSFORMER/create@0.5.1/com.simibubi.create.Create.init(Create.java:55)`.
fn class_of(line: &str) -> Option<String> {
    let (method, _) = line.trim_start().strip_prefix("at ")?.split_once('(')?;
    let method = method.rsplit('/').next()?;
    let (class, _) = method.rsplit_once('.')?;
    // Many mods come with these ones, and any other mod can use them
    let is_shared = ["kotlin.", "kotlinx.", "scala."]
        .iter()
        .any(|start| class.starts_with(start));
    (!is_shared).then(|| class.replace('.', "/") + ".class")
}

type Jar = ZipArchive<BufReader<File>>;

/// The `.jar` files of the folder `mods`.
#[derive(Default)]
struct ModsFolder {
    folder: PathBuf,
    files: Vec<String>,
}

impl ModsFolder {
    fn of(data: &Path) -> Self {
        let Some(folder) = own_folder(data, "mods") else {
            return Self::default();
        };
        let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
        let mut files: Vec<_> = entries
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.to_ascii_lowercase().ends_with(".jar"))
            .collect();
        files.sort();
        Self { folder, files }
    }

    fn jars(&self) -> impl Iterator<Item = (&String, Jar)> {
        self.files.iter().filter_map(|name| {
            let file = File::open(self.folder.join(name)).ok()?;
            Some((name, ZipArchive::new(BufReader::new(file)).ok()?))
        })
    }

    /// Looks for the name and the file of each mod: in the report, and then inside the files.
    fn recognize(&self, suspects: Vec<Suspect>, report: &[&str]) -> Vec<FailedMod> {
        let mut found: Vec<Suspect> = Vec::new();
        for mut one in suspects {
            let is_platform = one.id.as_deref().is_some_and(|id| PLATFORM.contains(&id));
            let is_same = |other: &Suspect| match (&one.id, &other.id) {
                (Some(id), Some(other)) => id == other,
                _ => one.file == other.file,
            };
            if is_platform || found.iter().any(is_same) || found.len() == MOST_MODS {
                continue;
            }
            let listed = report.iter().find_map(|line| listed_mod(line, &one));
            let listed = listed.unwrap_or_default();
            let is_here = |file: &String| self.files.contains(file);
            one.file = one.file.filter(is_here).or(listed.file.filter(is_here));
            one.name = one.name.or(listed.name);
            one.id = one.id.or(listed.id);
            found.push(one);
        }
        // It opens every file, so only if something is missing
        if found.iter().any(|one| one.file.is_none()) {
            for (file, mut jar) in self.jars() {
                for (id, name) in mods_in(&mut jar) {
                    let is_it = |one: &&mut Suspect| one.id.as_ref() == Some(&id);
                    if let Some(one) = found.iter_mut().find(is_it) {
                        one.file.get_or_insert_with(|| file.clone());
                        one.name = one.name.take().or(name);
                    }
                }
            }
        }
        found
            .into_iter()
            .filter_map(|one| {
                let name = one.name.or(one.id).or_else(|| one.file.clone())?;
                Some(FailedMod {
                    name: short(&name, LONGEST_NAME),
                    file: one.file,
                })
            })
            .filter(|one| !one.name.is_empty())
            .collect()
    }

    /// The mod that has the first of the classes. The error only went through it, so it is a guess.
    fn owner_of(&self, classes: &[String]) -> Option<FailedMod> {
        if classes.is_empty() {
            return None;
        }
        let mut best: Option<(usize, FailedMod)> = None;
        for (file, mut jar) in self.jars() {
            let limit = best.as_ref().map_or(classes.len(), |(index, _)| *index);
            let is_here = |class: &String| jar.index_for_name(class).is_some();
            if let Some(index) = classes[..limit].iter().position(is_here) {
                let name = mods_in(&mut jar).into_iter().next();
                let name = name.map(|(id, name)| name.unwrap_or(id));
                let name = short(&name.unwrap_or_else(|| file.clone()), LONGEST_NAME);
                let file = Some(file.clone());
                best = Some((index, FailedMod { name, file }));
            }
        }
        best.map(|(_, one)| one)
    }
}

/// Reads a line of the list of mods of Forge: `create.jar |Create |create |0.5.1 |DONE`. A long
/// name of a file is cut there, so it is none of the ones in `mods`.
fn listed_mod(line: &str, wanted: &Suspect) -> Option<Suspect> {
    let mut columns = line.split('|').map(str::trim);
    let (file, name, id) = (columns.next()?, columns.next()?, columns.next()?);
    let is_it = match &wanted.id {
        Some(wanted) => wanted == id,
        None => wanted.file.as_deref() == Some(file),
    };
    (is_it && is_id(id)).then(|| Suspect {
        id: Some(id.to_owned()),
        name: Some(name.to_owned()).filter(|name| !name.is_empty()),
        file: Some(file.to_owned()),
    })
}

/// The identifier and the name of each mod of a file.
fn mods_in(jar: &mut Jar) -> Vec<(String, Option<String>)> {
    #[derive(Deserialize)]
    struct Fabric {
        id: String,
        name: Option<String>,
    }
    let fabric = read(jar, "fabric.mod.json");
    let fabric = fabric.and_then(|text| serde_json::from_str::<Fabric>(&text).ok());
    let mut mods: Vec<_> = fabric.map(|one| (one.id, one.name)).into_iter().collect();
    for file in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        mods.extend(forge_mods(&read(jar, file).unwrap_or_default()));
    }
    mods
}

fn read(jar: &mut Jar, name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let file = jar.by_name(name).ok()?;
    file.take(LARGEST_DESCRIPTION)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads `modId` and `displayName` of each `[[mods]]`. The rest of the file does not matter.
fn forge_mods(text: &str) -> Vec<(String, Option<String>)> {
    let mut mods = Vec::new();
    for group in text.split("[[").filter(|group| group.starts_with("mods]]")) {
        let value = |wanted: &str| {
            let mut options = group.lines().filter_map(|line| line.split_once('='));
            let (_, value) = options.find(|(name, _)| name.trim() == wanted)?;
            let value = value.trim_start();
            let quote = value
                .chars()
                .next()
                .filter(|quote| "\"'".contains(*quote))?;
            value[1..].split(quote).next().map(str::to_owned)
        };
        if let Some(id) = value("modId") {
            mods.push((id, value("displayName")));
        }
    }
    mods
}

/// A text of a stranger in one line, without letters that hide or turn the others.
fn short(text: &str, longest: usize) -> String {
    let is_strange = |letter: char| {
        letter.is_control()
            || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let clean = text.trim().chars().filter(|letter| !is_strange(*letter));
    clean.take(longest).collect()
}

fn private(text: &str) -> String {
    redact(text, env::home_dir().as_deref())
}

fn shared_text(server: &Server, report: Option<&str>, console: &[String]) -> String {
    let version = server.minecraft_version.as_deref().unwrap_or("?");
    let loader = match server.loader {
        Loader::Vanilla => "Vanilla",
        Loader::Fabric => "Fabric",
        Loader::Forge => "Forge",
        Loader::NeoForge => "NeoForge",
        Loader::Paper => "Paper",
        Loader::Unknown => "?",
    };
    let mut text = format!("Minecraft {version}, {loader}\n\n");
    if let Some(report) = report {
        text.push_str(report);
        text.push('\n');
    }
    text.push_str("---- Last lines of the console ----\n");
    text.push_str(&console[console.len().saturating_sub(SHARED_LINES)..].join("\n"));
    private(&text)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;
    use crate::scan;

    /// The report of a server, with the lines of its error.
    fn report(error: &str) -> String {
        format!(
            "---- Minecraft Crash Report ----\n// Who set us up the TNT?\n\nTime: 2026-12-31 18:20:33\n{error}\n\n\n\
             A detailed walkthrough of the error, its code path and all known details is as follows:\n\
             ---------------------------------------------------------------------------------------\n\n"
        )
    }

    /// A server that ran for ten minutes, and closed one minute ago.
    struct Case {
        root: tempfile::TempDir,
        run: Run,
        console: Vec<String>,
    }

    impl Case {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("one")).unwrap();
            fs::write(root.path().join("one/server.properties"), "").unwrap();
            let noticed = SystemTime::now() - Duration::from_secs(60);
            let run = Run {
                started: noticed - Duration::from_secs(600),
                noticed,
                was_ready: false,
            };
            let console = Vec::new();
            Self { root, run, console }
        }

        fn path(&self, file: &str) -> PathBuf {
            self.root.path().join("one").join(file)
        }

        /// `age` is the time in seconds between the file and the moment when the server closed.
        fn write(&self, file: &str, bytes: impl AsRef<[u8]>, age: u64) {
            let file = self.path(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, bytes).unwrap();
            let file = File::options().append(true).open(file).unwrap();
            let date = self.run.noticed - Duration::from_secs(age);
            file.set_modified(date).unwrap();
        }

        fn write_jar(&self, name: &str, files: &[(&str, &str)]) {
            let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, text) in files {
                zip.start_file(*name, SimpleFileOptions::default()).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            let bytes = zip.finish().unwrap().into_inner();
            self.write(&format!("mods/{name}"), bytes, 0);
        }

        fn explain(&self) -> CrashReport {
            let server = scan(self.root.path()).unwrap().remove(0);
            explain(&server, &self.run, &self.console)
        }

        /// The cause with a report and a console.
        fn cause(&mut self, report: &str, console: &str) -> CrashCause {
            self.console = console.lines().map(str::to_owned).collect();
            self.write(
                "crash-reports/crash-2026-12-31_18.20.33-server.txt",
                report,
                1,
            );
            self.explain().cause
        }

        /// The cause of a server that wrote no report.
        fn cause_of_console(&mut self, console: &str) -> CrashCause {
            self.console = console.lines().map(str::to_owned).collect();
            self.explain().cause
        }
    }

    fn mods(is_sure: bool, mods: &[(&str, Option<&str>)]) -> CrashCause {
        let mods = mods.iter().map(|(name, file)| FailedMod {
            name: (*name).to_owned(),
            file: file.map(str::to_owned),
        });
        CrashCause::Mods {
            mods: mods.collect(),
            is_sure,
        }
    }

    fn unknown(description: Option<&str>) -> CrashCause {
        CrashCause::Unknown {
            description: description.map(str::to_owned),
        }
    }

    const TICKING: &str = "Description: Exception in server tick loop\n\n\
        java.lang.NullPointerException: Cannot invoke \"Foo.bar()\" because \"foo\" is null\n\
        \tat net.minecraft.server.MinecraftServer.m_5705_(MinecraftServer.java:814) ~[server-1.20.1.jar%23249!/:?] {re:classloading}\n\
        \tat com.yungnickyoung.bettercaves.Caves$Carver.carve(Caves.java:55) ~[better.jar%23200!/:2.0.5] {re:classloading}\n\
        \tat java.lang.Thread.run(Thread.java:840) ~[?:?] {}";

    #[test]
    fn names_the_mod_of_a_section_of_forge() {
        let mut case = Case::new();
        case.write("mods/YungsBetterCaves-1.20.1.jar", "", 0);
        let error = report(
            "Description: Mod loading error has occurred\n\njava.lang.Exception: Mod Loading has failed",
        );
        let section = |mod_file: &str| {
            format!(
                "{error}-- Head --\nThread: main\n\n-- MOD bettercaves --\nDetails:\n\tMod File: {mod_file}\n\
                 \tFailure message: §eBetter Caves§r (bettercaves) has failed to load correctly\n\
                 \t\t§7java.lang.NullPointerException: null\n\tMod Version: 2.0.5\n\
                 \tException message: java.lang.NullPointerException: null\nStacktrace:\n\
                 \tat com.foo.Bar.baz(Bar.java:1)\n\n-- System Details --\nDetails:\n\tJava Version: 17.0.9\n"
            )
        };
        let expected = mods(
            true,
            &[("Better Caves", Some("YungsBetterCaves-1.20.1.jar"))],
        );
        for file in [
            "/C:/Users/Ana/bmc4/mods/YungsBetterCaves-1.20.1.jar",
            r"C:\Users\Ana\bmc4\mods\YungsBetterCaves-1.20.1.jar",
            "YungsBetterCaves-1.20.1.jar",
        ] {
            assert_eq!(case.cause(&section(file), ""), expected);
        }
        // A file that is not in `mods` is of no use, and it can be any text
        for file in ["NO FILE INFO", "/other/evil.jar", "../server.properties"] {
            let expected = mods(true, &[("Better Caves", None)]);
            assert_eq!(case.cause(&section(file), ""), expected);
        }
        let newer = section("/srv/mods/YungsBetterCaves-1.20.1.jar")
            .replace(
                "-- MOD bettercaves --",
                "-- Mod loading issue for: bettercaves --",
            )
            .replace("Mod File", "Mod file");
        assert_eq!(case.cause(&newer, ""), expected);
        let nameless = section("/srv/mods/YungsBetterCaves-1.20.1.jar")
            .replace("MOD bettercaves", "NO MOD INFO AVAILABLE")
            .replace("§eBetter Caves§r (bettercaves) has failed", "It has failed");
        let file = "YungsBetterCaves-1.20.1.jar";
        assert_eq!(case.cause(&nameless, ""), mods(true, &[(file, Some(file))]));
    }

    #[test]
    fn several_suspects_are_a_guess() {
        let mut case = Case::new();
        case.write("mods/create-1.20.1.jar", "", 0);
        let head = format!("{}-- Head --\nThread: Server thread\n", report(TICKING));
        let end = "\nStacktrace:\n\tat com.foo.Bar.baz(Bar.java:1)\n\n-- System Details --\nDetails:\n\tMod List: \n\
            \t\tcreate-1.20.1.jar            |Create                        |create                        |0.5.1.f             |DONE      |Manifest: NOSIGNATURE\n";
        let one = "Suspected Mod: \n\tCreate (create), Version: 0.5.1.f\n\t\tIssue tracker URL: https://github.com/a (b)\n\t\tat TRANSFORMER/create@0.5.1.f/com.foo.Bar.baz(Bar.java:1)";
        let create = ("Create", Some("create-1.20.1.jar"));
        let cause = case.cause(&format!("{head}{one}{end}"), "");
        assert_eq!(cause, mods(false, &[create]));

        let two = "Suspected Mods: \n\tCreate (create), Version: 0.5.1.f\n\t\tat a\n\tFoo (Forge) (foo), Version: 1\n\t\tat b\n\tMinecraft (minecraft), Version: 1.20.1";
        let cause = case.cause(&format!("{head}{two}{end}"), "");
        assert_eq!(cause, mods(false, &[create, ("Foo (Forge)", None)]));
        // Another mod writes them in one line
        let line = "Suspected Mods: Create (create), Foo (Forge) (foo)";
        let cause = case.cause(&format!("{head}{line}{end}"), "");
        assert_eq!(cause, mods(false, &[create, ("Foo (Forge)", None)]));

        let none = case.cause(&format!("{head}Suspected Mods: NONE{end}"), "");
        assert_eq!(none, unknown(Some("Exception in server tick loop")));
    }

    #[test]
    fn a_mod_of_the_stack_trace_is_a_guess() {
        let mut case = Case::new();
        case.write_jar(
            "caves.jar",
            &[
                ("com/yungnickyoung/bettercaves/Caves$Carver.class", ""),
                (
                    "META-INF/mods.toml",
                    "modLoader=\"javafml\"\n[[mods]]\nmodId = \"bettercaves\" # id\ndisplayName='Better Caves'\n[[dependencies.bettercaves]]\nmodId=\"forge\"\n",
                ),
            ],
        );
        case.write_jar("other.jar", &[("com/foo/Bar.class", "")]);
        case.write("mods/broken.jar", "PK no", 0);
        let better = ("Better Caves", Some("caves.jar"));
        assert_eq!(case.cause(&report(TICKING), ""), mods(false, &[better]));

        // The deepest error is the reason of the others
        let deeper = format!(
            "{TICKING}\nCaused by: java.lang.IllegalStateException: no\n\tat knot//com.foo.Bar.baz(Bar.java:1)\n\t... 3 more"
        );
        let cause = case.cause(&report(&deeper), "");
        assert_eq!(cause, mods(false, &[("other.jar", Some("other.jar"))]));

        // The details have the traces of other threads
        let details = report("Description: Ticking entity\n\njava.lang.Error: no");
        let details = format!("{details}Stacktrace:\n\tat com.foo.Bar.baz(Bar.java:1)\n");
        assert_eq!(case.cause(&details, ""), unknown(Some("Ticking entity")));
    }

    #[test]
    fn names_the_mod_that_fabric_blames() {
        let mut case = Case::new();
        case.write_jar(
            "example-1.0.jar",
            &[(
                "fabric.mod.json",
                r#"{ "id": "examplemod", "name": "Example Mod" }"#,
            )],
        );
        let expected = mods(true, &[("Example Mod", Some("example-1.0.jar"))]);
        for console in [
            "Exception in thread \"main\" java.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors, provided by 'examplemod' at 'com.example.ExampleMod'!\n\tat net.fabricmc.loader.impl.FabricLoaderImpl.lambda$invokeEntrypoints$2(FabricLoaderImpl.java:403)",
            "Caused by: org.spongepowered.asm.mixin.throwables.MixinApplyError: Mixin [examplemod.mixins.json:FooMixin from mod examplemod] from phase [DEFAULT] in config [examplemod.mixins.json] FAILED during APPLY",
        ] {
            assert_eq!(case.cause_of_console(console), expected, "{console}");
        }
        // The server can go on without some changes, and end for another reason
        let one = "[18:20:33] [main/ERROR]: Mixin apply for mod examplemod failed examplemod.mixins.json:FooMixin from mod examplemod -> net.minecraft.class_1: org.spongepowered.asm.mixin.injection.throwables.InvalidInjectionException no";
        let example = ("Example Mod", Some("example-1.0.jar"));
        assert_eq!(case.cause_of_console(one), mods(false, &[example]));
        let both = "[18:20:33] [main/ERROR]: Mixin apply for mod one failed a\n[18:20:33] [main/ERROR]: Mixin apply for mod two failed b";
        let cause = case.cause_of_console(both);
        assert_eq!(cause, mods(false, &[("one", None), ("two", None)]));
        // The mod works without this change
        let warning = "[18:20:33] [main/WARN]: Mixin apply for mod examplemod failed a";
        assert_eq!(case.cause_of_console(warning), unknown(None));
    }

    #[test]
    fn says_which_mods_are_missing_or_do_not_work_together() {
        let mut case = Case::new();
        let one = |name: &str, other: &str, kind| ModProblem {
            name: name.into(),
            other: other.into(),
            kind,
        };
        let fabric = "[18:20:33] [main/ERROR]: Incompatible mods found!\n\
            net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\n\
            A potential solution has been determined, this may resolve your problem:\n\
            \t - Install fabric-api, any version.\nMore details:\n\
            \t - Mod 'Mod Menu' (modmenu) 7.2.2 requires any version of fabric-api, which is missing!\n\
            \t - Mod 'Lithium' (lithium) 0.11.2 requires version 1.20.1 of 'Minecraft' (minecraft), but only the wrong version is present: 1.20.4!\n\
            \t - Mod 'OptiFabric' (optifabric) 1.11 is incompatible with any version of mod 'Sodium' (sodium), but a matching version is present: 0.4.1!\n\
            \tat net.fabricmc.loader.impl.FormattedException.ofLocalized(FormattedException.java:51)";
        let problems = vec![
            one("Mod Menu", "fabric-api", ModProblemKind::Missing),
            one("Lithium", "Minecraft", ModProblemKind::Platform),
            one("OptiFabric", "Sodium", ModProblemKind::Conflict),
        ];
        let expected = CrashCause::IncompatibleMods { problems };
        assert_eq!(case.cause_of_console(fabric), expected);

        let forge = "[31Dec2026 18:20:33.123] [main/ERROR] [net.minecraftforge.fml.loading.ModSorter/LOADING]: Missing or unsupported mandatory dependencies:\n\
            \tMod ID: 'curios', Requested by: 'artifacts', Expected range: '[5.2.0-beta.3,)', Actual version: '[MISSING]'\n\
            \tMod ID: 'forge', Requested by: 'create', Expected range: '[47.1.3,)', Actual version: '47.1.0'";
        let missing = one("artifacts", "curios", ModProblemKind::Missing);
        let old = one("create", "forge", ModProblemKind::Platform);
        let problems = vec![missing.clone(), old];
        let expected = CrashCause::IncompatibleMods { problems };
        assert_eq!(case.cause_of_console(forge), expected);

        // The report has it as the failure of the mod that needs the other one
        let section = "-- MOD artifacts --\nDetails:\n\tMod File: /srv/mods/artifacts.jar\n\
            \tFailure message: Mod §eartifacts§r requires §6curios§r §o5.2.0-beta.3 or above§r\n\
            \t\t§7Currently, §6curios§r§7 is §o§nnot installed\n\tMod Version: 9\n";
        let cause = case.cause(
            &(report("Description: Mod loading error has occurred") + section),
            "",
        );
        let problems = vec![missing];
        assert_eq!(cause, CrashCause::IncompatibleMods { problems });
    }

    #[test]
    fn recognizes_the_causes_that_are_not_a_mod() {
        let mut case = Case::new();
        let damaged = CrashCause::DamagedWorld;
        for (console, expected) in [
            (
                "Error: LinkageError occurred while loading main class net.minecraft.bundler.Main\n\
                 \tjava.lang.UnsupportedClassVersionError: net/minecraft/bundler/Main has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0",
                CrashCause::OldJava { needed: Some(21) },
            ),
            (
                "Exception in thread \"main\" java.lang.UnsupportedClassVersionError: a",
                CrashCause::OldJava { needed: None },
            ),
            (
                "[18:20:33] [Server thread/WARN]: **** FAILED TO BIND TO PORT!\n\
                 [18:20:33] [Server thread/WARN]: The exception was: java.net.BindException: Address already in use: bind",
                CrashCause::PortInUse,
            ),
            (
                "Exception in thread \"Server thread\" java.lang.OutOfMemoryError: Java heap space",
                CrashCause::OutOfMemory,
            ),
            (
                "java.lang.OutOfMemoryError: unable to create native thread: possibly out of memory",
                unknown(None),
            ),
            (
                "[18:20:33] [Server Watchdog/FATAL]: A single server tick took 60.00 seconds (should be max 0.05)",
                CrashCause::SlowTick { seconds: Some(60) },
            ),
            (
                "[18:20:33] [main/ERROR]: Failed to load level world",
                damaged.clone(),
            ),
            (
                "[18:20:33] [main/ERROR]: Failed to load world data from ./world/level.dat and ./world/level.dat_old. World files may be corrupted. Shutting down.",
                damaged.clone(),
            ),
        ] {
            assert_eq!(case.cause_of_console(console), expected, "{console}");
        }
    }

    #[test]
    fn the_report_also_says_the_other_causes() {
        let mut case = Case::new();
        for (error, expected) in [
            (
                "Description: Exception in server tick loop\n\njava.lang.OutOfMemoryError: Java heap space",
                CrashCause::OutOfMemory,
            ),
            (
                "Description: Watching Server\n\njava.lang.Error: ServerHangWatchdog detected that a single server tick took 75.31 seconds (should be max 0.05)",
                CrashCause::SlowTick { seconds: Some(75) },
            ),
        ] {
            assert_eq!(case.cause(&report(error), ""), expected);
        }
        // The report does not know that it is the port
        let port = "[18:20:33] [Server thread/WARN]: **** FAILED TO BIND TO PORT!\n[18:20:33] [Server thread/WARN]: The exception was: java.net.BindException: Address already in use: bind";
        let error = "Description: Exception in server tick loop\n\njava.lang.IllegalStateException: Failed to initialize server";
        assert_eq!(case.cause(&report(error), port), CrashCause::PortInUse);
    }

    #[test]
    fn nobody_can_invent_a_cause_in_the_chat() {
        let mut case = Case::new();
        let chat = "[18:20:33] [Server thread/INFO]: <Steve> java.lang.OutOfMemoryError\n\
            [31Dec2026 18:20:33.123] [Server thread/INFO] [net.minecraft.server.MinecraftServer/]: <Steve> A single server tick took 60.00 seconds\n\
            [18:20:33 INFO]: <Steve> provided by 'create' due to errors, Encountered an unexpected exception";
        assert_eq!(case.cause_of_console(chat), unknown(None));
        assert!(!chat.lines().any(is_crash));
        assert!(is_crash(
            "[18:20:33] [Server thread/ERROR]: Encountered an unexpected exception"
        ));
    }

    #[test]
    fn what_fails_at_the_start_does_not_explain_a_later_failure() {
        let mut case = Case::new();
        case.run.was_ready = true;
        let world = "[18:20:33] [main/ERROR]: Exception reading ./world/level.dat";
        assert_eq!(case.cause_of_console(world), unknown(None));
        let memory = "java.lang.OutOfMemoryError: Java heap space\n";
        assert_eq!(case.cause_of_console(memory), CrashCause::OutOfMemory);
        let long_ago = memory.to_owned() + &"[18:20:33] [Server thread/WARN]: a\n".repeat(500);
        assert_eq!(case.cause_of_console(&long_ago), unknown(None));
    }

    #[test]
    fn an_old_report_never_explains_a_new_failure() {
        let mut case = Case::new();
        let memory = report("Description: a\n\njava.lang.OutOfMemoryError: Java heap space");
        let old = "crash-reports/crash-2026-12-30_10.00.00-server.txt";
        let is_shared = |case: &Case| case.explain().text.contains("OutOfMemoryError");
        // From one second before the start, or with the wrong date of another computer
        case.write(old, &memory, 601);
        assert_eq!(case.explain().cause, unknown(None));
        assert!(!is_shared(&case));
        let file = File::options().append(true).open(case.path(old)).unwrap();
        file.set_modified(case.run.noticed + Duration::from_secs(3600))
            .unwrap();
        assert_eq!(case.explain().cause, unknown(None));

        case.write(old, &memory, 599);
        assert_eq!(case.explain().cause, CrashCause::OutOfMemory);
        assert!(is_shared(&case));
        // Only the last one of the run counts
        let newer = report("Description: Ticking entity\n\njava.lang.Error: no");
        assert_eq!(case.cause(&newer, ""), unknown(Some("Ticking entity")));
        assert!(!is_shared(&case));
    }

    #[test]
    fn a_huge_or_damaged_report_does_not_fail() {
        let mut case = Case::new();
        let name = "crash-reports/crash-2026-12-31_18.20.33-server.txt";
        let console = "java.lang.OutOfMemoryError: Java heap space";
        let limit = usize::try_from(LARGEST_REPORT).unwrap();
        case.write(name, vec![b'a'; limit + 1], 1);
        assert_eq!(case.cause_of_console(console), CrashCause::OutOfMemory);
        // After a power cut, a file can have only zeros
        case.write(name, [0; 5000], 1);
        assert_eq!(case.cause_of_console(""), unknown(None));
        fs::remove_file(case.path(name)).unwrap();
        fs::create_dir(case.path(name)).unwrap();
        assert_eq!(case.cause_of_console(""), unknown(None));
        fs::remove_dir(case.path(name)).unwrap();

        // Java 8 writes the paths of Windows with other letters
        let error = "Description: Ticking entity\n\njava.lang.Error: no";
        let mut bytes = (report(error) + r"Folder: C:\Users\Jos").into_bytes();
        bytes.extend(b"\xe9\\bmc4\n-- MOD ");
        case.write(name, bytes, 1);
        let found = case.explain();
        assert_eq!(found.cause, unknown(Some("Ticking entity")));
        assert!(found.text.contains(r"C:\Users\<user>\bmc4"));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_a_link_out_of_the_server() {
        use std::os::unix::fs::symlink;

        let mut case = Case::new();
        let memory = report("Description: a\n\njava.lang.OutOfMemoryError: Java heap space");
        case.write("outside/crash-1-server.txt", &memory, 1);
        case.write("outside/evil.jar", "", 1);
        symlink(case.path("outside"), case.path("crash-reports")).unwrap();
        symlink(case.path("outside"), case.path("mods")).unwrap();
        let blamed = "[18:20:33] [main/ERROR]: Mixin apply for mod evil failed a";
        assert_eq!(
            case.cause_of_console(blamed),
            mods(false, &[("evil", None)])
        );
        fs::remove_file(case.path("crash-reports")).unwrap();
        fs::create_dir(case.path("crash-reports")).unwrap();
        let link = case.path("crash-reports/crash-1-server.txt");
        symlink(case.path("outside/crash-1-server.txt"), link).unwrap();
        assert_eq!(case.cause_of_console(""), unknown(None));
    }

    #[test]
    fn says_when_it_closed_and_when_the_world_was_saved() {
        let case = Case::new();
        let seconds = |date: SystemTime| date.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let noticed = seconds(case.run.noticed);
        let found = case.explain();
        assert_eq!((found.closed, found.ran), (noticed, 600));
        assert_eq!((found.saved, found.may_have_lost_changes), (None, false));
        assert_eq!(found.cause, unknown(None));

        // The log can be the one of the last time, if Java did not even start
        case.write("logs/latest.log", "", 700);
        assert_eq!(case.explain().closed, noticed);
        case.write("logs/latest.log", "", 30);
        let found = case.explain();
        assert_eq!((found.closed, found.ran), (noticed - 30, 570));

        case.write("world/level.dat", "", 300);
        let found = case.explain();
        assert_eq!(
            (found.closed, found.saved),
            (noticed - 30, Some(noticed - 300))
        );
        assert!(!found.may_have_lost_changes, "nobody could play");
    }

    #[test]
    fn the_text_to_share_has_nothing_private() {
        let mut case = Case::new();
        let details = "-- System Details --\nDetails:\n\tJVM Flags: 1 total; -Dapi.token=abc\n\tFolder: /home/ana/bmc4\n";
        let console = "[18:20:33] [Server thread/INFO]: Steve[/203.0.113.5:51234] logged in\nrcon.password=hunter2\n[18:20:33 INFO]: Alex issued server command: /login swordfish\n[18:20:34] [Server thread/INFO]: Alex[/[2001:db8::1]:51234] logged in";
        case.cause(&(report(TICKING) + details), console);
        let text = case.explain().text;
        for private in [
            "abc",
            "ana",
            "203.0.113.5",
            "hunter2",
            "swordfish",
            "2001:db8",
        ] {
            assert!(!text.contains(private), "{private}");
        }
        for useful in ["Minecraft ?, ?", "Caves.java:55", "Steve[/<ip>:51234]"] {
            assert!(text.contains(useful), "{useful}");
        }
    }

    #[test]
    fn a_name_cannot_hide_text() {
        let mut case = Case::new();
        let name = format!("Bad\u{202e}\u{7} {}", "a".repeat(500));
        let text = format!("{}Suspected Mods: {name} (bad)\n", report("Description: a"));
        let expected = format!("Bad {}", "a".repeat(LONGEST_NAME - 4));
        assert_eq!(case.cause(&text, ""), mods(false, &[(&expected, None)]));
    }
    /// What a server says when it is ready.
    const DONE: &str = "[18:21:33] [Server thread/INFO]: Done (3.1s)! For help, type \"help\"\n";

    /// A section of a report of NeoForge about one mod.
    fn neoforge(failure: &str) -> String {
        report(
            "Description: Mod loading failures have occurred; consult the issue messages for more details\n\nnet.neoforged.neoforge.logging.CrashReportExtender$ModLoadingCrashException: Mod loading has failed",
        ) + "-- Mod loading issue for: oculus --\nDetails:\n\tMod file: /srv/mods/oculus.jar\n\tFailure message: "
            + failure
            + "\n\tMod version: 1\n"
    }

    #[test]
    fn a_crash_is_an_error_that_only_the_game_can_write() {
        for line in [
            "[18:20:33] [Server thread/ERROR]: Encountered an unexpected exception",
            "[31Dec2026 18:20:33.123] [Server thread/FATAL] [net.minecraft.server.MinecraftServer/]: Encountered an unexpected exception",
            "[18:20:33 ERROR]: Encountered an unexpected exception",
            // What 1.4.7 and 1.6.4 wrote
            "2027-01-01 11:00:22 [SEVERE] Encountered an unexpected exception RuntimeException",
        ] {
            assert!(is_crash(line), "{line}");
        }
        for line in [
            // A horse with that name
            "[18:20:33] [Server thread/WARN]: Encountered an unexpected exception (vehicle of Steve) moved wrongly! 0.3",
            "[18:20:33] [Server thread/ERROR]: Encountered an unexpected exception (vehicle of Steve)",
            "org.bukkit.command.CommandException: Unhandled exception executing 'warp Encountered an unexpected exception' in plugin Foo v1",
            "[18:20:33] [Server thread/INFO]: Encountered an unexpected exception",
            "Encountered an unexpected exception",
            "2027-01-01 11:00:22 [INFO] Encountered an unexpected exception RuntimeException",
            "2027-01-01 11:00:22 [SEVERE] Encountered an unexpected exception (vehicle of Steve)",
        ] {
            assert!(!is_crash(line), "{line}");
        }
    }

    #[test]
    fn the_name_of_an_animal_is_not_a_cause() {
        let mut case = Case::new();
        for name in [
            "java.lang.OutOfMemoryError",
            "java.lang.OutOfMemoryError: a",
            "FAILED during from mod create]",
            "Mixin apply for mod create failed",
            "**** FAILED TO BIND TO PORT!",
            "A single server tick took 60",
        ] {
            let line = format!(
                "{DONE}[18:22:33] [Server thread/WARN]: {name} (vehicle of Steve) moved wrongly! 0.3"
            );
            assert_eq!(case.cause_of_console(&line), unknown(None), "{name}");
            let details = report(
                "Description: Ticking entity\n\njava.lang.NullPointerException: a",
            ) + "-- Entity being ticked --\nDetails:\n\tEntity Type: minecraft:pig\n\tEntity Name: "
                + name
                + "\n";
            let expected = unknown(Some("Ticking entity"));
            assert_eq!(case.cause(&details, ""), expected, "{name}");
            fs::remove_dir_all(case.path("crash-reports")).unwrap();
        }
        let command = format!(
            "{DONE}[18:22:33] [Server thread/ERROR]: Command exception: /java.lang.OutOfMemoryError: a\norg.bukkit.command.CommandException: Unhandled exception executing 'java.lang.OutOfMemoryError: a' in plugin Foo v1"
        );
        assert_eq!(case.cause_of_console(&command), unknown(None));
    }

    #[test]
    fn the_last_failure_wins_over_the_earlier_ones() {
        let mut case = Case::new();
        // Paper goes on without a plugin for a newer Java
        let plugin = "[18:20:30 ERROR]: Could not load 'plugins/Foo.jar' in folder 'plugins'\norg.bukkit.plugin.InvalidPluginException: java.lang.UnsupportedClassVersionError: com/foo/Foo has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0\n";
        let port = "[18:20:33 WARN]: **** FAILED TO BIND TO PORT!\n[18:20:33 WARN]: The exception was: java.net.BindException: Address already in use: bind\n";
        let error = "Description: Exception in server tick loop\n\njava.lang.IllegalStateException: Failed to initialize server";
        let console = format!("{plugin}{port}");
        assert_eq!(case.cause(&report(error), &console), CrashCause::PortInUse);
        fs::remove_dir_all(case.path("crash-reports")).unwrap();
        let blamed = "Exception in thread \"main\" java.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors, provided by 'examplemod' at 'a'!\n";
        let example = mods(true, &[("examplemod", None)]);
        assert_eq!(case.cause_of_console(&format!("{plugin}{blamed}")), example);

        // The game reads the copy of the file, and goes on
        let level = "[18:20:30] [main/ERROR]: Exception reading ./world/level.dat\njava.util.zip.ZipException: Not in GZIP format\n";
        assert_eq!(case.cause_of_console(&format!("{level}{blamed}")), example);
        let other = "[18:20:33] [main/ERROR]: Failed to start the minecraft server\njava.lang.IllegalStateException: a\n";
        let cause = case.cause_of_console(&format!("{level}{other}"));
        assert_eq!(cause, unknown(None));

        // The last error does not say that it is because of the mod
        let mixin = "[18:20:31] [main/ERROR]: Mixin apply for mod foo failed a\n";
        let cause = case.cause_of_console(&format!("{mixin}{other}"));
        assert_eq!(cause, mods(false, &[("foo", None)]));

        // What the server survived hours ago
        let start = "[18:20:33] [Worker-Main-1/ERROR]: Task failed\njava.lang.OutOfMemoryError: Java heap space\n[18:20:34] [main/ERROR]: Mixin apply for mod foo failed foo.mixins.json:A from mod foo\n";
        let end = "[23:20:33] [Server thread/ERROR]: Encountered an unexpected exception\njava.lang.NullPointerException: a\n";
        let entity = report("Description: Ticking entity\n\njava.lang.NullPointerException: a");
        let cause = case.cause(&entity, &format!("{start}{DONE}{end}"));
        assert_eq!(cause, unknown(Some("Ticking entity")));
        let memory = "[19:20:33] [Worker-Main-1/ERROR]: Task failed\njava.lang.OutOfMemoryError: Java heap space\n";
        let cause = case.cause(&entity, &format!("{DONE}{memory}{end}"));
        assert_eq!(cause, unknown(Some("Ticking entity")));
        // The error of the report also wins over the one of the console
        let watchdog = "[23:20:33] [Server Watchdog/ERROR]: A single server tick took 60.00 seconds (should be max 0.05)";
        let memory = report("Description: a\n\njava.lang.OutOfMemoryError: Java heap space");
        assert_eq!(case.cause(&memory, watchdog), CrashCause::OutOfMemory);
    }

    #[test]
    fn a_world_that_does_not_load_at_all_is_damaged() {
        let mut case = Case::new();
        // From a real server 1.20.1
        let level = |name: &str| {
            format!(
                "[21:37:40] [ServerMain/ERROR]: Exception reading .\\world\\{name}\njava.util.zip.ZipException: Not in GZIP format\n\tat rb.b(SourceFile:31) ~[server-1.20.1.jar:?]\n"
            )
        };
        let end = "[21:37:41] [ServerMain/WARN]: Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with --safeMode\njava.util.concurrent.ExecutionException: java.io.UncheckedIOException: java.util.zip.ZipException: Not in GZIP format\n\tat a.b(a:1)\nCaused by: java.util.zip.ZipException: Not in GZIP format\n\tat a.b(a:1)\n";
        let both = level("level.dat") + &level("level.dat_old") + end;
        assert_eq!(case.cause_of_console(&both), CrashCause::DamagedWorld);
        // Without a copy, the last error is the same one
        let one = level("level.dat") + end;
        assert_eq!(case.cause_of_console(&one), CrashCause::DamagedWorld);
        let folder = "Unable to read or access folder where game worlds are saved!";
        let console = format!(
            "[18:20:33] [main/ERROR]: Failed to start the minecraft server\nnet.minecraft.world.level.storage.LevelStorageException: {folder}"
        );
        assert_eq!(case.cause_of_console(&console), unknown(Some(folder)));
        let locked = "[18:20:33] [main/ERROR]: Failed to start the minecraft server\nnet.minecraft.util.DirectoryLock$LockException: /srv/world/session.lock: already locked (possibly by other Minecraft instance?)";
        assert_eq!(case.cause_of_console(locked), CrashCause::WorldInUse);
        let short = "Exception in thread \"main\" aoa$a: C:\\bmc4\\.\\world\\session.lock: already locked (possibly by other Minecraft instance?)";
        assert_eq!(case.cause_of_console(short), CrashCause::WorldInUse);
    }

    #[test]
    fn says_why_the_port_does_not_open() {
        let mut case = Case::new();
        for (reason, expected) in [
            (
                "java.net.BindException: Address already in use: bind",
                CrashCause::PortInUse,
            ),
            (
                "io.netty.channel.unix.Errors$NativeIoException: bind(..) failed: Address already in use",
                CrashCause::PortInUse,
            ),
            (
                "java.net.BindException: Cannot assign requested address: bind",
                CrashCause::WrongAddress,
            ),
            (
                "java.net.BindException: No se puede asignar la dirección solicitada",
                CrashCause::WrongAddress,
            ),
            (
                "java.net.SocketException: Permission denied",
                CrashCause::PortDenied,
            ),
            (
                "java.net.SocketException: a",
                unknown(Some("java.net.SocketException: a")),
            ),
        ] {
            let console = format!(
                "[18:20:33] [Server thread/WARN]: **** FAILED TO BIND TO PORT!\n[18:20:33] [Server thread/WARN]: The exception was: {reason}\n[18:20:33] [Server thread/WARN]: Perhaps a server is already running on that port?"
            );
            assert_eq!(case.cause_of_console(&console), expected, "{reason}");
        }
    }

    #[test]
    fn a_suspect_is_always_a_guess() {
        let mut case = Case::new();
        for list in ["Create (create)", "Create (create), Minecraft (minecraft)"] {
            let text = format!("{}Suspected Mods: {list}\n", report("Description: a"));
            assert_eq!(case.cause(&text, ""), mods(false, &[("Create", None)]));
        }
        // One of two failures has no mod
        let failure = "oculus (oculus) encountered an error";
        assert_eq!(
            case.cause(&neoforge(failure), ""),
            mods(true, &[("oculus", None)])
        );
        let other = "\n-- Mod loading issue --\nDetails:\n\tMod file: <No mod information provided>\n\tFailure message: It failed\n";
        let cause = case.cause(&(neoforge(failure) + other), "");
        assert_eq!(cause, mods(false, &[("oculus", None)]));
        let platform = "\n-- MOD forge --\nDetails:\n\tMod File: forge.jar\n\tFailure message: Forge (forge) has failed\n";
        let cause = case.cause(&(neoforge(failure) + platform), "");
        assert_eq!(cause, mods(false, &[("oculus", None)]));
    }

    #[test]
    fn tells_a_conflict_an_old_java_and_another_loader_apart() {
        let mut case = Case::new();
        let problems = |name: &str, other: &str, kind| CrashCause::IncompatibleMods {
            problems: vec![ModProblem {
                name: name.into(),
                other: other.into(),
                kind,
            }],
        };
        let conflict =
            "Mod oculus is incompatible with embeddium any\n\t\tCurrently, embeddium is 1.0";
        let expected = problems("oculus", "embeddium", ModProblemKind::Conflict);
        assert_eq!(case.cause(&neoforge(conflict), ""), expected);
        fs::remove_dir_all(case.path("crash-reports")).unwrap();

        let fabric = |line: &str| {
            format!(
                "[18:20:33] [main/ERROR]: Incompatible mods found!\nnet.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\nMore details:\n\t - Mod {line}"
            )
        };
        let java = fabric(
            "'Sodium' (sodium) 0.5.3 requires version 21 or later of 'OpenJDK 64-Bit Server VM' (java), but only the wrong version is present: 17!",
        );
        assert_eq!(
            case.cause_of_console(&java),
            CrashCause::OldJava { needed: Some(21) }
        );
        let game = fabric(
            "'Lithium' (lithium) 0.11.2 requires version 1.20.1 of 'Minecraft' (minecraft), but only the wrong version is present: 1.20.4!",
        );
        let expected = problems("Lithium", "Minecraft", ModProblemKind::Platform);
        assert_eq!(case.cause_of_console(&game), expected);
        let forge = "[18:20:33] [main/ERROR]: Missing or unsupported mandatory dependencies:\n\tMod ID: 'neoforge', Requested by: 'create', Expected range: '[21.1.200,)', Actual version: '21.1.1'";
        let expected = problems("create", "neoforge", ModProblemKind::Platform);
        assert_eq!(case.cause_of_console(forge), expected);
    }

    #[test]
    fn names_the_two_files_of_a_mod() {
        let mut case = Case::new();
        case.write("mods/create-1.jar", "", 0);
        case.write("mods/create-2.jar", "", 0);
        let expected = CrashCause::DuplicateMod {
            name: "create".into(),
            files: vec!["create-1.jar".into(), "create-2.jar".into()],
        };
        let failure = "-- NO MOD INFO AVAILABLE --\nDetails:\n\tMod File: NO FILE INFO\n\tFailure message: Mod create is present in multiple files: create-1.jar, create-2.jar, other.jar\n";
        let text = report(
            "Description: Mod loading error has occurred\n\njava.lang.Exception: Mod Loading has failed",
        ) + failure;
        assert_eq!(case.cause(&text, ""), expected);
    }

    #[test]
    fn a_mod_for_the_game_is_not_for_a_server() {
        let mut case = Case::new();
        case.write_jar(
            "screens.jar",
            &[
                ("com/foo/Screens.class", ""),
                (
                    "fabric.mod.json",
                    r#"{ "id": "screens", "name": "Screens" }"#,
                ),
            ],
        );
        let client = |is_sure, list: &[(&str, Option<&str>)]| match mods(is_sure, list) {
            CrashCause::Mods { mods, is_sure } => CrashCause::ClientMod { mods, is_sure },
            other => other,
        };
        let screens = ("Screens", Some("screens.jar"));
        let class = "java.lang.RuntimeException: Attempted to load class net/minecraft/client/gui/screens/Screen for invalid dist DEDICATED_SERVER";
        let error = format!(
            "Description: Exception in server tick loop\n\njava.lang.BootstrapMethodError: {class}\n\tat net.minecraftforge.fml.loading.RuntimeDistCleaner.processClassWithFlags(RuntimeDistCleaner.java:57)\n\tat com.foo.Screens.open(Screens.java:5)"
        );
        assert_eq!(case.cause(&report(&error), ""), client(false, &[screens]));
        let section = neoforge("Oculus (oculus) encountered an error")
            + "\tException message: "
            + class
            + "\n";
        assert_eq!(case.cause(&section, ""), client(true, &[("Oculus", None)]));
        fs::remove_dir_all(case.path("crash-reports")).unwrap();
        let fabric = "Exception in thread \"main\" java.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors, provided by 'screens' at 'com.foo.Screens'!\n\tat a.b(a:1)\nCaused by: java.lang.RuntimeException: Cannot load class net.minecraft.class_437 in environment type SERVER\n\tat c.d(c:1)";
        assert_eq!(case.cause_of_console(fabric), client(true, &[screens]));
        let nameless =
            "[18:20:33] [main/ERROR]: Failed to start the minecraft server\n".to_owned() + class;
        assert_eq!(case.cause_of_console(&nameless), client(false, &[]));
    }

    #[test]
    fn tells_the_kinds_of_missing_memory_apart() {
        let mut case = Case::new();
        for (console, expected) in [
            (
                "Error occurred during initialization of VM\nCould not reserve enough space for 8388608KB object heap",
                CrashCause::NoFreeMemory {
                    may_need_64_bits: true,
                },
            ),
            (
                "Error occurred during initialization of VM\nCould not reserve enough space for object heap",
                CrashCause::NoFreeMemory {
                    may_need_64_bits: true,
                },
            ),
            (
                "[18:20:33] [main/INFO]: a\n#\n# There is insufficient memory for the Java Runtime Environment to continue.\n# Native memory allocation (mmap) failed to map 262144 bytes",
                CrashCause::NoFreeMemory {
                    may_need_64_bits: false,
                },
            ),
            (
                "Exception in thread \"main\" java.lang.OutOfMemoryError: Metaspace",
                unknown(None),
            ),
            (
                "Exception in thread \"main\" java.lang.OutOfMemoryError: GC overhead limit exceeded",
                CrashCause::OutOfMemory,
            ),
            (
                "Exception in thread \"ServerMain\" java.lang.ExceptionInInitializerError\n\tat cpo.<clinit>(SourceFile:1185)\nCaused by: java.lang.OutOfMemoryError: Java heap space\n\tat dca$a.a(SourceFile:1032)",
                CrashCause::OutOfMemory,
            ),
            (
                "Exception: java.lang.OutOfMemoryError thrown from the UncaughtExceptionHandler in thread \"main\"",
                CrashCause::OutOfMemory,
            ),
        ] {
            assert_eq!(case.cause_of_console(console), expected, "{console}");
        }
        // The section names the mod, and more memory for the server does not help
        let section = neoforge("Oculus (oculus) encountered an error")
            + "\tException message: java.lang.OutOfMemoryError: Metaspace\n";
        assert_eq!(case.cause(&section, ""), mods(true, &[("Oculus", None)]));
    }

    #[test]
    fn recognizes_the_watchdogs_of_the_game_and_of_paper() {
        let mut case = Case::new();
        let slow = |seconds| CrashCause::SlowTick { seconds };
        let real = |time: &str| {
            format!(
                "{DONE}[21:36:57] [Server Watchdog/ERROR]: A single server tick took {time} seconds (should be max 0.05)\n[21:36:57] [Server Watchdog/ERROR]: Considering it to be crashed, server will forcibly shutdown.\n[21:36:57] [Server thread/INFO]: Stopping server"
            )
        };
        let error =
            report("Description: Watching Server\n\njava.lang.Error: Watchdog\n\tat a.b(a:1)");
        assert_eq!(case.cause(&error, &real("60.00")), slow(Some(60)));
        assert_eq!(case.cause(&error, &real("0.00")), slow(None));
        assert_eq!(case.cause(&error, ""), slow(None));
        fs::remove_dir_all(case.path("crash-reports")).unwrap();
        let paper = DONE.to_owned()
            + "[18:20:33] [Paper Watchdog Thread/ERROR]: ------------------------------\n[18:20:33] [Paper Watchdog Thread/ERROR]: The server has stopped responding! This is (probably) not a Paper bug.\n[18:20:33] [Paper Watchdog Thread/ERROR]: Current Thread: Server thread";
        assert_eq!(case.cause_of_console(&paper), slow(None));
        let early = DONE.to_owned()
            + "[18:20:33] [Paper Watchdog Thread/ERROR]: The server has not responded for 10 seconds! Creating thread dump";
        assert_eq!(case.cause_of_console(&early), unknown(None));
    }

    #[test]
    fn a_quiet_server_closed_after_its_last_line() {
        let mut case = Case::new();
        case.run.was_ready = true;
        case.run.started = case.run.noticed - Duration::from_secs(6 * 3600);
        let noticed = case
            .run
            .noticed
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        case.write("logs/latest.log", "", 3 * 3600);
        case.write("world/level.dat", "", 240);
        let found = case.explain();
        assert_eq!(found.closed, noticed - 240);
        // The date of the world has no parts of a second
        assert!((21_359..=21_360).contains(&found.ran));
        assert!(found.may_have_lost_changes);
        case.cause(&report("Description: a"), "");
        assert_eq!(case.explain().closed, noticed - 1);

        // Only the lines of the last save say that everything is there
        let stop = "[21:08:53] [Server thread/INFO]: Stopping server\n[21:08:53] [Server thread/INFO]: Saving worlds\n";
        let saved = "[21:08:54] [Server thread/INFO]: ThreadedAnvilChunkStorage: All dimensions are saved\n";
        for (console, may_have_lost) in [
            (format!("{stop}{saved}"), false),
            (format!("{saved}{stop}"), true),
            (stop.to_owned(), true),
        ] {
            case.cause_of_console(&console);
            assert_eq!(
                case.explain().may_have_lost_changes,
                may_have_lost,
                "{console}"
            );
        }
    }
    #[test]
    fn an_error_that_the_server_can_survive_is_not_a_cause() {
        let mut case = Case::new();
        let plugin = "[18:20:30 ERROR]: Could not load 'plugins/Foo.jar' in folder 'plugins'\norg.bukkit.plugin.InvalidPluginException: java.lang.UnsupportedClassVersionError: com/foo/Foo has been compiled by a more recent version of the Java Runtime (class file version 65.0)\n";
        let level = "[18:20:30] [main/ERROR]: Exception reading ./world/level.dat\njava.util.zip.ZipException: Not in GZIP format\n";
        let client = "[18:20:30] [main/ERROR]: A mod has a problem\njava.lang.RuntimeException: Cannot load class net.minecraft.class_437 in environment type SERVER\n";
        for error in [plugin, level, client] {
            // The system can end Java at any moment, and Java can fail by itself
            for end in [
                "",
                "[18:20:36] [Server thread/INFO]: Preparing spawn area: 10%",
                "[18:20:36] [Server thread/INFO]: Preparing spawn area: 10%\n#\n# A fatal error has been detected by the Java Runtime Environment:",
            ] {
                let cause = case.cause_of_console(&format!("{error}{end}"));
                assert_eq!(cause, unknown(None), "{error}{end}");
            }
        }
        let mixin = "[18:20:30] [main/ERROR]: Mixin apply for mod foo failed a";
        assert_eq!(case.cause_of_console(mixin), mods(false, &[("foo", None)]));
    }

    #[test]
    fn a_mod_that_uses_the_game_while_the_server_runs_is_a_guess() {
        let mut case = Case::new();
        case.run.was_ready = true;
        let error = "Description: Ticking player\n\njava.lang.BootstrapMethodError: java.lang.RuntimeException: Attempted to load class net/minecraft/client/Minecraft for invalid dist DEDICATED_SERVER\n\tat com.foo.Chair.use(Chair.java:5)";
        let cause = case.cause(&report(error), DONE);
        assert_eq!(cause, unknown(Some("Ticking player")));
        case.write_jar("furniture.jar", &[("com/foo/Chair.class", "")]);
        let furniture = ("furniture.jar", Some("furniture.jar"));
        let cause = case.cause(&report(error), DONE);
        assert_eq!(cause, mods(false, &[furniture]));
    }

    #[test]
    fn sees_the_lack_of_memory_behind_other_ends() {
        let mut case = Case::new();
        let joined = "[19:20:33] [Server thread/INFO]: Steve joined the game\n";
        let end = "Terminating due to java.lang.OutOfMemoryError: Java heap space";
        let cause = case.cause_of_console(&format!("{DONE}{joined}{end}"));
        assert_eq!(cause, CrashCause::OutOfMemory);

        let error =
            report("Description: Watching Server\n\njava.lang.Error: Watchdog\n\tat a.b(a:1)");
        let memory = "[19:20:33] [Worker-Main-3/ERROR]: Caught exception in thread Thread[#33]\njava.lang.OutOfMemoryError: GC overhead limit exceeded\n";
        let warning = "[19:20:34] [Server thread/WARN]: Can't keep up! Is the server overloaded?\n";
        let watchdog = "[19:21:33] [Server Watchdog/ERROR]: A single server tick took 60.00 seconds (should be max 0.05)\n[19:21:33] [Server Watchdog/ERROR]: Considering it to be crashed, server will forcibly shutdown.";
        let cause = case.cause(&error, &format!("{DONE}{memory}{warning}{watchdog}"));
        assert_eq!(cause, CrashCause::OutOfMemory);
        // Another one of hours ago has nothing to do with it
        let later = joined.repeat(50);
        let cause = case.cause(&error, &format!("{DONE}{memory}{later}{watchdog}"));
        assert_eq!(cause, CrashCause::SlowTick { seconds: Some(60) });
    }

    #[test]
    fn a_mod_can_need_an_older_java() {
        let mut case = Case::new();
        let forge = |range: &str, actual: &str| {
            format!(
                "[18:20:33] [main/ERROR]: Missing or unsupported mandatory dependencies:\n\tMod ID: 'java', Requested by: 'foo', Expected range: '{range}', Actual version: '{actual}'\n[18:20:33] [main/ERROR]: Failed to start the minecraft server\njava.lang.IllegalStateException: a"
            )
        };
        let fabric = |wanted: &str, actual: &str| {
            format!(
                "[18:20:33] [main/ERROR]: Incompatible mods found!\nnet.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\nMore details:\n\t - Mod 'A' (a) 1 requires {wanted} of 'OpenJDK 64-Bit Server VM' (java), but only the wrong version is present: {actual}!"
            )
        };
        let old = |needed| CrashCause::OldJava { needed };
        let new = |needed| CrashCause::NewJava { needed };
        for (console, expected) in [
            (forge("[17,18)", "21.0.2"), new(Some(17))),
            (forge("(,18)", "21.0.2"), new(None)),
            (forge("[21,)", "17.0.9"), old(Some(21))),
            (fabric("version 21 or later", "17"), old(Some(21))),
            (
                fabric(
                    "any version between 17 (inclusive) and 18 (exclusive)",
                    "21",
                ),
                new(Some(17)),
            ),
            (fabric("any version before 21", "21"), new(None)),
        ] {
            assert_eq!(case.cause_of_console(&console), expected, "{console}");
        }
    }

    #[test]
    fn a_report_that_the_server_survived_is_not_the_cause() {
        let mut case = Case::new();
        case.run.was_ready = true;
        case.run.started = case.run.noticed - Duration::from_secs(6 * 3600);
        let name = "crash-reports/crash-1-server.txt";
        let error = report("Description: a\n\njava.lang.OutOfMemoryError: Java heap space");
        case.write(name, &error, 5 * 3600);
        case.write("logs/latest.log", "", 10);
        let joined = format!("{DONE}[23:20:33] [Server thread/INFO]: Steve joined the game\n");
        assert_eq!(case.cause_of_console(&joined), unknown(None));
        assert!(!case.explain().text.contains("OutOfMemoryError"));
        // Java can stay open for hours after the error, until somebody ends it
        let crash = "[18:25:33] [Server thread/ERROR]: Encountered an unexpected exception\njava.lang.OutOfMemoryError: Java heap space\n";
        let cause = case.cause_of_console(&format!("{joined}{crash}"));
        assert_eq!(cause, CrashCause::OutOfMemory);
        case.write(name, &error, 120);
        assert_eq!(case.cause_of_console(&joined), CrashCause::OutOfMemory);
    }
}
