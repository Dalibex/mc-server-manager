//! What the app does alone with the servers: the tasks that the user has written, and starting again
//! the servers that close by themselves.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;

use crate::{
    Server,
    errors::explain,
    status::{Reason, Status},
    talk::chat,
    tasks::{
        self, Action, Clock, Outcome, Progress, ServerTasks, StartAgain, Task, TaskState, Turn,
        local_clock,
    },
};

use super::{
    Control, Exit, Manager, Running, Runtime, ServerState, StartProblem, StartRequest,
    is_docker_closed, lock, looks_closed,
};

const MINUTE: i64 = 60;
/// A restart that waits for the players looks at them once in this time.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
/// After this time, a restart does not wait for the players any more, and nobody does it.
const LONGEST_WAIT: i64 = 3 * 60 * MINUTE;
/// After this time, the players do not expect a restart any more, although the app warned them.
const WARNING_LASTS: i64 = 3 * MINUTE;
/// The computer needs a moment to free the port and the files of a server that has just closed.
const PAUSE: Duration = Duration::from_secs(10);
/// Docker or the disk can be slow for a moment, so one bad answer does not cancel a restart.
const LONGEST_REFUSAL: Duration = Duration::from_secs(5 * 60);
/// After this time, the app does not finish a restart that the computer cut when it shut down.
const LONGEST_DEBT: i64 = 24 * 60 * MINUTE;
/// A server that runs for this time works, so the next failure is another one.
const GOOD_RUN: Duration = Duration::from_secs(30 * 60);

/// What the app writes in the chat before a restart, in the language of the user.
#[derive(Debug, Clone, Default)]
pub struct ChatTexts {
    /// With `{minutes}` in the place of the number.
    pub restart_in: String,
    pub restart_in_one: String,
    /// What comes after them if the restart waits for the players.
    pub restart_waits: String,
}

/// A server that is closed and could not start without the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WantedStart {
    pub server: PathBuf,
    /// How it was running.
    pub request: StartRequest,
}

/// What the tasks need from the outside. The tests have their own clock and their own Java.
struct Outside<'a> {
    now: i64,
    /// The same moment, for the pauses, because the clock of the computer can change.
    instant: Instant,
    clock: &'a Clock<'a>,
    /// Whether a server that is open now could start again.
    can_start: &'a dyn Fn(&Server) -> bool,
    texts: &'a ChatTexts,
    start: &'a Start<'a>,
}

type Start<'a> = dyn Fn(&Server, &[Server], &StartRequest) -> io::Result<Option<StartProblem>> + 'a;

/// What goes on, by the folder of each server.
#[derive(Default)]
pub(super) struct OnTime {
    restarts: HashMap<PathBuf, Restart>,
    crashes: HashMap<PathBuf, Crash>,
    /// When the app told the players for the last time that a restart was near.
    warned: HashMap<PathBuf, i64>,
    /// When the app read the tasks for the last time, for the servers whose file cannot be read now.
    unread: HashMap<PathBuf, i64>,
    /// When to look again whether the app owes a start to some server.
    next_owed_look: Option<Instant>,
}

/// A restart, from the hour of its task until the server starts again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Restart {
    /// Several tasks can have the same hour, or arrive while the server closes.
    tasks: Vec<RestartTask>,
    /// The hour of the first one.
    time: i64,
    /// Why the server is still open.
    why: Outcome,
    /// Since when the app could not start the server again, in the last looks.
    refused: Option<Instant>,
    next_look: Instant,
    stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RestartTask {
    id: String,
    time: i64,
    warns: bool,
    waits_for_players: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The server is open, and this is not the moment.
    Waiting,
    /// The app has asked it to close.
    Closing {
        /// Where it answered.
        port: Option<u16>,
        /// The app started it, so it knows for sure when it has closed.
        was_child: bool,
    },
    /// Docker has the order to start it.
    Starting,
}

/// A server of the app that has closed by itself, and how many times in a row the app has started it
/// since then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Crash {
    tries: u32,
    port: u16,
    stage: CrashStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrashStage {
    /// It has just closed.
    Closed,
    /// The app waits until this moment to start it.
    Pause(Instant),
    Starting,
    /// The app has started it.
    Open,
    /// The app could not start it, so the window asks the user. The count goes on.
    Asking,
    /// It has closed too many times.
    GivenUp,
}

/// What a look at something that goes on has decided.
enum Next<T> {
    Look(T),
    /// It has ended. The restart of a task says how.
    End(Outcome),
}

impl OnTime {
    /// Whether some server closes, or is closed, and is about to start.
    pub(super) fn will_start_any(&self) -> bool {
        self.restarts.values().any(Restart::will_start)
            || self.crashes.values().any(Crash::will_start)
    }

    pub(super) fn will_start(&self, server: &Path) -> bool {
        self.restarts.get(server).is_some_and(Restart::will_start)
            || self.crashes.get(server).is_some_and(Crash::will_start)
    }

    /// Whether something has to happen now with a server.
    fn is_due(&self, server: &Path, now: Instant) -> bool {
        let restart = self.restarts.get(server);
        let crash = self.crashes.get(server);
        restart.is_some_and(|restart| restart.next_look <= now)
            || crash.is_some_and(|crash| crash.is_due(now))
    }

    fn is_warned(&self, server: &Path, now: i64) -> bool {
        let last = self.warned.get(server);
        last.is_some_and(|last| (0..=WARNING_LASTS).contains(&(now - last)))
    }

    pub(super) fn notice_crash(&mut self, server: &Path, child: &Running) {
        // Rare, and the file is small
        let is_on = tasks::load(server).is_ok_and(|plan| plan.start_again.is_on);
        if !is_on {
            self.crashes.remove(server);
            return;
        }
        let tries = self.crashes.get(server).map_or(0, |crash| crash.tries);
        let crash = Crash {
            tries: if child.started.elapsed().map_or(true, |ran| ran < GOOD_RUN) {
                tries
            } else {
                0
            },
            port: child.port,
            stage: CrashStage::Closed,
        };
        self.crashes.insert(server.to_owned(), crash);
    }

    /// How many times in a row a server that the app starts again has closed by itself.
    pub(super) fn crashes_in_a_row(&self, server: &Path) -> u32 {
        // A server that fails while it closes for a restart does not count for the limit
        let crash = self.crashes.get(server);
        crash.map_or(1, |crash| crash.tries.max(1))
    }

    pub(super) fn forget_crashes(&mut self, server: &Path) {
        self.crashes.remove(server);
    }

    /// The app is about to close, so nothing goes on.
    pub(super) fn take_all(&mut self) -> Vec<(PathBuf, Restart)> {
        self.crashes.clear();
        self.restarts.drain().collect()
    }
}

impl Restart {
    fn will_start(&self) -> bool {
        matches!(self.stage, Stage::Closing { .. })
    }
}

impl Crash {
    fn will_start(&self) -> bool {
        match self.stage {
            CrashStage::Closed | CrashStage::Pause(_) | CrashStage::Starting => true,
            CrashStage::Open | CrashStage::Asking | CrashStage::GivenUp => false,
        }
    }

    fn is_due(&self, now: Instant) -> bool {
        match self.stage {
            CrashStage::Closed => true,
            CrashStage::Pause(end) => end <= now,
            CrashStage::Starting | CrashStage::Open | CrashStage::Asking | CrashStage::GivenUp => {
                false
            }
        }
    }
}

impl Manager {
    /// Reads how the tasks went the last time that the app was open.
    pub fn set_task_file(&self, file: PathBuf) {
        self.task_log.open(file);
    }

    /// Notes when the app looked at the tasks for the last time, to know later which ones it missed.
    pub fn save_task_log(&self) -> io::Result<()> {
        self.task_log.save()
    }

    pub fn tasks(&self, server: &Server) -> io::Result<ServerTasks> {
        let plan = tasks::load(&server.path)?;
        let known = lock(&self.servers);
        let restart = known.on_time.restarts.get(&server.path).cloned();
        let crash = known.on_time.crashes.get(&server.path).copied();
        drop(known);
        let state = |task: Task| {
            let is_own = |restart: &&Restart| restart.tasks.iter().any(|one| one.id == task.id);
            let restart = restart.as_ref().filter(is_own);
            let now = match restart.map(|restart| (restart.stage, restart.time)) {
                Some((Stage::Waiting, time)) => Some(Progress::Waiting {
                    until: time + LONGEST_WAIT,
                }),
                Some(_) => Some(Progress::Running),
                None => {
                    let is_running = self.task_log.is_running(&server.path, &task.id);
                    is_running.then_some(Progress::Running)
                }
            };
            TaskState {
                last: self.task_log.last(&server.path, &task.id),
                now,
                task,
            }
        };
        Ok(ServerTasks {
            tasks: plan.tasks.into_iter().map(state).collect(),
            unknown: plan.unknown,
            start_again: plan.start_again,
            has_given_up: crash.is_some_and(|crash| crash.stage == CrashStage::GivenUp),
            backups: plan.backups,
        })
    }

    /// Adds a task, or changes the one with the same `id`.
    pub fn save_task(&self, server: &Server, task: &Task) -> io::Result<ServerTasks> {
        tasks::save(&server.path, task)?;
        self.stop_waiting(server, &task.id);
        self.tasks(server)
    }

    pub fn delete_task(&self, server: &Server, id: &str) -> io::Result<ServerTasks> {
        tasks::delete(&server.path, id)?;
        self.stop_waiting(server, id);
        self.task_log.forget(&server.path, id);
        self.tasks(server)
    }

    /// The user has changed a task that waits for the players, so its restart does not happen.
    fn stop_waiting(&self, server: &Server, id: &str) {
        let mut known = lock(&self.servers);
        let restarts = &mut known.on_time.restarts;
        let restart = restarts.get_mut(&server.path);
        let Some(restart) = restart.filter(|one| one.stage == Stage::Waiting) else {
            return;
        };
        let count = restart.tasks.len();
        restart.tasks.retain(|one| one.id != id);
        let was_there = restart.tasks.len() < count;
        if restart.tasks.is_empty() {
            restarts.remove(&server.path);
        }
        drop(known);
        if was_there {
            self.task_log.forget(&server.path, id);
        }
    }

    pub fn save_start_again(
        &self,
        server: &Server,
        start_again: &StartAgain,
    ) -> io::Result<ServerTasks> {
        tasks::save_start_again(&server.path, start_again)?;
        if !start_again.is_on {
            lock(&self.servers).on_time.forget_crashes(&server.path);
        }
        self.tasks(server)
    }

    /// The user does not want the start that is about to happen. Returns whether there was one.
    pub(super) fn cancel_start(&self, server: &Server) -> bool {
        self.task_log.settle_start(&server.path);
        let mut known = lock(&self.servers);
        if !known.on_time.will_start(&server.path) {
            return false;
        }
        known.on_time.forget_crashes(&server.path);
        let restart = known.on_time.restarts.remove_entry(&server.path);
        drop(known);
        self.cancel(restart, &Outcome::Stopped);
        true
    }

