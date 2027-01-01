//! What the app does with a server at the hour that the user chose, and how it went.

use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::{OffsetDateTime, UtcOffset};

use crate::{
    json_file,
    launch::{self, BackupSettings},
    talk::command_of,
};

const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;
/// The app can look a bit late, such as after a short sleep of the computer. After this time, a task
/// waits for its next day, because nobody expects it any more.
const LATEST: i64 = 5 * MINUTE;
const LONGEST_WARNING: u8 = 60;
/// The remote console does not accept much more, and a letter can need four bytes.
const LONGEST_TEXT: usize = 200;
const LONGEST_COMMAND: usize = 1000;

/// The names of the parts of `gestor.json` that belong to this module.
const TASKS: &str = "tasks";
const START_AGAIN: &str = "startAgain";

/// Something that the app does with a server at the same hour of some days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// The app gives one to each new task, which comes with an empty one.
    pub id: String,
    pub is_on: bool,
    /// From Monday, which is 1, to Sunday, which is 7.
    pub days: Vec<u8>,
    /// In the clock of the computer.
    pub hour: u8,
    pub minute: u8,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Restart {
        /// How long before it the players know it. With zero, nobody tells them.
        warn_minutes: u8,
        waits_for_players: bool,
    },
    /// It writes in the chat.
    Message {
        text: String,
    },
    Command {
        command: String,
    },
}

/// Whether the app starts a server again when it closes by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StartAgain {
    pub is_on: bool,
    /// How many times in a row. After them, the server has a problem that a start does not solve.
    pub times: u32,
}

impl Default for StartAgain {
    fn default() -> Self {
        Self {
            is_on: false,
            times: 3,
        }
    }
}

/// What the file of a server says about this module.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub tasks: Vec<Task>,
    /// The tasks that this version of the app does not understand. They stay in the file.
    pub unknown: usize,
    pub start_again: StartAgain,
    pub backups: BackupSettings,
}

/// What the interface shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTasks {
    pub tasks: Vec<TaskState>,
    /// How many tasks only another version of the app understands.
    pub unknown: usize,
    pub start_again: StartAgain,
    /// The server closed by itself too many times in a row, so the app has stopped trying.
    pub has_given_up: bool,
    pub backups: BackupSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskState {
    #[serde(flatten)]
    pub task: Task,
    pub last: Option<Run>,
    pub now: Option<Progress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Progress {
    /// Somebody plays, or the server does something else. The time is in seconds since 1970.
    Waiting {
        until: i64,
    },
    Running,
}

/// How a task went the last time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// Its hour, in seconds since 1970, also if it ran later.
    pub time: i64,
    pub outcome: Outcome,
}

/// Why a task was not done, or that it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", content = "detail", rename_all = "camelCase")]
pub enum Outcome {
    Done,
    AppClosed,
    /// The computer slept.
    Asleep,
    ServerOff,
    /// Somebody played all the time.
    Players,
    /// The server does not tell the app whether somebody plays.
    HiddenPlayers,
    /// A backup, for example.
    Busy,
    /// The user stopped the server in the meantime.
    Stopped,
    /// The app left the server open, because it could not start it again.
    CannotStart,
    /// The app could not read the file with the tasks.
    Unreadable,
    /// The server has closed, and the user has to answer something before it starts.
    NeedsAnswer,
    /// The interface translates the codes.
    Failed(String),
}

/// What a task has to do now. The times are in seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Now(i64),
    /// Nobody looked at its hour, and it is too late.
    Missed(i64),
    /// A restart is near, and the players do not know it yet.
    Soon(i64),
}

/// How many seconds a clock is ahead of UTC at a moment.
pub type Clock<'a> = dyn Fn(i64) -> Option<i64> + 'a;

/// The clock of the computer, with its summer time.
pub fn local_clock(moment: i64) -> Option<i64> {
    let moment = OffsetDateTime::from_unix_timestamp(moment).ok()?;
    let offset = UtcOffset::local_offset_at(moment).ok()?;
    Some(offset.whole_seconds().into())
}

/// The first moment when a clock shows an hour. `wanted` is that hour as if the clock was in UTC.
/// In spring, the clock jumps over some hours, and then it is the first one that exists after them.
fn first_moment(wanted: i64, clock: &Clock) -> Option<i64> {
    // A clock changes at most once in these two days
    let (mut before, mut after) = (wanted - DAY, wanted + DAY);
    let (old, new) = (clock(before)?, clock(after)?);
    // In autumn, an hour happens twice, and the first time has the old difference
    for ahead in [old, new] {
        if clock(wanted - ahead)? == ahead {
            return Some(wanted - ahead);
        }
    }
    while after - before > 1 {
        let middle = before + (after - before) / 2;
        if clock(middle)? == old {
            before = middle;
        } else {
            after = middle;
        }
    }
    Some(after)
}

impl Task {
    fn is_valid(&self) -> bool {
        let is_short = |text: &str, limit| text.chars().count() <= limit;
        let is_good_action = match &self.action {
            Action::Restart { warn_minutes, .. } => *warn_minutes <= LONGEST_WARNING,
            Action::Message { text } => {
                !text.trim().is_empty()
                    && is_short(text, LONGEST_TEXT)
                    && !text.contains(char::is_control)
            }
            Action::Command { command } => {
                command_of(command).is_ok() && is_short(command, LONGEST_COMMAND)
            }
        };
        is_good_action
            && self.hour < 24
            && self.minute < 60
            && !self.days.is_empty()
            && self.days.iter().all(|day| (1..=7).contains(day))
    }

    /// When the task runs on a day of the calendar, which counts from 1970.
    fn moment(&self, day: i64, clock: &Clock) -> Option<i64> {
        // The first day was a Thursday
        let weekday = (day + 3).rem_euclid(7) + 1;
        if !self.days.iter().any(|one| i64::from(*one) == weekday) {
            return None;
        }
        let minutes = i64::from(self.hour) * 60 + i64::from(self.minute);
        first_moment(day * DAY + minutes * MINUTE, clock)
    }

    /// What the task has to do, if the app looked for the last time at `last`.
    pub fn turn(&self, last: i64, now: i64, clock: &Clock) -> Option<Turn> {
        let today = (now + clock(now)?).div_euclid(DAY);
        let latest = (0..=7)
            .filter_map(|ago| self.moment(today - ago, clock))
            .find(|moment| *moment <= now);
        if let Some(moment) = latest.filter(|moment| *moment > last) {
            return Some(if now - moment <= LATEST {
                Turn::Now(moment)
            } else {
                Turn::Missed(moment)
            });
        }
        let Action::Restart { warn_minutes, .. } = self.action else {
            return None;
        };
        let next = (0..=1)
            .filter_map(|ahead| self.moment(today + ahead, clock))
            .find(|moment| *moment > now)?;
        let arrives = |minutes: u8| {
            let moment = next - i64::from(minutes) * MINUTE;
            last < moment && moment <= now
        };
        (warn_minutes > 0 && (arrives(warn_minutes) || arrives(1))).then_some(Turn::Soon(next))
    }
}

pub fn load(folder: &Path) -> io::Result<Plan> {
    fn read<T: Default + for<'de> Deserialize<'de>>(value: Option<Value>) -> T {
        value
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }
    let mut file = launch::read_file(folder)?;
    let list: Vec<Value> = read(file.remove(TASKS));
    let count = list.len();
    let tasks: Vec<Task> = list
        .into_iter()
        .filter_map(|task| serde_json::from_value(task).ok())
        .filter(Task::is_valid)
        .collect();
    Ok(Plan {
        unknown: count - tasks.len(),
        tasks,
        start_again: read(file.remove(START_AGAIN)),
        backups: read(file.remove("backups")),
    })
}

impl Plan {
    /// Whether the app does something with the server while it is open.
    pub fn needs_app(&self) -> bool {
        self.backups.every_minutes.is_some() || self.tasks.iter().any(|task| task.is_on)
    }
}

/// The tasks in the file, also the ones that the app does not understand.
fn list(file: &mut Map<String, Value>) -> io::Result<&mut Vec<Value>> {
    let list = file
        .entry(TASKS)
        .or_insert_with(|| Value::Array(Vec::new()));
    // Another version of the app keeps them in another way
    list.as_array_mut()
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn position(list: &[Value], id: &str) -> Option<usize> {
    list.iter().position(|task| task["id"] == id)
}

/// Adds a task, or changes the one with the same `id`.
pub fn save(folder: &Path, task: &Task) -> io::Result<()> {
    if !task.is_valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    launch::change_file(folder, |file| {
        let list = list(file)?;
        let mut task = task.clone();
        if task.id.is_empty() {
            task.id = new_id(list);
            list.push(serde_json::to_value(task)?);
        } else {
            let place = position(list, &task.id).ok_or(io::ErrorKind::NotFound)?;
            list[place] = serde_json::to_value(task)?;
        }
        Ok(())
    })
}

/// One that no other task has had, because the app remembers how each one went.
fn new_id(list: &[Value]) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let mut number = now.unwrap_or_default().as_nanos();
    loop {
        let id = format!("{number:x}");
        if position(list, &id).is_none() {
            return id;
        }
        number += 1;
    }
}