    /// The user has stopped a server, so nothing starts it again.
    pub(super) fn leave_off(&self, server: &Server) {
        let mut known = lock(&self.servers);
        known.on_time.forget_crashes(&server.path);
        known.recoveries.remove(&server.path);
        let restart = known.on_time.restarts.remove_entry(&server.path);
        drop(known);
        self.cancel(restart, &Outcome::Stopped);
    }

    pub(super) fn cancel(
        &self,
        restarts: impl IntoIterator<Item = (PathBuf, Restart)>,
        why: &Outcome,
    ) {
        for (server, restart) in restarts {
            // Docker goes on without the app
            let is_done = restart.stage == Stage::Starting;
            let why = if is_done { &Outcome::Done } else { why };
            self.task_log.settle_start(&server);
            self.finish(&server, &restart.tasks, why);
        }
    }

    fn finish(&self, server: &Path, tasks: &[RestartTask], outcome: &Outcome) {
        for RestartTask { id, time, .. } in tasks {
            self.task_log.finish(server, id, *time, outcome.clone());
        }
    }

    /// Does the tasks whose hour has come, goes on with the restarts, and starts again the servers
    /// that have closed by themselves. The app calls it every few seconds.
    ///
    /// Returns the servers that are closed now and could not start without the user.
    pub fn run_tasks(&self, now: SystemTime, texts: &ChatTexts) -> Vec<WantedStart> {
        self.run_tasks_in(&Outside {
            now: seconds(now),
            instant: Instant::now(),
            clock: &local_clock,
            can_start: &|server| self.can_start_again(server),
            texts,
            start: &|server, servers, request| self.start(server, servers, request),
        })
    }

    fn run_tasks_in(&self, outside: &Outside) -> Vec<WantedStart> {
        let servers = {
            let mut known = lock(&self.servers);
            if known.is_shutting_down || known.exit != Exit::No {
                return Vec::new();
            }
            known.notice_ends();
            known.list.clone()
        };
        self.forget_other_servers(&servers);
        // The app has not looked for its servers yet, so it cannot say that it has done their tasks
        if servers.is_empty() {
            return Vec::new();
        }
        let mut turns = self.turns(&servers, outside);
        let mut stuck = Vec::new();
        // Docker can be closed for days, and each look asks it
        let looks_for_owed = {
            let next = &mut lock(&self.servers).on_time.next_owed_look;
            let is_time = next.is_none_or(|next| next <= outside.instant);
            if is_time {
                *next = Some(outside.instant + LOOK_AGAIN);
            }
            is_time
        };
        for server in &servers {
            let turns = turns.remove(&server.path).unwrap_or_default();
            let is_due = lock(&self.servers)
                .on_time
                .is_due(&server.path, outside.instant);
            let owes = looks_for_owed && self.task_log.owed_start(&server.path).is_some();
            if turns.is_empty() && !is_due && !owes {
                continue;
            }
            // Another server can have needed a minute, and somebody can play here since then
            let (_, states) = self.look(&mut lock(&self.monitor), server);
            let Some(state) = states.first() else {
                continue;
            };
            if owes {
                self.take_up_restart(server, state, outside);
            }
            for (task, turn) in turns {
                self.take_turn(server, state, task, turn, outside);
            }
            let request = self
                .go_on_with_restart(server, &servers, state, outside)
                .or_else(|| self.go_on_after_crash(server, &servers, state, outside));
            stuck.extend(request.map(|request| WantedStart {
                server: server.path.clone(),
                request: StartRequest {
                    is_retry: true,
                    ..request
                },
            }));
        }
        stuck
    }

    /// The user has chosen another folder, so nobody looks at the servers of before.
    fn forget_other_servers(&self, servers: &[Server]) {
        let is_gone = |path: &PathBuf| !servers.iter().any(|server| server.path == *path);
        let gone: Vec<_> = {
            let on_time = &mut lock(&self.servers).on_time;
            on_time.crashes.retain(|path, _| !is_gone(path));
            on_time.unread.retain(|path, _| !is_gone(path));
            on_time.warned.retain(|path, _| !is_gone(path));
            let restarts = &mut on_time.restarts;
            restarts.extract_if(|path, _| is_gone(path)).collect()
        };
        self.cancel(gone, &Outcome::AppClosed);
    }

    /// The tasks that have something to do since the last look.
    fn turns(&self, servers: &[Server], outside: &Outside) -> HashMap<PathBuf, Vec<(Task, Turn)>> {
        let now = outside.now;
        let (last, why_missed) = self.task_log.look(now);
        // The hour of a task has no seconds, so nothing comes in the middle of a minute
        let is_new_minute = last.div_euclid(MINUTE) != now.div_euclid(MINUTE);
        let mut turns = HashMap::new();
        for server in servers {
            let unread = lock(&self.servers).on_time.unread.remove(&server.path);
            if !is_new_minute && unread.is_none() {
                continue;
            }
            let Ok(plan) = tasks::load(&server.path) else {
                // Another program can have the file open for a moment, so the app looks again soon
                let unread = unread.unwrap_or(last);
                let known = &mut lock(&self.servers).on_time.unread;
                known.insert(server.path.clone(), unread);
                continue;
            };
            let (last, why_missed) = match unread {
                Some(last) => (last, &Outcome::Unreadable),
                None => (last, &why_missed),
            };
            let turns_of_server: Vec<_> = plan
                .tasks
                .into_iter()
                .filter(|task| task.is_on)
                .filter_map(|task| Some((task.turn(last, now, outside.clock)?, task)))
                .filter_map(|(turn, task)| match turn {
                    Turn::Now(time) | Turn::Missed(time)
                        if self.task_log.has(&server.path, &task.id, time) =>
                    {
                        None
                    }
                    Turn::Missed(time) => {
                        let why = why_missed.clone();
                        self.task_log.note(&server.path, &task.id, time, why);
                        None
                    }
                    Turn::Now(_) | Turn::Soon(_) => Some((task, turn)),
                })
                .collect();
            if !turns_of_server.is_empty() {
                turns.insert(server.path.clone(), turns_of_server);
            }
        }
        turns
    }

    fn take_turn(
        &self,
        server: &Server,
        state: &ServerState,
        task: Task,
        turn: Turn,
        outside: &Outside,
    ) {
        match (task.action, turn) {
            (
                Action::Restart {
                    waits_for_players, ..
                },
                Turn::Soon(time),
            ) => {
                // After a backup, the last minute begins again
                let is_false = state.work.is_some() && time - outside.now <= MINUTE;
                if is_open(&state.status) && !is_false {
                    self.warn(server, time - outside.now, waits_for_players, outside);
                }
            }
            (
                Action::Restart {
                    warn_minutes,
                    waits_for_players,
                },
                Turn::Now(time),
            ) => {
                let task = RestartTask {
                    id: task.id,
                    time,
                    warns: warn_minutes > 0,
                    waits_for_players,
                };
                self.begin_restart(server, task, outside);
            }
            (Action::Message { text }, Turn::Now(time)) => {
                self.send_alone(
                    server,
                    state,
                    &chat(text.trim(), server.minecraft_version.as_deref()),
                    &task.id,
                    time,
                );
            }
            (Action::Command { command }, Turn::Now(time)) => {
                self.send_alone(server, state, &command, &task.id, time);
            }
            (_, Turn::Soon(_) | Turn::Missed(_)) => {}
        }
    }

    fn begin_restart(&self, server: &Server, task: RestartTask, outside: &Outside) {
        let path = &server.path;
        self.task_log.begin(path, &task.id, task.time);
        let mut known = lock(&self.servers);
        let is_ending = known.exit != Exit::No || known.is_shutting_down;
        let current = known.on_time.restarts.get_mut(path);
        let is_same = |one: &&mut Restart| one.stage != Stage::Waiting || one.time == task.time;
        let (ended, why) = if is_ending {
            // Since the look began
            (vec![task], Outcome::AppClosed)
        } else if let Some(current) = current.filter(is_same) {
            // The server only has to restart once
            current.tasks.push(task);
            return;
        } else {
            let restart = Restart {
                time: task.time,
                tasks: vec![task],
                why: Outcome::ServerOff,
                refused: None,
                next_look: outside.instant,
                stage: Stage::Waiting,
            };
            let before = known.on_time.restarts.insert(path.clone(), restart);
            before.map_or((Vec::new(), Outcome::Done), |one| (one.tasks, one.why))
        };
        drop(known);
        self.finish(path, &ended, &why);
    }

    /// Writes in the chat how long is left. Nobody waits for the answer, because a server that hangs
    /// can need a minute for it.
    fn warn(&self, server: &Server, seconds: i64, waits_for_players: bool, outside: &Outside) {
        let minutes = (seconds + MINUTE - 1) / MINUTE;
        let mut text = if minutes <= 1 {
            outside.texts.restart_in_one.clone()
        } else {
            let text = &outside.texts.restart_in;
            text.replace("{minutes}", &minutes.to_string())
        };
        if waits_for_players {
            text = format!("{text} {}", outside.texts.restart_waits);
        }
        if let Ok(Some(line)) =
            self.prepare(server, &chat(&text, server.minecraft_version.as_deref()))
        {
            thread::spawn(move || line.send());
        }
        let warned = &mut lock(&self.servers).on_time.warned;
        warned.insert(server.path.clone(), outside.now);
    }

    /// Sends the command of a task, and notes how it went when the server has answered.
    fn send_alone(&self, server: &Server, state: &ServerState, command: &str, id: &str, time: i64) {
        let path = &server.path;
        if !is_open(&state.status) {
            return self.task_log.note(path, id, time, Outcome::ServerOff);
        }
        self.task_log.begin(path, id, time);
        match self.prepare(server, command) {
            Ok(Some(line)) => {
                let log = Arc::clone(&self.task_log);
                let (path, id) = (path.clone(), id.to_owned());
                thread::spawn(move || {
                    let outcome = line.send().map_or_else(failed, |_| Outcome::Done);
                    log.finish(&path, &id, time, outcome);
                });
            }
            // It was the order to stop
            Ok(None) => self.task_log.finish(path, id, time, Outcome::Done),
            Err(error) => self.task_log.finish(path, id, time, failed(error)),
        }
    }

    /// Goes on with a restart that the end of the app cut in two, such as when the computer shut down.
    fn take_up_restart(&self, server: &Server, state: &ServerState, outside: &Outside) {
        let mut known = lock(&self.servers);
        if known.is_shutting_down || known.exit != Exit::No {
            return;
        }
        // Somebody can have stopped the server during the look, and that settles it
        let Some(tasks) = self.task_log.owed_start(&server.path) else {
            return;
        };
        if known.on_time.restarts.contains_key(&server.path) {
            return;
        }
        // Later, the user can have closed it without the app
        let is_old = |(_, time): &(String, i64)| outside.now - time > LONGEST_DEBT;
        if tasks.iter().all(is_old) {
            drop(known);
            self.task_log.settle_start(&server.path);
            return;
        }
        // With Docker closed, nobody knows yet whether the server is
        if is_docker_closed(&state.status) || !is_settled(&state.status) {
            return;
        }
        if !looks_closed(&state.status) {
            drop(known);
            self.task_log.settle_start(&server.path);
            return;
        }
        let tasks: Vec<_> = tasks
            .into_iter()
            .map(|(id, time)| RestartTask {
                id,
                time,
                warns: false,
                waits_for_players: false,
            })
            .collect();
        let restart = Restart {
            time: tasks.first().map_or(outside.now, |task| task.time),
            tasks: tasks.clone(),
            why: Outcome::AppClosed,
            refused: None,
            next_look: outside.instant,
            stage: Stage::Closing {
                port: None,
                was_child: false,
            },
        };
        known.on_time.restarts.insert(server.path.clone(), restart);
        drop(known);
        for RestartTask { id, time, .. } in tasks {
            self.task_log.begin(&server.path, &id, time);
        }
    }

    /// Returns how to start the server if it has closed and only the user can start it.
    fn go_on_with_restart(
        &self,
        server: &Server,
        servers: &[Server],
        state: &ServerState,
        outside: &Outside,
    ) -> Option<StartRequest> {
        let path = &server.path;
        let restart = lock(&self.servers).on_time.restarts.get(path).cloned();
        let mut restart = restart.filter(|one| one.next_look <= outside.instant)?;
        let mut stuck = None;
        let next = match restart.stage {
            Stage::Waiting => self.try_to_close(server, state, &mut restart, outside),
            Stage::Closing { port, was_child } => {
                let is_closing = matches!(state.status, Status::Stopping(_));
                if is_closing || !is_settled(&state.status) {
                    return None;
                }
                if looks_closed(&state.status) {
                    let request = StartRequest {
                        allow_hidden_java: was_child,
                        ..request_of(server, port)
                    };
                    match self.start_alone(server, servers, &request, outside) {
                        None => return None,
                        Some(Outcome::Done) if server.runtime == Runtime::Docker => {
                            Next::Look(Restart {
                                stage: Stage::Starting,
                                ..restart.clone()
                            })
                        }
                        Some(outcome) => {
                            stuck = (outcome != Outcome::Done).then_some(request);
                            Next::End(outcome)
                        }
                    }
                } else {
                    // Docker could not stop it, or somebody has already started it
                    let error = state.error.clone();
                    Next::End(error.map_or(Outcome::Done, Outcome::Failed))
                }
            }
            Stage::Starting => {
                let known = lock(&self.servers);
                if known.jobs.contains_key(path) {
                    return None;
                }
                let error = known.errors.get(path).cloned();
                Next::End(error.map_or(Outcome::Done, Outcome::Failed))
            }
        };
        let mut known = lock(&self.servers);
        // The user can have stopped the server or changed the task in the meantime
        let current = known.on_time.restarts.get_mut(path);
        let current = current.filter(|current| **current == restart)?;
        match next {
            Next::Look(after) => {
                *current = after;
                None
            }
            Next::End(outcome) => {
                known.on_time.restarts.remove(path);
                if stuck.is_some() {
                    // The app must not end before the window asks
                    known.failed_alone_at = Some(Instant::now());
                }
                drop(known);
                self.task_log.settle_start(path);
                self.finish(path, &restart.tasks, &outcome);
                stuck
            }
        }
    }

    /// Asks a server to close if this is a good moment. Then `restart` is what the app knows since
    /// the order.
    fn try_to_close(
        &self,
        server: &Server,
        state: &ServerState,
        restart: &mut Restart,
        outside: &Outside,
    ) -> Next<Restart> {
        let path = &server.path;
        if looks_closed(&state.status) || matches!(state.status, Status::Stopping(_)) {
            return Next::End(Outcome::ServerOff);
        }
        // Also if nobody plays now, because the computer can have slept since the last look
        if outside.now - restart.time >= LONGEST_WAIT {
            return Next::End(restart.why.clone());
        }
        let later = |why| Restart {
            why,
            refused: None,
            next_look: outside.instant + LOOK_AGAIN,
            ..restart.clone()
        };
        if !is_open(&state.status) {
            return Next::Look(later(Outcome::ServerOff));
        }
        // Nobody knows when it ends, so a warning would be false
        if state.work.is_some() {
            return Next::Look(later(Outcome::Busy));
        }
        // Of several tasks, one that does not wait is enough
        let waits_for_players = restart.tasks.iter().all(|one| one.waits_for_players);
        let warns = restart.tasks.iter().any(|one| one.warns);
        let must_warn = warns && !lock(&self.servers).on_time.is_warned(path, outside.now);
        let has_players = if waits_for_players || must_warn {
            self.has_players(server, state)
        } else {
            Some(false)
        };
        let players = has_players.map_or(Outcome::HiddenPlayers, |_| Outcome::Players);
        if waits_for_players && has_players != Some(false) {
            return Next::Look(later(players));
        }
        if !(outside.can_start)(server) {
            let since = restart.refused.unwrap_or(outside.instant);
            if outside.instant.saturating_duration_since(since) >= LONGEST_REFUSAL {
                return Next::End(Outcome::CannotStart);
            }
            return Next::Look(Restart {
                refused: Some(since),
                ..later(Outcome::CannotStart)
            });
        }
        if has_players != Some(false) {
            // The computer slept when the warning had to arrive, or a backup came after it
            self.warn(server, MINUTE, false, outside);
            return Next::Look(later(players));
        }
        let waiting = restart.clone();
        let closing = Restart {
            stage: Stage::Closing {
                port: state.port,
                was_child: state.control == Control::Console,
            },
            next_look: outside.instant,
            ..waiting.clone()
        };
        {
            let mut known = lock(&self.servers);
            // The looks before this can take a minute. Docker does not open again a container that
            // somebody stopped, and after this the app could not start it.
            if known.is_shutting_down || known.exit != Exit::No {
                return Next::Look(waiting);
            }
            // Somebody has stopped it since the look began, so it has to stay off
            if known.stopping.contains_key(path) {
                return Next::End(Outcome::Stopped);
            }
            let current = known.on_time.restarts.get_mut(path);
            let Some(current) = current.filter(|current| **current == waiting) else {
                // The user has changed it, and the caller notices it
                return Next::Look(waiting);
            };
            // From here on, a change of the task does not cancel it, because nobody would start the
            // server again
            current.clone_from(&closing);
            if server.runtime == Runtime::Docker {
                // With the lock, so that nobody can cancel the restart before this
                let tasks = closing.tasks.iter().map(|one| (one.id.clone(), one.time));
                self.task_log.owe_start(path, tasks.collect());
            }
        }
        // The app goes on without the file
        let _ = self.task_log.save();
        *restart = closing.clone();
        match self.begin_stop(server).map_err(failed) {
            Ok(()) => Next::Look(closing),
            Err(Outcome::Busy) => {
                // The server is still open
                self.task_log.settle_start(path);
                Next::Look(Restart {
                    why: Outcome::Busy,
                    next_look: outside.instant + LOOK_AGAIN,
                    ..waiting
                })
            }
            Err(outcome) => Next::End(outcome),
        }
    }

    /// Nothing if the server does not tell it.
    fn has_players(&self, server: &Server, state: &ServerState) -> Option<bool> {
        if let Some(players) = &state.players {
            return Some(players.online > 0);
        }
        let players = self.online_players(server).ok().flatten()?;
        Some(!players.is_empty())
    }

    /// Starts a server that nobody has asked for now. Returns how it went, or nothing if the app has
    /// to try again.
    fn start_alone(
        &self,
        server: &Server,
        servers: &[Server],
        request: &StartRequest,
        outside: &Outside,
    ) -> Option<Outcome> {
        let result = (outside.start)(server, servers, request);
        let known = lock(&self.servers);
        match result {
            Ok(None) => Some(Outcome::Done),
            Ok(Some(StartProblem::Busy)) => None,
            // Somebody else has started it now
            Ok(Some(StartProblem::AlreadyRunning)) if known.open.contains_key(&server.path) => {
                Some(Outcome::Done)
            }
            Ok(Some(_)) => Some(Outcome::NeedsAnswer),
            Err(_) if known.is_shutting_down || known.exit != Exit::No => None,
            Err(error) => Some(Outcome::Failed(explain(error))),
        }
    }

    /// Returns how to start the server if only the user can do it.
    fn go_on_after_crash(
        &self,
        server: &Server,
        servers: &[Server],
        state: &ServerState,
        outside: &Outside,
    ) -> Option<StartRequest> {
        let path = &server.path;
        let crash = lock(&self.servers).on_time.crashes.get(path).copied();
        let crash = crash.filter(|crash| crash.is_due(outside.instant))?;
        let start_again = tasks::load(path).unwrap_or_default().start_again;
        if !start_again.is_on {
            self.change_crash(path, crash, None);
            return None;
        }
        if crash.stage == CrashStage::Closed {
            let stage = if crash.tries < start_again.times {
                CrashStage::Pause(outside.instant + PAUSE)
            } else {
                CrashStage::GivenUp
            };
            self.change_crash(path, crash, Some(Crash { stage, ..crash }));
            return None;
        }
        if !matches!(state.status, Status::Stopped(Some(Reason::Closed(_)))) {
            // Somebody else has started it
            self.change_crash(path, crash, None);
            return None;
        }
        let starting = Crash {
            tries: crash.tries + 1,
            stage: CrashStage::Starting,
            ..crash
        };
        if !self.change_crash(path, crash, Some(starting)) {
            return None;
        }
        let request = StartRequest {
            allow_hidden_java: true,
            ..request_of(server, Some(crash.port))
        };
        match self.start_alone(server, servers, &request, outside) {
            Some(Outcome::Done) => {
                let stage = CrashStage::Open;
                self.change_crash(path, starting, Some(Crash { stage, ..starting }));
                None
            }
            // It tries again soon
            None => {
                self.change_crash(path, starting, Some(crash));
                None
            }
            Some(_) => {
                let mut known = lock(&self.servers);
                if known.on_time.crashes.get(path) != Some(&starting) {
                    return None;
                }
                let asking = Crash {
                    stage: CrashStage::Asking,
                    ..starting
                };
                known.on_time.crashes.insert(path.clone(), asking);
                // The app must not end before the window asks
                known.failed_alone_at = Some(Instant::now());
                Some(request)
            }
        }
    }

    /// Returns false if something has changed since the look began: the user can have started or
    /// stopped the server, or it has closed again.
    fn change_crash(&self, server: &Path, before: Crash, after: Option<Crash>) -> bool {
        let crashes = &mut lock(&self.servers).on_time.crashes;
        let is_same = crashes.get(server) == Some(&before);
        if is_same {
            crashes.remove(server);
            crashes.extend(after.map(|after| (server.to_owned(), after)));
        }
        is_same
    }
}

/// How the app starts a server that was open until now, with the same memory.
fn request_of(server: &Server, port: Option<u16>) -> StartRequest {
    StartRequest {
        port: port.filter(|port| server.port != Some(*port)),
        allow_low_memory: true,
        is_automatic: true,
        ..Default::default()
    }
}

/// Whether the server reads its commands, as far as the app knows.
fn is_open(status: &Status) -> bool {
    matches!(
        status,
        Status::Running | Status::Unknown(Reason::NotResponding)
    )
}

/// Whether the app knows if the server has a process. Without Docker, for example, it does not.
fn is_settled(status: &Status) -> bool {
    looks_closed(status) || super::is_open(status)
}