pub fn delete(folder: &Path, id: &str) -> io::Result<()> {
    launch::change_file(folder, |file| {
        list(file)?.retain(|task| task["id"] != id);
        Ok(())
    })
}

pub fn save_start_again(folder: &Path, start_again: &StartAgain) -> io::Result<()> {
    if !(1..=5).contains(&start_again.times) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    launch::change_file(folder, |file| {
        file.insert(START_AGAIN.to_owned(), serde_json::to_value(start_again)?);
        Ok(())
    })
}

/// How the tasks of all the servers went. It is lost without harm, so a damaged file is ignored.
#[derive(Default)]
pub struct TaskLog {
    file: OnceLock<PathBuf>,
    known: Mutex<Known>,
    /// Only one writes the file at a time.
    writing: Mutex<()>,
}

#[derive(Default)]
struct Known {
    saved: Saved,
    /// Whether the app has looked at the tasks since it opened.
    has_looked: bool,
    /// The tasks that have begun and not ended.
    running: HashSet<(PathBuf, String)>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    /// When the app looked at the tasks for the last time. After it, nobody did any.
    last_look: Option<i64>,
    /// By the folder of the server and the `id` of the task.
    runs: HashMap<PathBuf, HashMap<String, Run>>,
    /// The containers that the app stopped only to start them again, until it has done it. Each one
    /// has the `id` and the hour of its tasks.
    owed: HashMap<PathBuf, Vec<(String, i64)>>,
}

impl TaskLog {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads how the tasks went the last time that the app was open.
    pub fn open(&self, file: PathBuf) {
        self.known().saved = json_file::load(&file).unwrap_or_default();
        let _ = self.file.set(file);
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(file) = self.file.get() else {
            return Ok(());
        };
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut saved = self.known().saved.clone();
        // JSON has no way to write the name of a folder that is not text
        let runs = &mut saved.runs;
        runs.retain(|server, runs| server.to_str().is_some() && !runs.is_empty());
        saved.owed.retain(|server, _| server.to_str().is_some());
        json_file::replace(file, serde_json::to_vec(&saved)?)
    }

    /// Notes that the app looks at the tasks. Returns when it did it before, and why it has not
    /// looked since then if that was long ago.
    pub fn look(&self, now: i64) -> (i64, Outcome) {
        let mut known = self.known();
        // Somebody can put the clock back
        let last = known.saved.last_look.replace(now).unwrap_or(now).min(now);
        let why = if known.has_looked {
            Outcome::Asleep
        } else {
            Outcome::AppClosed
        };
        known.has_looked = true;
        (last, why)
    }

    /// Whether the app already knows how a task went at one of its hours, or is doing it.
    pub fn has(&self, server: &Path, id: &str, time: i64) -> bool {
        self.last(server, id).is_some_and(|run| run.time == time)
    }

    pub fn last(&self, server: &Path, id: &str) -> Option<Run> {
        self.known().saved.runs.get(server)?.get(id).cloned()
    }

    pub fn is_running(&self, server: &Path, id: &str) -> bool {
        let key = (server.to_owned(), id.to_owned());
        self.known().running.contains(&key)
    }

    /// A task begins. If the app closes before its end, the file already says that it was not done.
    pub fn begin(&self, server: &Path, id: &str, time: i64) {
        let key = (server.to_owned(), id.to_owned());
        self.known().running.insert(key);
        self.note(server, id, time, Outcome::AppClosed);
    }

    /// The end of a task that has begun. Nothing happens if the user has deleted it meanwhile.
    pub fn finish(&self, server: &Path, id: &str, time: i64, outcome: Outcome) {
        let key = (server.to_owned(), id.to_owned());
        if self.known().running.remove(&key) {
            self.note(server, id, time, outcome);
        }
    }

    /// Remembers how a task went.
    pub fn note(&self, server: &Path, id: &str, time: i64, outcome: Outcome) {
        {
            let mut known = self.known();
            let runs = known.saved.runs.entry(server.to_owned()).or_default();
            runs.insert(id.to_owned(), Run { time, outcome });
        }
        // The app goes on without the file
        let _ = self.save();
    }