fn failed(error: io::Error) -> Outcome {
    match error.kind() {
        io::ErrorKind::ResourceBusy => Outcome::Busy,
        _ => Outcome::Failed(explain(error)),
    }
}

fn seconds(time: SystemTime) -> i64 {
    let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(time.as_secs()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        io::Write,
        sync::atomic::{AtomicU32, Ordering},
        time::Duration,
    };

    use crate::{
        docker::Docker,
        manager::{
            Closing, NeedsApp, Recovered, WorkKind, is_complete,
            tests::{World, docker_world, keep_busy},
        },
        status::tests::{Answers, until},
    };

    use super::*;

    /// In seconds.
    const PAUSE: i64 = 10;
    /// Thursday 1 January 2026, 05:00 in UTC, which is the clock of these tests.
    const HOUR_OF_TASK: i64 = 1_767_243_600;

    /// A server of the app with some players, and the tests decide what time it is.
    struct Scene {
        world: World,
        manager: Manager,
        players: Arc<AtomicU32>,
        answers: RefCell<Option<Answers>>,
        now: Cell<i64>,
        /// What the app has asked to start.
        starts: RefCell<Vec<StartRequest>>,
        /// What the user has to solve before a start.
        problem: RefCell<Option<StartProblem>>,
        /// When the test began, and how many seconds somebody has moved the clock since then.
        began: Instant,
        shift: Cell<i64>,
        can_start: Cell<bool>,
    }

    impl Scene {
        fn new() -> Self {
            Self {
                world: World::new(),
                manager: Manager::default(),
                players: Arc::default(),
                answers: RefCell::default(),
                now: Cell::new(HOUR_OF_TASK - 60 * MINUTE),
                starts: RefCell::default(),
                problem: RefCell::default(),
                began: Instant::now(),
                shift: Cell::default(),
                can_start: Cell::new(true),
            }
        }

        fn server(&self) -> &Server {
            &self.world.servers[0]
        }

        fn status(&self) -> Status {
            self.world.first(&self.manager).status
        }

        fn open(&self) {
            self.world.spawn(&self.manager, self.world.port);
            let answers = Answers::with_players(&self.world.listener, Arc::clone(&self.players));
            *self.answers.borrow_mut() = Some(answers);
            until(|| self.status() == Status::Running);
        }

        fn add(&self, action: Action) -> String {
            let task = Task {
                id: String::new(),
                is_on: true,
                days: (1..=7).collect(),
                hour: 5,
                minute: 0,
                action,
            };
            let tasks = self.manager.save_task(self.server(), &task).unwrap().tasks;
            tasks.last().unwrap().task.id.clone()
        }

        /// The app looks at the tasks at a moment, in seconds from the hour of the task.
        fn look(&self, moment: i64) -> Vec<WantedStart> {
            self.now.set(HOUR_OF_TASK + moment + self.shift.get());
            // Every moment of the tests is after this one
            let since = u64::try_from(moment + 24 * 60 * MINUTE).unwrap();
            let texts = ChatTexts {
                restart_in: "in {minutes}".into(),
                restart_in_one: "in one".into(),
                restart_waits: "if empty".into(),
            };
            self.manager.run_tasks_in(&Outside {
                now: self.now.get(),
                instant: self.began + Duration::from_secs(since),
                clock: &|_| Some(0),
                can_start: &|_| self.can_start.get(),
                texts: &texts,
                start: &|server, _, request| {
                    assert_eq!(server.path, self.server().path);
                    self.starts.borrow_mut().push(request.clone());
                    let problem = self.problem.borrow().clone();
                    if problem.is_none() {
                        let port = request.port.unwrap_or(self.world.port);
                        self.world.spawn_for(&self.manager, port, request);
                    }
                    Ok(problem)
                },
            })
        }

        fn state(&self, id: &str) -> TaskState {
            let tasks = self.manager.tasks(self.server()).unwrap().tasks;
            tasks.into_iter().find(|state| state.task.id == id).unwrap()
        }

        fn outcome(&self, id: &str) -> Option<Outcome> {
            let state = self.state(id);
            assert_eq!(state.now, None, "it has ended");
            state.last.map(|run| run.outcome)
        }

        /// The same, also while the task goes on.
        fn outcome_now(&self, id: &str) -> Option<Outcome> {
            self.state(id).last.map(|run| run.outcome)
        }

        /// The commands that the server has received, also the ones of the app.
        fn commands(&self) -> Vec<String> {
            let lines = self.manager.console(self.server(), 0, 0).unwrap().lines;
            let commands = lines.iter().filter_map(|line| line.strip_prefix("> "));
            commands.map(str::to_owned).collect()
        }

        fn wait_until_closed(&self) {
            until(|| looks_closed(&self.status()));
        }

        /// Writes in the server as somebody inside the game.
        fn play(&self, command: &str) {
            let input = {
                let known = lock(&self.manager.servers);
                Arc::clone(&known.children[&self.server().path].input)
            };
            writeln!(input.lock().unwrap(), "{command}").unwrap();
        }

        /// Nobody else looks at the players in the tests.
        fn wait_for_players(&self, online: u32) {
            self.players.store(online, Ordering::SeqCst);
            until(|| {
                let players = self.world.first(&self.manager).players;
                players.is_some_and(|players| players.online == online)
            });
        }

        fn will_start(&self) -> bool {
            self.world.first(&self.manager).will_start
        }

        fn recovered(&self) -> Option<Recovered> {
            self.world.first(&self.manager).recovered
        }

        /// The app starts the server again after it has closed by itself.
        fn recover(&self, moment: i64) {
            self.look(moment);
            self.look(moment + PAUSE);
            until(|| self.status() == Status::Running);
        }

        /// The server closes by itself.
        fn crash(&self) {
            let mut known = lock(&self.manager.servers);
            let child = known.children.get_mut(&self.server().path).unwrap();
            child.process.kill().unwrap();
            drop(known);
            until(|| {
                let status = self.status();
                matches!(status, Status::Stopped(Some(Reason::Closed(_))))
            });
        }
    }

    impl Drop for Scene {
        fn drop(&mut self) {
            self.manager.close_children();
            if !thread::panicking() {
                until(|| self.manager.closing() != Closing::Waiting);
            }
        }
    }

    fn restart(warn_minutes: u8, waits_for_players: bool) -> Action {
        Action::Restart {
            warn_minutes,
            waits_for_players,
        }
    }

    #[test]
    fn a_restart_warns_the_players_and_starts_the_server_in_the_same_port() {
        let mut scene = Scene::new();
        scene.players.store(2, Ordering::SeqCst);
        let id = scene.add(restart(10, false));
        // It does not use the port of its files
        scene.world.servers[0].port = Some(1);
        scene.open();

        scene.look(-11 * MINUTE);
        assert_eq!(scene.commands(), [""; 0]);
        scene.look(-10 * MINUTE + 4);
        until(|| scene.commands() == ["say in 10"]);
        scene.look(-5 * MINUTE);
        scene.look(-MINUTE);
        until(|| scene.commands() == ["say in 10", "say in one"]);
        assert_eq!(scene.state(&id).last, None);
        scene.look(2);
        assert!(matches!(
            scene.status(),
            Status::Stopping(_) | Status::Stopped(None)
        ));
        assert_eq!(scene.state(&id).now, Some(Progress::Running));
        assert_eq!(scene.manager.needs_app(), Some(NeedsApp::Servers));
        scene.wait_until_closed();
        // The app must not end now, because the server is about to start
        assert_eq!(scene.manager.needs_app(), Some(NeedsApp::Servers));
        assert!(!scene.manager.close_for_update());
        assert!(scene.look(7).is_empty());
        let request = scene.starts.borrow()[0].clone();
        assert_eq!(request.port, Some(scene.world.port));
        assert!(request.allow_low_memory && request.is_automatic);
        assert_eq!(scene.outcome(&id), Some(Outcome::Done));
        assert_eq!(scene.state(&id).last.unwrap().time, HOUR_OF_TASK);
        scene.look(MINUTE);
        assert_eq!(scene.starts.borrow().len(), 1);
    }

    #[test]
    fn a_restart_waits_until_nobody_plays() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        let id = scene.add(restart(1, true));
        scene.open();
        scene.look(-2 * MINUTE);
        scene.look(-MINUTE);
        until(|| scene.commands() == ["say in one if empty"]);
        scene.look(0);
        scene.look(60 * MINUTE);
        let until_then = HOUR_OF_TASK + LONGEST_WAIT;
        let waiting = Progress::Waiting { until: until_then };
        assert_eq!(scene.state(&id).now, Some(waiting));
        assert_eq!(scene.status(), Status::Running);
        scene.players.store(0, Ordering::SeqCst);
        scene.look(61 * MINUTE);
        scene.wait_until_closed();
        scene.look(61 * MINUTE + 5);
        assert_eq!(scene.outcome(&id), Some(Outcome::Done));
        assert_eq!(scene.starts.borrow().len(), 1);
    }

    #[test]
    fn a_restart_gives_up_if_somebody_plays_for_hours() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        let id = scene.add(restart(0, true));
        scene.open();
        for moment in [-MINUTE, 0, LONGEST_WAIT - MINUTE] {
            scene.look(moment);
        }
        assert!(scene.state(&id).now.is_some());
        // The computer can have slept until now, and it is too late although nobody plays
        scene.players.store(0, Ordering::SeqCst);
        until(|| {
            let players = scene.world.first(&scene.manager).players;
            players.is_some_and(|players| players.online == 0)
        });
        scene.look(LONGEST_WAIT);
        assert_eq!(scene.outcome(&id), Some(Outcome::Players));
        scene.look(LONGEST_WAIT + MINUTE);
        assert_eq!(scene.status(), Status::Running);
        assert_eq!(scene.commands(), [""; 0]);
    }

    #[test]
    fn a_restart_that_waits_does_not_close_a_server_that_hides_its_players() {
        let scene = Scene::new();
        let id = scene.add(restart(0, true));
        scene.open();
        // It does not answer now, and the app cannot ask in another way
        *scene.answers.borrow_mut() = None;
        for moment in [-MINUTE, 0, LONGEST_WAIT] {
            scene.look(moment);
        }
        assert_eq!(scene.outcome(&id), Some(Outcome::HiddenPlayers));
        assert_eq!(scene.commands(), [""; 0]);
    }

    #[test]
    fn a_restart_never_surprises_the_players_when_the_computer_wakes_up() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        scene.add(restart(10, false));
        scene.open();
        scene.look(-30 * MINUTE);
        // The computer slept in the meantime
        scene.look(3 * MINUTE);
        until(|| scene.commands() == ["say in one"]);
        scene.look(3 * MINUTE + 30);
        assert_eq!(scene.status(), Status::Running);
        scene.look(4 * MINUTE);
        until(|| scene.commands() == ["say in one", "stop"]);
        scene.wait_until_closed();
        scene.look(4 * MINUTE + 5);
        assert_eq!(scene.starts.borrow().len(), 1);
    }

    #[test]
    fn a_task_that_nobody_looked_at_does_not_run_later() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("tasks.json");
        scene.manager.set_task_file(file.clone());
        scene.open();
        scene.look(-30 * MINUTE);
        scene.look(6 * MINUTE);
        assert_eq!(scene.outcome(&id), Some(Outcome::Asleep));
        assert_eq!(scene.status(), Status::Running);
        scene.manager.save_task_log().unwrap();

        // The app opens again two days later
        let next = Manager::default();
        next.set_task_file(file);
        next.check(&scene.world.servers);
        let texts = ChatTexts {
            restart_in: String::new(),
            restart_in_one: String::new(),
            restart_waits: String::new(),
        };
        next.run_tasks_in(&Outside {
            now: HOUR_OF_TASK + 49 * 60 * MINUTE,
            instant: Instant::now(),
            clock: &|_| Some(0),
            can_start: &|_| true,
            texts: &texts,
            start: &|_, _, _| panic!("nothing starts"),
        });
        let last = next.tasks(scene.server()).unwrap().tasks[0].last.clone();
        let last = last.unwrap();
        assert_eq!(last.outcome, Outcome::AppClosed);
        assert_eq!(last.time, HOUR_OF_TASK + 48 * 60 * MINUTE);
    }

    #[test]
    fn a_task_runs_once_if_somebody_puts_the_clock_back() {
        let scene = Scene::new();
        scene.add(Action::Message { text: "a".into() });
        scene.open();
        for moment in [-MINUTE, 0, -10 * MINUTE, 0, MINUTE] {
            scene.look(moment);
        }
        until(|| !scene.commands().is_empty());
        assert_eq!(scene.commands(), ["say a"]);
    }

    #[test]
    fn a_restart_that_needs_an_answer_calls_the_user() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        // A backup has begun, so the start waits for it
        *scene.problem.borrow_mut() = Some(StartProblem::Busy);
        assert!(scene.look(5).is_empty());
        assert_eq!(scene.state(&id).now, Some(Progress::Running));
        *scene.problem.borrow_mut() = Some(StartProblem::NeedsEula);
        assert_eq!(scene.look(10)[0].server, scene.server().path);
        assert_eq!(scene.outcome(&id), Some(Outcome::NeedsAnswer));
        assert!(scene.look(15).is_empty(), "once is enough");
        assert_eq!(scene.manager.needs_app(), None);
    }

    #[test]
    fn the_user_can_stop_the_server_during_a_restart() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        let id = scene.add(restart(0, true));
        scene.open();
        // While it waits for the players
        scene.look(-MINUTE);
        scene.look(0);
        scene.manager.stop(scene.server()).unwrap();
        assert_eq!(scene.outcome(&id), Some(Outcome::Stopped));
        scene.wait_until_closed();
        scene.look(MINUTE);

        // While it closes
        let day = 24 * 60 * MINUTE;
        scene.open();
        scene.players.store(0, Ordering::SeqCst);
        until(|| {
            let players = scene.world.first(&scene.manager).players;
            players.is_some_and(|players| players.online == 0)
        });
        scene.look(day - MINUTE);
        scene.look(day);
        assert_eq!(scene.state(&id).now, Some(Progress::Running));
        scene.manager.stop(scene.server()).unwrap();
        assert_eq!(scene.outcome(&id), Some(Outcome::Stopped));
        scene.wait_until_closed();
        scene.look(day + 5);
        scene.look(day + MINUTE);
        assert!(scene.starts.borrow().is_empty());
        assert_eq!(scene.status(), Status::Stopped(None));
    }

    #[test]
    fn a_change_of_the_task_cancels_the_restart_that_waits() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        let id = scene.add(restart(0, true));
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        let mut task = scene.state(&id).task;
        task.is_on = false;
        scene.manager.save_task(scene.server(), &task).unwrap();
        assert_eq!(scene.outcome(&id), None);
        scene.players.store(0, Ordering::SeqCst);
        scene.look(MINUTE);
        assert_eq!(scene.status(), Status::Running);

        // The next day, the user deletes it
        let day = 24 * 60 * MINUTE;
        task.is_on = true;
        scene.manager.save_task(scene.server(), &task).unwrap();
        scene.players.store(1, Ordering::SeqCst);
        until(|| {
            let players = scene.world.first(&scene.manager).players;
            players.is_some_and(|players| players.online == 1)
        });
        scene.look(day);
        assert!(scene.state(&id).now.is_some());
        let left = scene.manager.delete_task(scene.server(), &id).unwrap();
        assert_eq!(left.tasks, []);
        scene.players.store(0, Ordering::SeqCst);
        scene.look(day + MINUTE);
        assert_eq!(scene.status(), Status::Running);
    }

    #[test]
    fn a_restart_waits_for_a_backup() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        scene.open();
        let hold = keep_busy(&scene.manager, scene.server(), WorkKind::Backup);
        scene.look(-MINUTE);
        scene.look(0);
        assert_eq!(scene.status(), Status::Running);
        assert!(matches!(
            scene.state(&id).now,
            Some(Progress::Waiting { .. })
        ));
        drop(hold);
        until(|| {
            scene.manager.needs_app();
            !scene.manager.has_work()
        });
        scene.look(MINUTE);
        scene.wait_until_closed();
        scene.look(MINUTE + 5);
        assert_eq!(scene.outcome(&id), Some(Outcome::Done));
    }

    #[test]
    fn a_restart_warns_again_after_a_long_backup() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        scene.add(restart(5, false));
        scene.open();
        for moment in [-6 * MINUTE, -5 * MINUTE, -MINUTE] {
            scene.look(moment);
        }
        until(|| scene.commands() == ["say in 5", "say in one"]);
        let hold = keep_busy(&scene.manager, scene.server(), WorkKind::Backup);
        scene.look(0);
        drop(hold);
        until(|| {
            scene.manager.needs_app();
            !scene.manager.has_work()
        });
        scene.look(40 * MINUTE);
        until(|| scene.commands().len() == 3);
        assert_eq!(scene.commands()[2], "say in one");
        assert_eq!(scene.status(), Status::Running);
        scene.look(41 * MINUTE);
        until(|| scene.commands().len() == 4);
        assert_eq!(scene.commands()[3], "stop");
    }

    #[test]
    fn a_task_never_starts_a_server_that_is_closed() {
        let scene = Scene::new();
        let ids = [
            scene.add(restart(10, false)),
            scene.add(Action::Message { text: "a".into() }),
        ];
        scene.status();
        scene.look(-10 * MINUTE);
        scene.look(-MINUTE);
        scene.look(0);
        scene.look(MINUTE);
        for id in ids {
            assert_eq!(scene.outcome(&id), Some(Outcome::ServerOff));
        }
        assert!(scene.starts.borrow().is_empty());
    }

    #[test]
    fn a_message_and_a_command_reach_the_server_once() {
        let scene = Scene::new();
        let message = scene.add(Action::Message {
            text: "Hola a @a".into(),
        });
        let command = scene.add(Action::Command {
            command: "/save-all".into(),
        });
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.look(5);
        scene.look(MINUTE);
        until(|| scene.commands().len() == 2);
        let mut commands = scene.commands();
        commands.sort_unstable();
        assert_eq!(
            commands,
            ["save-all", r#"tellraw @a {"text":"[Server] Hola a @a"}"#]
        );
        let is_done = |id: &str| scene.state(id).last.unwrap().outcome == Outcome::Done;
        until(|| is_done(&message) && is_done(&command));

        // The next day, a backup goes on, and the command would change the world under the copy
        let day = 24 * 60 * MINUTE;
        let hold = keep_busy(&scene.manager, scene.server(), WorkKind::Backup);
        scene.look(day);
        assert_eq!(scene.outcome(&command), Some(Outcome::Busy));
        until(|| scene.commands().len() == 3);
        drop(hold);
    }

    #[test]
    fn nothing_begins_while_the_app_or_the_computer_closes() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        scene.open();
        scene.look(-MINUTE);
        let _shutdown = scene.manager.begin_shutdown();
        scene.look(0);
        assert_eq!(scene.status(), Status::Running);
        scene.manager.cancel_shutdown();
        // The computer goes on, and it is not late yet
        scene.look(MINUTE);
        scene.wait_until_closed();

        // The user closes the app before the server starts again
        scene.manager.close_children();
        scene.look(MINUTE + 5);
        assert_eq!(scene.manager.closing(), Closing::Done);
        assert_eq!(scene.outcome(&id), Some(Outcome::AppClosed));
        assert!(scene.starts.borrow().is_empty());
        scene.look(24 * 60 * MINUTE);
        assert!(scene.starts.borrow().is_empty());
    }

    #[test]
    fn a_start_of_the_app_does_not_cancel_its_exit() {
        let manager = Manager::default();
        let server = Path::new("mc");
        let mut request = StartRequest {
            is_automatic: true,
            ..Default::default()
        };
        let start = |request: &StartRequest| {
            let mut known = lock(&manager.servers);
            known.can_start_for(server, request)
        };
        let crash = Crash {
            tries: 1,
            port: 1,
            stage: CrashStage::Starting,
        };
        let crashes = HashMap::from([(server.to_owned(), crash)]);
        lock(&manager.servers).on_time.crashes = crashes;
        start(&request).unwrap();
        lock(&manager.servers).on_time.forget_crashes(server);
        assert!(start(&request).is_err(), "the user has stopped it");
        manager.close_children();
        assert_eq!(start(&request).unwrap_err().to_string(), "code:closing");
        assert_eq!(manager.closing(), Closing::Done);
        manager.cancel_update();
        manager.close_children();
        request.is_automatic = false;
        start(&request).unwrap();
        assert_eq!(manager.closing(), Closing::Cancelled);
    }

    fn start_again(scene: &Scene, times: u32) {
        let start_again = StartAgain { is_on: true, times };
        let saved = scene.manager.save_start_again(scene.server(), &start_again);
        assert_eq!(saved.unwrap().start_again, start_again);
    }

    #[test]
    fn starts_again_a_server_that_closes_by_itself_until_it_gives_up() {
        let scene = Scene::new();
        start_again(&scene, 2);
        scene.open();
        scene.look(0);
        for tries in 1..=2 {
            let start = i64::from(tries) * 100;
            scene.crash();
            assert_eq!(scene.manager.needs_app(), Some(NeedsApp::Servers));
            scene.look(start);
            scene.look(start + PAUSE - 1);
            assert_eq!(scene.starts.borrow().len(), tries as usize - 1);
            assert!(scene.look(start + PAUSE).is_empty());
            assert_eq!(scene.starts.borrow().len(), tries as usize);
            assert_eq!(scene.status(), Status::Running);
        }
        let request = scene.starts.borrow()[1].clone();
        assert_eq!(request.port, None, "it is the one of its files");
        assert!(request.allow_low_memory && request.is_automatic);

        let has_given_up = || {
            let tasks = scene.manager.tasks(scene.server()).unwrap();
            tasks.has_given_up
        };
        assert!(!has_given_up());
        scene.crash();
        scene.look(300);
        scene.look(300 + PAUSE);
        assert!(has_given_up());
        assert_eq!(scene.starts.borrow().len(), 2);
        assert!(matches!(
            scene.status(),
            Status::Stopped(Some(Reason::Closed(_)))
        ));
        assert_eq!(scene.manager.needs_app(), None);

        // The user starts it, so the count begins again
        let request = StartRequest::default();
        let _ = scene.manager.start(scene.server(), &[], &request);
        assert!(!has_given_up());
    }

    #[test]
    fn a_server_that_starts_again_remembers_its_last_failure() {
        let scene = Scene::new();
        let manager = &scene.manager;
        let server = scene.server();
        start_again(&scene, 2);
        scene.open();
        assert_eq!(scene.recovered(), None);
        scene.play("crash");
        scene.wait_until_closed();
        assert_eq!(scene.recovered(), None, "the status says it");
        scene.recover(0);
        let first = scene.recovered().unwrap();
        assert_eq!(first.times, 1);
        assert!(first.lines.contains("Encountered an unexpected exception"));
        assert!(super::super::seconds_since_1970().abs_diff(first.closed) < 60);
        let report = manager.crash_report(server).unwrap();
        assert!(report.text.contains("Encountered an unexpected exception"));

        // The last one counts
        scene.crash();
        assert_eq!(scene.recovered(), None);
        scene.recover(100);
        let second = scene.recovered().unwrap();
        assert_eq!(second.times, 2);
        assert!(!second.lines.contains("exception"), "{}", second.lines);
        let report = manager.crash_report(server).unwrap();
        assert!(!report.text.contains("exception"));

        // The user reads it, and the count of the starts goes on
        manager.forget_recovery(server);
        assert_eq!(scene.recovered(), None);
        assert_eq!(manager.crash_report(server), None);
        assert_eq!(scene.status(), Status::Running);
        scene.crash();
        scene.look(200);
        assert!(manager.tasks(server).unwrap().has_given_up);
        assert!(manager.crash_report(server).is_some());
    }

    #[test]
    fn what_the_user_does_forgets_an_old_failure() {
        let scene = Scene::new();
        let manager = &scene.manager;
        let server = scene.server();
        start_again(&scene, 5);
        let fail = |moment| {
            scene.open();
            scene.crash();
            scene.recover(moment);
            assert!(scene.recovered().is_some());
        };
        for (number, order) in [Manager::stop as fn(&Manager, &Server) -> _, Manager::kill]
            .into_iter()
            .enumerate()
        {
            fail(number as i64 * 100);
            order(manager, server).unwrap();
            assert_eq!(scene.recovered(), None);
            scene.wait_until_closed();
        }
        // Somebody closes it in the game, and then the user starts it
        fail(200);
        scene.play("stop");
        scene.wait_until_closed();
        assert_eq!(scene.status(), Status::Stopped(None));
        assert_eq!(scene.recovered(), None);
        assert_eq!(manager.crash_report(server), None);
        scene.open();
        assert_eq!(scene.recovered(), None);
        // The user is faster than the app
        scene.crash();
        scene.look(300);
        scene.open();
        scene.look(300 + PAUSE);
        assert_eq!(scene.recovered(), None);
        assert_eq!(manager.crash_report(server), None);
    }

    #[test]
    fn only_an_answer_of_the_user_to_a_blocked_start_forgets_a_failure() {
        for (is_retry, times) in [(true, Some(1)), (false, None)] {
            let scene = Scene::new();
            start_again(&scene, 3);
            scene.open();
            scene.crash();
            scene.look(0);
            *scene.problem.borrow_mut() = Some(StartProblem::AlreadyRunning);
            let wanted = scene.look(PAUSE).pop().unwrap();
            // The page tries it again by itself, or asks the user
            let text = serde_json::to_string(&wanted.request).unwrap();
            let request = StartRequest {
                is_retry,
                ..serde_json::from_str(&text).unwrap()
            };
            let port = scene.world.port;
            scene.world.spawn_for(&scene.manager, port, &request);
            assert_eq!(scene.recovered().map(|recovered| recovered.times), times);
        }
    }

    #[test]
    fn a_restart_of_a_task_does_not_hide_a_failure() {
        let scene = Scene::new();
        scene.add(restart(0, false));
        start_again(&scene, 3);
        scene.open();
        scene.crash();
        scene.recover(-30 * MINUTE);
        let before = scene.recovered();
        assert!(before.is_some());
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        scene.look(5);
        until(|| scene.status() == Status::Running);
        assert_eq!(scene.starts.borrow().len(), 2);
        assert_eq!(scene.recovered(), before);
    }

    #[test]
    fn a_new_save_does_not_look_like_the_last_one_before_a_failure() {
        let scene = Scene::new();
        start_again(&scene, 3);
        let world = scene.server().path.join("world");
        std::fs::create_dir(&world).unwrap();
        // The app cannot read it, so its date is the one of the file
        let level = std::fs::File::create(world.join("level.dat")).unwrap();
        let hour = Duration::from_secs(3600);
        let saved = || {
            let report = scene.manager.crash_report(scene.server());
            report.unwrap().saved
        };
        scene.open();
        scene.crash();
        scene.recover(0);
        level.set_modified(SystemTime::now() - hour).unwrap();
        assert!(saved().is_some());
        level.set_modified(SystemTime::now() + hour).unwrap();
        assert_eq!(saved(), None);
        // A server that is off has not saved anything since then
        scene.crash();
        assert!(saved().is_some());
    }

    #[test]
    fn a_long_run_begins_the_count_again() {
        let scene = Scene::new();
        start_again(&scene, 1);
        scene.open();
        for round in 0..3 {
            let mut known = lock(&scene.manager.servers);
            let child = known.children.get_mut(&scene.server().path).unwrap();
            child.started -= GOOD_RUN;
            drop(known);
            scene.crash();
            scene.look(round * 100);
            scene.look(round * 100 + PAUSE);
            until(|| scene.status() == Status::Running);
        }
        assert_eq!(scene.starts.borrow().len(), 3);
        scene.crash();
        scene.look(300);
        scene.look(300 + PAUSE);
        assert_eq!(scene.starts.borrow().len(), 3, "it was a short one");
    }

    #[test]
    fn a_server_that_somebody_closes_stays_closed() {
        let scene = Scene::new();
        let id = scene.add(Action::Command {
            command: "stop".into(),
        });
        let look = |moment| {
            scene.look(moment);
            scene.look(moment + PAUSE);
        };
        // It is off by default
        scene.open();
        scene.crash();
        look(-50 * MINUTE);

        start_again(&scene, 3);
        scene.open();
        scene.manager.stop(scene.server()).unwrap();
        scene.wait_until_closed();
        look(-40 * MINUTE);
        // The user forces it
        scene.open();
        scene.manager.kill(scene.server()).unwrap();
        scene.wait_until_closed();
        look(-30 * MINUTE);
        // Somebody writes it in the game
        scene.open();
        scene.manager.send(scene.server(), "/stop").unwrap();
        scene.wait_until_closed();
        look(-20 * MINUTE);
        // A task
        scene.open();
        look(-MINUTE);
        look(0);
        assert_eq!(scene.outcome(&id), Some(Outcome::Done));
        scene.wait_until_closed();
        look(MINUTE);
        assert!(scene.starts.borrow().is_empty());

        // The user turns the option off, or starts it, during the pause
        scene.open();
        scene.crash();
        scene.look(10 * MINUTE);
        let off = StartAgain::default();
        scene
            .manager
            .save_start_again(scene.server(), &off)
            .unwrap();
        assert_eq!(scene.manager.needs_app(), None);
        look(11 * MINUTE);
        start_again(&scene, 3);
        scene.open();
        scene.crash();
        scene.look(20 * MINUTE);
        scene.open();
        look(21 * MINUTE);
        assert!(scene.starts.borrow().is_empty());

        // The app closes
        scene.crash();
        scene.manager.close_children();
        look(30 * MINUTE);
        assert!(scene.starts.borrow().is_empty());
        until(|| scene.manager.closing() != Closing::Waiting);
    }

    #[test]
    fn a_server_that_dies_while_the_app_closes_does_not_keep_the_app_open() {
        let scene = Scene::new();
        start_again(&scene, 3);
        scene.open();
        // It gets the order to stop when its backup ends
        let hold = keep_busy(&scene.manager, scene.server(), WorkKind::Backup);
        scene.manager.close_children();
        scene.crash();
        drop(hold);
        until(|| scene.manager.closing() != Closing::Waiting);
        assert_eq!(scene.manager.needs_app(), None);
        scene.look(0);
        scene.look(PAUSE);
        assert!(scene.starts.borrow().is_empty());
    }

    #[test]
    fn a_server_that_cannot_start_again_calls_the_user_once() {
        let scene = Scene::new();
        start_again(&scene, 3);
        scene.open();
        scene.crash();
        scene.look(0);
        *scene.problem.borrow_mut() = Some(StartProblem::Busy);
        assert!(scene.look(PAUSE).is_empty());
        *scene.problem.borrow_mut() = Some(StartProblem::NoJava { needed: None });
        assert_eq!(scene.look(PAUSE + 5)[0].server, scene.server().path);
        assert!(scene.look(PAUSE + 10).is_empty());
        assert_eq!(scene.starts.borrow().len(), 2);
        assert_eq!(scene.manager.needs_app(), None);
    }

    #[test]
    fn restarts_a_server_with_docker() {
        let (_root, servers, docker, manager) = docker_world();
        let server = &servers[0];
        let task = Task {
            id: String::new(),
            is_on: true,
            days: vec![4],
            hour: 5,
            minute: 0,
            action: restart(5, false),
        };
        manager.save_task(server, &task).unwrap();
        // The container goes on without the app, but the task does not
        assert_eq!(manager.needs_app(), Some(NeedsApp::Backups));
        let texts = ChatTexts {
            restart_in: "in {minutes}".into(),
            restart_in_one: "in one".into(),
            restart_waits: String::new(),
        };
        let look = |moment| {
            manager.run_tasks_in(&Outside {
                now: HOUR_OF_TASK + moment,
                instant: Instant::now(),
                clock: &|_| Some(0),
                can_start: &|server| manager.can_start_again(server),
                texts: &texts,
                start: &|server, servers, request| manager.start(server, servers, request),
            })
        };
        look(-6 * MINUTE);
        look(-5 * MINUTE);
        let calls = || docker.calls().replace('"', "");
        until(|| calls().contains("exec mc rcon-cli say in 5"));
        look(-MINUTE);
        until(|| calls().contains("exec mc rcon-cli say in one"));
        look(0);
        until(|| calls().contains("stop -t 3600 mc"));
        docker.answer("exited\tExited (0) 1 second ago");
        until(|| {
            look(5);
            calls().contains("up --detach")
        });
        let outcome = || {
            let last = manager.tasks(server).unwrap().tasks[0].last.clone();
            last.unwrap().outcome
        };
        // Docker needs a moment to answer
        until(|| {
            look(10);
            outcome() == Outcome::Done
        });
        assert!(!manager.has_work());
    }

    #[test]
    fn a_failure_of_the_game_starts_the_server_again_although_java_ends_well() {
        let scene = Scene::new();
        start_again(&scene, 3);
        scene.open();
        // It is the name of a horse
        scene.play("horse");
        scene.play("stop");
        scene.wait_until_closed();
        scene.look(0);
        scene.look(PAUSE);
        assert_eq!(scene.starts.borrow().len(), 0);

        scene.open();
        scene.play("crash");
        scene.wait_until_closed();
        assert!(matches!(
            scene.status(),
            Status::Stopped(Some(Reason::Closed(_)))
        ));
        scene.look(20);
        scene.look(20 + PAUSE);
        assert_eq!(scene.starts.borrow().len(), 1);

        // It fails while it closes for the user
        scene.play("crash");
        scene.manager.stop(scene.server()).unwrap();
        scene.wait_until_closed();
        scene.look(40);
        scene.look(40 + PAUSE);
        assert_eq!(scene.starts.borrow().len(), 1);
    }

    #[test]
    fn a_stop_in_the_game_counts_also_before_the_app_looks() {
        let scene = Scene::new();
        start_again(&scene, 3);
        scene.world.spawn(&scene.manager, scene.world.port);
        scene.play("done");
        scene.play("stop");
        scene.wait_until_closed();
        assert_eq!(scene.status(), Status::Stopped(None));
        scene.look(0);
        scene.look(PAUSE);
        assert!(scene.starts.borrow().is_empty());
    }

    #[test]
    fn a_hidden_java_does_not_stop_the_second_half_of_a_restart() {
        let scene = Scene::new();
        scene.add(restart(0, false));
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        scene.look(5);
        // The app has seen that its own process has ended
        assert!(scene.starts.borrow()[0].allow_hidden_java);
    }

    #[test]
    fn a_server_that_could_not_start_again_stays_open() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        scene.open();
        scene.can_start.set(false);
        for minute in -1..5 {
            scene.look(minute * MINUTE);
        }
        assert!(scene.state(&id).now.is_some(), "it insists");
        scene.look(5 * MINUTE);
        assert_eq!(scene.outcome(&id), Some(Outcome::CannotStart));
        scene.can_start.set(true);
        scene.look(6 * MINUTE);
        assert_eq!(scene.status(), Status::Running);
        assert_eq!(scene.commands(), [""; 0]);
    }

    #[test]
    fn a_slow_answer_does_not_lose_the_restart_of_a_day() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        scene.open();
        scene.look(-MINUTE);
        // Docker needs a moment, for example
        scene.can_start.set(false);
        scene.look(0);
        scene.can_start.set(true);
        scene.look(MINUTE);
        scene.wait_until_closed();
        scene.look(MINUTE + 5);
        assert_eq!(scene.outcome(&id), Some(Outcome::Done));
    }

    #[test]
    fn the_page_does_not_skip_the_limit_of_starts() {
        let scene = Scene::new();
        start_again(&scene, 2);
        scene.open();
        let mut opened = 0;
        for round in 0..6 {
            scene.crash();
            scene.look(round * 60);
            // Something keeps the port for some seconds after each failure
            *scene.problem.borrow_mut() = Some(StartProblem::AlreadyRunning);
            let Some(wanted) = scene.look(round * 60 + PAUSE).pop() else {
                break;
            };
            assert_eq!(scene.manager.needs_app(), None, "the page has the question");
            // The page tries it again by itself, and by then the port is free
            let text = serde_json::to_string(&wanted.request).unwrap();
            let request = serde_json::from_str(&text).unwrap();
            let _ = scene.manager.start(scene.server(), &[], &request);
            scene.open();
            opened += 1;
        }
        assert_eq!(opened, 2);
        let tasks = scene.manager.tasks(scene.server()).unwrap();
        assert!(tasks.has_given_up);
    }

    #[test]
    fn knows_what_a_start_needs_before_it_closes_a_server() {
        let world = World::new();
        let folder = &world.servers[0].path;
        let mut options = crate::launch::launch_options(&world.servers[0], None).unwrap();
        options.java = Some(crate::Java {
            program: "java".into(),
            version: "21".into(),
            major: 21,
        });
        assert!(is_complete(&world.servers[0], &options));
        std::fs::write(folder.join("eula.txt"), "eula=false").unwrap();
        assert!(!is_complete(&world.servers[0], &options));
        assert!(!Manager::default().can_start_again(&world.servers[0]));
        std::fs::write(folder.join("eula.txt"), "eula=true").unwrap();
        std::fs::remove_file(folder.join("server.jar")).unwrap();
        assert!(!is_complete(&world.servers[0], &options));
        std::fs::write(folder.join("server.jar"), "").unwrap();
        options.java = None;
        assert!(!is_complete(&world.servers[0], &options));

        // A copy of the folder has the same project, and Docker would stop the original
        let (_root, servers, docker, manager) = docker_world();
        assert!(manager.can_start_again(&servers[0]));
        let other = tempfile::tempdir().unwrap();
        let line = format!("mc\trunning\tUp\tmc\tmc\t{}\n", other.path().display());
        docker.write("ps.txt", &line);
        assert!(!manager.can_start_again(&servers[0]));
    }

    #[test]
    fn the_user_can_keep_a_server_off_when_the_app_is_about_to_start_it() {
        let scene = Scene::new();
        let id = scene.add(restart(0, false));
        start_again(&scene, 3);
        let day = |day: i64| day * 24 * 60 * MINUTE;
        let begin = |day| {
            scene.open();
            scene.look(day - MINUTE);
            assert!(!scene.will_start());
            scene.look(day);
            assert!(scene.will_start());
        };
        // The user forces it while it saves
        begin(day(0));
        scene.manager.kill(scene.server()).unwrap();
        assert!(!scene.will_start());
        assert_eq!(scene.outcome(&id), Some(Outcome::Stopped));
        scene.wait_until_closed();
        scene.look(day(0) + 5);

        let orders = [Manager::stop as fn(&Manager, &Server) -> _, Manager::kill];
        for (number, order) in orders.into_iter().enumerate() {
            // It is already closed
            let day = day(number as i64 + 1);
            begin(day);
            scene.wait_until_closed();
            assert!(scene.will_start());
            order(&scene.manager, scene.server()).unwrap();
            assert!(!scene.will_start());
            assert_eq!(scene.outcome(&id), Some(Outcome::Stopped));
            scene.look(day + 5);

            // It has closed by itself
            scene.open();
            scene.crash();
            scene.look(day + 20);
            assert!(scene.will_start());
            order(&scene.manager, scene.server()).unwrap();
            assert!(!scene.will_start());
            scene.look(day + 20 + PAUSE);
            assert!(scene.starts.borrow().is_empty());
            let again = order(&scene.manager, scene.server());
            assert!(again.is_err(), "nothing waits");
        }
    }

    #[test]
    fn nothing_starts_a_server_while_the_user_stops_it() {
        let scene = Scene::new();
        let first = scene.add(restart(0, false));
        start_again(&scene, 3);
        let manager = &scene.manager;
        let server = scene.server();
        let request = StartRequest {
            is_automatic: true,
            ..Default::default()
        };
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        assert!(scene.will_start());
        let stopped = manager.turn_off(server, || {
            // The app was already looking at the servers for the start
            let start = lock(&manager.servers).can_start_for(&server.path, &request);
            assert!(start.is_err());
            manager.begin_stop(server)
        });
        stopped.unwrap();

        // It closes by itself in the middle
        scene.open();
        let stopped = manager.turn_off(server, || {
            scene.crash();
            assert!(scene.will_start());
            manager.begin_stop(server)
        });
        stopped.unwrap();
        assert!(!scene.will_start());

        // A backup does not let it stop, and the restart still waits for the players
        scene.players.store(1, Ordering::SeqCst);
        let id = scene.add(restart(0, true));
        let day = 24 * 60 * MINUTE;
        scene.open();
        scene.look(day - MINUTE);
        let hold = keep_busy(manager, server, WorkKind::Backup);
        manager.delete_task(server, &first).unwrap();
        scene.look(day);
        assert!(manager.stop(server).is_err());
        assert!(matches!(
            scene.state(&id).now,
            Some(Progress::Waiting { .. })
        ));
        drop(hold);
    }

    #[test]
    fn a_container_that_cannot_be_killed_does_not_start_again() {
        for (state, is_closed) in [
            ("exited\tExited (0) 1 second ago", true),
            ("running\tUp 1 minute (healthy)", false),
        ] {
            let (_root, servers, docker, manager) = docker_world();
            let server = &servers[0];
            let restart = Restart {
                tasks: Vec::new(),
                time: HOUR_OF_TASK,
                why: Outcome::ServerOff,
                refused: None,
                next_look: Instant::now(),
                stage: Stage::Closing {
                    port: None,
                    was_child: false,
                },
            };
            let restarts = HashMap::from([(server.path.clone(), restart)]);
            lock(&manager.servers).on_time.restarts = restarts;
            // The app has not looked since then
            docker.answer(state);
            docker.write("error.txt", "container mc is not running\n");
            assert_eq!(manager.kill(server).is_ok(), is_closed, "{state}");
            assert!(!lock(&manager.servers).on_time.will_start(&server.path));
        }
    }

    #[test]
    fn a_restart_does_not_warn_while_a_backup_goes_on() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        scene.add(restart(5, false));
        scene.open();
        scene.look(-6 * MINUTE);
        scene.look(-5 * MINUTE);
        until(|| scene.commands() == ["say in 5"]);
        let hold = keep_busy(&scene.manager, scene.server(), WorkKind::Backup);
        for minute in -1..30 {
            scene.look(minute * MINUTE);
        }
        thread::sleep(Duration::from_millis(300));
        assert_eq!(scene.commands(), ["say in 5"]);
        drop(hold);
        until(|| {
            scene.manager.needs_app();
            !scene.manager.has_work()
        });
        scene.look(30 * MINUTE);
        until(|| scene.commands() == ["say in 5", "say in one"]);
    }

    #[test]
    fn the_app_does_not_end_before_it_asks_about_a_restart() {
        let scene = Scene::new();
        scene.add(restart(0, false));
        start_again(&scene, 3);
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        let closed_at = Instant::now();
        *scene.problem.borrow_mut() = Some(StartProblem::NeedsEula);
        assert_eq!(scene.look(5).len(), 1);
        let close = |closed_at| scene.manager.close_if_empty(closed_at, || true);
        assert_eq!(close(closed_at), Closing::Failed);

        // The same after a failure from before the window closed
        *scene.problem.borrow_mut() = None;
        scene.open();
        scene.crash();
        scene.look(20);
        let closed_at = Instant::now();
        *scene.problem.borrow_mut() = Some(StartProblem::NeedsEula);
        assert_eq!(scene.look(20 + PAUSE).len(), 1);
        assert_eq!(close(closed_at), Closing::Failed);
    }

    #[test]
    fn forgets_a_failure_of_a_server_that_leaves_the_list() {
        for left in [1..2, 0..0] {
            let scene = Scene::new();
            start_again(&scene, 3);
            scene.open();
            scene.crash();
            scene.look(0);
            assert_eq!(scene.manager.needs_app(), Some(NeedsApp::Servers));
            // What the app does when the user chooses another folder, also an empty one
            scene.manager.set_servers(&scene.world.servers[left]);
            scene.look(5);
            assert_eq!(scene.manager.needs_app(), None);
            scene.look(PAUSE);
            assert!(scene.starts.borrow().is_empty());
        }
    }

    #[test]
    fn a_stop_wins_over_a_restart_of_the_same_minute() {
        let scene = Scene::new();
        let stop = scene.add(Action::Command {
            command: "stop".into(),
        });
        let again = scene.add(restart(0, false));
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        assert_eq!(scene.outcome(&stop), Some(Outcome::Done));
        assert_eq!(scene.outcome(&again), Some(Outcome::Stopped));
        scene.wait_until_closed();
        scene.look(5);
        assert!(scene.starts.borrow().is_empty());
    }

    #[test]
    fn two_restarts_of_the_same_minute_are_one() {
        let scene = Scene::new();
        scene.players.store(1, Ordering::SeqCst);
        let ids = [
            scene.add(restart(0, true)),
            scene.add(restart(0, true)),
            scene.add(restart(0, true)),
        ];
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        for id in &ids {
            assert!(matches!(
                scene.state(id).now,
                Some(Progress::Waiting { .. })
            ));
        }
        // The user deletes one of them, and the others go on
        scene.manager.delete_task(scene.server(), &ids[0]).unwrap();
        scene.wait_for_players(0);
        scene.look(MINUTE);
        scene.wait_until_closed();
        scene.look(MINUTE + 5);
        for id in &ids[1..] {
            assert_eq!(scene.outcome(id), Some(Outcome::Done));
        }
        assert_eq!(scene.starts.borrow().len(), 1);
    }

    #[test]
    fn the_question_knows_how_the_server_was_running() {
        let mut scene = Scene::new();
        scene.world.servers[0].port = Some(1);
        scene.add(restart(0, false));
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        *scene.problem.borrow_mut() = Some(StartProblem::NeedsEula);
        let wanted = scene.look(5).remove(0);
        assert_eq!(wanted.request.port, Some(scene.world.port));
        assert!(wanted.request.allow_low_memory);
        // The interface gives it back, and then it is the user who starts it
        let text = serde_json::to_string(&wanted.request).unwrap();
        let request: StartRequest = serde_json::from_str(&text).unwrap();
        assert!(!request.is_automatic);
        assert_eq!(
            StartRequest {
                is_automatic: true,
                ..request
            },
            wanted.request
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_for_a_moment_does_not_lose_a_task() {
        let scene = Scene::new();
        let id = scene.add(Action::Message { text: "a".into() });
        scene.open();
        let file = scene.server().path.join("gestor.json");
        let good = std::fs::read(&file).unwrap();
        let day = 24 * 60 * MINUTE;
        scene.look(-MINUTE);
        std::fs::write(&file, "{").unwrap();
        scene.look(0);
        std::fs::write(&file, &good).unwrap();
        scene.look(5);
        until(|| scene.commands() == ["say a"]);
        until(|| scene.outcome_now(&id) == Some(Outcome::Done));

        // The next day, it takes too long
        scene.look(day - MINUTE);
        std::fs::write(&file, "{").unwrap();
        for moment in [0, 5, 4 * MINUTE, 6 * MINUTE] {
            scene.look(day + moment);
        }
        std::fs::write(&file, &good).unwrap();
        scene.look(day + 6 * MINUTE + 5);
        assert_eq!(scene.outcome(&id), Some(Outcome::Unreadable));
        assert_eq!(scene.commands(), ["say a"]);
        scene.look(2 * day);
        until(|| scene.commands().len() == 2);
    }

    #[test]
    fn a_change_of_the_clock_does_not_leave_a_server_off() {
        let scene = Scene::new();
        scene.add(restart(0, false));
        start_again(&scene, 3);
        scene.open();
        scene.look(-MINUTE);
        scene.look(0);
        scene.wait_until_closed();
        scene.shift.set(-10 * 60 * MINUTE);
        scene.look(5);
        assert_eq!(scene.starts.borrow().len(), 1);

        scene.crash();
        scene.look(10);
        scene.shift.set(-20 * 60 * MINUTE);
        scene.look(10 + PAUSE);
        assert_eq!(scene.starts.borrow().len(), 2);
    }

    #[test]
    fn a_restart_that_a_shutdown_cuts_goes_on_when_the_app_opens() {
        let (root, servers, docker, manager) = docker_world();
        let file = root.path().join("tasks.json");
        manager.set_task_file(file.clone());
        let task = Task {
            id: String::new(),
            is_on: true,
            days: vec![4],
            hour: 5,
            minute: 0,
            action: restart(0, false),
        };
        manager.save_task(&servers[0], &task).unwrap();
        let look = |manager: &Manager, moment: i64| {
            let texts = ChatTexts {
                restart_in: String::new(),
                restart_in_one: String::new(),
                restart_waits: String::new(),
            };
            manager.run_tasks_in(&Outside {
                now: HOUR_OF_TASK + moment,
                instant: Instant::now() + Duration::from_secs(moment.unsigned_abs()),
                clock: &|_| Some(0),
                can_start: &|_| true,
                texts: &texts,
                start: &|server, servers, request| manager.start(server, servers, request),
            });
        };
        look(&manager, -MINUTE);
        look(&manager, 0);
        until(|| docker.calls().contains("3600 mc"));
        // The computer ends here, and Docker leaves the container closed
        docker.answer("exited\tExited (0) 1 second ago");
        drop(manager);

        let open = || {
            let manager = Manager {
                docker: Docker::at(&docker.program()),
                ..Manager::default()
            };
            manager.set_task_file(file.clone());
            manager.check(&servers);
            manager
        };
        // Docker needs more time than the app to open
        let after = open();
        docker.close(false);
        look(&after, 60 * MINUTE);
        assert!(!after.has_work() && !docker.calls().contains("--detach"));
        docker.remove("closed.txt");
        until(|| {
            look(&after, 61 * MINUTE);
            docker.calls().contains("--detach")
        });
        until(|| {
            look(&after, 62 * MINUTE);
            after.task_log.owed_start(&servers[0].path).is_none()
        });
        let state = after.tasks(&servers[0]).unwrap().tasks.remove(0);
        assert_eq!(state.last.map(|run| run.outcome), Some(Outcome::Done));

        // It happens only once
        let times = || docker.calls().matches("--detach").count();
        assert_eq!(times(), 1);
        look(&open(), 90 * MINUTE);
        assert_eq!(times(), 1);
    }

    #[test]
    fn a_start_that_the_app_owes_ends_with_the_decision_of_somebody() {
        let (root, servers, docker, _) = docker_world();
        let file = root.path().join("tasks.json");
        let path = &servers[0].path;
        let open = || {
            let manager = Manager {
                docker: Docker::at(&docker.program()),
                ..Manager::default()
            };
            manager.set_task_file(file.clone());
            manager
                .task_log
                .owe_start(path, vec![("one".into(), seconds(SystemTime::now()))]);
            manager.check(&servers);
            manager
        };
        // Somebody has started it
        let manager = open();
        manager.run_tasks(SystemTime::now(), &ChatTexts::default());
        assert_eq!(manager.task_log.owed_start(path), None);
        // Somebody wants it closed, such as to delete it
        let manager = open();
        manager.cancel_start(&servers[0]);
        assert_eq!(manager.task_log.owed_start(path), None);

        docker.answer("exited\tExited (0) 1 minute ago");
        let look = |manager: &Manager| {
            let state = manager.check(&servers).remove(0);
            let texts = ChatTexts::default();
            let outside = Outside {
                now: seconds(SystemTime::now()),
                instant: Instant::now(),
                clock: &|_| Some(0),
                can_start: &|_| true,
                texts: &texts,
                start: &|_, _, _| panic!("nobody wants it"),
            };
            manager.take_up_restart(&servers[0], &state, &outside);
            manager.needs_app()
        };
        // Somebody stops it, or the app closes, while the app looks at Docker
        let manager = open();
        manager.cancel_start(&servers[0]);
        assert_eq!(look(&manager), None);
        let manager = open();
        manager.close_children();
        assert_eq!(look(&manager), None);
        assert_eq!(manager.closing(), Closing::Done);
        // The computer was off for days
        let manager = open();
        let old = seconds(SystemTime::now()) - 2 * LONGEST_DEBT;
        manager.task_log.owe_start(path, vec![("one".into(), old)]);
        assert_eq!(look(&manager), None);
        assert_eq!(manager.task_log.owed_start(path), None);
        assert!(!docker.calls().contains("--detach"));
    }

    #[test]
    fn a_shutdown_in_the_last_look_of_a_restart_does_not_stop_the_container() {
        let (_root, servers, docker, manager) = docker_world();
        let task = Task {
            id: String::new(),
            is_on: true,
            days: vec![4],
            hour: 5,
            minute: 0,
            action: restart(0, false),
        };
        manager.save_task(&servers[0], &task).unwrap();
        let texts = ChatTexts {
            restart_in: String::new(),
            restart_in_one: String::new(),
            restart_waits: String::new(),
        };
        let asked = Cell::new(false);
        for moment in [-MINUTE, 0, 5] {
            manager.run_tasks_in(&Outside {
                now: HOUR_OF_TASK + moment,
                instant: Instant::now(),
                clock: &|_| Some(0),
                can_start: &|_| {
                    asked.set(true);
                    drop(manager.begin_shutdown());
                    true
                },
                texts: &texts,
                start: &|_, _, _| panic!("nothing starts now"),
            });
        }
        assert!(asked.get() && !manager.has_work());
        assert!(!docker.calls().contains("stop"), "{}", docker.calls());
    }

    #[test]
    fn a_restart_with_docker_waits_for_its_answer() {
        let (_root, servers, docker, manager) = docker_world();
        let server = &servers[0];
        let task = Task {
            id: String::new(),
            is_on: true,
            days: vec![4],
            hour: 5,
            minute: 0,
            action: restart(0, false),
        };
        manager.save_task(server, &task).unwrap();
        let texts = ChatTexts {
            restart_in: String::new(),
            restart_in_one: String::new(),
            restart_waits: String::new(),
        };
        let look = |moment| {
            manager.run_tasks_in(&Outside {
                now: HOUR_OF_TASK + moment,
                instant: Instant::now(),
                clock: &|_| Some(0),
                can_start: &|_| true,
                texts: &texts,
                start: &|server, servers, request| manager.start(server, servers, request),
            })
        };
        let state = || manager.tasks(server).unwrap().tasks.remove(0);
        look(-MINUTE);
        look(0);
        until(|| docker.calls().contains("3600 mc"));
        docker.answer("exited\tExited (0) 1 second ago");
        until(|| {
            manager.needs_app();
            !manager.has_work()
        });
        docker.write("error.txt", "port is already allocated\n");
        docker.write("hold.txt", "");
        until(|| {
            look(5);
            docker.calls().contains("--detach")
        });
        look(10);
        assert_eq!(state().now, Some(Progress::Running));
        docker.remove("hold.txt");
        until(|| {
            look(15);
            state().now.is_none()
        });
        let error = "port is already allocated".to_owned();
        assert_eq!(state().last.unwrap().outcome, Outcome::Failed(error));
    }
}