    /// Notes that the app owes a start to a server. If the computer shuts down before it, nobody else
    /// does it: Docker leaves closed what somebody stopped.
    ///
    /// It only notes it in memory, because the caller has a lock. `save` has to come after it.
    pub fn owe_start(&self, server: &Path, tasks: Vec<(String, i64)>) {
        self.known().saved.owed.insert(server.to_owned(), tasks);
    }

    pub fn owed_start(&self, server: &Path) -> Option<Vec<(String, i64)>> {
        self.known().saved.owed.get(server).cloned()
    }

    /// The server has started, or somebody wants it closed.
    pub fn settle_start(&self, server: &Path) {
        let was_owed = self.known().saved.owed.remove(server).is_some();
        if was_owed {
            let _ = self.save();
        }
    }

    /// Another server can have this folder later.
    pub fn forget_server(&self, server: &Path) {
        {
            let mut known = self.known();
            known.saved.runs.remove(server);
            known.saved.owed.remove(server);
            known.running.retain(|(one, _)| one != server);
        }
        let _ = self.save();
    }

    pub fn forget(&self, server: &Path, id: &str) {
        let mut known = self.known();
        known.running.remove(&(server.to_owned(), id.to_owned()));
        if let Some(runs) = known.saved.runs.get_mut(server) {
            runs.remove(id);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    const HOUR: i64 = 60 * MINUTE;
    /// Sunday 29 March 2026, 01:00 in UTC: in Madrid, after 01:59 comes 03:00.
    const SPRING: i64 = 1_774_746_000;
    /// Sunday 25 October 2026, 01:00 in UTC: in Madrid, after 02:59 comes 02:00 again.
    const AUTUMN: i64 = 1_792_890_000;
    /// Monday 5 January 2026, 05:00 in Madrid.
    const MONDAY: i64 = 1_767_585_600;

    #[expect(clippy::unnecessary_wraps, reason = "it is a `Clock`")]
    fn madrid(moment: i64) -> Option<i64> {
        let is_summer = (SPRING..AUTUMN).contains(&moment);
        Some(if is_summer { 2 * HOUR } else { HOUR })
    }

    pub(crate) fn task(hour: u8, minute: u8, action: Action) -> Task {
        Task {
            id: "one".into(),
            is_on: true,
            days: (1..=7).collect(),
            hour,
            minute,
            action,
        }
    }

    pub(crate) fn restart(warn_minutes: u8, waits_for_players: bool) -> Action {
        Action::Restart {
            warn_minutes,
            waits_for_players,
        }
    }

    #[test]
    fn runs_once_in_its_minute_and_never_late() {
        let task = task(5, 0, restart(0, false));
        let turn = |last, now| task.turn(MONDAY + last, MONDAY + now, &madrid);
        assert_eq!(turn(-10, -5), None);
        assert_eq!(turn(-5, 0), Some(Turn::Now(MONDAY)));
        assert_eq!(turn(-1, 4), Some(Turn::Now(MONDAY)));
        assert_eq!(turn(0, 5), None, "the last look already saw it");
        // The computer slept
        assert_eq!(turn(-HOUR, 5 * MINUTE), Some(Turn::Now(MONDAY)));
        assert_eq!(turn(-HOUR, 5 * MINUTE + 1), Some(Turn::Missed(MONDAY)));
        // The app was closed for some days, and only the last time matters
        let days = 3 * DAY;
        assert_eq!(
            turn(-HOUR, days + HOUR),
            Some(Turn::Missed(MONDAY + days)),
            "it is Thursday"
        );
        assert_eq!(
            turn(HOUR, days - HOUR),
            Some(Turn::Missed(MONDAY + 2 * DAY))
        );
    }

    #[test]
    fn runs_only_on_its_days() {
        let mut task = task(5, 0, restart(0, false));
        let runs = |task: &Task| -> Vec<i64> {
            let is_now = |day: &i64| {
                let moment = MONDAY + day * DAY;
                task.turn(moment - 5, moment, &madrid) == Some(Turn::Now(moment))
            };
            (0..14).filter(is_now).collect()
        };
        assert_eq!(runs(&task), Vec::from_iter(0..14));
        task.days = vec![1, 7];
        assert_eq!(runs(&task), [0, 6, 7, 13]);
        // From Tuesday, the last time was on Monday, and from Monday at 04:00, on Sunday
        let missed = |now| task.turn(MONDAY - 9 * DAY, MONDAY + now, &madrid);
        assert_eq!(missed(DAY), Some(Turn::Missed(MONDAY)));
        assert_eq!(missed(-HOUR), Some(Turn::Missed(MONDAY - DAY)));
    }

    /// All the moments when a task runs, if the app looks every minute.
    fn moments(task: &Task, from: i64, to: i64) -> Vec<i64> {
        (from..to)
            .step_by(60)
            .filter_map(|now| match task.turn(now - 60, now, &madrid)? {
                Turn::Now(moment) => Some(moment),
                turn => panic!("{turn:?}"),
            })
            .collect()
    }

    #[test]
    fn an_hour_that_does_not_exist_runs_at_the_next_one_that_does() {
        let around = |hour, minute| {
            let task = task(hour, minute, restart(0, false));
            moments(&task, SPRING - 12 * HOUR, SPRING + 12 * HOUR)
        };
        assert_eq!(around(1, 59), [SPRING - MINUTE]);
        assert_eq!(around(2, 0), [SPRING]);
        assert_eq!(around(2, 30), [SPRING]);
        assert_eq!(around(3, 0), [SPRING]);
        assert_eq!(around(3, 30), [SPRING + 30 * MINUTE]);
        // The day before and the day after, with a difference of 23 hours
        let task = task(5, 0, restart(0, false));
        assert_eq!(
            moments(&task, SPRING - DAY, SPRING + DAY),
            [SPRING - 21 * HOUR, SPRING + 2 * HOUR]
        );
    }

    #[test]
    fn an_hour_that_happens_twice_runs_once() {
        let around = |hour, minute| {
            let task = task(hour, minute, restart(0, false));
            moments(&task, AUTUMN - 12 * HOUR, AUTUMN + 12 * HOUR)
        };
        assert_eq!(around(1, 59), [AUTUMN - HOUR - MINUTE]);
        assert_eq!(around(2, 0), [AUTUMN - HOUR]);
        assert_eq!(around(2, 30), [AUTUMN - 30 * MINUTE]);
        assert_eq!(around(3, 0), [AUTUMN + HOUR]);
    }

    #[test]
    fn warns_at_the_chosen_minutes_and_one_minute_before() {
        let warnings = |minutes| {
            let task = task(5, 0, restart(minutes, true));
            let is_soon = |minutes: &i64| {
                let now = MONDAY - minutes * MINUTE;
                task.turn(now - 60, now, &madrid) == Some(Turn::Soon(MONDAY))
            };
            (1..60).rev().filter(is_soon).collect::<Vec<_>>()
        };
        assert_eq!(warnings(10), [10, 1]);
        assert_eq!(warnings(30), [30, 1]);
        assert_eq!(warnings(1), [1]);
        assert_eq!(warnings(0), [0_i64; 0]);
        // At midnight, the warning is from the day before
        let mut midnight = task(0, 5, restart(10, false));
        midnight.days = vec![2];
        let moment = MONDAY + 19 * HOUR + 5 * MINUTE;
        let now = moment - 10 * MINUTE;
        assert_eq!(
            midnight.turn(now - 5, now, &madrid),
            Some(Turn::Soon(moment))
        );
        let message = task(5, 0, Action::Message { text: "a".into() });
        assert_eq!(message.turn(MONDAY - 61, MONDAY - 60, &madrid), None);
    }

    #[test]
    fn reads_the_clock_of_this_computer() {
        let ahead = local_clock(MONDAY).unwrap();
        assert!((-12 * HOUR..=14 * HOUR).contains(&ahead));
    }

    #[test]
    fn keeps_a_task_that_only_another_version_understands() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("gestor.json");
        let future = json!({ "id": "x", "kind": "dance", "steps": [1, 2] });
        let odd_hour = json!({
            "id": "y", "isOn": true, "days": [1], "hour": 25, "minute": 0,
            "kind": "message", "text": "a"
        });
        let text = json!({
            "memoryMb": 4096,
            "backups": { "everyMinutes": 60, "keep": 5 },
            "startAgain": "always",
            "tasks": [future, odd_hour, "text"]
        });
        fs::write(&file, text.to_string()).unwrap();
        let mut plan = load(root.path()).unwrap();
        assert_eq!((plan.tasks.len(), plan.unknown), (0, 3));
        assert_eq!(plan.start_again, StartAgain::default());
        assert_eq!(plan.backups.every_minutes, Some(60));

        // The other settings work, and a change of any part keeps the task
        assert_eq!(
            launch::load_settings(root.path()).unwrap().memory_mb,
            Some(4096)
        );
        let mut task = task(5, 0, restart(10, true));
        task.id.clear();
        save(root.path(), &task).unwrap();
        let changes = launch::LaunchChanges {
            memory_mb: Some(None),
            ..Default::default()
        };
        launch::save_settings(root.path(), &changes).unwrap();
        plan = load(root.path()).unwrap();
        assert_eq!((plan.tasks.len(), plan.unknown), (1, 3));
        task.id.clone_from(&plan.tasks[0].id);
        assert!(!task.id.is_empty());
        assert_eq!(plan.tasks[0], task);
        delete(root.path(), &task.id).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["tasks"], json!([future, odd_hour, "text"]));
    }

    #[test]
    fn changes_only_the_task_that_the_user_names() {
        let root = tempfile::tempdir().unwrap();
        let mut new = task(
            20,
            30,
            Action::Message {
                text: "Hola".into(),
            },
        );
        assert!(save(root.path(), &new).is_err(), "nobody has that `id`");
        new.id.clear();
        save(root.path(), &new).unwrap();
        save(root.path(), &new).unwrap();
        let first = load(root.path()).unwrap().tasks;
        assert_ne!(first[0].id, first[1].id);
        let mut changed = first[1].clone();
        changed.is_on = false;
        save(root.path(), &changed).unwrap();
        assert_eq!(
            load(root.path()).unwrap().tasks,
            [first[0].clone(), changed]
        );

        // Another version of the app keeps its tasks in another way
        fs::write(root.path().join("gestor.json"), r#"{ "tasks": {} }"#).unwrap();
        assert!(save(root.path(), &new).is_err());
    }

    #[test]
    fn does_not_accept_a_task_that_cannot_run() {
        let is_valid = |action| task(5, 0, action).is_valid();
        let message = |text: &str| Action::Message { text: text.into() };
        let command = |command: &str| Action::Command {
            command: command.into(),
        };
        assert!(is_valid(message("¡Hola, @a!")) && is_valid(command("/time set day")));
        let long = "a".repeat(LONGEST_TEXT + 1);
        for wrong in ["", "  ", "one\ntwo", &long] {
            assert!(!is_valid(message(wrong)), "{wrong:?}");
        }
        for wrong in ["", " / ", "say a\nstop", "--help"] {
            assert!(!is_valid(command(wrong)), "{wrong:?}");
        }
        assert!(!is_valid(restart(61, false)));
        for (days, hour, minute) in [(vec![], 5, 0), (vec![8], 5, 0), (vec![1], 24, 0)] {
            let mut task = task(hour, minute, restart(0, false));
            task.days = days;
            assert!(!task.is_valid());
        }
        let root = tempfile::tempdir().unwrap();
        for times in [0, 6] {
            let start_again = StartAgain { is_on: true, times };
            assert!(save_start_again(root.path(), &start_again).is_err());
        }
    }

    #[test]
    fn remembers_how_the_tasks_went_after_the_app_opens_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/tasks.json");
        let (server, other) = (Path::new("mc ñ"), Path::new("other"));
        let log = TaskLog::default();
        log.open(file.clone());
        assert_eq!(log.look(MONDAY), (MONDAY, Outcome::AppClosed));
        assert_eq!(log.look(MONDAY + 5), (MONDAY, Outcome::Asleep));
        log.begin(server, "one", MONDAY);
        log.finish(server, "one", MONDAY, Outcome::Players);
        log.begin(server, "two", MONDAY);
        assert!(log.is_running(server, "two") && !log.is_running(server, "one"));

        // The app closes in the middle of the second one
        let log = TaskLog::default();
        log.open(file.clone());
        let last = |id| log.last(server, id).map(|run| run.outcome);
        assert_eq!(last("one"), Some(Outcome::Players));
        assert_eq!(last("two"), Some(Outcome::AppClosed));
        assert!(log.has(server, "two", MONDAY) && !log.has(server, "two", MONDAY + DAY));
        assert!(!log.is_running(server, "two"));
        assert_eq!(log.last(other, "one"), None);
        assert_eq!(log.look(MONDAY + HOUR), (MONDAY + 5, Outcome::AppClosed));
        // Somebody puts the clock back
        assert_eq!(log.look(MONDAY), (MONDAY, Outcome::Asleep));

        // The user deletes it while it runs
        log.begin(server, "three", MONDAY);
        log.forget(server, "three");
        log.finish(server, "three", MONDAY, Outcome::Done);
        assert_eq!(log.last(server, "three"), None);

        fs::write(&file, "{").unwrap();
        let log = TaskLog::default();
        log.open(file);
        assert_eq!(log.last(server, "one"), None);
    }
}
