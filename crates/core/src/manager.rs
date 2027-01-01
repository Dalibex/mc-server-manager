use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    Runtime, Server,
    backup::{self, Backup, Draft, Progress, Snapshot, Stage},
    compose_options::{self, ComposeOptions},
    console::{self, ConsoleLines, Delays, DockerLog, Log, LogFile, SharedLog},
    crash::{self, CrashReport, Run},
    detect,
    docker::{self, Container, Docker, DockerUsage},
    files,
    history::{History, UsageHistory, UsagePoint},
    invite::{self, Invitation, Outside},
    java,
    java_download::{self, Release},
    json_file,
    launch::{self, LaunchOptions},
    log4shell::Fix,
    network::Listens,
    new_server::{self, Arrived, CreateError, NewServer},
    open,
    options::{self, PlayerLists},
    ping::Players,
    play_hours::{PlayHour, PlayHours},
    players::{self, KnownPlayer, PlayerTime},
    port::is_in_use,
    process::hide_window,
    properties,
    rcon::Rcon,
    skins::{Account, Skins},
    status::{Checked, Monitor, Reason, Status, Usage, same_folder, started},
    talk::{SLOW_COMMAND, Talk, WorkError, command_of},
    tasks::{self, Outcome, TaskLog},
    trash::Trash,
    version::saves_late,
    visits::{Visit, Visits},
    whitelist::{self, Found},
};

mod on_time;
use on_time::OnTime;
pub use on_time::{ChatTexts, WantedStart};
mod removal;
pub use removal::Removal;

/// The pause between two measures while nobody looks at the server.
const MEASURE_SECONDS: u64 = 4;
const DOCKER_MEASURE_SECONDS: u64 = 60;
/// The lines that explain why a server closed.
const LAST_LINES: usize = 15;
/// A large modpack needs time to save, so the app waits before it offers to end the process.
const SLOW_STOP: Duration = Duration::from_secs(3 * 60);
/// The start of the names of the backups. The app only deletes the automatic ones by itself.
const MANUAL: &str = "mcsm-manual-";
const AUTOMATIC: &str = "mcsm-auto-";
const BEFORE_RESTORE: &str = "mcsm-before-restore-";
/// The minutes with players since the last automatic backup.
const MINUTES_FILE: &str = ".mcsm-minutes";
/// It exists while a server does not save by itself.
const MARKER_FILE: &str = ".mcsm-saving-off";
/// After an automatic backup that fails, the app tries again soon.
const RETRY_MINUTES: u32 = 5;
/// The same for a server that is closed.
const LATE_RETRY: Duration = Duration::from_secs(5 * 60);
/// The interface asks for the lines several times a second while it shows them.
const UNUSED_LOG: Duration = Duration::from_secs(20);

/// Starts and stops the servers. Without Docker, the ones that it starts are its children, and
/// it reads their console. It can also see the ones that another program started.
#[derive(Default)]
pub struct Manager {
    docker: Docker,
    trash: Trash,
    /// Where the app downloads Java.
    java_folder: OnceLock<PathBuf>,
    /// How many downloads go on.
    java_downloads: AtomicUsize,
    /// It can take seconds to look at the servers, so nothing else waits for it. A start holds
    /// it, so that two starts cannot happen at once. Take it before `servers`, never after.
    monitor: Mutex<Monitor>,
    servers: Mutex<Servers>,
    /// Keep the lock only for a moment, and take no other one with it.
    history: Mutex<History>,
    /// Where the history stays while the app is closed. Only one writes it at a time.
    usage_file: OnceLock<PathBuf>,
    saving_usage: Mutex<()>,
    /// The same three for the number of players. The last one says whether the app has read the file.
    play_hours: Mutex<PlayHours>,
    play_hours_file: OnceLock<PathBuf>,
    has_read_play_hours: Mutex<bool>,
    /// Take no other lock with it.
    task_log: Arc<TaskLog>,
}

/// The other servers that were open when the computer began to shut down. The ones of the app stop.
pub struct Shutdown {
    /// The ones that have not begun to save yet.
    save: Vec<(Talk, PathBuf)>,
    saving: Vec<JoinHandle<()>>,
}

/// What the app knows about the servers. Keep the lock only for a moment.
#[derive(Default)]
struct Servers {
    children: HashMap<PathBuf, Running>,
    /// The saves that the app has asked for. Each one goes on while somebody has its `Arc`.
    saves: HashMap<PathBuf, Weak<()>>,
    /// The Docker commands in progress.
    jobs: HashMap<PathBuf, Job>,
    /// The servers that the app asked to stop.
    stopping: HashMap<PathBuf, Stopping>,
    /// The servers that closed by themselves.
    failures: HashMap<PathBuf, Failure>,
    /// The ones that the app has started again since then, until the user knows it.
    recoveries: HashMap<PathBuf, Recovery>,
    /// The errors of the last Docker command.
    errors: HashMap<PathBuf, String>,
    /// When something that the user asked for failed the last time.
    order_failed_at: Option<Instant>,
    /// The same for what happens alone: an automatic backup, or a server that closes by itself.
    failed_alone_at: Option<Instant>,
    /// The open servers in the last check.
    open: HashMap<PathBuf, Open>,
    /// Where the servers were in the last check.
    places: HashMap<PathBuf, Place>,
    /// The containers in the last check, open or not.
    containers: HashMap<PathBuf, String>,
    /// The consoles of the servers of the app that have closed.
    old_logs: HashMap<PathBuf, SharedLog>,
    docker_logs: HashMap<PathBuf, DockerLog>,
    log_files: HashMap<PathBuf, LogFile>,
    /// The processes that do not save by themselves, after the user knows it.
    warned: HashSet<(PathBuf, Option<u32>)>,
    /// The servers of the last check.
    list: Vec<Server>,
    /// Since when each player is in each server.
    visits: HashMap<PathBuf, Visits>,
    /// The backups and restores in progress, and how the last one of each server ended.
    work: HashMap<PathBuf, Work>,
    results: HashMap<PathBuf, WorkResult>,
    on_time: OnTime,
    exit: Exit,
    /// The computer waits for the worlds, so nothing new can begin.
    is_shutting_down: bool,
    /// The server that is on its way to the trash.
    removing: Option<PathBuf>,
    /// When the app tried the last automatic backup of each server that only has them closed.
    late_tries: HashMap<PathBuf, Instant>,
    /// While the app creates a server. A true value cancels it.
    creation: Option<Arc<AtomicBool>>,
}

/// A server that closed by itself.
struct Failure {
    /// The last lines of its console.
    lines: String,
    run: Run,
}

/// The last failure of a server that the app has started again.
struct Recovery {
    failure: Failure,
    /// The console of that run.
    log: Option<SharedLog>,
    times: u32,
}

struct Running {
    process: Child,
    started: SystemTime,
    input: Arc<Mutex<ChildStdin>>,
    log: SharedLog,
    readers: Vec<JoinHandle<()>>,
    port: u16,
    was_ready: bool,
    /// The user ended it without waiting for its world.
    was_killed: bool,
    /// Its remote console, if nobody else used the port when it started. The user can edit the
    /// file later, but the server only reads it once.
    rcon: Option<Rcon>,
    memory_mb: u32,
    /// Its console says when it is late.
    tells_delays: bool,
}

/// What the app knows about a server when it starts it.
struct Launch {
    command: Command,
    port: u16,
    rcon: Option<Rcon>,
    memory_mb: u32,
    /// The user has not asked for it now.
    is_alone: bool,
}

/// A Docker command that runs in another thread.
struct Job {
    is_start: bool,
    result: JoinHandle<Result<(), String>>,
}

/// A backup or a restore in another thread.
struct Work {
    kind: WorkKind,
    progress: SharedProgress,
    result: JoinHandle<Result<(), WorkError>>,
}

/// The stage of a backup or a restore, and the percentage of the whole work.
type SharedProgress = Arc<Mutex<Option<(Stage, u64)>>>;

/// Joins the steps of a work in one percentage that never goes back.
struct Steps {
    /// About how much of the time each step takes, out of 100.
    weights: &'static [u64],
    step: usize,
    last: Option<Progress>,
}

/// Copy and check.
const BACKUP_STEPS: &[u64] = &[75, 25];
/// Check the backup and extract it.
const RESTORE_STEPS: &[u64] = &[30, 70];
/// The same, after a backup of the current world.
const SAFE_RESTORE_STEPS: &[u64] = &[45, 15, 10, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkKind {
    Backup,
    AutomaticBackup,
    Restore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkState {
    pub kind: WorkKind,
    /// Nothing while the server saves its world.
    pub stage: Option<Stage>,
    pub percent: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkResult {
    pub kind: WorkKind,
    pub error: Option<WorkError>,
    /// In seconds since 1970.
    pub time: u64,
}

#[derive(Clone)]
struct Open {
    process: Option<u32>,
    container: Option<Container>,
    control: Control,
    /// It has a remote console that no other open server shares.
    has_rcon: bool,
}

/// Where players find a server.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    is_running: bool,
    /// Nothing means that its files say it, and the same for the address.
    port: Option<u16>,
    listens: Option<Listens>,
    hides_status: bool,
}

struct Stopping {
    since: Instant,
    /// The process from another program, and when it started, because the system uses the numbers
    /// again. When it is gone, the server has closed.
    process: Option<(u32, Option<u64>)>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Exit {
    #[default]
    No,
    /// The app closes when its servers have closed. The user asked for it at that moment.
    Waiting(Instant),
    Now,
}

/// What the app does after the user asked to close it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    Cancelled,
    Waiting,
    /// Something went wrong meanwhile, so the app stays until the user reads it.
    Failed,
    Done,
}

/// What ends when the app closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NeedsApp {
    Servers,
    /// Also the tasks of a server that goes on without the app.
    Backups,
}

/// A server that closed by itself before the app started it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recovered {
    /// When the app saw it, in seconds since 1970.
    pub closed: u64,
    /// How many times in a row it has closed by itself.
    pub times: u32,
    /// The last lines of its console.
    pub lines: String,
}

/// What the interface shows for one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerState {
    #[serde(flatten)]
    pub status: Status,
    /// Where the server answers now. It can be different from the one in its files.
    pub port: Option<u16>,
    pub control: Control,
    pub players: Option<Players>,
    /// Only without Docker.
    pub usage: Option<Usage>,
    /// How often the game has been late. It is nothing if the app cannot know, such as in a server
    /// whose console it does not read all the time, or that has just opened.
    pub delays: Option<Delays>,
    /// The players whose name the app knows, also one that the last check has missed.
    pub visits: Vec<Visit>,
    /// A running server does not write its world by itself, since a backup or because somebody told it
    /// so. It stays after the user has read why.
    pub saving_is_off: bool,
    /// What Docker said when the last action failed.
    pub error: Option<String>,
    pub work: Option<WorkState>,
    pub result: Option<WorkResult>,
    /// The app is about to start it again by itself, unless the user stops it.
    pub will_start: bool,
    /// The app has started it again by itself, and the user has not said yet that they know it.
    pub recovered: Option<Recovered>,
}

impl ServerState {
    /// The one of a server that goes to the trash, which is closed.
    fn leaving() -> Self {
        Self {
            status: Status::Stopped(None),
            port: None,
            control: Control::None,
            players: None,
            usage: None,
            delays: None,
            visits: Vec::new(),
            saving_is_off: false,
            error: None,
            work: None,
            result: None,
            will_start: false,
            recovered: None,
        }
    }

    /// How many people play now, or nothing if the app does not know it.
    fn count_players(&self) -> Option<u32> {
        match self.status {
            // Some servers hide it. One that stops has players until it closes.
            Status::Running | Status::Stopping(_) => Some(self.players.as_ref()?.online),
            Status::Stopped(_) if !is_docker_closed(&self.status) => Some(0),
            // Without an answer yet, a server that another program opened can be full. On Linux, a
            // container can go on without Docker.
            Status::Starting | Status::Stopped(_) | Status::Unknown(_) => None,
        }
    }
}

/// How the app can stop a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Control {
    /// The app started it.
    Console,
    /// Another program started it, but it has a remote console.
    Rcon,
    Docker,
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StartRequest {
    /// Instead of the port in the files of the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub allow_low_memory: bool,
    /// The user knows that the hidden Java process is not this server.
    pub allow_hidden_java: bool,
    /// The page tries again a start of the app, and the user has not said anything yet.
    pub is_retry: bool,
    /// Nobody has asked for it now, so it does not change the mind of an app that is about to close.
    #[serde(skip)]
    pub is_automatic: bool,
}

impl StartRequest {
    /// Whether the app starts the server, and not the user.
    fn is_alone(&self) -> bool {
        self.is_automatic || self.is_retry
    }
}

/// What the user has to solve before the server can start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StartProblem {
    AlreadyRunning,
    /// A backup or a restore is in progress.
    Busy,
    /// Another open server has the same world.
    WorldInUse {
        server: PathBuf,
    },
    /// A Java process that the app cannot identify can be this server.
    MaybeRunning,
    NoProgram,
    /// Docker is closed, or it is not installed.
    NoDocker,
    NoJava {
        needed: Option<u32>,
    },
    NeedsEula,
    PortInUse {
        port: u16,
        /// The folder of the server that uses it, if it is one of the list.
        server: Option<PathBuf>,
        control: Control,
        free_port: Option<u16>,
    },
    LowMemory {
        needed_mb: u32,
        free_mb: u32,
    },
    /// The app could not close the Log4Shell hole.
    Unprotected {
        reason: String,
    },
}

/// The interface explains it.
fn busy() -> WorkError {
    WorkError::Other("code:busy".into())
}

/// What a command of the user does to the files of the world.
#[derive(Debug, PartialEq, Eq)]
enum Order {
    Stop,
    /// It writes the world, or decides when the game writes it.
    Save,
    Other,
}

impl Order {
    fn of(command: &str) -> Self {
        // Such as `minecraft:stop`. Some servers do not care about the capital letters.
        let split = |text: &str| {
            let (name, rest) = text.split_once(' ').unwrap_or((text, ""));
            let name = name.rsplit(':').next().unwrap_or(name).to_lowercase();
            (name, rest.trim().to_owned())
        };
        let (mut name, mut rest) = split(command);
        // Such as `execute as @a run save-all`
        let is_nested = ["execute", "return"].contains(&name.as_str());
        if is_nested {
            (name, rest) = split(command.rsplit(" run ").next().unwrap_or_default().trim());
        }
        match name.as_str() {
            "stop" if rest.is_empty() && !is_nested => Self::Stop,
            "stop" | "restart" | "save-all" | "save-on" | "save-off" => Self::Save,
            _ => Self::Other,
        }
    }
}

/// After a failure in another thread, the servers are still there.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Manager {
    /// Where the app downloads Java, and looks for it.
    pub fn set_java_folder(&self, folder: PathBuf) {
        let _ = self.java_folder.set(folder);
    }

    /// How the app will start a server without Docker.
    pub fn launch_options(&self, server: &Server) -> io::Result<LaunchOptions> {
        launch::launch_options(server, self.java_folder.get().map(PathBuf::as_path))
    }

    /// The Java that the app can download for a server that needs a version.
    pub fn find_java(&self, needed: Option<u32>) -> io::Result<Option<Release>> {
        java_download::find(java::to_download(needed))
    }

    /// Downloads a Java to the folder of the app. It returns at the end.
    pub fn install_java(&self, release: &Release, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
        let folder = self.java_folder.get().ok_or(io::ErrorKind::NotFound)?;
        self.java_downloads.fetch_add(1, Ordering::SeqCst);
        let result = java_download::install(release, folder, progress).map(drop);
        self.java_downloads.fetch_sub(1, Ordering::SeqCst);
        result
    }

    /// Creates a server in the folder of servers, and returns its path. It returns at the end, and
    /// the app does not end before.
    pub fn create_server(
        &self,
        root: &Path,
        plan: &NewServer,
        progress: &mut dyn FnMut(Arrived),
    ) -> Result<PathBuf, CreateError> {
        self.run_creation(|cancel| new_server::create(root, plan, cancel, progress))
    }

    /// One at a time, because all of them use the same temporary folder.
    fn run_creation(
        &self,
        action: impl FnOnce(&AtomicBool) -> Result<PathBuf, CreateError>,
    ) -> Result<PathBuf, CreateError> {
        /// Tells that it has ended, also after a failure of the program.
        struct Turn<'a>(&'a Manager);
        impl Drop for Turn<'_> {
            fn drop(&mut self) {
                lock(&self.0.servers).creation = None;
            }
        }

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut known = lock(&self.servers);
            if known.creation.is_some() {
                return Err(CreateError::Busy);
            }
            known.can_start()?;
            known.creation = Some(Arc::clone(&cancel));
        }
        let _turn = Turn(self);
        action(&cancel)
    }

    /// Asks the creation to stop, and returns whether there is one. It ends some moments later.
    pub fn cancel_creation(&self) -> bool {
        lock(&self.servers).cancel_creation()
    }

    pub fn is_creating(&self) -> bool {
        lock(&self.servers).creation.is_some()
    }

    /// Cancels the creation because the app ends now, and gives it time to delete its folder.
    pub fn end_creation(&self, patience: Duration) {
        self.cancel_creation();
        let start = Instant::now();
        while self.is_creating() && start.elapsed() < patience {
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Returns one state for each server, in the same order.
    pub fn check(&self, servers: &[Server]) -> Vec<ServerState> {
        {
            let mut known = lock(&self.servers);
            let Servers {
                list,
                open,
                places,
                children,
                ..
            } = &mut *known;
            *list = servers.to_vec();
            // Nobody would notice that a server of another folder closes
            let is_here = |path: &PathBuf| {
                children.contains_key(path) || servers.iter().any(|server| server.path == *path)
            };
            open.retain(|path, _| is_here(path));
            places.retain(|path, _| is_here(path));
        }
        self.check_with(&mut lock(&self.monitor), servers)
    }

    fn check_with(&self, monitor: &mut Monitor, servers: &[Server]) -> Vec<ServerState> {
        let removing = lock(&self.servers).removing.clone();
        let place = servers
            .iter()
            .position(|server| Some(&server.path) == removing.as_ref());
        let Some(place) = place else {
            return self.check_all(monitor, servers);
        };
        // A file that the app reads in that folder can stop its way to the trash
        let mut left = servers.to_vec();
        left.remove(place);
        let mut states = self.check_all(monitor, &left);
        states.insert(place, ServerState::leaving());
        states
    }

    fn check_all(&self, monitor: &mut Monitor, servers: &[Server]) -> Vec<ServerState> {
        let ports = {
            let mut known = lock(&self.servers);
            known.notice_ends();
            let children = known.children.iter();
            children
                .map(|(path, child)| (path.clone(), child.port))
                .collect()
        };
        let began = SystemTime::now();
        let found = monitor.check(servers, &ports, &self.docker);
        let states = lock(&self.servers).describe_all(servers, found, began);
        for (server, state) in servers.iter().zip(&states) {
            if let Some(usage) = state.usage {
                self.record(&server.path, Some(usage.memory_mb), usage.cpu_permille);
            }
            if let Some(players) = state.count_players() {
                lock(&self.play_hours).add(&server.path, seconds_since_1970(), players);
            }
        }
        states
    }

    fn record(&self, server: &Path, memory_mb: Option<u32>, cpu_permille: Option<u32>) {
        let point = UsagePoint {
            time: seconds_since_1970(),
            memory_mb,
            cpu_permille,
        };
        lock(&self.history).add(server, point);
    }

    /// Reads the history of the last time that the app was open.
    pub fn set_usage_file(&self, file: PathBuf) {
        *lock(&self.history) = History::load(&file, seconds_since_1970());
        let _ = self.usage_file.set(file);
    }

    /// The servers that there are now. Nobody asks for the states of an empty list, and the tasks and
    /// the backups of the ones before would go on.
    pub fn set_servers(&self, servers: &[Server]) {
        lock(&self.servers).list = servers.to_vec();
    }

    pub fn save_usage(&self) -> io::Result<()> {
        let Some(file) = self.usage_file.get() else {
            return Ok(());
        };
        let _saving = lock(&self.saving_usage);
        // A slow disk must not stop who records a measure
        let bytes = lock(&self.history).to_bytes()?;
        json_file::replace(file, bytes)
    }

    /// What a server used in the last minutes.
    pub fn usage_history(&self, server: &Server, minutes: u64) -> UsageHistory {
        lock(&self.history).view(&server.path, seconds_since_1970(), minutes)
    }

    /// The same as `set_usage_file`, for the number of players.
    pub fn set_play_hours_file(&self, file: PathBuf) {
        // After an error, each save tries again
        let _ = self.read_play_hours(&file, &mut lock(&self.has_read_play_hours));
        let _ = self.play_hours_file.set(file);
    }

    /// Reads the file once. Another program can have it open when the app opens.
    fn read_play_hours(&self, file: &Path, has_read: &mut bool) -> io::Result<()> {
        if !*has_read {
            let now = seconds_since_1970();
            let saved = PlayHours::load(file, now)?;
            lock(&self.play_hours).join(saved, now);
            *has_read = true;
        }
        Ok(())
    }

    /// The file has weeks, so the app does not write over it before it has read it.
    pub fn save_play_hours(&self) -> io::Result<()> {
        let Some(file) = self.play_hours_file.get() else {
            return Ok(());
        };
        let mut has_read = lock(&self.has_read_play_hours);
        self.read_play_hours(file, &mut has_read)?;
        let bytes = lock(&self.play_hours).to_bytes()?;
        json_file::replace(file, bytes)
    }

    /// How many players a server had in each hour of the last four weeks.
    pub fn play_hours(&self, server: &Server) -> Vec<PlayHour> {
        lock(&self.play_hours).view(&server.path, seconds_since_1970())
    }

    /// Measures the open servers that nobody has measured for a moment, such as with the window
    /// minimized or closed. The app calls it every few seconds.
    pub fn measure(&self) {
        let servers = lock(&self.servers).list.clone();
        let now = seconds_since_1970();
        let is_due = |server: &Server, pause: u64| {
            let last = lock(&self.history).last_time(&server.path);
            last.is_none_or(|last| now.abs_diff(last) >= pause)
        };
        let is_native = |server: &&Server| server.runtime == Runtime::Native;
        if servers
            .iter()
            .filter(is_native)
            .any(|server| is_due(server, MEASURE_SECONDS))
        {
            let usages = lock(&self.monitor).usages(&servers);
            for (server, usage) in usages {
                self.record(&server, Some(usage.memory_mb), usage.cpu_permille);
            }
        }
        // Docker needs a second or two for each container
        let due: Vec<_> = servers
            .iter()
            .filter(|server| {
                server.runtime == Runtime::Docker && is_due(server, DOCKER_MEASURE_SECONDS)
            })
            .collect();
        if due.is_empty() || !lock(&self.history).is_docker_due(now) {
            return;
        }
        let Ok(containers) = self.docker.containers() else {
            return;
        };
        for server in due {
            let container = docker::find(&containers, server);
            let Some(container) = container.filter(|found| found.state == "running") else {
                continue;
            };
            if let Ok(usage) = self.docker.usage(&container.name) {
                self.record(&server.path, usage.memory_mb, usage.cpu_permille);
            }
        }
    }

    /// Starts a server, or says what the user has to solve first.
    pub fn start(
        &self,
        server: &Server,
        servers: &[Server],
        request: &StartRequest,
    ) -> io::Result<Option<StartProblem>> {
        if lock(&self.servers).exit == Exit::Now {
            return Err(io::Error::other("code:closing"));
        }
        // The user starts it now, so the count of its failures begins again
        if !request.is_alone() {
            lock(&self.servers).on_time.forget_crashes(&server.path);
        }
        let mut monitor = lock(&self.monitor);
        let states = self.check_with(&mut monitor, servers);
        // A backup or a restore also holds `monitor` when it begins
        if lock(&self.servers).has_work_on(&server.path) {
            return Ok(Some(StartProblem::Busy));
        }
        let is_off = |status: &Status| matches!(status, Status::Stopped(_));
        if let Some(other) = same_world(server, servers, &states, is_off) {
            return Ok(Some(StartProblem::WorldInUse {
                server: other.path.clone(),
            }));
        }
        let problem = match server.runtime {
            Runtime::Native => self.start_native(server, servers, &states, request)?,
            Runtime::Docker => self.start_docker(server, servers, &states, request)?,
        };
        Ok(problem)
    }

    fn start_native(
        &self,
        server: &Server,
        servers: &[Server],
        states: &[ServerState],
        request: &StartRequest,
    ) -> io::Result<Option<StartProblem>> {
        if lock(&self.servers).children.contains_key(&server.path) {
            return Ok(Some(StartProblem::AlreadyRunning));
        }
        // Somebody can have changed the version since the app found the server, and with it the
        // Java and the protection that it needs
        let newest = detect::detect(&server.path).filter(|new| new.runtime == Runtime::Native);
        let server = newest.as_ref().unwrap_or(server);
        let options = self.launch_options(server)?;
        let Some(arguments) = launch::arguments(server, &options, request.port) else {
            return Ok(Some(StartProblem::NoProgram));
        };
        let Some(java) = &options.java else {
            return Ok(Some(StartProblem::NoJava {
                needed: options.needed_java,
            }));
        };
        let (_, free_mb) = launch::memory_of_computer()?;
        if let Some(problem) = find_problem(server, servers, states, &options, free_mb, request) {
            return Ok(Some(problem));
        }
        // A restore can have stopped in the middle, with the app or with the computer
        backup::recover(&server.path)?;
        if let Some(fix) = Fix::for_server(server)
            && let Err(error) = fix.prepare(&server.path)
        {
            return Ok(Some(StartProblem::Unprotected {
                reason: error.to_string(),
            }));
        }
        let mut command = Command::new(&java.program);
        command.args(arguments);
        let launch = Launch {
            command,
            port: wanted_port(server, request),
            rcon: free_rcon(server),
            memory_mb: options.memory.mb,
            is_alone: request.is_alone(),
        };
        let mut known = lock(&self.servers);
        known.can_start_for(&server.path, request)?;
        known.spawn(&server.path, launch)?;
        Ok(None)
    }

    fn start_docker(
        &self,
        server: &Server,
        servers: &[Server],
        states: &[ServerState],
        request: &StartRequest,
    ) -> io::Result<Option<StartProblem>> {
        let own = servers.iter().zip(states);
        let status = own
            .filter(|(other, _)| other.path == server.path)
            .map(|(_, state)| &state.status)
            .next();
        match status {
            Some(Status::Stopped(Some(Reason::DockerStopped)))
            | Some(Status::Unknown(Reason::DockerMissing | Reason::DockerSilent)) => {
                return Ok(Some(StartProblem::NoDocker));
            }
            Some(Status::Stopped(_)) => {}
            Some(Status::Unknown(Reason::Paused | Reason::NotResponding))
            | Some(Status::Running | Status::Starting | Status::Stopping(_)) => {
                return Ok(Some(StartProblem::AlreadyRunning));
            }
            Some(Status::Unknown(_)) | None => {
                return Err(io::Error::other("code:unknownState"));
            }
        }
        if let Some(port) = server.port
            && let Some(mut problem) = port_problem(port, servers, states, false)
        {
            // The port is in the Compose file
            if let StartProblem::PortInUse { free_port, .. } = &mut problem {
                *free_port = None;
            }
            return Ok(Some(problem));
        }
        if let Some(data) = &server.data {
            backup::recover(data)?;
        }
        let mut known = lock(&self.servers);
        known.can_start_for(&server.path, request)?;
        let docker = self.docker.clone();
        let folder = server.path.clone();
        known.run_job(&server.path, true, move || docker.start(&folder));
        Ok(None)
    }

    /// Asks a server to save its world and close, because the user wants it. `check` tells when it
    /// has closed.
    pub fn stop(&self, server: &Server) -> io::Result<()> {
        self.turn_off(server, || self.begin_stop(server))
    }

    /// Gives an order of the user that closes a server, and cancels what would start it again.
    fn turn_off(&self, server: &Server, order: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        // Before the order, so that the app cannot start the server in the middle
        let was_about_to_start = self.cancel_start(server);
        let Err(error) = order() else {
            self.leave_off(server);
            return Ok(());
        };
        // The server can have closed by itself since then. A restart that only waits for the players
        // goes on, because the server is still open.
        let was_about_to_start = self.cancel_start(server) || was_about_to_start;
        if was_about_to_start && self.has_closed(server) {
            return Ok(());
        }
        Err(error)
    }

    /// Looks at a server that did not accept an order.
    fn has_closed(&self, server: &Server) -> bool {
        self.look(&mut lock(&self.monitor), server);
        let known = lock(&self.servers);
        let is_starting = known.jobs.get(&server.path).is_some_and(|job| job.is_start);
        !is_starting
            && !known.children.contains_key(&server.path)
            && !known.open.contains_key(&server.path)
    }

    fn begin_stop(&self, server: &Server) -> io::Result<()> {
        let rcon = {
            let mut known = lock(&self.servers);
            if known.stopping.contains_key(&server.path) {
                return Ok(());
            }
            // The server writes in its world when it stops
            if known.has_work_on(&server.path) {
                return Err(io::ErrorKind::ResourceBusy.into());
            }
            let open = known.open.get(&server.path).cloned();
            if known.children.contains_key(&server.path) {
                known.stop_child(&server.path);
                return Ok(());
            }
            let unsupported = || io::Error::from(io::ErrorKind::Unsupported);
            let open = open.ok_or_else(unsupported)?;
            match (open.control, open.container) {
                (Control::Docker, Some(container)) => {
                    if known.jobs.contains_key(&server.path) {
                        return Err(io::ErrorKind::ResourceBusy.into());
                    }
                    let docker = self.docker.clone();
                    let folder = server.path.clone();
                    let stop = move || docker.stop(&folder, &container);
                    known.run_job(&server.path, false, stop);
                    known.mark_as_stopping(&server.path, None);
                    return Ok(());
                }
                (Control::Rcon, _) => {
                    let rcon = Rcon::of(server).ok_or_else(unsupported)?;
                    // A save goes on in the game, and a backup must not begin from here on
                    known.mark_as_stopping(&server.path, open.process);
                    rcon
                }
                _ => return Err(unsupported()),
            }
        };
        // The server can need seconds to answer
        rcon.send("stop").inspect_err(|_| {
            lock(&self.servers).stopping.remove(&server.path);
        })
    }

    /// Ends the process without saving, after asking the user. Not for a server that another
    /// program started.
    pub fn kill(&self, server: &Server) -> io::Result<()> {
        self.turn_off(server, || self.kill_process(server))
    }

    fn kill_process(&self, server: &Server) -> io::Result<()> {
        let mut known = lock(&self.servers);
        if let Some(child) = known.children.get_mut(&server.path) {
            child.was_killed = true;
            return child.process.kill();
        }
        let container = known.open.get(&server.path).cloned();
        drop(known);
        match container {
            Some(Open {
                control: Control::Docker,
                container: Some(container),
                ..
            }) => self.docker.kill(&container.name).map_err(io::Error::other),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    /// Why a server closed by itself, or nothing if it did not. It also tells it when the app has
    /// started the server again, until the user knows it.
    pub fn crash_report(&self, server: &Server) -> Option<CrashReport> {
        let (run, console, is_open) = {
            let known = lock(&self.servers);
            let path = &server.path;
            let (failure, log, is_open) = match known.failures.get(path) {
                Some(failure) => (failure, known.old_logs.get(path), false),
                None => {
                    let recovery = known.recovery(path)?;
                    (&recovery.failure, recovery.log.as_ref(), true)
                }
            };
            let lines: Option<Vec<String>> =
                log.map(|log| console::lock(log).iter().map(str::to_owned).collect());
            (failure.run.clone(), lines.unwrap_or_default(), is_open)
        };
        // It opens many files, and nothing else may wait for it
        let mut report = crash::explain(server, &run, &console);
        if is_open {
            // The server that runs now has saved its world too, and the date of before is lost
            let noticed = seconds_of(run.noticed);
            report.saved = report.saved.filter(|saved| *saved <= noticed);
        }
        Some(report)
    }

    /// Whether a server that is open now could start again, as far as the app knows it before the
    /// server closes.
    fn can_start_again(&self, server: &Server) -> bool {
        match server.runtime {
            Runtime::Native => {
                let options = self.launch_options(server);
                options.is_ok_and(|options| is_complete(server, &options))
            }
            Runtime::Docker => self.docker.check(&server.path).is_ok(),
        }
    }

    /// Returns the new lines of the console of a server, after the ones that the interface has.
    pub fn console(&self, server: &Server, id: u64, number: u64) -> io::Result<ConsoleLines> {
        let mut known = lock(&self.servers);
        let known = &mut *known;
        let path = &server.path;
        if let Some(child) = known.children.get(path) {
            return Ok(console::lock(&child.log).since(id, number));
        }
        if server.runtime == Runtime::Docker {
            let Some(container) = known.containers.get(path) else {
                return Ok(Log::default().since(0, 0));
            };
            // Docker closes the log when the container stops, so open it again after a start
            let is_old = known
                .docker_logs
                .get_mut(path)
                .is_none_or(|open| open.can_open_again() && known.open.contains_key(path));
            if is_old {
                let open = DockerLog::open(self.docker.logs(container))?;
                known.docker_logs.insert(path.clone(), open);
            }
            let open = known
                .docker_logs
                .get_mut(path)
                .ok_or(io::ErrorKind::NotFound)?;
            open.used = Instant::now();
            return Ok(console::lock(&open.log).since(id, number));
        }
        if let Some(log) = known.old_logs.get(path) {
            return Ok(console::lock(log).since(id, number));
        }
        let file = known.log_files.entry(path.clone());
        let file = file.or_insert_with(|| LogFile::new(path));
        file.update()?;
        Ok(file.log.since(id, number))
    }

    /// Sends a command of the user and returns its answer, or nothing if the answer arrives in the
    /// console, together with the rest of the text.
    pub fn send(&self, server: &Server, command: &str) -> io::Result<Option<String>> {
        match self.prepare(server, command)? {
            Some(line) => line.send(),
            None => Ok(None),
        }
    }

    /// Finds how a command arrives at a server, or stops the server if the command says so.
    fn prepare(&self, server: &Server, command: &str) -> io::Result<Option<Line>> {
        let command = command_of(command)?;
        let order = Order::of(command);
        if order == Order::Stop {
            return self.stop(server).map(|()| None);
        }
        // During a backup, it would change the world under the copy
        let turn = match order {
            Order::Save => {
                let turn = lock(&self.servers).begin_save(&server.path);
                Some(turn.ok_or(io::ErrorKind::ResourceBusy)?)
            }
            _ => None,
        };
        Ok(Some(Line {
            command: command.to_owned(),
            rcon: self.rcon_of_child(server),
            talk: self.talk(server).ok_or(io::ErrorKind::Unsupported)?,
            _turn: turn,
        }))
    }

    /// The app writes in the console of the servers that it started, but only the remote console
    /// gives each answer on its own. A copy of the server, outside the list, can have the same port
    /// and password, so the server itself must say that it opened the port.
    fn rcon_of_child(&self, server: &Server) -> Option<Rcon> {
        let known = lock(&self.servers);
        let child = known.children.get(&server.path)?;
        let is_alone = known.open.get(&server.path)?.has_rcon;
        let is_open = console::lock(&child.log).has_opened_rcon;
        (is_open && is_alone).then(|| child.rcon.clone())?
    }

    /// The connected players, also the ones who hide their name in the server list. The answer is
    /// nothing if the server would write it in its console, between the other lines.
    pub fn online_players(&self, server: &Server) -> io::Result<Option<Vec<KnownPlayer>>> {
        // With the identifiers, the game gives the real names, without the titles of the teams
        for command in ["list uuids", "list"] {
            let Some(answer) = self.ask(server, command)? else {
                return Ok(None);
            };
            if let Some(players) = players::online(&plain(&answer)) {
                let names = players.iter().map(|player| player.name.as_str());
                let mut known = lock(&self.servers);
                let visits = known.visits.entry(server.path.clone()).or_default();
                visits.look(names, players.len(), seconds_since_1970());
                drop(known);
                return Ok(Some(players));
            }
        }
        Ok(None)
    }

    /// Runs a command only if its answer arrives on its own.
    fn ask(&self, server: &Server, command: &str) -> io::Result<Option<String>> {
        if let Some(rcon) = self.rcon_of_child(server) {
            return rcon.try_run(command, SLOW_COMMAND);
        }
        match self.talk(server) {
            None | Some(Talk::Console { .. }) => Ok(None),
            Some(talk) => talk.run(command).map(Some),
        }
    }

    /// How to send commands to a server, if it is open and the app can.
    fn talk(&self, server: &Server) -> Option<Talk> {
        let known = lock(&self.servers);
        if let Some(child) = known.children.get(&server.path) {
            return Some(child.talk());
        }
        let open = known.open.get(&server.path)?;
        match (open.control, &open.container) {
            (Control::Rcon, _) => Rcon::of(server).map(|rcon| Talk::Rcon {
                rcon,
                process: open.process,
            }),
            (Control::Docker, Some(container)) => Some(Talk::Docker {
                docker: self.docker.clone(),
                container: container.name.clone(),
            }),
            _ => None,
        }
    }

    /// The options of the game in the files of a server.
    pub fn game_options(&self, server: &Server) -> io::Result<BTreeMap<String, String>> {
        options::read(server.data.as_ref().ok_or(io::ErrorKind::Unsupported)?)
    }

    /// Only for a closed server without Docker. With Docker, the image writes the file again from
    /// the Compose file.
    pub fn change_game_options(
        &self,
        server: &Server,
        changes: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        let _closed = self.keep_closed(server)?;
        options::write(&server.path, changes)
    }

    /// Checks that a server without Docker is closed, and that nobody else uses its folder. Nobody
    /// can start it from the app until the caller drops the guard.
    fn keep_closed(&self, server: &Server) -> io::Result<MutexGuard<'_, Monitor>> {
        if server.runtime != Runtime::Native {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        let mut monitor = lock(&self.monitor);
        let (servers, states) = self.look(&mut monitor, server);
        let is_off = |status: &Status| matches!(status, Status::Stopped(_));
        let is_closed = states.first().is_some_and(|state| is_off(&state.status));
        let is_busy = lock(&self.servers).has_work_on(&server.path);
        if !is_closed || is_busy {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        // It went to the trash while this waited, and a change would bring back its folder
        if !server.path.is_dir() {
            return Err(io::ErrorKind::NotFound.into());
        }
        if same_world(server, &servers, &states, is_off).is_some() {
            return Err(io::Error::other("code:folderInUse"));
        }
        Ok(monitor)
    }

    /// Adds a player to the whitelist of a closed server without Docker. It can ask Mojang for the
    /// identifier, which takes seconds.
    pub fn add_to_whitelist(&self, server: &Server, name: &str, skins: &Skins) -> io::Result<()> {
        self.add_to_whitelist_with(server, name, |name| skins.account(name))
    }

    fn add_to_whitelist_with(
        &self,
        server: &Server,
        name: &str,
        ask: impl FnOnce(&str) -> io::Result<Account>,
    ) -> io::Result<()> {
        let found = {
            let _closed = self.keep_closed(server)?;
            if whitelist::is_of_names(&server.path, server.minecraft_version.as_deref()) {
                return whitelist::add_name(&server.path, name);
            }
            whitelist::find(&server.path, name, &date_in_name(seconds_since_1970())[..8])?
        };
        let account = match found {
            Found::Listed => return Ok(()),
            Found::Known(account) => account,
            Found::Unknown => ask(name)?,
        };
        // Somebody can have opened the server in the meantime
        let _closed = self.keep_closed(server)?;
        whitelist::add(&server.path, &account)
    }

    /// Only for a closed server without Docker.
    pub fn remove_from_whitelist(&self, server: &Server, name: &str) -> io::Result<()> {
        let _closed = self.keep_closed(server)?;
        if whitelist::is_of_names(&server.path, server.minecraft_version.as_deref()) {
            return whitelist::remove_name(&server.path, name);
        }
        whitelist::remove(&server.path, name)
    }

    /// The options of a server with Docker, in its Compose file.
    pub fn compose_options(&self, server: &Server) -> io::Result<ComposeOptions> {
        if server.runtime != Runtime::Docker {
            return Err(io::ErrorKind::Unsupported.into());
        }
        compose_options::read(&server.path)
    }

    /// Only for a closed server, because the container takes the options when it starts. With Docker
    /// closed, it cannot run either. The stamp is the one of the options that the user saw.
    pub fn change_compose_options(
        &self,
        server: &Server,
        stamp: &str,
        changes: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        let mut monitor = lock(&self.monitor);
        if server.runtime != Runtime::Docker || !self.is_closed(&mut monitor, server) {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        compose_options::write(&server.path, stamp, changes)
    }

    /// Whether a server is off and without a backup in progress. It cannot start while the caller has
    /// the monitor.
    fn is_closed(&self, monitor: &mut Monitor, server: &Server) -> bool {
        let (_, states) = self.look(monitor, server);
        let status = states.first().map(|state| &state.status);
        let is_busy = lock(&self.servers).has_work_on(&server.path);
        matches!(status, Some(Status::Stopped(_))) && !is_busy && server.path.is_dir()
    }

    pub fn player_lists(&self, server: &Server) -> io::Result<PlayerLists> {
        let data = server.data.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        options::player_lists(data, server.minecraft_version.as_deref())
    }

    /// The players that the server remembers, with the last one to leave first.
    pub fn known_players(&self, server: &Server) -> io::Result<Vec<KnownPlayer>> {
        players::known(server.data.as_ref().ok_or(io::ErrorKind::Unsupported)?)
    }

    /// How long each player has played in the world of the server, with the longest time first.
    pub fn player_times(&self, server: &Server) -> io::Result<Vec<PlayerTime>> {
        players::times(server.data.as_ref().ok_or(io::ErrorKind::Unsupported)?)
    }

    /// What the container of an open server uses.
    pub fn docker_usage(&self, server: &Server) -> io::Result<DockerUsage> {
        let container = {
            let known = lock(&self.servers);
            let open = known.open.get(&server.path);
            open.and_then(|open| Some(open.container.as_ref()?.name.clone()))
        };
        let container = container.ok_or(io::ErrorKind::NotFound)?;
        let usage = self.docker.usage(&container).map_err(io::Error::other)?;
        self.record(&server.path, usage.memory_mb, usage.cpu_permille);
        Ok(usage)
    }

    /// The addresses of this computer for the people who want to join a server.
    pub fn invitation(&self, server: &Server) -> Invitation {
        let place = self.place(server);
        let listens = place.listens.unwrap_or(server.listens);
        Invitation::read(place.port.or(server.port), listens)
    }

    /// Opens the page of the router that the invitation names first. It looks for it again, so that
    /// nobody else chooses the address.
    pub fn open_router(&self, server: &Server) -> io::Result<()> {
        let homes = self.invitation(server).homes;
        let home = homes.first().ok_or(io::ErrorKind::NotFound)?;
        open::open_router(home.router)
    }

    /// Asks services on the internet whether a running server answers from outside. They receive the
    /// public address of this computer, so it is only for when the user wants it.
    pub fn check_from_outside(&self, server: &Server) -> io::Result<Outside> {
        let place = self.place(server);
        if !place.is_running {
            // It closed after the user pressed the button
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let hides_status = match (server.runtime, &server.data) {
            // Docker says nothing about it, but the image writes the file before the start
            (Runtime::Docker, Some(data)) => properties::hides_status(&properties::read(data)),
            _ => place.hides_status,
        };
        if hides_status {
            return Ok(Outside::hidden());
        }
        let listens = place.listens.unwrap_or(server.listens);
        let port = place.port.or(server.port);
        match port.filter(|_| !listens.is_only_here()) {
            Some(port) => {
                let own = (listens.from_here(), port).into();
                Ok(invite::check_from_outside(own))
            }
            None => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    /// From the last check, which the window asks for every two seconds. Another one here would count
    /// as one more without an answer for a server that is slow.
    fn place(&self, server: &Server) -> Place {
        let known = lock(&self.servers);
        known.places.get(&server.path).copied().unwrap_or_default()
    }

    /// The backups in the folder of a server, with the newest one first.
    pub fn backups(&self, server: &Server) -> io::Result<Vec<Backup>> {
        backup::list(&backups_folder(server))
    }

    /// The state of one server. The other ones matter too, because they can share a port or a
    /// world.
    fn look(&self, monitor: &mut Monitor, server: &Server) -> (Vec<Server>, Vec<ServerState>) {
        let mut servers = lock(&self.servers).list.clone();
        servers.retain(|other| other.path != server.path);
        servers.insert(0, server.clone());
        let states = self.check_with(monitor, &servers);
        (servers, states)
    }

    /// Checks that nobody else uses the world of a server, and returns the status of the server
    /// and the folder of the world.
    fn look_at_world(
        &self,
        monitor: &mut Monitor,
        server: &Server,
    ) -> Result<(Status, PathBuf), WorkError> {
        let reason = "the world is in a volume of Docker, and the app cannot reach it";
        let data = server.data.clone();
        let data = data.ok_or_else(|| WorkError::Other(reason.into()))?;
        let (servers, states) = self.look(monitor, server);
        // The container can be running
        if servers.iter().zip(&states).any(|(other, state)| {
            other.path == server.path
                && matches!(
                    state.status,
                    Status::Unknown(Reason::DockerMissing | Reason::DockerSilent)
                )
        }) {
            return Err(WorkError::DockerClosed);
        }
        let is_off =
            |status: &Status| matches!(status, Status::Stopped(None | Some(Reason::Closed(_))));
        if let Some(other) = same_world(server, &servers, &states, is_off) {
            return Err(WorkError::WorldInUse(other.name.clone()));
        }
        let own = states.into_iter().next();
        let status = own.map_or(Status::Stopped(None), |state| state.status);
        Ok((status, data))
    }

    /// Looks at the servers and creates the automatic backups that are due. The app calls it once a
    /// minute.
    pub fn back_up_on_time(&self) {
        let servers = {
            let known = lock(&self.servers);
            if known.is_shutting_down {
                return;
            }
            known.list.clone()
        };
        if servers.is_empty() {
            return;
        }
        let schedules: Vec<_> = servers
            .iter()
            .map(|server| {
                let settings = launch::load_settings(&server.path).unwrap_or_default();
                let has_marker = backups_folder(server).join(MARKER_FILE).exists();
                (settings.backups.every_minutes, has_marker)
            })
            .collect();
        // Also without backups: nobody looks while the window is minimized, and a shutdown has to
        // know which servers are open
        let states = self.check_with(&mut lock(&self.monitor), &servers);
        for ((server, (every, has_marker)), state) in servers.iter().zip(schedules).zip(states) {
            // It tries again in a minute
            if state.work.is_some() || lock(&self.servers).is_saving(&server.path) {
                continue;
            }
            if has_marker {
                self.repair_saving(server, &state.status);
            }
            let Some(every) = every else { continue };
            let minutes = Minutes::of(server);
            // While it runs, nobody can tell a good backup of it from a damaged one
            let waits_for_the_end = saves_late(server.minecraft_version.as_deref());
            let has_closed =
                matches!(state.status, Status::Stopped(_)) && !is_docker_closed(&state.status);
            // Without players, the world does not change. Some servers hide them.
            let has_players = state.players.is_none_or(|players| players.online > 0);
            let result = if waits_for_the_end && has_closed {
                // It usually begins when the server closes. This is for the other times, such as
                // after a failure, or if the app was not open then.
                if minutes.read() < every || !lock(&self.servers).can_try_late_backup(&server.path)
                {
                    continue;
                }
                self.back_up(server, true)
            } else if state.status != Status::Running || !has_players {
                continue;
            } else {
                let played = minutes.read().saturating_add(1);
                if played < every || waits_for_the_end {
                    minutes.write(played.min(every)).map_err(WorkError::from)
                } else {
                    self.back_up(server, true)
                }
            };
            // Something else goes on, such as a backup of the user. It tries again in a minute.
            if result == Err(busy()) {
                continue;
            }
            if let Err(error) = result {
                let _ = minutes.write(minutes_to_retry(server, every));
                let mut known = lock(&self.servers);
                if !known.is_shutting_down {
                    known.remember(&server.path, WorkKind::AutomaticBackup, Some(error));
                }
            }
        }
    }

    /// The app closed in the middle of a backup, and the server does not save by itself since
    /// then.
    fn repair_saving(&self, server: &Server, status: &Status) {
        let marker = backups_folder(server).join(MARKER_FILE);
        // A backup that has just begun needs the server quiet, and the marker is its own
        let Some(_turn) = lock(&self.servers).begin_save(&server.path) else {
            return;
        };
        let process = {
            let known = lock(&self.servers);
            known.open.get(&server.path).and_then(|open| open.process)
        };
        // All the containers have the same number of process
        let native = process.filter(|_| server.runtime == Runtime::Native);
        let is_new_start = *status == Status::Running
            && native
                .and_then(started)
                .is_some_and(|started| !saving_is_off(server, Some(started)));
        // With Docker closed, nobody knows it: on Linux, a container can go on without Docker
        let has_closed = matches!(status, Status::Stopped(_)) && !is_docker_closed(status);
        if has_closed || is_new_start {
            // It saves again when it starts
            let _ = fs::remove_file(marker);
            let mut known = lock(&self.servers);
            known.forget_saving_is_off(&server.path);
            known.warned.retain(|(path, _)| *path != server.path);
        } else if *status == Status::Running {
            let result = match self.talk(server) {
                Some(talk) => talk.repair_saving(&marker),
                None => Err(WorkError::SavingIsOff("code:unsupported".into())),
            };
            let mut known = lock(&self.servers);
            // It saves by itself now, or it has closed and will do it when it starts
            if !marker.exists() {
                known.forget_saving_is_off(&server.path);
                known.warned.retain(|(path, _)| *path != server.path);
            }
            // Once for each start, because the user can turn it on in the game
            if let Err(error @ WorkError::SavingIsOff(_)) = result
                && known.warned.insert((server.path.clone(), process))
            {
                known.remember(&server.path, WorkKind::AutomaticBackup, Some(error));
            }
        }
    }

    /// Creates a backup in another thread. A running server saves its world before, and does not
    /// write in it until the backup ends.
    pub fn back_up(&self, server: &Server, is_automatic: bool) -> Result<(), WorkError> {
        // Until the work is in the list, nobody can start the server
        let mut monitor = lock(&self.monitor);
        let (status, data) = self.look_at_world(&mut monitor, server)?;
        let talk = match status {
            Status::Running => {
                let talk = self.talk(server);
                let reason = "code:unsupported";
                Some(talk.ok_or_else(|| WorkError::CannotSave(reason.into()))?)
            }
            Status::Stopped(_) if !world_is_locked(&data) => None,
            _ => return Err(busy()),
        };
        // It went to the trash while this waited, and the backup would bring back its folder
        if !server.path.is_dir() {
            return Err(WorkError::from(io::Error::from(io::ErrorKind::NotFound)));
        }
        let work = BackupWork {
            server: server.clone(),
            data,
            talk,
            closed_docker: is_docker_closed(&status).then(|| self.docker.clone()),
            is_automatic,
        };
        self.run_work(server, work.kind(), move |shared| work.run(&shared))
    }

    /// Replaces the world of a stopped server with the one of a backup, in another thread. It
    /// saves the current world in another backup first.
    pub fn restore(&self, server: &Server, file_name: &str) -> Result<(), WorkError> {
        let file = self.find_backup(server, file_name)?;
        let mut monitor = lock(&self.monitor);
        let (status, data) = self.look_at_world(&mut monitor, server)?;
        // A container can start by itself when Docker opens, and write in a world that is half new
        if is_docker_closed(&status) {
            return Err(WorkError::DockerClosed);
        }
        if !matches!(status, Status::Stopped(_)) || world_is_locked(&data) {
            return Err(WorkError::Other("code:mustBeStopped".into()));
        }
        let folder = backups_folder(server);
        let mut users = lock(&self.servers).list.clone();
        users.retain(|other| {
            other.path != server.path
                && other
                    .data
                    .as_ref()
                    .is_some_and(|one| same_folder(one, &data))
        });
        users.push(server.clone());
        let docker = self.docker.clone();
        self.run_work(server, WorkKind::Restore, move |shared| {
            backup::recover(&data)?;
            let world = properties::world_name(&data);
            let before = Snapshot::of(&data, &world)?;
            let states = states_of(&users, &docker);
            // Without `level.dat` there can still be a world to rescue, such as after a power cut
            let has_world = !before.is_empty();
            let steps = if has_world {
                SAFE_RESTORE_STEPS
            } else {
                RESTORE_STEPS
            };
            let progress = &mut Steps::new(steps).report_to(&shared);
            if has_world {
                let name = backup_name(&folder, BEFORE_RESTORE);
                let draft = backup::draft_of_any(&data, &world, &folder, &name, progress)?;
                if !before.is_same(&data, &world) {
                    return Err(WorkError::WorldChanged);
                }
                draft.keep()?;
            }
            // Another program can have opened the server since the restore began
            let is_quiet = || {
                before.is_same(&data, &world)
                    && !world_is_locked(&data)
                    && states.iter().all(looks_closed)
                    && states == states_of(&users, &docker)
            };
            if backup::restore_if(&file, &data, &world, progress, is_quiet)? {
                Ok(())
            } else {
                Err(WorkError::WorldChanged)
            }
        })
    }

    pub fn delete_backup(&self, server: &Server, file_name: &str) -> io::Result<()> {
        if lock(&self.servers).has_work_on(&server.path) {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        fs::remove_file(self.find_backup(server, file_name)?)
    }

    /// The name comes from the interface, so it must be one of the list.
    fn find_backup(&self, server: &Server, file_name: &str) -> io::Result<PathBuf> {
        let backups = self.backups(server)?;
        let backup = backups.into_iter().find(|one| one.file_name == file_name);
        Ok(backup.ok_or(io::ErrorKind::NotFound)?.path)
    }

    fn run_work(
        &self,
        server: &Server,
        kind: WorkKind,
        action: impl FnOnce(SharedProgress) -> Result<(), WorkError> + Send + 'static,
    ) -> Result<(), WorkError> {
        let mut known = lock(&self.servers);
        let is_busy = known.has_work_on(&server.path)
            || known.jobs.contains_key(&server.path)
            || known.stopping.contains_key(&server.path)
            || known.is_saving(&server.path);
        if is_busy || known.exit != Exit::No || known.is_shutting_down {
            return Err(busy());
        }
        known.begin_work(&server.path, kind, action);
        Ok(())
    }

    /// The user has read the result of the last backup or restore.
    pub fn forget_result(&self, server: &Server) {
        lock(&self.servers).results.remove(&server.path);
    }

    /// The user knows that the app has started the server again.
    pub fn forget_recovery(&self, server: &Server) {
        lock(&self.servers).recoveries.remove(&server.path);
    }

    /// Why the app must stay open after its window closes. The servers with Docker continue
    /// without it, but only the app creates its automatic backups.
    pub fn needs_app(&self) -> Option<NeedsApp> {
        let mut known = lock(&self.servers);
        known.notice_ends();
        known.needs_app()
    }

    /// Whether a backup, a restore, an order to Docker or the creation of a server goes on.
    pub fn has_work(&self) -> bool {
        let known = lock(&self.servers);
        !known.work.is_empty()
            || !known.jobs.is_empty()
            || known.creation.is_some()
            || known.removing.is_some()
    }

    /// Whether something that the user asked for has failed after a moment, such as the one when the
    /// window closed.
    pub fn has_failed_order_since(&self, moment: Instant) -> bool {
        let mut known = lock(&self.servers);
        known.notice_ends();
        known.order_failed_at.is_some_and(|time| time >= moment)
    }

    /// Asks an open server to write its world to the disk, and returns when it is there.
    pub fn save_world(&self, server: &Server) -> Result<(), WorkError> {
        let reason = "code:unsupported";
        let talk = self
            .talk(server)
            .ok_or_else(|| WorkError::CannotSave(reason.into()))?;
        let Some(_turn) = lock(&self.servers).begin_save(&server.path) else {
            return Err(busy());
        };
        talk.save()
            .map(drop)
            .map_err(|error| WorkError::CannotSave(error.to_string()))
    }

    /// The computer shuts down. The servers of the app will save and close, and the other ones that
    /// the app can talk to will only save, because Docker opens its containers again later. Nothing
    /// new begins until `cancel_shutdown`.
    pub fn begin_shutdown(&self) -> Shutdown {
        let others = {
            let mut known = lock(&self.servers);
            known.is_shutting_down = true;
            known.notice_ends();
            let mut others = known.list.clone();
            others.retain(|server| !known.children.contains_key(&server.path));
            others
        };
        let save = others
            .into_iter()
            .filter_map(|server| Some((self.talk(&server)?, server.path)))
            .collect();
        Shutdown {
            save,
            saving: Vec::new(),
        }
    }

    /// The computer goes on, so the servers can start again.
    pub fn cancel_shutdown(&self) {
        lock(&self.servers).is_shutting_down = false;
    }

    /// Goes on with a shutdown, and returns whether the computer still has to wait.
    pub fn is_ending(&self, shutdown: &mut Shutdown) -> bool {
        let mut known = lock(&self.servers);
        known.notice_ends();
        known.stop_children();
        shutdown.save.retain(|(talk, path)| {
            // It saves before it closes
            if known.stopping.contains_key(path) {
                return false;
            }
            // A save in the middle of a backup would change the world under the copy
            let Some(turn) = known.begin_save(path) else {
                return true;
            };
            let talk = talk.clone();
            shutdown.saving.push(thread::spawn(move || {
                let _ = talk.save();
                drop(turn);
            }));
            false
        });
        !known.children.is_empty()
            || !known.work.is_empty()
            || known.removing.is_some()
            || known.is_waiting_for_a_stop()
            || !shutdown.save.is_empty()
            || !shutdown.saving.iter().all(JoinHandle::is_finished)
    }

    /// Asks all the servers of the app to save and close, because the app closes too. The one that
    /// it creates is cancelled.
    pub fn close_children(&self) {
        let mut known = lock(&self.servers);
        known.cancel_creation();
        // The app already ends, and nothing may begin again
        if known.exit != Exit::Now {
            known.exit = Exit::Waiting(Instant::now());
        }
        known.stop_children();
        let restarts = known.on_time.take_all();
        drop(known);
        self.cancel(restarts, &Outcome::AppClosed);
    }

    /// Tells the app whether it can close after `close_children`.
    pub fn closing(&self) -> Closing {
        lock(&self.servers).closing()
    }

    /// Prepares the app to close if it has nothing to do and `wants_to` is still true. A window
    /// that opens changes the answer inside `stay_open`.
    ///
    /// `closed_at` is when the window closed. If something has failed since then, nobody has read
    /// the reason, and it would be lost with the app.
    pub fn close_if_empty(&self, closed_at: Instant, wants_to: impl FnOnce() -> bool) -> Closing {
        let mut known = lock(&self.servers);
        known.notice_ends();
        // The app is what makes the computer wait for the other servers
        if known.is_shutting_down || known.needs_app().is_some() || known.is_busy() {
            return Closing::Waiting;
        }
        if !wants_to() {
            return Closing::Cancelled;
        }
        if known.has_failed_since(closed_at) {
            return Closing::Failed;
        }
        known.exit = Exit::Now;
        Closing::Done
    }

    /// Prepares the app to close for its own update, unless it would end a server or some work. The
    /// containers go on without it, and their automatic backups wait some seconds. After a `true`,
    /// nothing new begins until `cancel_update`.
    pub fn close_for_update(&self) -> bool {
        let mut known = lock(&self.servers);
        known.notice_ends();
        let is_free = known.exit == Exit::No
            && !known.is_waiting_for_a_stop()
            && self.java_downloads.load(Ordering::SeqCst) == 0
            && known.can_end();
        if is_free {
            known.exit = Exit::Now;
        }
        is_free
    }

    /// Whether the app can still end some moments after `close_for_update`. The computer can have
    /// begun to shut down.
    pub fn can_still_update(&self) -> bool {
        let mut known = lock(&self.servers);
        known.notice_ends();
        known.exit == Exit::Now && known.can_end()
    }

    /// The update could not begin, so the app goes on.
    pub fn cancel_update(&self) {
        lock(&self.servers).exit = Exit::No;
    }

    /// Cancels `close_children`, because the user opened the app again. The app cannot decide
    /// to close during `action`.
    pub fn stay_open(&self, action: impl FnOnce()) {
        let mut known = lock(&self.servers);
        if matches!(known.exit, Exit::Waiting(_)) {
            known.exit = Exit::No;
        }
        action();
    }
}

impl Servers {
    fn is_saving(&self, folder: &Path) -> bool {
        let save = self.saves.get(folder);
        save.is_some_and(|turn| turn.strong_count() > 0)
    }

    /// A save during a backup would change the world under the copy, and two at once would take the
    /// answer of each other. The save lasts until the caller drops the answer.
    fn begin_work(
        &mut self,
        folder: &Path,
        kind: WorkKind,
        action: impl FnOnce(SharedProgress) -> Result<(), WorkError> + Send + 'static,
    ) {
        // The user has not read yet what failed, and did not ask for this one
        if kind != WorkKind::AutomaticBackup || !self.has_unread_failure(folder) {
            self.results.remove(folder);
        }
        let progress = SharedProgress::default();
        let shared = Arc::clone(&progress);
        let result = thread::spawn(move || action(shared));
        let work = Work {
            kind,
            progress,
            result,
        };
        self.work.insert(folder.to_owned(), work);
    }

    /// A server has just closed. If it is from before 1.5, its automatic backup waited for this. It
    /// begins at once, because the server can open again in a moment, or the app can end.
    fn back_up_at_the_end(&mut self, folder: &Path) {
        let server = self.list.iter().find(|server| server.path == folder);
        let server = server.filter(|server| saves_late(server.minecraft_version.as_deref()));
        let Some((server, data)) = server.and_then(|one| Some((one.clone(), one.data.clone()?)))
        else {
            return;
        };
        // Windows does not wait so long
        let cannot = self.is_shutting_down
            || self.exit == Exit::Now
            || self.has_work_on(folder)
            || self.jobs.contains_key(folder)
            || self.is_saving(folder);
        let every = launch::load_settings(folder)
            .unwrap_or_default()
            .backups
            .every_minutes;
        let is_due = every.is_some_and(|every| Minutes::of(&server).read() >= every);
        if cannot || !is_due || !self.can_try_late_backup(folder) {
            return;
        }
        let work = BackupWork {
            server,
            data,
            talk: None,
            closed_docker: None,
            is_automatic: true,
        };
        self.begin_work(folder, work.kind(), move |shared| work.run(&shared));
    }

    /// Whether the last try was some time ago. Nobody plays in a closed server, so the minutes say
    /// nothing.
    fn can_try_late_backup(&mut self, folder: &Path) -> bool {
        let last = self.late_tries.get(folder);
        if last.is_some_and(|last| last.elapsed() < LATE_RETRY) {
            return false;
        }
        self.late_tries.insert(folder.to_owned(), Instant::now());
        true
    }

    /// Whether a backup, a restore or the deletion of a server goes on.
    fn has_work_on(&self, folder: &Path) -> bool {
        self.work.contains_key(folder) || self.removing.as_deref() == Some(folder)
    }

    fn begin_save(&mut self, folder: &Path) -> Option<Arc<()>> {
        if self.has_work_on(folder) || self.is_saving(folder) {
            return None;
        }
        let turn = Arc::new(());
        self.saves.insert(folder.to_owned(), Arc::downgrade(&turn));
        Some(turn)
    }

    fn notice_ends(&mut self) {
        let closed: Vec<_> = self
            .children
            .iter_mut()
            .filter_map(|(path, child)| {
                let exit = child.process.try_wait().ok()??;
                Some((path.clone(), exit))
            })
            .collect();
        for (path, exit) in closed {
            let Some(child) = self.children.remove(&path) else {
                continue;
            };
            let requested = self.stopping.remove(&path).is_some();
            if !requested {
                child.wait_for_lines();
            }
            // Someone can also write `stop` in the game. That is not a failure.
            let ended_well = requested || (exit.success() && child.has_loaded());
            // The user can press the button when it has already failed and still saves
            if !ended_well || child.has_crashed() {
                self.failures.insert(path.clone(), child.failure());
                self.failed_alone_at = Some(Instant::now());
                let is_wanted = !requested && !child.was_killed;
                if is_wanted && self.exit == Exit::No && !self.is_shutting_down {
                    self.on_time.notice_crash(&path, &child);
                }
            }
            console::lock(&child.log).is_closed = true;
            self.old_logs.insert(path.clone(), child.log);
            self.back_up_at_the_end(&path);
        }

        self.docker_logs
            .retain(|_, open| open.used.elapsed() < UNUSED_LOG);

        let ended: Vec<_> = self
            .jobs
            .extract_if(|_, job| job.result.is_finished())
            .collect();
        let done: Vec<_> = self
            .work
            .extract_if(|_, work| work.result.is_finished())
            .collect();
        for (path, work) in done {
            let failed = || Err(WorkError::Other("the app failed".into()));
            let error = work.result.join().unwrap_or_else(|_| failed()).err();
            self.remember(&path, work.kind, error);
        }

        for (path, job) in ended {
            if !job.is_start {
                self.stopping.remove(&path);
            }
            let result = job.result.join();
            if let Err(error) = result.unwrap_or_else(|_| Err("the app failed".into())) {
                self.errors.insert(path, last_lines(error.lines()));
                self.order_failed_at = Some(Instant::now());
            } else if !job.is_start {
                self.back_up_at_the_end(&path);
            }
        }
    }

    fn has_failed_since(&self, moment: Instant) -> bool {
        let mut failures = [self.order_failed_at, self.failed_alone_at]
            .into_iter()
            .flatten();
        failures.any(|time| time >= moment)
    }

    fn can_end(&self) -> bool {
        !self.is_shutting_down && !self.is_busy()
    }

    /// The servers of the app, also the ones that are about to start again, the works, the orders
    /// to Docker and a new server that have not ended.
    fn is_busy(&self) -> bool {
        !self.children.is_empty()
            || !self.jobs.is_empty()
            || !self.work.is_empty()
            || self.creation.is_some()
            || self.removing.is_some()
            || self.on_time.will_start_any()
    }

    fn cancel_creation(&self) -> bool {
        let Some(cancel) = &self.creation else {
            return false;
        };
        cancel.store(true, Ordering::SeqCst);
        true
    }

    /// Whether a server that is not a child of the app still closes. Nobody may look at the servers
    /// now, so this asks for the process.
    fn is_waiting_for_a_stop(&self) -> bool {
        let mut processes = self.stopping.values().filter_map(|one| one.process);
        self.jobs.values().any(|job| !job.is_start)
            || processes.any(|(id, time)| time.is_some() && started(id) == time)
    }

    fn has_unread_failure(&self, folder: &Path) -> bool {
        let result = self.results.get(folder);
        result.is_some_and(|result| result.error.is_some())
    }

    /// The last failure of a server that is open because the app has started it again.
    fn recovery(&self, folder: &Path) -> Option<&Recovery> {
        self.children.get(folder)?;
        self.recoveries.get(folder)
    }

    /// The server saves by itself again, so the warning is no longer true.
    fn forget_saving_is_off(&mut self, folder: &Path) {
        let result = self.results.get(folder);
        let error = result.and_then(|result| result.error.as_ref());
        if matches!(error, Some(WorkError::SavingIsOff(_))) {
            self.results.remove(folder);
        }
    }

    fn remember(&mut self, folder: &Path, kind: WorkKind, error: Option<WorkError>) {
        if error.is_some() {
            let failed_at = match kind {
                WorkKind::AutomaticBackup => &mut self.failed_alone_at,
                WorkKind::Backup | WorkKind::Restore => &mut self.order_failed_at,
            };
            *failed_at = Some(Instant::now());
        }
        if kind == WorkKind::AutomaticBackup && !matches!(error, Some(WorkError::SavingIsOff(_))) {
            if error.is_none() {
                // The server has saved again at the end of this one
                self.forget_saving_is_off(folder);
            }
            // The user did not ask for this one, and has not read yet what failed
            let is_restore = |result: &WorkResult| result.kind == WorkKind::Restore;
            if self.has_unread_failure(folder)
                && (error.is_none() || self.results.get(folder).is_some_and(is_restore))
            {
                return;
            }
        }
        let result = WorkResult {
            kind,
            error,
            time: seconds_since_1970(),
        };
        self.results.insert(folder.to_owned(), result);
    }

    /// The open servers that lose something when the app closes.
    fn needs_app(&self) -> Option<NeedsApp> {
        if !self.children.is_empty() || self.on_time.will_start_any() {
            return Some(NeedsApp::Servers);
        }
        let needs_app = |path: &PathBuf| tasks::load(path).is_ok_and(|plan| plan.needs_app());
        let mut open = self.open.keys();
        open.any(needs_app).then_some(NeedsApp::Backups)
    }

    /// `began` is the moment before the app looked for what it `found`.
    fn describe_all(
        &mut self,
        servers: &[Server],
        found: Vec<Checked>,
        began: SystemTime,
    ) -> Vec<ServerState> {
        // Copies of a folder have the same remote console, and only one of them can use it
        let mut consoles = HashMap::new();
        for (server, found) in servers.iter().zip(&found) {
            if server.runtime == Runtime::Native
                && found.process.is_some()
                && let Some(rcon) = Rcon::of(server)
            {
                *consoles.entry(rcon.port()).or_insert(0) += 1;
            }
        }
        servers
            .iter()
            .zip(found)
            .map(|(server, found)| self.describe(server, found, &consoles, began))
            .collect()
    }

    fn describe(
        &mut self,
        server: &Server,
        found: Checked,
        consoles: &HashMap<u16, u32>,
        began: SystemTime,
    ) -> ServerState {
        let path = &server.path;
        let has_rcon = server.runtime == Runtime::Native
            && found.process.is_some()
            && Rcon::of(server).is_some_and(|rcon| consoles.get(&rcon.port()) == Some(&1));
        let control = match server.runtime {
            Runtime::Native if self.children.contains_key(path) => Control::Console,
            Runtime::Native if has_rcon => Control::Rcon,
            Runtime::Docker if found.container.is_some() && is_open(&found.status) => {
                Control::Docker
            }
            _ => Control::None,
        };
        match &found.container {
            Some(container) => self.containers.insert(path.clone(), container.name.clone()),
            None => self.containers.remove(path),
        };
        if found.process.is_some() || control != Control::None {
            // Another thread can have seen it close since then
            let failure = self.failures.get(path);
            if failure.is_none_or(|failure| failure.run.noticed <= began) {
                self.failures.remove(path);
                self.old_logs.remove(path);
            }
            let open = Open {
                process: found.process,
                container: found.container.clone(),
                control,
                has_rcon,
            };
            self.open.insert(path.clone(), open);
        } else if looks_closed(&found.status) {
            // After an error of Docker, the server can still be open
            self.open.remove(path);
        }
        let is_gone = |stopping: &Stopping| match found.process {
            Some(process) => stopping.process.is_none_or(|(id, _)| id != process),
            None => looks_closed(&found.status),
        };
        let visits = self.visits.entry(path.clone()).or_default();
        let players = found.players.map(players::without_messages);
        let now = seconds_since_1970();
        visits.check(&found.status, found.process, players.as_ref(), now);
        let visits = visits.list();

        let is_ours = self.children.contains_key(path) || self.jobs.contains_key(path);
        if !is_ours && self.stopping.get(path).is_some_and(is_gone) {
            self.stopping.remove(path);
        }

        let mut status = found.status;
        if status == Status::Running
            && let Some(child) = self.children.get_mut(path)
        {
            child.was_ready = true;
        }
        // A child has just started or has just ended, and the next check will tell
        let is_starting =
            self.children.contains_key(path) || self.jobs.get(path).is_some_and(|job| job.is_start);
        if is_starting && looks_closed(&status) {
            status = Status::Starting;
        }
        // It has its port before anybody can see it there, and no other server may take it
        let port = found.port.or(match (server.runtime, &status) {
            (Runtime::Docker, Status::Starting) => server.port,
            _ => self.children.get(path).map(|child| child.port),
        });
        let place = Place {
            is_running: status == Status::Running && !self.stopping.contains_key(path),
            port,
            listens: found.listens,
            hides_status: found.hides_status,
        };
        self.places.insert(path.clone(), place);
        if let Some(stopping) = self.stopping.get(path) {
            let is_slow = stopping.since.elapsed() > SLOW_STOP;
            status = Status::Stopping(is_slow.then_some(Reason::SlowStop));
        } else if looks_closed(&status)
            && let Some(failure) = self.failures.get(path)
        {
            status = Status::Stopped(Some(Reason::Closed(failure.lines.clone())));
        }
        // During a backup, the app has turned them off for a moment
        let child = self.children.get(path);
        let saving_is_off = status == Status::Running
            && !self.work.contains_key(path)
            && (saving_is_off(server, found.usage.map(|usage| usage.started))
                || child.is_some_and(Running::saves_are_off));
        ServerState {
            status,
            port,
            control,
            players,
            usage: found.usage.map(|usage| Usage {
                limit_mb: self.children.get(path).map(|child| child.memory_mb),
                ..usage
            }),
            delays: self.children.get(path).and_then(Running::delays),
            visits,
            saving_is_off,
            error: self.errors.get(path).cloned(),
            work: self.work.get(path).map(Work::state),
            result: self.results.get(path).cloned(),
            will_start: self.on_time.will_start(path),
            recovered: self.recovery(path).map(Recovery::state),
        }
    }

    fn can_start(&mut self) -> io::Result<()> {
        if self.exit == Exit::Now {
            return Err(io::Error::other("code:closing"));
        }
        if self.is_shutting_down {
            return Err(io::Error::other("code:shuttingDown"));
        }
        // The user wants to continue
        self.exit = Exit::No;
        Ok(())
    }

    fn can_start_for(&mut self, server: &Path, request: &StartRequest) -> io::Result<()> {
        if request.is_automatic && self.exit != Exit::No {
            return Err(io::Error::other("code:closing"));
        }
        // The user can have stopped it while the app looked at the servers
        if request.is_automatic && !self.on_time.will_start(server) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.can_start()
    }

    fn closing(&mut self) -> Closing {
        self.notice_ends();
        let since = match self.exit {
            Exit::No => return Closing::Cancelled,
            Exit::Now => return Closing::Done,
            Exit::Waiting(since) => since,
        };
        self.stop_children();
        // The app is what makes the computer wait for the other servers
        if self.is_busy() || self.is_shutting_down {
            return Closing::Waiting;
        }
        if self.has_failed_since(since) {
            self.exit = Exit::No;
            return Closing::Failed;
        }
        self.exit = Exit::Now;
        Closing::Done
    }

    /// The ones with a backup in progress stop after it.
    fn stop_children(&mut self) {
        let is_busy =
            |path: &&PathBuf| self.stopping.contains_key(*path) || self.work.contains_key(*path);
        let paths = self.children.keys().filter(|path| !is_busy(path));
        for path in paths.cloned().collect::<Vec<_>>() {
            self.stop_child(&path);
        }
    }

    fn stop_child(&mut self, folder: &Path) {
        if let Some(child) = self.children.get(folder) {
            let talk = child.talk();
            // A process that hangs does not read its console, and the app must not wait for it
            thread::spawn(move || talk.run("stop"));
            self.mark_as_stopping(folder, None);
        }
    }

    fn mark_as_stopping(&mut self, folder: &Path, process: Option<u32>) {
        self.stopping
            .insert(folder.to_owned(), Stopping::now(process));
    }

    fn run_job(
        &mut self,
        folder: &Path,
        is_start: bool,
        action: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        self.errors.remove(folder);
        let job = Job {
            is_start,
            result: thread::spawn(action),
        };
        self.jobs.insert(folder.to_owned(), job);
    }

    fn spawn(&mut self, folder: &Path, launch: Launch) -> io::Result<()> {
        let mut command = launch.command;
        hide_window(&mut command);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Ctrl+C in the terminal of the app must not reach the server
            command.process_group(0);
        }
        let started = SystemTime::now();
        let mut process = command
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let log = SharedLog::default();
        let readers = vec![
            console::follow(process.stdout.take(), &log),
            console::follow(process.stderr.take(), &log),
        ];
        let input = process.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let failure = self.failures.remove(folder);
        if !launch.is_alone {
            self.recoveries.remove(folder);
        } else if let Some(failure) = failure {
            // Nobody has to be there to see it, and a server that runs looks fine
            let recovery = Recovery {
                failure,
                log: self.old_logs.get(folder).cloned(),
                times: self.on_time.crashes_in_a_row(folder),
            };
            self.recoveries.insert(folder.to_owned(), recovery);
        }
        self.stopping.remove(folder);
        let running = Running {
            process,
            started,
            input: Arc::new(Mutex::new(input)),
            log,
            readers,
            port: launch.port,
            was_ready: false,
            was_killed: false,
            rcon: launch.rcon,
            memory_mb: launch.memory_mb,
            tells_delays: tells_delays(folder),
        };
        self.children.insert(folder.to_owned(), running);
        Ok(())
    }
}

impl Recovery {
    fn state(&self) -> Recovered {
        Recovered {
            closed: seconds_of(self.failure.run.noticed),
            times: self.times,
            lines: self.failure.lines.clone(),
        }
    }
}

impl Stopping {
    fn now(process: Option<u32>) -> Self {
        Self {
            since: Instant::now(),
            process: process.map(|id| (id, started(id))),
        }
    }
}

/// Without a process that the app can see. With hidden processes, it cannot be sure.
fn looks_closed(status: &Status) -> bool {
    matches!(
        status,
        Status::Stopped(_) | Status::Unknown(Reason::HiddenJava)
    )
}

/// With a process, even if it does not answer.
fn is_open(status: &Status) -> bool {
    matches!(
        status,
        Status::Running
            | Status::Starting
            | Status::Unknown(Reason::NotResponding | Reason::Paused)
    )
}

fn last_lines<'a>(lines: impl DoubleEndedIterator<Item = &'a str>) -> String {
    let mut last: Vec<_> = lines.rev().take(LAST_LINES).collect();
    last.reverse();
    last.join("\n")
}

/// A command on its way to a server. It has all that it needs, so it can wait for its answer in
/// another thread.
struct Line {
    command: String,
    /// The one of a server of the app, if it is open.
    rcon: Option<Rcon>,
    talk: Talk,
    /// Nobody else can save the world meanwhile.
    _turn: Option<Arc<()>>,
}

impl Line {
    /// The server can need seconds to answer.
    fn send(self) -> io::Result<Option<String>> {
        if let Some(rcon) = &self.rcon
            && let Some(answer) = rcon.try_run(&self.command, SLOW_COMMAND)?
        {
            return Ok(Some(plain(&answer)));
        }
        let answer = self.talk.run(&self.command)?;
        Ok((!matches!(self.talk, Talk::Console { .. })).then(|| plain(&answer)))
    }
}

impl Running {
    fn talk(&self) -> Talk {
        Talk::Console {
            input: Arc::clone(&self.input),
            log: Arc::clone(&self.log),
        }
    }

    /// The last lines can arrive after the process has ended.
    fn wait_for_lines(&self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500)
            && !self.readers.iter().all(JoinHandle::is_finished)
        {
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn last_lines(&self) -> String {
        last_lines(console::lock(&self.log).iter())
    }

    /// After an error of the game, Java can end as if everything was fine.
    fn has_crashed(&self) -> bool {
        console::lock(&self.log).iter().any(crash::is_crash)
    }

    fn failure(&self) -> Failure {
        Failure {
            lines: self.last_lines(),
            run: Run {
                started: self.started,
                noticed: SystemTime::now(),
                was_ready: self.has_loaded(),
            },
        }
    }

    /// The app does not look at a server all the time, so it can load and close between two looks.
    fn has_loaded(&self) -> bool {
        self.was_ready || console::lock(&self.log).has_loaded
    }

    fn saves_are_off(&self) -> bool {
        console::lock(&self.log).saves_are_off(Instant::now())
    }

    fn delays(&self) -> Option<Delays> {
        self.tells_delays
            .then(|| console::lock(&self.log).delays(Instant::now()))?
    }
}

/// Paper and Spigot have an option that hides the warning of a server that is late. Without the file,
/// it is on. If the app cannot read it, nobody knows.
fn tells_delays(folder: &Path) -> bool {
    let text = match files::read_text(&folder.join("bukkit.yml"), files::LARGEST) {
        Ok(text) => text,
        Err(error) => return error.kind() == io::ErrorKind::NotFound,
    };
    let mut lines = text.lines().filter_map(|line| line.split_once(':'));
    !lines.any(|(name, value)| {
        let value = value.split('#').next().unwrap_or_default().trim();
        name.trim() == "warn-on-overload"
            && ["false", "off", "no"]
                .iter()
                .any(|off| value.eq_ignore_ascii_case(off))
    })
}

fn wanted_port(server: &Server, request: &StartRequest) -> u16 {
    request
        .port
        .unwrap_or_else(|| properties::port(&properties::read(&server.path)))
}

/// Whether the folder of a server has all that a start needs. The rest depends on the other servers
/// and on the memory of that moment.
fn is_complete(server: &Server, options: &LaunchOptions) -> bool {
    options.java.is_some()
        && launch::arguments(server, options, None).is_some()
        && launch::accepted_eula(&server.path)
}

fn find_problem(
    server: &Server,
    servers: &[Server],
    states: &[ServerState],
    options: &LaunchOptions,
    free_mb: u32,
    request: &StartRequest,
) -> Option<StartProblem> {
    let mut all = servers.iter().zip(states);
    let own = all.find(|(other, _)| other.path == server.path);
    let own = own.map(|(_, state)| &state.status);
    if own.is_some_and(|status| !looks_closed(status)) || world_is_locked(&server.path) {
        return Some(StartProblem::AlreadyRunning);
    }
    let is_hidden = own == Some(&Status::Unknown(Reason::HiddenJava));
    if is_hidden && !request.allow_hidden_java {
        return Some(StartProblem::MaybeRunning);
    }
    if !launch::accepted_eula(&server.path) {
        return Some(StartProblem::NeedsEula);
    }
    let port = wanted_port(server, request);
    if let Some(mut problem) = port_problem(port, servers, states, is_hidden) {
        if let StartProblem::PortInUse { free_port, .. } = &mut problem
            && !launch::takes_a_port(server)
        {
            *free_port = None;
        }
        return Some(problem);
    }
    let needed_mb = options.memory.mb;
    if needed_mb > free_mb && !request.allow_low_memory {
        return Some(StartProblem::LowMemory { needed_mb, free_mb });
    }
    None
}

/// `is_hidden`: a process that the app cannot identify can be the server that starts.
fn port_problem(
    port: u16,
    servers: &[Server],
    states: &[ServerState],
    is_hidden: bool,
) -> Option<StartProblem> {
    // A server that starts has not opened its port yet
    let user = servers
        .iter()
        .zip(states)
        .find(|(_, state)| state.port == Some(port));
    if user.is_none() && !is_in_use(port) {
        return None;
    }
    let is_free =
        |port: &u16| !is_in_use(*port) && states.iter().all(|state| state.port != Some(*port));
    Some(StartProblem::PortInUse {
        port,
        server: user.map(|(other, _)| other.path.clone()),
        control: user.map_or(Control::None, |(_, state)| state.control),
        // The hidden process can be this server, already in its port
        free_port: (user.is_some() || !is_hidden)
            .then(|| (port.saturating_add(1)..=port.saturating_add(20)).find(is_free))
            .flatten(),
    })
}

impl Work {
    fn state(&self) -> WorkState {
        let progress = *lock(&self.progress);
        WorkState {
            kind: self.kind,
            stage: progress.map(|(stage, _)| stage),
            percent: progress.map_or(0, |(_, percent)| percent),
        }
    }
}

impl Steps {
    fn new(weights: &'static [u64]) -> Self {
        Self {
            weights,
            step: 0,
            last: None,
        }
    }

    fn report_to(mut self, shared: &SharedProgress) -> impl FnMut(Progress) {
        move |now| *lock(shared) = Some((now.stage, self.percent(now)))
    }

    fn percent(&mut self, now: Progress) -> u64 {
        let is_next = |last: Progress| last.stage != now.stage || last.done_bytes > now.done_bytes;
        if self.last.replace(now).is_some_and(is_next) && self.step + 1 < self.weights.len() {
            self.step += 1;
        }
        let before: u64 = self.weights[..self.step].iter().sum();
        let done = now.done_bytes.saturating_mul(self.weights[self.step]);
        // A file can grow while the app reads it
        let done = done.checked_div(now.total_bytes).unwrap_or(0);
        before + done.min(self.weights[self.step])
    }
}

/// Another server of the list that uses the same world. A backup or a restore uses it too.
fn same_world<'a>(
    server: &Server,
    servers: &'a [Server],
    states: &[ServerState],
    is_off: impl Fn(&Status) -> bool,
) -> Option<&'a Server> {
    let data = server.data.as_ref()?;
    let mut all = servers.iter().zip(states);
    all.find(|(other, state)| {
        other.path != server.path
            && (!is_off(&state.status) || state.work.is_some())
            && other
                .data
                .as_ref()
                .is_some_and(|one| same_folder(one, data))
    })
    .map(|(other, _)| other)
}

/// The app can close in the middle of a backup. Only one backup of a server runs at a time.
fn remove_unfinished(backups: &Path) {
    for entry in fs::read_dir(backups).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("mcsm-") && name.ends_with(".zip.partial") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// How many minutes count after a backup that failed, so that the app tries it again soon. A server
/// that is closed does not count more.
fn minutes_to_retry(server: &Server, every: u32) -> u32 {
    if saves_late(server.minecraft_version.as_deref()) {
        every
    } else {
        every.saturating_sub(RETRY_MINUTES)
    }
}

/// A backup that is about to begin.
struct BackupWork {
    server: Server,
    data: PathBuf,
    /// Nothing if the server is closed.
    talk: Option<Talk>,
    /// A container can open again with it.
    closed_docker: Option<Docker>,
    is_automatic: bool,
}

impl BackupWork {
    fn kind(&self) -> WorkKind {
        if self.is_automatic {
            WorkKind::AutomaticBackup
        } else {
            WorkKind::Backup
        }
    }

    fn run(self, shared: &SharedProgress) -> Result<(), WorkError> {
        let Self {
            server,
            data,
            talk,
            closed_docker,
            is_automatic,
        } = self;
        let prefix = if is_automatic { AUTOMATIC } else { MANUAL };
        let folder = backups_folder(&server);
        let settings = launch::load_settings(&server.path)
            .unwrap_or_default()
            .backups;
        let minutes = Minutes::of(&server);
        let progress = &mut Steps::new(BACKUP_STEPS).report_to(shared);
        remove_unfinished(&folder);
        let world = properties::world_name(&data);
        let name = backup_name(&folder, prefix);
        let mut draft = None;
        let mut saved = None;
        let level = data.join(&world).join("level.dat");
        let before = version_of(&level);
        let result = match &talk {
            Some(talk) => talk.while_saved(&folder.join(MARKER_FILE), || {
                // The user can have changed the name of the world for the next start, or the
                // answer can come from a copy of the server
                if !changes_soon(&level, before) {
                    return Err(WorkError::CannotSave("code:otherWorld".into()));
                }
                saved = Some(Snapshot::of_regions(&data, &world)?);
                let copy = backup::draft(&data, &world, &folder, &name, progress);
                draft = Some(copy.map_err(|error| match error.kind() {
                    // A part of the world did not stop changing
                    io::ErrorKind::ResourceBusy => WorkError::WorldChanged,
                    _ => error.into(),
                })?);
                Ok(())
            }),
            None => backup::recover(&data)
                .map_err(WorkError::from)
                .and_then(|_| {
                    let docker = closed_docker.as_ref();
                    let quiet = draft_of_closed(docker, &data, &world, &folder, &name, progress);
                    draft = Some(quiet?);
                    Ok(())
                }),
        };
        // After another error, the draft disappears: it looks like a good backup, but the server
        // can have written its world in the middle. It can also have closed without an answer.
        let is_good = match &result {
            Ok(()) => true,
            Err(WorkError::SavingIsOff(_)) => saved.is_some_and(|saved| {
                Snapshot::of_regions(&data, &world).is_ok_and(|now| now == saved)
            }),
            Err(_) => false,
        };
        let result = match draft.filter(|_| is_good).map(Draft::keep) {
            Some(Err(error)) => result.and(Err(error.into())),
            _ => result,
        };
        if is_automatic {
            let every = settings.every_minutes.unwrap_or_default();
            let retry = minutes_to_retry(&server, every);
            let written = minutes.write(if result.is_ok() { 0 } else { retry });
            // The reason of the backup matters more than the one of a small file
            result?;
            // Another program can have an old one open. The new one is good anyway.
            let _ = backup::prune(&folder, AUTOMATIC, settings.keep as usize, &name);
            written?;
            return Ok(());
        }
        result
    }
}

/// The minutes with players since the last automatic backup. They stay in a file, because a
/// session can be shorter than the time between two backups.
struct Minutes(PathBuf);

impl Minutes {
    fn of(server: &Server) -> Self {
        Self(backups_folder(server).join(MINUTES_FILE))
    }

    fn read(&self) -> u32 {
        let text = files::read_text(&self.0, 100).unwrap_or_default();
        text.trim().parse().unwrap_or(0)
    }

    fn write(&self, minutes: u32) -> io::Result<()> {
        // A server in the trash would come back as a folder with only this file
        let server = self.0.parent().and_then(Path::parent);
        if !server.is_some_and(Path::is_dir) {
            return Err(io::ErrorKind::NotFound.into());
        }
        files::replace(&self.0, minutes.to_string())
    }
}

fn backups_folder(server: &Server) -> PathBuf {
    server.path.join("backups")
}

fn seconds_since_1970() -> u64 {
    seconds_of(SystemTime::now())
}

/// The seconds from 1970 to a moment.
fn seconds_of(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A name that no backup has, even when two are created in the same second.
fn backup_name(folder: &Path, prefix: &str) -> String {
    let start = format!("{prefix}{}", date_in_name(seconds_since_1970()));
    let mut name = format!("{start}.zip");
    let mut number = 2;
    while folder.join(&name).exists() {
        name = format!("{start}-{number}.zip");
        number += 1;
    }
    name
}

/// Writes a time as 20261230-143005, in UTC.
/// <https://howardhinnant.github.io/date_algorithms.html#civil_from_days>
fn date_in_name(seconds: u64) -> String {
    let (days, time) = (seconds / 86_400 + 719_468, seconds % 86_400);
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (time / 3600, time / 60 % 60, time % 60);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// Whether the app turned off the saves of a server for a backup, and could not turn them on again.
/// `started` is when its process began, in seconds since 1970. A new process saves by itself, and
/// `Manager::repair_saving` removes the marker of the one before.
fn saving_is_off(server: &Server, started: Option<u64>) -> bool {
    let marker = fs::metadata(backups_folder(server).join(MARKER_FILE));
    let Ok(time) = marker.and_then(|marker| marker.modified()) else {
        return false;
    };
    let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    started.is_none_or(|started| time.as_secs() >= started)
}

fn is_docker_closed(status: &Status) -> bool {
    *status == Status::Stopped(Some(Reason::DockerStopped))
}

/// Backs up the world of a server that is closed. Another program can open it in the middle, and then
/// there is no backup.
///
/// `closed_docker` is for a server whose Docker is closed too. Its container can start by itself when
/// Docker opens, and the app would not know that it has started.
fn draft_of_closed(
    closed_docker: Option<&Docker>,
    data: &Path,
    world: &str,
    backups: &Path,
    file_name: &str,
    progress: &mut dyn FnMut(Progress),
) -> Result<Draft, WorkError> {
    let before = Snapshot::of(data, world)?;
    let draft = backup::draft(data, world, backups, file_name, progress)?;
    let is_docker_closed = closed_docker.is_none_or(|docker| {
        let containers = docker.containers();
        containers.is_err_and(|status| is_docker_closed(&status))
    });
    // On Linux, a container can even go on without Docker, so the world counts in any case
    if is_docker_closed && before.is_same(data, world) {
        Ok(draft)
    } else {
        Err(WorkError::WorldChanged)
    }
}

/// The size and the date of a file, if it is there.
fn version_of(file: &Path) -> Option<(u64, SystemTime)> {
    let metadata = fs::metadata(file).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// Whether a server has written the level of this world after the order to save. The game always
/// does it then, and some servers do it a moment after their answer. The other files say less,
/// because a server that nobody has asked to save also writes them.
fn changes_soon(level: &Path, before: Option<(u64, SystemTime)>) -> bool {
    const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
    let start = Instant::now();
    while version_of(level) == before {
        if start.elapsed() > PATIENCE {
            return false;
        }
        thread::sleep(Duration::from_millis(200));
    }
    true
}

/// Looks at some servers from the thread of a work, which cannot wait for the monitor of the app.
fn states_of(servers: &[Server], docker: &Docker) -> Vec<Status> {
    let found = Monitor::default().check(servers, &HashMap::new(), docker);
    found.into_iter().map(|found| found.status).collect()
}

/// Windows does not let anyone read a file that the game has locked. Two processes damage a world.
fn world_is_locked(folder: &Path) -> bool {
    const LOCK_VIOLATION: i32 = 33;
    cfg!(windows)
        && properties::world_folder(folder)
            .and_then(|world| files::read(&world.join("session.lock"), files::LARGEST))
            .is_err_and(|error| error.raw_os_error() == Some(LOCK_VIOLATION))
}

/// A server that finds its port in use goes on without a remote console, and the commands for it
/// would reach the other program. That one can be a copy of the server, with the same password.
fn free_rcon(server: &Server) -> Option<Rcon> {
    Rcon::of(server).filter(|rcon| !is_in_use(rcon.port()))
}

/// The answer of a command, without the codes of the colors.
fn plain(answer: &str) -> String {
    let lines: Vec<_> = answer.lines().map(console::without_colors).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    use super::*;
    use crate::{
        CrashCause, OutsideResult, Reach,
        launch::{BackupSettings, LaunchChanges},
        scan,
        status::tests::{Answers, accept, fake_java, until},
    };

    /// Two servers with the same port, and the program that pretends to be Java.
    pub(super) struct World {
        _root: tempfile::TempDir,
        pub servers: Vec<Server>,
        programs: tempfile::TempDir,
        pub listener: TcpListener,
        pub port: u16,
    }

    impl World {
        pub fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            for name in ["one", "two"] {
                let folder = root.path().join(name);
                fs::create_dir(&folder).unwrap();
                fs::write(folder.join("server.jar"), "").unwrap();
                fs::write(folder.join("eula.txt"), "eula=true").unwrap();
                let text = format!("server-port={port}\n");
                fs::write(folder.join("server.properties"), text).unwrap();
            }
            Self {
                servers: scan(root.path()).unwrap(),
                _root: root,
                programs: tempfile::tempdir().unwrap(),
                listener,
                port,
            }
        }

        pub fn spawn(&self, manager: &Manager, port: u16) {
            self.spawn_for(manager, port, &StartRequest::default());
        }

        pub fn spawn_for(&self, manager: &Manager, port: u16, request: &StartRequest) {
            let launch = Launch {
                command: fake_java(self.programs.path()),
                port,
                rcon: free_rcon(&self.servers[0]),
                memory_mb: 1024,
                is_alone: request.is_alone(),
            };
            let mut known = lock(&manager.servers);
            known.spawn(&self.servers[0].path, launch).unwrap();
        }

        fn allow_rcon(&self, port: u16) {
            let text = format!(
                "server-port={}\nenable-rcon=true\nrcon.port={port}\nrcon.password=secret\n",
                self.port
            );
            fs::write(self.servers[0].path.join("server.properties"), text).unwrap();
        }

        pub fn first(&self, manager: &Manager) -> ServerState {
            manager.check(&self.servers).remove(0)
        }

        fn problem(&self, manager: &Manager, request: &StartRequest) -> Option<StartProblem> {
            let states = manager.check(&self.servers);
            let options = launch::launch_options(&self.servers[1], None).unwrap();
            find_problem(
                &self.servers[1],
                &self.servers,
                &states,
                &options,
                1_000_000,
                request,
            )
        }
    }

    #[test]
    fn starts_and_stops_a_server() {
        let world = World::new();
        let manager = Manager::default();
        assert!(!manager.needs_app().is_some());
        world.spawn(&manager, world.port);
        let state = world.first(&manager);
        assert_eq!(state.status, Status::Starting);
        assert_eq!(state.control, Control::Console);
        let usage = state.usage.unwrap();
        assert!(usage.memory_mb > 0);
        assert_eq!(usage.limit_mb, Some(1024));
        assert!(seconds_since_1970().abs_diff(usage.started) < 60);
        assert!(manager.needs_app().is_some());

        let answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        drop(answers);

        manager.stop(&world.servers[0]).unwrap();
        // The user presses the button twice
        manager.stop(&world.servers[0]).unwrap();
        let status = world.first(&manager).status;
        assert!(matches!(
            status,
            Status::Stopping(None) | Status::Stopped(None)
        ));
        until(|| world.first(&manager).status == Status::Stopped(None));
        assert!(!manager.needs_app().is_some());
        assert!(manager.stop(&world.servers[0]).is_err());
    }

    #[test]
    fn measures_a_server_that_nobody_looks_at() {
        let world = World::new();
        let server = &world.servers[0];
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("usage.json");
        let manager = Manager::default();
        manager.set_usage_file(file.clone());
        // The app has not looked for the servers yet
        manager.measure();
        world.spawn(&manager, world.port);
        // Before that, it has almost no memory yet
        let lines = || manager.console(server, 0, 0).unwrap().lines;
        until(|| lines().contains(&"ready".to_owned()));
        lock(&manager.servers).list = world.servers.clone();
        let start = Instant::now();
        manager.measure();
        let history = manager.usage_history(server, 10);
        assert_eq!(history.points.len(), 1);
        assert!(history.memory.unwrap().highest > 0);
        // It was measured a moment ago
        manager.measure();
        if start.elapsed() < Duration::from_secs(MEASURE_SECONDS - 1) {
            assert_eq!(manager.usage_history(server, 10).points.len(), 1);
        }
        assert!(
            manager
                .usage_history(&world.servers[1], 10)
                .points
                .is_empty()
        );

        manager.save_usage().unwrap();
        let next = Manager::default();
        next.set_usage_file(file);
        let last = manager.usage_history(server, 60).memory;
        assert_eq!(next.usage_history(server, 60).memory, last);
    }

    #[test]
    fn counts_the_players_of_each_hour() {
        let world = World::new();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("play-hours.json");
        let manager = Manager::default();
        manager.set_play_hours_file(file.clone());
        let totals = |manager: &Manager, server| {
            let hours = manager.play_hours(&world.servers[server]).into_iter();
            hours.fold((0, 0), |(minutes, players), hour| {
                (minutes + hour.minutes, players + hour.player_minutes)
            })
        };
        assert_eq!(totals(&manager, 0), (0, 0));

        // A server that is off has no players, and the app knows it
        manager.check(&world.servers);
        assert_eq!(totals(&manager, 0), (1, 0));

        // This minute already counts
        *lock(&manager.play_hours) = PlayHours::default();
        world.spawn(&manager, world.port);
        assert_eq!(world.first(&manager).status, Status::Starting);
        assert_eq!(totals(&manager, 0), (0, 0));
        // A look that knows nothing leaves the minute for the next ones
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        assert_eq!(totals(&manager, 0), (1, 1));

        manager.save_play_hours().unwrap();
        let next = Manager::default();
        next.set_play_hours_file(file);
        assert_eq!(totals(&next, 0), (1, 1));
    }

    #[test]
    fn a_file_that_cannot_be_read_waits_for_the_next_save() {
        let world = World::new();
        let server = &world.servers[0];
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("play-hours.json");
        let mut old = PlayHours::default();
        old.add(&server.path, seconds_since_1970() - 3600, 7);
        fs::write(&file, old.to_bytes().unwrap()).unwrap();
        let totals = |manager: &Manager| {
            let hours = manager.play_hours(server).into_iter();
            hours.fold((0, 0), |(minutes, players), hour| {
                (minutes + hour.minutes, players + hour.player_minutes)
            })
        };
        let manager = Manager::default();
        {
            // Another program has the file for a moment
            #[cfg(windows)]
            let _open = {
                use std::os::windows::fs::OpenOptionsExt;
                let mut options = fs::File::options();
                options.read(true).share_mode(0).open(&file).unwrap()
            };
            #[cfg(unix)]
            allow(&file, 0o000);
            manager.set_play_hours_file(file.clone());
            manager.check(&world.servers);
            let _ = manager.save_play_hours();
        }
        #[cfg(unix)]
        allow(&file, 0o600);
        let next = Manager::default();
        next.set_play_hours_file(file.clone());
        assert!(totals(&next).1 == 7, "the old hours are still there");

        manager.save_play_hours().unwrap();
        assert_eq!(totals(&manager), (2, 7));
        manager.save_play_hours().unwrap();
        let next = Manager::default();
        next.set_play_hours_file(file);
        assert_eq!(totals(&next), (2, 7));
    }

    #[cfg(unix)]
    fn allow(file: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn only_counts_the_players_that_the_app_knows() {
        let state = |status, online: Option<u32>| ServerState {
            status,
            port: None,
            control: Control::None,
            players: online.map(|online| Players {
                online,
                ..Players::default()
            }),
            usage: None,
            error: None,
            work: None,
            result: None,
            saving_is_off: false,
            delays: None,
            visits: Vec::new(),
            will_start: false,
            recovered: None,
        };
        for (status, online, expected) in [
            (Status::Running, Some(3), Some(3)),
            // The option `enable-status` is off, or one answer was slow
            (Status::Running, None, None),
            (Status::Unknown(Reason::NotResponding), None, None),
            (Status::Unknown(Reason::HiddenJava), None, None),
            // Another program can have opened it long before the app
            (Status::Starting, None, None),
            (Status::Stopping(None), Some(2), Some(2)),
            (Status::Stopping(None), None, None),
            (Status::Stopped(None), None, Some(0)),
            (
                Status::Stopped(Some(Reason::Closed("text".into()))),
                None,
                Some(0),
            ),
            // On Linux, a container can go on without it
            (Status::Stopped(Some(Reason::DockerStopped)), None, None),
        ] {
            let state = state(status, online);
            assert_eq!(state.count_players(), expected, "{state:?}");
        }
    }

    #[test]
    fn says_why_a_server_closed_by_itself() {
        let world = World::new();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        until(|| {
            let lines = lock(&manager.servers).children[&world.servers[0].path].last_lines();
            lines.contains("ready")
        });
        manager.kill(&world.servers[0]).unwrap();
        until(|| {
            let state = world.first(&manager);
            matches!(state.status, Status::Stopped(Some(Reason::Closed(text))) if text.contains("ready"))
        });

        // A new start forgets the failure
        world.spawn(&manager, world.port);
        assert_eq!(world.first(&manager).status, Status::Starting);
        manager.close_children();
        until(|| !manager.needs_app().is_some());
        assert_eq!(world.first(&manager).status, Status::Stopped(None));
    }

    /// Writes to the server as somebody inside the game, so the app does not know what it does.
    fn play(world: &World, manager: &Manager, command: &str) {
        let input = Arc::clone(&lock(&manager.servers).children[&world.servers[0].path].input);
        writeln!(input.lock().unwrap(), "{command}").unwrap();
    }

    /// Starts the first server and waits until it is ready.
    fn run(world: &World, manager: &Manager) {
        world.spawn(manager, world.port);
        let answers = Answers::on(&world.listener);
        until(|| world.first(manager).status == Status::Running);
        drop(answers);
    }

    #[test]
    fn a_player_can_close_the_server_and_cannot_invent_a_crash() {
        let world = World::new();
        let manager = Manager::default();
        for commands in [&["stop"][..], &["horse", "stop"]] {
            run(&world, &manager);
            for command in commands {
                play(&world, &manager, command);
            }
            until(|| manager.needs_app().is_none());
            assert_eq!(world.first(&manager).status, Status::Stopped(None));
        }
    }

    #[test]
    fn a_stop_in_the_game_is_not_a_crash_when_nobody_looked_at_the_start() {
        let world = World::new();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        play(&world, &manager, "done");
        play(&world, &manager, "stop");
        until(|| manager.needs_app().is_none());
        assert_eq!(world.first(&manager).status, Status::Stopped(None));
        // Before that line, nobody could play and close it
        world.spawn(&manager, world.port);
        play(&world, &manager, "stop");
        until(|| manager.needs_app().is_none());
        assert!(manager.crash_report(&world.servers[0]).is_some());
    }

    #[test]
    fn a_look_that_began_before_a_crash_does_not_hide_it() {
        let world = World::new();
        let manager = Manager::default();
        run(&world, &manager);
        let began = SystemTime::now();
        let ports = HashMap::from([(world.servers[0].path.clone(), world.port)]);
        let found = lock(&manager.monitor).check(&world.servers, &ports, &manager.docker);
        assert!(found[0].process.is_some());
        play(&world, &manager, "crash");
        until(|| manager.needs_app().is_none());
        lock(&manager.servers).describe_all(&world.servers, found, began);
        assert!(manager.crash_report(&world.servers[0]).is_some());
        let status = world.first(&manager).status;
        assert!(matches!(status, Status::Stopped(Some(Reason::Closed(_)))));
    }

    #[test]
    fn a_crash_stays_when_the_user_presses_stop_after_it() {
        let world = World::new();
        let manager = Manager::default();
        run(&world, &manager);
        lock(&manager.servers).mark_as_stopping(&world.servers[0].path, None);
        play(&world, &manager, "crash");
        until(|| manager.needs_app().is_none());
        let status = world.first(&manager).status;
        assert!(matches!(status, Status::Stopped(Some(Reason::Closed(_)))));
        assert!(manager.crash_report(&world.servers[0]).is_some());
    }

    #[test]
    fn a_crash_is_a_failure_also_when_java_ends_well() {
        let world = World::new();
        let manager = Manager::default();
        for (command, is_failure) in [("stop", false), ("crash", true)] {
            run(&world, &manager);
            manager.send(&world.servers[0], command).unwrap();
            until(|| manager.needs_app().is_none());
            let status = world.first(&manager).status;
            let has_failed = matches!(status, Status::Stopped(Some(Reason::Closed(_))));
            assert_eq!(has_failed, is_failure, "{command}: {status:?}");
            assert_eq!(
                manager.crash_report(&world.servers[0]).is_some(),
                is_failure
            );
        }
        let report = manager.crash_report(&world.servers[0]).unwrap();
        assert_eq!(report.cause, CrashCause::Unknown { description: None });
        assert!(report.text.contains("Encountered an unexpected exception"));
        assert!(seconds_since_1970().abs_diff(report.closed) < 60);
        assert!(report.may_have_lost_changes);
        world.spawn(&manager, world.port);
        assert_eq!(manager.crash_report(&world.servers[0]), None);
        manager.close_children();
        until(|| manager.needs_app().is_none());
    }

    #[test]
    fn tells_who_uses_the_port_and_offers_another() {
        let world = World::new();
        let manager = Manager::default();
        let request = StartRequest::default();
        world.spawn(&manager, world.port);
        // Another test can take the offered port
        until(|| {
            let Some(StartProblem::PortInUse {
                port,
                server,
                control,
                free_port: Some(free_port),
            }) = world.problem(&manager, &request)
            else {
                panic!("the port is in use");
            };
            assert_eq!(port, world.port);
            assert_eq!(server.as_ref(), Some(&world.servers[0].path));
            assert_eq!(control, Control::Console);
            let request = StartRequest {
                port: Some(free_port),
                ..Default::default()
            };
            world.problem(&manager, &request).is_none()
        });

        // It starts in the other port, and the app looks for it there
        manager.close_children();
        until(|| !manager.needs_app().is_some());
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let other_port = other.local_addr().unwrap().port();
        world.spawn(&manager, other_port);
        let _answers = Answers::on(&other);
        until(|| world.first(&manager).status == Status::Running);
        assert_eq!(world.first(&manager).port, Some(other_port));

        // Now another program has the port
        assert!(matches!(
            world.problem(&manager, &StartRequest::default()),
            Some(StartProblem::PortInUse { server: None, .. })
        ));
        manager.close_children();
        until(|| !manager.needs_app().is_some());
    }

    #[test]
    fn an_invitation_has_the_place_where_the_server_is_now() {
        let mut world = World::new();
        let manager = Manager::default();
        let server = &world.servers[0];
        // Before any check, and after a change in the files that no check has seen
        assert_eq!(manager.invitation(server).port, Some(world.port));
        world.first(&manager);
        world.servers[0].port = Some(25599);
        let server = &world.servers[0];
        assert_eq!(manager.invitation(server).port, Some(25599));
        // Nobody asks the internet about a closed server
        let error = manager.check_from_outside(server).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);

        let text = format!("server-port={}\nserver-ip=127.0.0.1\n", world.port);
        fs::write(server.path.join("server.properties"), text).unwrap();
        world.spawn(&manager, world.port);
        assert_eq!(world.first(&manager).status, Status::Starting);
        let invitation = manager.invitation(server);
        assert_eq!(invitation.port, Some(world.port));
        assert_eq!(invitation.reach, Reach::OnlyHere);
        let error = manager.check_from_outside(server).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe, "it is starting");

        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        // Nobody can reach it, so there is nothing to ask
        let error = manager.check_from_outside(server).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn an_invitation_does_not_check_a_slow_server_again() {
        let world = World::new();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        drop(answers);
        for _ in 0..10 {
            manager.invitation(&world.servers[0]);
        }
        assert_eq!(world.first(&manager).status, Status::Running);
    }

    #[test]
    fn nobody_can_check_a_server_that_hides_from_the_list() {
        let world = World::new();
        let manager = Manager::default();
        let server = &world.servers[0];
        let text = format!("server-port={}\nenable-status=FALSE\n", world.port);
        fs::write(server.path.join("server.properties"), text).unwrap();
        world.spawn(&manager, world.port);
        until(|| world.first(&manager).status == Status::Running);
        // The result arrives without the internet
        let outside = manager.check_from_outside(server).unwrap();
        assert_eq!(outside.result, OutsideResult::Hidden);
        assert_eq!(outside.address, None);
    }

    #[test]
    fn a_container_on_this_computer_only_has_no_check() {
        let (_root, mut servers, docker, manager) = docker_world();
        servers[0].port = Some(25599);
        servers[0].listens = Listens::of(Some("127.0.0.1"));
        docker.answer("running\tUp 9 minutes (healthy)");
        assert_eq!(manager.check(&servers).remove(0).status, Status::Running);
        let invitation = manager.invitation(&servers[0]);
        assert_eq!(
            (invitation.port, invitation.reach),
            (Some(25599), Reach::OnlyHere)
        );
        let error = manager.check_from_outside(&servers[0]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);

        // The image writes this file from the Compose file
        servers[0].listens = Listens::Everywhere;
        manager.check(&servers);
        let data = servers[0].data.clone().unwrap();
        fs::write(data.join("server.properties"), "enable-status=false").unwrap();
        let outside = manager.check_from_outside(&servers[0]).unwrap();
        assert_eq!(outside.result, OutsideResult::Hidden);
    }

    #[test]
    fn checks_the_rest_before_a_start() {
        let world = World::new();
        let server = &world.servers[0];
        let options = launch::launch_options(server, None).unwrap();
        let stopped = Manager::default().check(&world.servers);
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let request = StartRequest {
            port: Some(port),
            ..Default::default()
        };
        let problem = |free_mb, request: &StartRequest| {
            find_problem(server, &world.servers, &stopped, &options, free_mb, request)
        };
        let needed_mb = options.memory.mb;
        assert_eq!(
            problem(1, &request),
            Some(StartProblem::LowMemory {
                needed_mb,
                free_mb: 1
            })
        );
        let anyway = StartRequest {
            allow_low_memory: true,
            ..request.clone()
        };
        assert_eq!(problem(1, &anyway), None);
        fs::write(server.path.join("eula.txt"), "eula=false").unwrap();
        assert_eq!(problem(needed_mb, &request), Some(StartProblem::NeedsEula));
    }

    #[test]
    fn stops_a_server_of_another_program_through_its_remote_console() {
        let world = World::new();
        let server = &world.servers[0];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let text = format!(
            "server-port={}\nenable-rcon=true\nrcon.port={port}\nrcon.password=secret\n",
            world.port
        );
        fs::write(server.path.join("server.properties"), text).unwrap();
        let mut java = fake_java(world.programs.path())
            .current_dir(&server.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let game = thread::spawn(move || {
            // The password is right the second time
            let mut commands = Vec::new();
            for answer in [-1_i32, 1] {
                let mut log_in = [0; 4 + 10 + 6];
                let mut stream = accept(&listener, &mut log_in);
                assert_eq!(log_in, *b"\x10\0\0\0\x01\0\0\0\x03\0\0\0secret\0\0");
                stream.write_all(b"\x0a\0\0\0").unwrap();
                stream.write_all(&answer.to_le_bytes()).unwrap();
                stream.write_all(b"\x02\0\0\0\0\0").unwrap();
                commands.clear();
                stream.read_to_end(&mut commands).unwrap();
            }
            commands
        });
        let manager = Manager::default();
        until(|| world.first(&manager).control == Control::Rcon);
        let error = manager.stop(server).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(!error.to_string().contains("secret"));
        assert_eq!(world.first(&manager).status, Status::Starting);

        manager.stop(server).unwrap();
        assert_eq!(world.first(&manager).status, Status::Stopping(None));
        assert_eq!(
            game.join().unwrap(),
            *b"\x0e\0\0\0\x01\0\0\0\x02\0\0\0stop\0\0"
        );
        java.stdin.take().unwrap().write_all(b"stop\n").unwrap();
        java.wait().unwrap();
        until(|| world.first(&manager).status == Status::Stopped(None));
    }

    #[test]
    fn gives_the_answer_of_a_command_on_its_own_when_the_server_has_rcon() {
        let world = World::new();
        let server = &world.servers[0];
        let address = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap();
        world.allow_rcon(address.port());
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let listener = TcpListener::bind(address).unwrap();
        let lines = || manager.console(server, 0, 0).unwrap().lines;
        until(|| lines().contains(&"ready".to_owned()));
        // The remote console opens at the end, so the first command goes the other way
        assert_eq!(manager.send(server, "early").unwrap(), None);
        until(|| lines().contains(&"]: command early".to_owned()));

        assert_eq!(manager.send(server, "open rcon").unwrap(), None);
        until(|| lines().contains(&"[Server thread/INFO]: RCON running on 1".to_owned()));
        world.first(&manager);
        let game = thread::spawn(move || {
            let mut stream = accept(&listener, &mut [0; 4 + 10 + 6]);
            stream
                .write_all(b"\x0a\0\0\0\x01\0\0\0\x02\0\0\0\0\0")
                .unwrap();
            let mut command = [0; 4 + 10 + 4];
            stream.read_exact(&mut command).unwrap();
            assert_eq!(command, *b"\x0e\0\0\0\x01\0\0\0\x02\0\0\0list\0\0");
            stream
                .write_all(b"\x17\0\0\0\x01\0\0\0\0\0\0\0\xc2\xa7anobody\x1b[0m\0\0")
                .unwrap();
        });
        let answer = manager.send(server, "list").unwrap();
        assert_eq!(answer.as_deref(), Some("nobody"));
        game.join().unwrap();
        assert!(!lines().iter().any(|line| line.contains("list")));

        // Now nobody listens there, and the command still arrives, only once
        assert_eq!(manager.send(server, "late").unwrap(), None);
        until(|| lines().contains(&"]: command late".to_owned()));
        let late = lines().into_iter().filter(|line| line.contains("late"));
        assert_eq!(late.count(), 2);
    }

    #[test]
    fn says_how_often_a_server_of_the_app_is_late() {
        const OPEN: &str = "[12:00:00] [Server thread/INFO]: Done (1.0s)! For help, type \"help\"";
        const DELAY: &str = "[12:00:00] [Server thread/WARN]: Can't keep up! Is the server \
                             overloaded? Running 2345ms or 46 ticks behind";
        let ago = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds));
        let world = World::new();
        let folder = &world.servers[0].path;
        let write = |manager: &Manager, line: &str, seconds| {
            let known = lock(&manager.servers);
            console::lock(&known.children[folder].log).push_at(line, ago(seconds).unwrap());
        };
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        assert_eq!(world.first(&manager).delays, None);
        write(&manager, OPEN, 100);
        write(&manager, DELAY, 30);
        let once = Delays {
            recent: 1,
            longest_ms: 2345,
            since_start: 1,
        };
        assert_eq!(world.first(&manager).delays, Some(once));

        // The user of a server of Spigot can turn the warning off, and then silence says nothing
        let settings = "settings:\n  allow-end: true\n  warn-on-overload: false\n";
        fs::write(folder.join("bukkit.yml"), settings).unwrap();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        write(&manager, OPEN, 100);
        assert_eq!(world.first(&manager).delays, None);
    }

    #[test]
    fn knows_whether_a_server_tells_its_delays() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        assert!(tells_delays(folder), "only some types have the file");
        let file = folder.join("bukkit.yml");
        let with = |value: &str| {
            fs::write(&file, format!("settings:\n  warn-on-overload: {value}\n")).unwrap();
            tells_delays(folder)
        };
        for value in ["true", "on", "yes", "true # not off"] {
            assert!(with(value), "{value}");
        }
        for value in ["false", "False", "off", "OFF", "no", "false # quiet"] {
            assert!(!with(value), "{value}");
        }
        fs::write(&file, "settings:\n  allow-end: false\n").unwrap();
        assert!(tells_delays(folder));
        // The app cannot read it, so it cannot know
        fs::write(&file, b"settings:\n  motd: \xff\n").unwrap();
        assert!(!tells_delays(folder));
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(!tells_delays(folder));
    }

    #[test]
    fn remembers_since_when_a_player_who_hides_the_name_is_in() {
        let world = World::new();
        let server = &world.servers[0];
        let address = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap();
        world.allow_rcon(address.port());
        let manager = Manager::default();
        // As a start does. Nobody is inside before it.
        world.first(&manager);
        world.spawn(&manager, world.port);
        let listener = TcpListener::bind(address).unwrap();
        lock(&manager.servers).children[&server.path]
            .talk()
            .run("open rcon")
            .unwrap();
        let lines = || manager.console(server, 0, 0).unwrap().lines;
        until(|| lines().contains(&"[Server thread/INFO]: RCON running on 1".to_owned()));
        // There is one player, and the answer does not say who
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        assert!(world.first(&manager).visits.is_empty());

        let game = thread::spawn(move || {
            let mut stream = accept(&listener, &mut [0; 4 + 10 + 6]);
            stream
                .write_all(b"\x0a\0\0\0\x01\0\0\0\x02\0\0\0\0\0")
                .unwrap();
            stream.read_exact(&mut [0; 4 + 10 + 10]).unwrap();
            let text = "There are 1 of a max of 5 players online: Ana";
            let length = u32::try_from(text.len() + 10).unwrap();
            stream.write_all(&length.to_le_bytes()).unwrap();
            stream.write_all(b"\x01\0\0\0\0\0\0\0").unwrap();
            stream.write_all(text.as_bytes()).unwrap();
            stream.write_all(b"\0\0").unwrap();
        });
        let players = manager.online_players(server).unwrap().unwrap();
        assert_eq!(players[0].name, "Ana");
        game.join().unwrap();
        let visits = world.first(&manager).visits;
        assert_eq!((visits.len(), visits[0].name.as_str()), (1, "Ana"));
        assert!(!visits[0].is_at_least);
        assert!(seconds_since_1970().abs_diff(visits[0].since) < 60);

        manager.kill(server).unwrap();
        until(|| world.first(&manager).visits.is_empty());
    }

    #[test]
    fn a_command_never_reaches_the_program_that_had_the_port_of_rcon() {
        let world = World::new();
        let server = &world.servers[0];
        let address = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap();
        world.allow_rcon(address.port());
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        // A copy of the server, outside the folder that the user chose, was also starting
        let copy = TcpListener::bind(address).unwrap();
        copy.set_nonblocking(true).unwrap();
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        assert_eq!(manager.send(server, "op Bob").unwrap(), None);
        let lines = || manager.console(server, 0, 0).unwrap().lines;
        until(|| lines().contains(&"]: command op Bob".to_owned()));
        assert!(copy.accept().is_err());

        // Or it had the port before
        assert!(free_rcon(server).is_none());
    }

    #[test]
    fn asks_before_a_start_when_a_hidden_process_can_be_the_server() {
        let world = World::new();
        let server = &world.servers[0];
        let options = launch::launch_options(server, None).unwrap();
        let hidden = ServerState {
            status: Status::Unknown(Reason::HiddenJava),
            port: None,
            control: Control::None,
            players: None,
            usage: None,
            delays: None,
            visits: Vec::new(),
            saving_is_off: false,
            error: None,
            work: None,
            result: None,
            will_start: false,
            recovered: None,
        };
        let states = [hidden.clone(), hidden];
        let problem = |request: &StartRequest| {
            find_problem(
                server,
                &world.servers,
                &states,
                &options,
                1_000_000,
                request,
            )
        };
        let request = StartRequest::default();
        assert_eq!(problem(&request), Some(StartProblem::MaybeRunning));
        // The process in the port can be this server, so another port is not a way out
        let request = StartRequest {
            allow_hidden_java: true,
            ..Default::default()
        };
        assert!(matches!(
            problem(&request),
            Some(StartProblem::PortInUse {
                server: None,
                free_port: None,
                ..
            })
        ));
    }

    #[cfg(windows)]
    #[test]
    fn does_not_start_a_world_that_another_process_has_open() {
        let world = World::new();
        let server = &world.servers[0];
        fs::create_dir(server.path.join("world")).unwrap();
        let lock = fs::File::create(server.path.join("world/session.lock")).unwrap();
        lock.lock().unwrap();
        let problem = Manager::default()
            .start(server, &world.servers, &StartRequest::default())
            .unwrap();
        // Without Java on this computer, that is the first problem
        assert!(matches!(
            problem,
            Some(StartProblem::AlreadyRunning | StartProblem::NoJava { .. })
        ));
        assert!(world_is_locked(&server.path));
        drop(lock);
        assert!(!world_is_locked(&server.path));
    }

    #[test]
    fn notices_that_another_program_closed_or_opened_the_server_again() {
        let world = World::new();
        let server = &world.servers[0];
        let checked = |status, process| Checked {
            status,
            process,
            port: process.map(|_| world.port),
            listens: None,
            hides_status: false,
            container: None,
            players: None,
            usage: None,
        };
        let mut known = Servers::default();
        let describe = |known: &mut Servers, status, process| {
            let found = checked(status, process);
            let now = SystemTime::now();
            known.describe(server, found, &HashMap::new(), now).status
        };
        let path = server.path.clone();
        for (status, process) in [
            // Closed, but another Java process hides its folder
            (Status::Unknown(Reason::HiddenJava), None),
            // A script opened it again before the app looked
            (Status::Starting, Some(8)),
        ] {
            known.mark_as_stopping(&path, Some(7));
            let before = describe(&mut known, Status::Running, Some(7));
            assert_eq!(before, Status::Stopping(None));
            assert_eq!(describe(&mut known, status.clone(), process), status);
            assert!(known.stopping.is_empty());
        }

        // An old failure does not come back after the server was open again
        let now = SystemTime::now();
        let run = Run {
            started: now,
            noticed: now,
            was_ready: true,
        };
        let lines = "lines".into();
        known.failures.insert(path, Failure { lines, run });
        let hidden = Status::Unknown(Reason::HiddenJava);
        assert_eq!(
            describe(&mut known, hidden, None),
            Status::Stopped(Some(Reason::Closed("lines".into())))
        );
        describe(&mut known, Status::Running, Some(9));
        let closed = describe(&mut known, Status::Stopped(None), None);
        assert_eq!(closed, Status::Stopped(None));
    }

    #[test]
    fn does_not_use_a_remote_console_that_two_open_servers_share() {
        let world = World::new();
        for server in &world.servers {
            let text = "enable-rcon=true\nrcon.password=secret\nrcon.port=25575";
            fs::write(server.path.join("server.properties"), text).unwrap();
        }
        let mut known = Servers::default();
        let mut control = |open: u32| {
            let found = Checked {
                status: Status::Running,
                process: Some(7),
                port: None,
                listens: None,
                hides_status: false,
                container: None,
                players: None,
                usage: None,
            };
            let consoles = HashMap::from([(25575, open)]);
            let now = SystemTime::now();
            known
                .describe(&world.servers[0], found, &consoles, now)
                .control
        };
        assert_eq!(control(1), Control::Rcon);
        assert_eq!(control(2), Control::None);
    }

    #[test]
    fn a_new_start_cancels_the_exit_of_the_app() {
        let manager = Manager::default();
        assert_eq!(manager.closing(), Closing::Cancelled);
        manager.close_children();
        lock(&manager.servers).can_start().unwrap();
        assert_eq!(manager.closing(), Closing::Cancelled);
        manager.close_children();
        assert_eq!(manager.closing(), Closing::Done);
        // The app is about to end, so a server would lose its console
        let world = World::new();
        let request = StartRequest::default();
        let start = manager.start(&world.servers[0], &world.servers, &request);
        assert!(start.is_err());
    }

    #[test]
    fn shows_the_console_and_sends_commands() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let text = |id, number| manager.console(server, id, number).unwrap();

        // Closed, with the file of the last time
        fs::create_dir(server.path.join("logs")).unwrap();
        fs::write(server.path.join("logs/latest.log"), "old line\n").unwrap();
        let old = text(0, 0);
        assert_eq!(old.lines, ["old line"]);

        world.spawn(&manager, world.port);
        until(|| text(old.id, old.next).lines.contains(&"ready".to_owned()));
        let before = text(0, 0);
        assert_ne!(before.id, old.id);
        assert_eq!(manager.send(server, "/say hola ñ").unwrap(), None);
        until(|| {
            let lines = text(before.id, before.next).lines;
            lines == ["> say hola ñ", "]: command say hola ñ"]
        });
        for wrong in ["", " / ", "say\nstop", "--help"] {
            assert!(manager.send(server, wrong).is_err());
        }

        // The console is still there after the server closes, which is not a failure
        manager.send(server, "stop").unwrap();
        until(|| world.first(&manager).status == Status::Stopped(None));
        assert!(text(before.id, 0).lines.contains(&"saved".to_owned()));
        assert!(manager.send(server, "list").is_err());
    }

    fn write_world(server: &Server, text: &str) {
        let world = server.path.join("world");
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), text).unwrap();
    }

    fn read_world(server: &Server) -> String {
        fs::read_to_string(server.path.join("world/level.dat")).unwrap()
    }

    #[test]
    fn backs_up_a_running_server_and_restores_it() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "first");
        let manager = Manager::default();
        let state = || world.first(&manager);
        world.spawn(&manager, world.port);

        // While it starts, it does not answer to commands
        assert_eq!(manager.back_up(server, false), Err(busy()));
        let answers = Answers::on(&world.listener);
        until(|| state().status == Status::Running);
        fs::write(server.path.join("hold"), "").unwrap();
        manager.back_up(server, false).unwrap();
        assert!(manager.back_up(server, false).is_err(), "one at a time");
        assert!(manager.stop(server).is_err(), "a stop writes in the world");
        // The backup goes on in another thread, which can take a moment to begin
        until(|| server.path.join("backups").join(MARKER_FILE).exists());
        fs::remove_file(server.path.join("hold")).unwrap();
        until(|| state().work.is_none());
        let result = state().result.unwrap();
        assert_eq!((result.kind, result.error), (WorkKind::Backup, None));
        assert!(!server.path.join("backups").join(MARKER_FILE).exists());
        manager.forget_result(server);
        assert_eq!(state().result, None);
        let commands: Vec<_> = manager.console(server, 0, 0).unwrap().lines;
        let commands = commands.iter().filter(|line| line.starts_with("> "));
        assert_eq!(
            commands.collect::<Vec<_>>(),
            ["> save-off", "> save-all flush", "> save-on"]
        );

        let backups = manager.backups(server).unwrap();
        let name = &backups[0].file_name;
        assert!(name.starts_with(MANUAL));
        assert!(manager.restore(server, name).is_err(), "it is running");
        drop(answers);
        manager.stop(server).unwrap();
        until(|| state().status == Status::Stopped(None));

        write_world(server, "second");
        assert!(manager.restore(server, "../other.zip").is_err());
        manager.restore(server, name).unwrap();
        let start = manager.start(server, &world.servers, &StartRequest::default());
        assert!(matches!(start, Ok(Some(StartProblem::Busy))) || state().work.is_none());
        until(|| state().result.is_some());
        assert_eq!(state().result.unwrap().error, None);
        assert_eq!(read_world(server), "first");

        // The world from before the restore is in a backup too
        let backups = manager.backups(server).unwrap();
        let before = backups
            .iter()
            .find(|backup| backup.file_name.starts_with(BEFORE_RESTORE))
            .unwrap();
        manager.restore(server, &before.file_name).unwrap();
        until(|| state().result.is_some());
        assert_eq!(state().result.unwrap().error, None);
        assert_eq!(read_world(server), "second");
        let count = manager.backups(server).unwrap().len();
        manager.delete_backup(server, &before.file_name).unwrap();
        assert_eq!(manager.backups(server).unwrap().len(), count - 1);
    }

    #[test]
    fn says_why_a_backup_failed_and_saves_before_the_app_closes() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        // There is no world yet
        manager.back_up(server, false).unwrap();
        until(|| world.first(&manager).result.is_some());
        let error = world.first(&manager).result.unwrap().error;
        assert!(matches!(error, Some(WorkError::Other(text)) if text.contains("level.dat")));

        write_world(server, "world");
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        manager.back_up(server, true).unwrap();
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
        let backups = manager.backups(server).unwrap();
        assert!(backups[0].file_name.starts_with(AUTOMATIC));
        let lines = manager.console(server, 0, 0).unwrap().lines;
        let position = |text: &str| lines.iter().position(|line| line == text);
        assert!(position("> save-on").unwrap() < position("> stop").unwrap());
    }

    #[test]
    fn a_shutdown_waits_for_the_backup_and_the_server_of_the_app() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let manager = Manager::default();
        assert!(!manager.is_ending(&mut manager.begin_shutdown()));
        manager.cancel_shutdown();
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        manager.back_up(server, false).unwrap();
        let mut shutdown = manager.begin_shutdown();
        assert!(manager.is_ending(&mut shutdown));
        until(|| !manager.is_ending(&mut shutdown));
        assert_eq!(manager.backups(server).unwrap().len(), 1);
        let lines = manager.console(server, 0, 0).unwrap().lines;
        let position = |text: &str| lines.iter().position(|line| line == text);
        assert!(position("> save-on").unwrap() < position("> stop").unwrap());

        // The user cancels the shutdown and starts the server again
        manager.cancel_shutdown();
        world.spawn(&manager, world.port);
        until(|| world.first(&manager).status == Status::Running);
        assert_eq!(manager.back_up(server, false), Ok(()));
        until(|| world.first(&manager).result.is_some());
        manager.stop(server).unwrap();
        until(|| manager.needs_app().is_none());
    }

    /// A server with Docker that runs, and its world.
    pub(super) fn docker_world() -> (tempfile::TempDir, Vec<Server>, FakeDocker, Manager) {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mc");
        let data = folder.join("data/world");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("level.dat"), "level").unwrap();
        let compose = "services: { mc: { image: itzg/minecraft-server, container_name: mc, \
                       volumes: ['./data:/data'] } }";
        fs::write(folder.join("compose.yaml"), compose).unwrap();
        let servers = scan(root.path()).unwrap();
        let docker = FakeDocker::new(&folder);
        docker.answer("running\tUp 1 minute (healthy)");
        fs::write(docker.0.path().join("started.txt"), "10:00").unwrap();
        let manager = Manager {
            docker: Docker::at(&docker.program()),
            ..Default::default()
        };
        assert_eq!(manager.check(&servers)[0].status, Status::Running);
        (root, servers, docker, manager)
    }

    #[test]
    fn a_shutdown_saves_a_container_after_its_backup_and_does_not_stop_it() {
        let (_root, servers, docker, manager) = docker_world();
        manager.back_up(&servers[0], false).unwrap();
        let mut shutdown = manager.begin_shutdown();
        until(|| !manager.is_ending(&mut shutdown));

        let calls = docker.calls().replace('"', "");
        let orders: Vec<_> = calls
            .lines()
            .filter_map(|line| line.trim().strip_prefix("exec mc rcon-cli "))
            .collect();
        // A save in the middle would change the world under the copy
        assert_eq!(
            orders,
            ["save-off", "save-all flush", "save-on", "save-all flush"]
        );
        assert!(!calls.contains("stop"));
    }

    #[test]
    fn a_copy_counts_without_an_answer_only_if_the_blocks_are_the_same() {
        let (_root, servers, docker, manager) = docker_world();
        let region = servers[0].data.as_ref().unwrap().join("world/region");
        fs::create_dir(&region).unwrap();
        fs::write(region.join("r.mca"), "blocks").unwrap();
        let back_up = || {
            manager.back_up(&servers[0], false).unwrap();
            until(|| {
                manager.needs_app();
                !manager.has_work()
            });
            let known = lock(&manager.servers);
            known.results[&servers[0].path].error.clone()
        };
        for (sign, count) in [("closes.txt", 0), ("hangs.txt", 1)] {
            let sign = docker.0.path().join(sign);
            fs::write(&sign, "").unwrap();
            assert!(matches!(back_up(), Some(WorkError::SavingIsOff(_))));
            assert_eq!(manager.backups(&servers[0]).unwrap().len(), count);
            fs::remove_file(sign).unwrap();
        }

        // With Docker closed, the container can go on without saving
        let marker = backups_folder(&servers[0]).join(MARKER_FILE);
        assert!(marker.exists());
        let closed = Status::Stopped(Some(Reason::DockerStopped));
        manager.repair_saving(&servers[0], &closed);
        assert!(marker.exists());
        manager.repair_saving(&servers[0], &Status::Stopped(None));
        assert!(!marker.exists());
    }

    #[test]
    fn an_order_that_never_arrived_leaves_nothing_to_repair() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        // The user has turned it on, but the server reads its file only when it starts
        let free = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap();
        world.allow_rcon(free.port());
        let talk = Talk::Rcon {
            rcon: Rcon::of(server).unwrap(),
            process: Some(std::process::id()),
        };
        let marker = server.path.join(MARKER_FILE);
        let start = Instant::now();
        let result = talk.while_saved(&marker, || panic!("nothing is saved"));
        assert!(matches!(result, Err(WorkError::CannotSave(_))));
        assert!(!marker.exists());
        // The one of an earlier backup stays, because that one did turn it off
        fs::write(&marker, "").unwrap();
        assert!(talk.while_saved(&marker, || Ok(())).is_err());
        assert!(marker.exists());
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "it does not insist"
        );
    }

    #[test]
    fn a_warning_does_not_stay_when_the_server_closes_during_the_repair() {
        let (_root, servers, docker, manager) = docker_world();
        let server = &servers[0];
        let marker = backups_folder(server).join(MARKER_FILE);
        files::replace(&marker, "").unwrap();
        let off = WorkError::SavingIsOff("no answer".into());
        lock(&manager.servers).remember(&server.path, WorkKind::Backup, Some(off));
        let error = "Error response from daemon: container mc is not running\n";
        fs::write(docker.0.path().join("error.txt"), error).unwrap();
        manager.repair_saving(server, &Status::Running);
        assert!(!marker.exists());
        assert!(lock(&manager.servers).results.is_empty());
    }

    #[test]
    fn warns_again_about_a_server_that_does_not_save_after_a_repair() {
        let (_root, servers, docker, manager) = docker_world();
        let server = &servers[0];
        let marker = backups_folder(server).join(MARKER_FILE);
        fs::create_dir(backups_folder(server)).unwrap();
        let hangs = docker.0.path().join("hangs.txt");
        let repair = || {
            fs::write(&marker, "").unwrap();
            manager.repair_saving(server, &Status::Running);
            let mut known = lock(&manager.servers);
            known.results.remove(&server.path).is_some()
        };
        fs::write(&hangs, "").unwrap();
        assert!(repair());
        assert!(!repair(), "once is enough");
        fs::remove_file(&hangs).unwrap();
        assert!(!repair());
        fs::write(&hangs, "").unwrap();
        assert!(repair(), "it is another problem");
    }

    #[test]
    fn still_knows_that_a_server_does_not_save_after_the_user_has_read_it() {
        let (_root, servers, docker, manager) = docker_world();
        let server = &servers[0];
        let is_off = || manager.check(&servers)[0].saving_is_off;
        let end = || {
            until(|| {
                manager.needs_app();
                !manager.has_work()
            });
        };
        let hangs = docker.0.path().join("hangs.txt");
        fs::write(&hangs, "").unwrap();
        manager.back_up(server, false).unwrap();
        // During a backup, the app has turned it off for a moment
        assert!(!is_off());
        end();
        assert!(is_off());
        manager.forget_result(server);
        assert!(is_off());
        manager.repair_saving(server, &Status::Running);
        manager.forget_result(server);
        assert!(is_off(), "the repair did not work");

        fs::remove_file(&hangs).unwrap();
        manager.repair_saving(server, &Status::Running);
        assert!(!is_off());
        manager.back_up(server, false).unwrap();
        end();
        assert!(!is_off(), "a good one");
    }

    #[test]
    fn a_new_start_saves_by_itself_also_after_a_backup_that_failed() {
        let world = World::new();
        let server = &world.servers[0];
        assert!(!saving_is_off(server, Some(1000)));
        let marker = backups_folder(server).join(MARKER_FILE);
        files::replace(&marker, "").unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(1000);
        let file = fs::File::options().write(true).open(&marker).unwrap();
        file.set_modified(time).unwrap();
        assert!(saving_is_off(server, Some(900)));
        assert!(!saving_is_off(server, Some(1100)));
        // Nobody knows when a container started
        assert!(saving_is_off(server, None));
    }

    #[test]
    fn notices_that_somebody_turned_off_the_saves_in_the_console() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        assert!(!world.first(&manager).saving_is_off);
        // The order of the user, which the app does not control
        let talk = lock(&manager.servers).children[&server.path].talk();
        talk.run("save-off").unwrap();
        until(|| world.first(&manager).saving_is_off);
        assert_eq!(world.first(&manager).result, None);
        // A backup turns them on again at its end
        manager.back_up(server, false).unwrap();
        assert!(!world.first(&manager).saving_is_off);
        until(|| world.first(&manager).result.is_some());
        assert!(!world.first(&manager).saving_is_off);
    }

    #[test]
    fn a_marker_of_an_earlier_start_does_not_warn_without_a_way_to_talk() {
        let world = World::new();
        let server = &world.servers[0];
        let mut java = fake_java(world.programs.path())
            .current_dir(&server.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let _answers = Answers::on(&world.listener);
        let manager = Manager::default();
        until(|| world.first(&manager).status == Status::Running);
        assert_eq!(world.first(&manager).control, Control::None);
        let marker = backups_folder(server).join(MARKER_FILE);
        files::replace(&marker, "").unwrap();
        // The app could not turn them on again in this start
        manager.repair_saving(server, &Status::Running);
        let state = world.first(&manager);
        assert!(state.saving_is_off && marker.exists());
        assert!(state.result.is_some_and(|result| result.error.is_some()));

        // It is from before this start
        let file = fs::File::options().write(true).open(&marker).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(1000))
            .unwrap();
        drop(file);
        manager.repair_saving(server, &Status::Running);
        assert!(!marker.exists());
        assert_eq!(world.first(&manager).result, None);
        java.kill().unwrap();
        java.wait().unwrap();
    }

    #[test]
    fn counts_the_minutes_of_a_server_that_does_not_tell_its_players() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let settings = LaunchChanges {
            backups: Some(BackupSettings {
                every_minutes: Some(30),
                keep: 2,
            }),
            ..Default::default()
        };
        launch::save_settings(&server.path, &settings).unwrap();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let minutes = || Minutes::of(server).read();
        let answers = Answers::with(&world.listener, r#"{"version":{"name":"1.21"}}"#);
        until(|| world.first(&manager).status == Status::Running);
        assert_eq!(world.first(&manager).players, None);
        manager.back_up_on_time();
        assert_eq!(minutes(), 1);
        drop(answers);

        let _answers = Answers::with(&world.listener, r#"{"players":{"online":0,"max":5}}"#);
        until(|| world.first(&manager).players.is_some());
        manager.back_up_on_time();
        assert_eq!(minutes(), 1, "nobody is inside");
    }

    #[test]
    fn the_automatic_backup_of_a_very_old_server_waits_until_it_closes() {
        let world = World::new();
        let server = Server {
            minecraft_version: Some("1.4.7".into()),
            ..world.servers[0].clone()
        };
        write_world(&server, "world");
        let settings = LaunchChanges {
            backups: Some(BackupSettings {
                every_minutes: Some(30),
                keep: 2,
            }),
            ..Default::default()
        };
        launch::save_settings(&server.path, &settings).unwrap();
        let manager = Manager::default();
        let minutes = Minutes::of(&server);
        minutes.write(29).unwrap();
        let status = || {
            let state = manager.check(std::slice::from_ref(&server)).remove(0);
            (state.status, state.result)
        };
        status();
        manager.back_up_on_time();
        assert!(!manager.has_work(), "it is not its time yet");

        world.spawn(&manager, world.port);
        let answers = Answers::of_1_4(&world.listener);
        until(|| status().0 == Status::Running);
        for _ in 0..3 {
            manager.back_up_on_time();
        }
        assert_eq!((minutes.read(), manager.has_work()), (30, false));
        assert_eq!(status().1, None, "nothing has failed");
        drop(answers);
        // The user closes the app, which waits for the server and for its backup
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
        assert_eq!(manager.backups(&server).unwrap().len(), 1);
        assert_eq!(minutes.read(), 0);

        // The app was not open when the server closed
        minutes.write(30).unwrap();
        let manager = Manager::default();
        let end = |manager: &Manager| {
            until(|| {
                manager.needs_app();
                !manager.has_work()
            });
        };
        manager.check(std::slice::from_ref(&server));
        manager.back_up_on_time();
        end(&manager);
        assert_eq!(manager.backups(&server).unwrap().len(), 2);
        manager.back_up_on_time();
        assert!(!manager.has_work(), "nobody has played since then");

        // After a failure, it does not try again at once, nor forgets it
        minutes.write(30).unwrap();
        fs::remove_file(server.path.join("world/level.dat")).unwrap();
        let manager = Manager::default();
        manager.check(std::slice::from_ref(&server));
        manager.back_up_on_time();
        end(&manager);
        assert!(
            manager.check(std::slice::from_ref(&server))[0]
                .result
                .is_some()
        );
        assert_eq!(minutes.read(), 30);
        manager.back_up_on_time();
        assert!(!manager.has_work());
    }

    #[test]
    fn a_shutdown_waits_for_a_container_that_stops() {
        let (_root, servers, docker, manager) = docker_world();
        let hold = docker.0.path().join("hold.txt");
        fs::write(&hold, "").unwrap();
        manager.stop(&servers[0]).unwrap();
        until(|| docker.calls().contains("--timeout"));
        let mut shutdown = manager.begin_shutdown();
        for _ in 0..5 {
            assert!(manager.is_ending(&mut shutdown));
            thread::sleep(Duration::from_millis(20));
        }
        fs::remove_file(hold).unwrap();
        until(|| !manager.is_ending(&mut shutdown));
        assert!(lock(&manager.servers).jobs.is_empty());
    }

    #[test]
    fn a_shutdown_waits_for_a_server_of_another_program_that_stops() {
        let world = World::new();
        let path = &world.servers[0].path;
        let mut java = fake_java(world.programs.path())
            .current_dir(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let manager = Manager::default();
        lock(&manager.servers).mark_as_stopping(path, Some(java.id()));
        let mut shutdown = manager.begin_shutdown();
        assert!(manager.is_ending(&mut shutdown));
        java.stdin.take().unwrap().write_all(b"stop\n").unwrap();
        java.wait().unwrap();
        // Nobody looks at the servers now, and the app notices it anyway
        until(|| !manager.is_ending(&mut shutdown));
    }

    #[test]
    fn nothing_new_begins_while_the_computer_shuts_down() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        manager.check(&world.servers);
        let mut shutdown = manager.begin_shutdown();
        assert!(!manager.is_ending(&mut shutdown));
        let start = lock(&manager.servers).can_start();
        assert_eq!(start.unwrap_err().to_string(), "code:shuttingDown");
        let work = || manager.run_work(server, WorkKind::Backup, |_| Ok(()));
        assert!(work().is_err());

        manager.cancel_shutdown();
        lock(&manager.servers).can_start().unwrap();
        assert_eq!(work(), Ok(()));
    }

    /// A work that goes on until the answer is dropped.
    pub(super) fn keep_busy(
        manager: &Manager,
        server: &Server,
        kind: WorkKind,
    ) -> std::sync::mpsc::Sender<()> {
        let (hold, wait) = std::sync::mpsc::channel::<()>();
        let work = move |_: SharedProgress| {
            let _ = wait.recv();
            Ok(())
        };
        manager.run_work(server, kind, work).unwrap();
        hold
    }

    #[test]
    fn knows_the_commands_that_write_the_world() {
        for (command, order) in [
            ("stop", Order::Stop),
            ("minecraft:stop", Order::Stop),
            ("STOP", Order::Stop),
            ("restart", Order::Save),
            ("save-all flush", Order::Save),
            ("minecraft:save-on", Order::Save),
            ("execute as @a run save-off", Order::Save),
            (
                "minecraft:execute as @a run minecraft:save-all",
                Order::Save,
            ),
            ("execute run execute run stop", Order::Save),
            ("say stop", Order::Other),
            ("say we run save-all", Order::Other),
            ("list", Order::Other),
        ] {
            assert_eq!(Order::of(command), order, "{command}");
        }
    }

    #[test]
    fn the_user_cannot_write_the_world_during_a_backup() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let hold = keep_busy(&manager, server, WorkKind::Backup);
        for command in ["save-on", "/save-all", "minecraft:save-all flush", "stop"] {
            let error = manager.send(server, command).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::ResourceBusy, "{command}");
        }
        assert_eq!(manager.send(server, "say save-all").unwrap(), None);
        drop(hold);
        until(|| {
            manager.needs_app();
            !manager.has_work()
        });
        assert_eq!(manager.send(server, "save-all").unwrap(), None);
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn a_backup_is_not_good_if_somebody_turns_saving_on_in_the_middle() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        let hold = server.path.join("hold");
        fs::write(&hold, "").unwrap();
        manager.back_up(server, false).unwrap();
        let lines = || manager.console(server, 0, 0).unwrap().lines;
        until(|| lines().contains(&"> save-all flush".to_owned()));
        // A player writes it in the game, and the game runs it right after the save of the app
        let talk = manager.talk(server).unwrap();
        talk.run("save-on").unwrap();
        fs::remove_file(hold).unwrap();
        until(|| world.first(&manager).result.is_some());
        let result = world.first(&manager).result.unwrap();
        assert_eq!(result.error, Some(WorkError::WorldChanged));
        assert_eq!(manager.backups(server).unwrap(), []);
        let left = fs::read_dir(server.path.join("backups")).unwrap();
        assert_eq!(left.count(), 0, "neither the copy nor the marker");
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn a_backup_of_a_closed_server_is_not_good_if_it_opens_in_the_middle() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let folder = server.path.join("backups");
        let copy = |progress: &mut dyn FnMut(Progress)| {
            draft_of_closed(None, &server.path, "world", &folder, "a.zip", progress)
        };
        assert!(copy(&mut |_| {}).is_ok());
        // The game writes this file when it opens the world
        let open = |_| fs::write(server.path.join("world/session.lock"), "x").unwrap();
        let mut open = Some(open);
        let result = copy(&mut |now| {
            if now.stage == Stage::Checking
                && let Some(open) = open.take()
            {
                open(());
            }
        });
        assert_eq!(result.unwrap_err(), WorkError::WorldChanged);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn a_restore_saves_first_a_world_that_a_power_cut_has_damaged() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "backup");
        let manager = Manager::default();
        let finish = || {
            until(|| world.first(&manager).result.is_some());
            world.first(&manager).result.unwrap().error
        };
        manager.back_up(server, false).unwrap();
        assert_eq!(finish(), None);
        let backup = manager.backups(server).unwrap().remove(0);
        // The game was changing the file of the level
        fs::remove_file(server.path.join("world/level.dat")).unwrap();
        fs::create_dir(server.path.join("world/region")).unwrap();
        let blocks = server.path.join("world/region/r.0.0.mca");
        fs::write(&blocks, "the only copy").unwrap();
        manager.restore(server, &backup.file_name).unwrap();
        assert_eq!(finish(), None);
        assert!(!blocks.exists());
        let backups = manager.backups(server).unwrap();
        let before = backups
            .iter()
            .find(|one| one.file_name.starts_with(BEFORE_RESTORE))
            .expect("the damaged world is in a backup");
        let bytes = fs::read(&before.path).unwrap();
        let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        let mut entry = archive.by_name("world/region/r.0.0.mca").unwrap();
        entry.read_to_string(&mut text).unwrap();
        assert_eq!(text, "the only copy");
    }

    #[test]
    fn a_backup_is_not_good_if_the_server_uses_another_world() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "played");
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        // The user wants another world the next time that the server starts
        fs::create_dir(server.path.join("other")).unwrap();
        fs::write(server.path.join("other/level.dat"), "old").unwrap();
        let text = format!("server-port={}\nlevel-name=other\n", world.port);
        fs::write(server.path.join("server.properties"), text).unwrap();
        manager.back_up(server, false).unwrap();
        until(|| world.first(&manager).result.is_some());
        let error = world.first(&manager).result.unwrap().error;
        let other = WorkError::CannotSave("code:otherWorld".into());
        assert_eq!(error, Some(other));
        assert_eq!(manager.backups(server).unwrap(), []);
        manager.close_children();
        until(|| manager.closing() != Closing::Waiting);
    }

    #[test]
    fn a_connection_that_fails_does_not_prove_that_the_server_has_closed() {
        let world = World::new();
        let free = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap();
        world.allow_rcon(free.port());
        let marker = world.servers[0].path.join(MARKER_FILE);
        let turn_on = |process| {
            fs::write(&marker, "").unwrap();
            let rcon = Rcon::of(&world.servers[0]).unwrap();
            let result = Talk::Rcon { rcon, process }.repair_saving(&marker);
            (result, marker.exists())
        };
        let (result, is_marked) = turn_on(Some(std::process::id()));
        assert!(matches!(result, Err(WorkError::SavingIsOff(_))) && is_marked);
        let (result, is_marked) = turn_on(None);
        assert!(matches!(result, Err(WorkError::CannotSave(_))) && !is_marked);
    }

    #[test]
    fn a_restore_stops_if_somebody_opens_the_world_in_the_middle() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "backup");
        // A busy computer needs time to let the other program write while the app copies this
        fs::write(server.path.join("world/large.dat"), vec![7; 32 << 20]).unwrap();
        let manager = Manager::default();
        manager.back_up(server, false).unwrap();
        until(|| world.first(&manager).result.is_some());
        let backups = manager.backups(server).unwrap();
        write_world(server, "current");
        let is_done = std::sync::atomic::AtomicBool::new(false);
        let (began, has_begun) = std::sync::mpsc::channel();
        thread::scope(|scope| {
            let is_done = &is_done;
            scope.spawn(move || {
                let mut size = 0;
                while !is_done.load(std::sync::atomic::Ordering::SeqCst) {
                    size += 1;
                    let _ = fs::write(server.path.join("world/session.lock"), vec![0; size]);
                    let _ = began.send(());
                }
            });
            has_begun.recv().unwrap();
            manager.restore(server, &backups[0].file_name).unwrap();
            until(|| world.first(&manager).result.is_some());
            is_done.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let error = world.first(&manager).result.unwrap().error;
        assert_eq!(error, Some(WorkError::WorldChanged));
        assert_eq!(read_world(server), "current");
        assert_eq!(manager.backups(server).unwrap(), backups);

        // The program can be open without having touched the world yet
        let docker = Docker::default();
        let users = &world.servers[..1];
        assert_eq!(states_of(users, &docker), [Status::Stopped(None)]);
        world.spawn(&manager, world.port);
        until(|| states_of(users, &docker) == [Status::Starting]);
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn a_stop_through_the_remote_console_and_a_backup_take_turns() {
        let world = World::new();
        let server = &world.servers[0];
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        world.allow_rcon(door.local_addr().unwrap().port());
        let manager = Manager::default();
        let open = Open {
            process: Some(1),
            container: None,
            control: Control::Rcon,
            has_rcon: true,
        };
        lock(&manager.servers)
            .open
            .insert(server.path.clone(), open);
        thread::scope(|scope| {
            let stopping = scope.spawn(|| manager.stop(server));
            // The app is still logging in, and the server saves when the order arrives
            let mut stream = accept(&door, &mut [0; 4 + 10 + 6]);
            let backup = manager.run_work(server, WorkKind::Backup, |_| Ok(()));
            assert_eq!(backup, Err(busy()));
            // The password is wrong, so the server goes on
            stream
                .write_all(b"\x0a\0\0\0\xff\xff\xff\xff\x02\0\0\0\0\0")
                .unwrap();
            assert!(stopping.join().unwrap().is_err());
        });
        let backup = manager.run_work(server, WorkKind::Backup, |_| Ok(()));
        assert_eq!(backup, Ok(()));
    }

    #[test]
    fn a_repair_does_not_touch_the_server_during_a_backup() {
        let world = World::new();
        let server = &world.servers[0];
        let marker = server.path.join("backups").join(MARKER_FILE);
        fs::create_dir(server.path.join("backups")).unwrap();
        fs::write(&marker, "").unwrap();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let off = WorkError::SavingIsOff("no answer".into());
        lock(&manager.servers).remember(&server.path, WorkKind::Backup, Some(off));
        let hold = keep_busy(&manager, server, WorkKind::AutomaticBackup);
        manager.repair_saving(server, &Status::Running);
        assert!(marker.exists());
        let lines = manager.console(server, 0, 0).unwrap().lines;
        assert!(!lines.contains(&"> save-on".to_owned()));
        drop(hold);
        until(|| {
            manager.needs_app();
            !manager.has_work()
        });
        lock(&manager.servers).results.clear();

        let off = WorkError::SavingIsOff("no answer".into());
        lock(&manager.servers).remember(&server.path, WorkKind::Backup, Some(off));
        manager.repair_saving(server, &Status::Running);
        assert!(!marker.exists());
        assert!(
            lock(&manager.servers).results.is_empty(),
            "the warning is old"
        );
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn an_automatic_backup_does_not_hide_what_failed() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let failed = |kind| {
            let error = Some(WorkError::DiskFull);
            lock(&manager.servers).remember(&server.path, kind, error);
        };
        let work = |kind| {
            manager.run_work(server, kind, |_| Ok(())).unwrap();
            until(|| {
                manager.needs_app();
                !manager.has_work()
            });
            let known = lock(&manager.servers);
            let result = &known.results[&server.path];
            (result.kind, result.error.is_some())
        };
        failed(WorkKind::Restore);
        failed(WorkKind::AutomaticBackup);
        assert_eq!(work(WorkKind::AutomaticBackup), (WorkKind::Restore, true));
        // The user has pressed a button, so they have seen it
        assert_eq!(work(WorkKind::Backup), (WorkKind::Backup, false));
        let automatic = (WorkKind::AutomaticBackup, false);
        assert_eq!(work(WorkKind::AutomaticBackup), automatic);
    }

    #[test]
    fn the_app_does_not_end_during_a_backup_and_other_servers_go_on() {
        let world = World::new();
        let manager = Manager::default();
        let now = Instant::now();
        let hold = keep_busy(&manager, &world.servers[0], WorkKind::Backup);
        assert_eq!(manager.close_if_empty(now, || true), Closing::Waiting);
        let other = keep_busy(&manager, &world.servers[1], WorkKind::Backup);
        drop((hold, other));
        until(|| manager.close_if_empty(now, || true) == Closing::Done);
        assert!(manager.back_up(&world.servers[0], false).is_err());
    }

    #[test]
    fn an_update_waits_for_the_servers_and_nothing_begins_after_it() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let hold = keep_busy(&manager, server, WorkKind::Backup);
        assert!(!manager.close_for_update());
        drop(hold);
        until(|| manager.close_for_update());
        assert!(manager.back_up(server, false).is_err());
        let start = manager.start(server, &world.servers, &StartRequest::default());
        assert!(start.is_err());
        // The user presses the button again, or closes the window
        assert!(!manager.close_for_update());
        manager.close_children();
        assert!(manager.can_still_update());
        let start = manager.start(server, &world.servers, &StartRequest::default());
        assert!(start.is_err());
        // The computer shuts down before the installer opens
        manager.begin_shutdown();
        assert!(!manager.can_still_update());
        manager.cancel_shutdown();

        manager.cancel_update();
        assert!(!manager.can_still_update());
        world.spawn(&manager, world.port);
        assert!(!manager.close_for_update());
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn creates_one_server_at_a_time_and_the_app_waits_for_it() {
        let manager = Manager::default();
        let done = |_: &AtomicBool| Ok(PathBuf::from("done"));
        manager
            .run_creation(|cancel| {
                assert!(manager.is_creating());
                assert_eq!(manager.run_creation(done), Err(CreateError::Busy));
                assert!(manager.has_work());
                assert!(!manager.close_for_update());
                let close = manager.close_if_empty(Instant::now(), || true);
                assert_eq!(close, Closing::Waiting);

                assert!(!cancel.load(Ordering::SeqCst));
                manager.cancel_creation();
                assert!(cancel.load(Ordering::SeqCst));
                Ok(PathBuf::new())
            })
            .unwrap();
        assert!(!manager.is_creating());
        // The cancel was for the other one
        let next = manager.run_creation(|cancel| {
            assert!(!cancel.load(Ordering::SeqCst));
            Err(CreateError::DiskFull)
        });
        assert_eq!(next, Err(CreateError::DiskFull));

        // The user closes the app
        let last = manager.run_creation(|cancel| {
            manager.close_children();
            assert_eq!(manager.closing(), Closing::Waiting);
            assert!(cancel.load(Ordering::SeqCst));
            Err(CreateError::Cancelled)
        });
        assert_eq!(last, Err(CreateError::Cancelled));
        assert_eq!(manager.closing(), Closing::Done);
        assert_eq!(
            manager.run_creation(done),
            Err(CreateError::Other("code:closing".into()))
        );
    }

    #[test]
    fn a_new_server_goes_on_until_the_app_ends() {
        const LONG: Duration = Duration::from_secs(20);
        let manager = Manager::default();
        // `needs` is the time between the cancel and the end
        let create = |needs: Duration| {
            manager.run_creation(|cancel| {
                until(|| cancel.load(Ordering::SeqCst));
                thread::sleep(needs);
                Err(CreateError::Cancelled)
            })
        };
        thread::scope(|scope| {
            scope.spawn(|| create(Duration::from_millis(200)));
            until(|| manager.is_creating());
            // The user can still change their mind about the shutdown
            assert!(!manager.is_ending(&mut manager.begin_shutdown()));
            assert!(manager.is_creating());
            manager.cancel_shutdown();

            let start = Instant::now();
            manager.end_creation(LONG);
            assert!(!manager.is_creating());
            assert!(start.elapsed() < LONG);

            // A dead connection takes longer than Windows waits
            scope.spawn(|| create(Duration::from_secs(1)));
            until(|| manager.is_creating());
            manager.end_creation(Duration::from_millis(100));
            assert!(manager.is_creating());
        });
        let start = Instant::now();
        manager.end_creation(LONG);
        assert!(start.elapsed() < Duration::from_secs(1), "there is none");
    }

    #[test]
    fn a_new_server_does_not_begin_while_the_computer_shuts_down() {
        let manager = Manager::default();
        manager.begin_shutdown();
        let result = manager.run_creation(|_| panic!("it has begun"));
        assert_eq!(result, Err(CreateError::Other("code:shuttingDown".into())));
        manager.cancel_shutdown();
        assert!(!manager.is_creating());
        assert!(manager.run_creation(|_| Ok(PathBuf::new())).is_ok());
    }

    #[test]
    fn the_app_does_not_end_before_somebody_reads_why_docker_failed() {
        let (_root, servers, docker, manager) = docker_world();
        docker.answer("exited\tExited (0)");
        fs::write(docker.0.path().join("error.txt"), "port in use\n").unwrap();
        let closed_at = Instant::now();
        let request = StartRequest::default();
        assert_eq!(
            manager.start(&servers[0], &servers, &request).unwrap(),
            None
        );
        until(|| manager.has_failed_order_since(closed_at));
        assert!(!manager.has_work());
        let close = |closed_at| manager.close_if_empty(closed_at, || true);
        assert_eq!(close(closed_at), Closing::Failed);
        // The window opened and closed again, so the user has seen it
        assert_eq!(close(Instant::now()), Closing::Done);
    }

    #[test]
    fn the_app_does_not_end_before_somebody_reads_what_failed() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let fail = |kind| {
            let work = |_: SharedProgress| Err(WorkError::DiskFull);
            manager.run_work(server, kind, work).unwrap();
        };
        let closed = || {
            let mut answer = Closing::Waiting;
            until(|| {
                answer = manager.closing();
                answer != Closing::Waiting
            });
            answer
        };
        for (kind, is_order) in [(WorkKind::Backup, true), (WorkKind::AutomaticBackup, false)] {
            let closed_at = Instant::now();
            fail(kind);
            until(|| manager.close_if_empty(closed_at, || true) == Closing::Failed);
            // What nobody asked for does not open the window while the app goes on
            assert_eq!(manager.has_failed_order_since(closed_at), is_order);
            // The user closes the app during the backup
            fail(kind);
            manager.close_children();
            assert_eq!(closed(), Closing::Failed);
            assert_eq!(manager.closing(), Closing::Cancelled);
        }

        let closed_at = Instant::now();
        world.spawn(&manager, world.port);
        manager.kill(server).unwrap();
        until(|| manager.close_if_empty(closed_at, || true) == Closing::Failed);
        manager.close_children();
        assert_eq!(closed(), Closing::Done, "the user has seen all of it");
    }

    #[test]
    fn the_app_does_not_end_while_the_computer_waits_for_another_server() {
        let manager = Manager::default();
        let _shutdown = manager.begin_shutdown();
        let now = Instant::now();
        assert_eq!(manager.close_if_empty(now, || true), Closing::Waiting);
        manager.close_children();
        assert_eq!(manager.closing(), Closing::Waiting);
        manager.cancel_shutdown();
        assert_eq!(manager.closing(), Closing::Done);
    }

    #[test]
    fn a_container_that_docker_still_creates_has_its_port() {
        let (_root, mut servers, docker, manager) = docker_world();
        servers[0].port = Some(25599);
        docker.answer("");
        let hold = docker.0.path().join("hold.txt");
        fs::write(&hold, "").unwrap();
        let request = StartRequest::default();
        manager.start(&servers[0], &servers, &request).unwrap();
        let state = manager.check(&servers).remove(0);
        assert_eq!((state.status, state.port), (Status::Starting, Some(25599)));
        fs::remove_file(hold).unwrap();
        until(|| {
            manager.needs_app();
            !manager.has_work()
        });
    }

    #[test]
    fn forgets_the_open_servers_of_another_folder() {
        let (_root, servers, _docker, manager) = docker_world();
        let backups = BackupSettings {
            every_minutes: Some(30),
            keep: 2,
        };
        let settings = LaunchChanges {
            backups: Some(backups),
            ..Default::default()
        };
        launch::save_settings(&servers[0].path, &settings).unwrap();
        assert_eq!(manager.needs_app(), Some(NeedsApp::Backups));
        manager.check(&[]);
        assert_eq!(manager.needs_app(), None);
    }

    #[test]
    fn a_save_and_a_backup_take_turns() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let manager = Manager::default();
        assert!(manager.save_world(server).is_err(), "it is stopped");
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        let hold = server.path.join("hold");
        fs::write(&hold, "").unwrap();
        thread::scope(|scope| {
            let saving = scope.spawn(|| manager.save_world(server));
            until(|| lock(&manager.servers).is_saving(&server.path));
            assert!(manager.back_up(server, false).is_err(), "it is saving");
            assert!(manager.save_world(server).is_err(), "it is saving");
            fs::remove_file(&hold).unwrap();
            assert_eq!(saving.join().unwrap(), Ok(()));
        });
        fs::write(&hold, "").unwrap();
        manager.back_up(server, false).unwrap();
        assert!(manager.save_world(server).is_err(), "a backup goes on");
        fs::remove_file(&hold).unwrap();
        until(|| world.first(&manager).result.is_some());
        assert_eq!(world.first(&manager).result.unwrap().error, None);
    }

    #[test]
    fn a_save_does_not_wait_for_a_server_that_has_died() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        fs::write(server.path.join("hold"), "").unwrap();
        thread::scope(|scope| {
            let saving = scope.spawn(|| manager.save_world(server));
            until(|| lock(&manager.servers).is_saving(&server.path));
            let mut known = lock(&manager.servers);
            known
                .children
                .get_mut(&server.path)
                .unwrap()
                .process
                .kill()
                .unwrap();
            drop(known);
            until(|| manager.needs_app().is_none());
            let error = saving.join().unwrap();
            assert!(matches!(error, Err(WorkError::CannotSave(_))));
        });
        drop(answers);
        until(|| matches!(world.first(&manager).status, Status::Stopped(_)));
        assert_eq!(manager.back_up(server, false), Ok(()));
        until(|| world.first(&manager).result.is_some());
    }

    #[test]
    fn a_backup_needs_a_game_that_says_when_the_blocks_are_written() {
        for (answer, is_good) in [
            ("Saved the game", true),
            // 1.12.2, and the ones from 1.6.4 without its text
            ("Flushing completed|Saved the world", true),
            ("commands.save.flushEnd|Saved the world", true),
            // 1.4.7 and 1.2.5
            ("Saved the world", false),
            ("Save complete.", false),
        ] {
            let world = World::new();
            let server = &world.servers[0];
            let manager = Manager::default();
            world.spawn(&manager, world.port);
            fs::write(server.path.join("answer"), answer).unwrap();
            let talk = lock(&manager.servers).children[&server.path].talk();
            let marker = server.path.join(MARKER_FILE);
            let mut has_copied = false;
            let result = talk.while_saved(&marker, || {
                has_copied = true;
                Ok(())
            });
            let late = WorkError::CannotSave("code:savesLate".into());
            assert_eq!(result.err(), (!is_good).then_some(late), "{answer}");
            assert_eq!(has_copied, is_good, "{answer}");
            assert!(!marker.exists(), "the server saves by itself again");
        }
    }

    #[test]
    fn a_backup_does_not_take_the_answer_of_a_save_that_the_user_wrote() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let talk = lock(&manager.servers).children[&server.path].talk();
        talk.run("save-all flush").unwrap();
        let mut saves = 0;
        let marker = server.path.join(MARKER_FILE);
        talk.while_saved(&marker, || {
            let lines = manager.console(server, 0, 0).unwrap().lines;
            saves = lines
                .iter()
                .filter(|line| line.ends_with("INFO]: Saved the game"))
                .count();
            Ok(())
        })
        .unwrap();
        assert_eq!(saves, 2, "both saves have ended before the copy");
    }

    #[test]
    fn a_backup_is_not_good_if_the_server_closes_in_the_middle() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        let talk = manager.talk(server).unwrap();
        let folder = server.path.join("backups");
        let marker = folder.join(MARKER_FILE);
        let result = talk.while_saved(&marker, || {
            // Someone writes it in the game, and the server still has to save
            talk.run("stop").unwrap();
            Ok(())
        });
        assert!(matches!(result, Err(WorkError::CannotSave(_))));
        assert!(!marker.exists());
        until(|| manager.needs_app().is_none());
    }

    #[test]
    fn does_not_touch_a_world_that_another_server_has_open() {
        let world = World::new();
        let mut copy = world.servers[1].clone();
        copy.data = world.servers[0].data.clone();
        let servers = [world.servers[0].clone(), copy.clone()];
        write_world(&servers[0], "world");
        let manager = Manager::default();
        manager.check(&servers);
        world.spawn(&manager, world.port);
        let in_use = WorkError::WorldInUse("one".into());
        assert_eq!(manager.back_up(&copy, false), Err(in_use.clone()));
        let start = manager.start(&copy, &servers, &StartRequest::default());
        assert_eq!(
            start.unwrap(),
            Some(StartProblem::WorldInUse {
                server: servers[0].path.clone()
            })
        );
        lock(&manager.servers).stop_children();
        until(|| manager.needs_app().is_none());

        // Both are closed, but a restore has the world
        let (hold, wait) = std::sync::mpsc::channel::<()>();
        let work = move |_: SharedProgress| {
            let _ = wait.recv();
            Ok(())
        };
        manager
            .run_work(&servers[0], WorkKind::Restore, work)
            .unwrap();
        assert_eq!(manager.back_up(&copy, false), Err(in_use));
        let start = manager.start(&copy, &servers, &StartRequest::default());
        assert!(matches!(
            start.unwrap(),
            Some(StartProblem::WorldInUse { .. })
        ));
        drop(hold);
    }

    #[test]
    fn lets_a_server_save_again_after_the_app_closed_in_the_middle() {
        let world = World::new();
        let server = &world.servers[0];
        let marker = server.path.join("backups").join(MARKER_FILE);
        fs::create_dir(server.path.join("backups")).unwrap();
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        // The server was already open when the app began that backup
        fs::write(&marker, "").unwrap();
        world.first(&manager);
        manager.back_up_on_time();
        assert!(marker.exists(), "it does not answer to commands yet");
        let _answers = Answers::on(&world.listener);
        until(|| world.first(&manager).status == Status::Running);
        manager.back_up_on_time();
        assert!(!marker.exists());
        let lines = manager.console(server, 0, 0).unwrap().lines;
        assert!(lines.contains(&"> save-on".to_owned()));
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn creates_a_backup_after_some_minutes_with_players() {
        let world = World::new();
        let server = &world.servers[0];
        write_world(server, "world");
        let backups = BackupSettings {
            every_minutes: Some(3),
            keep: 2,
        };
        let settings = LaunchChanges {
            backups: Some(backups),
            ..Default::default()
        };
        launch::save_settings(&server.path, &settings).unwrap();
        let folder = server.path.join("backups");
        fs::create_dir(&folder).unwrap();
        for name in ["mcsm-auto-1.zip", "mcsm-auto-2.zip", "world-1.zip"] {
            fs::write(folder.join(name), "").unwrap();
        }
        let manager = Manager::default();
        world.spawn(&manager, world.port);
        let minutes = || fs::read_to_string(folder.join(MINUTES_FILE)).ok();
        world.first(&manager);
        manager.back_up_on_time();
        assert_eq!(minutes(), None, "it is still starting");

        let _answers = Answers::on(&world.listener);
        until(|| {
            world
                .first(&manager)
                .players
                .is_some_and(|players| players.online == 1)
        });
        manager.back_up_on_time();
        manager.back_up_on_time();
        assert_eq!(minutes().as_deref(), Some("2"));
        // The app is busy with something else, which is not a failure
        lock(&manager.servers).exit = Exit::Waiting(Instant::now());
        manager.back_up_on_time();
        lock(&manager.servers).exit = Exit::No;
        assert_eq!(world.first(&manager).result, None);
        assert_eq!(minutes().as_deref(), Some("2"));
        until(|| {
            manager.back_up_on_time();
            world.first(&manager).result.is_some()
        });
        let result = world.first(&manager).result.unwrap();
        assert_eq!(result.kind, WorkKind::AutomaticBackup);
        assert_eq!(result.error, None);
        let names: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(names.contains(&"world-1.zip".to_owned()), "it is not ours");
        let own = names.iter().filter(|name| name.starts_with(AUTOMATIC));
        assert_eq!(own.count(), 2);
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn changes_the_options_of_a_closed_server_only() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let port = |port: &str| BTreeMap::from([("server-port".to_owned(), port.to_owned())]);
        manager.change_game_options(server, &port("25570")).unwrap();
        assert_eq!(manager.game_options(server).unwrap(), port("25570"));

        world.spawn(&manager, world.port);
        assert!(manager.change_game_options(server, &port("1")).is_err());
        assert_eq!(manager.game_options(server).unwrap(), port("25570"));
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    fn notch() -> Account {
        Account {
            uuid: "069a79f444e94726a5befca90e38aaf5".into(),
            name: "Notch".into(),
        }
    }

    #[test]
    fn changes_the_whitelist_of_a_closed_server_only() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let names = || manager.player_lists(server).unwrap().whitelist;
        let add = |name: &str| {
            manager.add_to_whitelist_with(server, name, |asked| {
                assert_eq!(asked, "notch");
                Ok(notch())
            })
        };
        add("notch").unwrap();
        // It is there, so nobody asks Mojang again
        add("NOTCH").unwrap();
        assert_eq!(names(), ["Notch"]);
        manager.remove_from_whitelist(server, "notch").unwrap();
        assert!(names().is_empty());
        add("notch").unwrap();

        let mut docker = server.clone();
        docker.runtime = Runtime::Docker;
        let busy = io::ErrorKind::ResourceBusy;
        let result = manager.remove_from_whitelist(&docker, "Notch");
        assert_eq!(result.unwrap_err().kind(), busy);

        world.spawn(&manager, world.port);
        let nobody_asks = |_: &str| panic!("the server is open");
        let result = manager.add_to_whitelist_with(server, "Alex", nobody_asks);
        assert_eq!(result.unwrap_err().kind(), busy);
        let result = manager.remove_from_whitelist(server, "Notch");
        assert_eq!(result.unwrap_err().kind(), busy);
        assert_eq!(names(), ["Notch"]);
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn a_server_that_opens_during_the_request_keeps_its_whitelist() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let result = manager.add_to_whitelist_with(server, "Notch", |_| {
            // The app goes on while Mojang does not answer
            assert!(manager.monitor.try_lock().is_ok());
            world.spawn(&manager, world.port);
            Ok(notch())
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::ResourceBusy);
        assert!(!server.path.join("whitelist.json").exists());
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn nobody_changes_the_files_of_a_server_during_a_backup() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let add = |ask: fn(&str) -> io::Result<Account>| {
            manager.add_to_whitelist_with(server, "Notch", ask)
        };
        add(|_| Ok(notch())).unwrap();
        let before = fs::read(server.path.join("whitelist.json")).unwrap();
        let options = manager.game_options(server).unwrap();

        let hold = keep_busy(&manager, server, WorkKind::Backup);
        let port = BTreeMap::from([("server-port".to_owned(), "25570".to_owned())]);
        for result in [
            manager.change_game_options(server, &port),
            manager.remove_from_whitelist(server, "Notch"),
            add(|_| panic!("the server is busy")),
        ] {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::ResourceBusy);
        }
        drop(hold);
        assert_eq!(manager.game_options(server).unwrap(), options);
        let after = fs::read(server.path.join("whitelist.json")).unwrap();
        assert_eq!(after, before);
    }

    #[test]
    fn nobody_changes_the_files_that_another_server_has_open() {
        let world = World::new();
        let open = &world.servers[0];
        let mut copy = world.servers[1].clone();
        copy.data = open.data.clone();
        let manager = Manager::default();
        manager.check(&[open.clone(), copy.clone()]);
        let port = BTreeMap::from([("server-port".to_owned(), "25570".to_owned())]);
        manager.change_game_options(&copy, &port).unwrap();

        world.spawn(&manager, world.port);
        for result in [
            manager.change_game_options(&copy, &port),
            manager.remove_from_whitelist(&copy, "Notch"),
            manager.add_to_whitelist_with(&copy, "Notch", |_| panic!("the folder is in use")),
        ] {
            assert_eq!(result.unwrap_err().to_string(), "code:folderInUse");
        }
        manager.close_children();
        until(|| manager.closing() == Closing::Done);
    }

    #[test]
    fn an_error_of_mojang_changes_nothing() {
        let world = World::new();
        let server = &world.servers[0];
        let manager = Manager::default();
        let result = manager
            .add_to_whitelist_with(server, "Notch", |_| Err(io::Error::other("code:noAccount")));
        assert_eq!(result.unwrap_err().to_string(), "code:noAccount");
        assert!(!server.path.join("whitelist.json").exists());
    }

    #[test]
    fn changes_the_compose_file_of_a_closed_server_only() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mc server");
        fs::create_dir(&folder).unwrap();
        let text = "services:\n  mc:\n    image: itzg/minecraft-server\n    container_name: mc\n    environment:\n      MEMORY: 4G # note\n";
        fs::write(folder.join("compose.yaml"), text).unwrap();
        let servers = scan(root.path()).unwrap();
        let server = &servers[0];
        let docker = FakeDocker::new(&folder);
        let mut manager = Manager {
            docker: Docker::at(&docker.program()),
            ..Default::default()
        };
        let change = |manager: &Manager, memory: &str| {
            let options = manager.compose_options(server).unwrap();
            let changes = BTreeMap::from([("MEMORY".to_owned(), memory.to_owned())]);
            manager.change_compose_options(server, &options.stamp, &changes)
        };
        let now = || fs::read_to_string(folder.join("compose.yaml")).unwrap();

        for state in [
            "running\tUp 1 minute (healthy)",
            "running\tUp 1 second (health: starting)",
            "paused\tUp 1 minute (Paused)",
            "restarting\tRestarting (1) 1 second ago",
        ] {
            docker.answer(state);
            let error = change(&manager, "6G").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::ResourceBusy, "{state}");
        }
        assert_eq!(now(), text);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        docker.answer("exited\tExited (0) 1 second ago");
        change(&manager, "6G").unwrap();
        assert_eq!(now(), text.replace("4G", "6G"));
        // The container cannot run without Docker
        docker.close(false);
        change(&manager, "8G").unwrap();
        assert_eq!(now(), text.replace("4G", "8G"));

        // The app cannot ask, and the server can be on
        manager.docker = Docker::at(&root.path().join("missing"));
        assert!(change(&manager, "4G").is_err());
        assert_eq!(now(), text.replace("4G", "8G"));
        let native = Server {
            runtime: Runtime::Native,
            ..server.clone()
        };
        assert!(manager.compose_options(&native).is_err());
    }

    #[test]
    fn does_not_change_the_compose_file_of_a_server_that_starts() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mc");
        fs::create_dir(&folder).unwrap();
        let text = "services:\n  mc:\n    image: itzg/minecraft-server\n";
        fs::write(folder.join("compose.yaml"), text).unwrap();
        let servers = scan(root.path()).unwrap();
        let docker = FakeDocker::new(&folder);
        let manager = Manager {
            docker: Docker::at(&docker.program()),
            ..Default::default()
        };
        let hold = docker.0.path().join("hold.txt");
        fs::write(&hold, "").unwrap();
        let start = manager.start(&servers[0], &servers, &StartRequest::default());
        assert_eq!(start.unwrap(), None);
        let stamp = manager.compose_options(&servers[0]).unwrap().stamp;
        let changes = BTreeMap::from([("PVP".to_owned(), "false".to_owned())]);
        let change = || manager.change_compose_options(&servers[0], &stamp, &changes);
        assert!(change().is_err());
        fs::remove_file(hold).unwrap();
        until(|| change().is_ok());
    }

    #[test]
    fn joins_the_steps_of_a_restore_in_one_percentage() {
        let mut steps = Steps::new(SAFE_RESTORE_STEPS);
        let mut percent = |stage, done_bytes, total_bytes| {
            steps.percent(Progress {
                stage,
                done_bytes,
                total_bytes,
            })
        };
        let seen = [
            percent(Stage::Copying, 0, 200),
            percent(Stage::Copying, 100, 200),
            percent(Stage::Copying, 200, 200),
            percent(Stage::Checking, 50, 100),
            percent(Stage::Checking, 100, 100),
            // The other backup, which the user chose
            percent(Stage::Checking, 10, 100),
            percent(Stage::Copying, 0, 100),
            percent(Stage::Copying, 100, 100),
        ];
        assert_eq!(seen, [0, 22, 45, 52, 60, 61, 70, 100]);
    }

    #[test]
    fn writes_the_date_in_the_name() {
        assert_eq!(date_in_name(0), "19700101-000000");
        assert_eq!(date_in_name(951_827_696), "20000229-123456");
        assert_eq!(date_in_name(1_798_641_005), "20261230-143005");
    }

    /// A `docker` that writes what it receives in `calls.txt` and answers with the files next
    /// to it: `ps.txt`, and `error.txt` if it has to fail. An order does not end while `hold.txt`
    /// exists. With `hangs.txt` it does not turn saving on, and with `closes.txt` it also writes the
    /// world, as a server that closes.
    pub(super) struct FakeDocker(tempfile::TempDir, PathBuf);

    impl FakeDocker {
        /// `server` is the folder of the Compose file.
        pub fn new(server: &Path) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let docker = Self(folder, server.to_owned());
            docker.answer("");
            #[cfg(windows)]
            let script = "@echo off\r\nif \"%1\"==\"ps\" if exist \"%~dp0closed.txt\" (type \"%~dp0closed.txt\" 1>&2 & (if exist \"%~dp0opens.txt\" del \"%~dp0closed.txt\") & exit /b 1)\r\nif \"%1\"==\"ps\" (type \"%~dp0ps.txt\" & exit /b 0)\r\n>>\"%~dp0calls.txt\" echo %*\r\nif \"%1\"==\"inspect\" (type \"%~dp0started.txt\" & exit /b 0)\r\nif \"%1\"==\"stats\" (type \"%~dp0stats.txt\" & exit /b 0)\r\nif \"%1\"==\"logs\" echo from docker\r\nif \"%2\"==\"config\" (echo {\"name\":\"mc\"} & exit /b 0)\r\nif \"%~4\"==\"save-all flush\" if exist \"LEVEL\" copy /b \"LEVEL\"+,, \"LEVEL\" >nul\r\nif \"%~4\"==\"save-on\" if exist \"%~dp0closes.txt\" (echo x>>\"REGION\" & echo connection refused 1>&2 & exit /b 1)\r\nif \"%~4\"==\"save-on\" if exist \"%~dp0hangs.txt\" (echo connection refused 1>&2 & exit /b 1)\r\nif \"%3\"==\"rcon-cli\" echo Saved the game\r\n:wait\r\nif not \"%1\"==\"exec\" if exist \"%~dp0hold.txt\" (ping -n 2 127.0.0.1 >nul & goto wait)\r\nif exist \"%~dp0error.txt\" (type \"%~dp0error.txt\" 1>&2 & exit /b 1)\r\n";
            #[cfg(not(windows))]
            let script = "#!/bin/sh\nhere=$(dirname \"$0\")\nif [ \"$1\" = ps ] && [ -f \"$here/closed.txt\" ]; then cat \"$here/closed.txt\" >&2; [ -f \"$here/opens.txt\" ] && rm \"$here/closed.txt\"; exit 1; fi\nif [ \"$1\" = ps ]; then cat \"$here/ps.txt\"; exit 0; fi\necho \"$*\" >> \"$here/calls.txt\"\nif [ \"$1\" = inspect ]; then cat \"$here/started.txt\"; exit 0; fi\nif [ \"$1\" = stats ]; then cat \"$here/stats.txt\"; exit 0; fi\nif [ \"$1\" = logs ]; then echo from docker; fi\nif [ \"$2\" = config ]; then echo '{\"name\":\"mc\"}'; exit 0; fi\nif [ \"$4\" = 'save-all flush' ]; then touch -c \"LEVEL\"; fi\nif [ \"$4\" = save-on ] && [ -f \"$here/closes.txt\" ]; then echo x >> \"REGION\"; echo connection refused >&2; exit 1; fi\nif [ \"$4\" = save-on ] && [ -f \"$here/hangs.txt\" ]; then echo connection refused >&2; exit 1; fi\nif [ \"$3\" = rcon-cli ]; then echo Saved the game; fi\nwhile [ \"$1\" != exec ] && [ -f \"$here/hold.txt\" ]; do sleep 0.1; done\nif [ -f \"$here/error.txt\" ]; then cat \"$here/error.txt\" >&2; exit 1; fi\n";
            let world = server.join("data").join("world");
            let script = script
                .replace("LEVEL", &world.join("level.dat").display().to_string())
                .replace(
                    "REGION",
                    &world.join("region").join("r.mca").display().to_string(),
                );
            fs::write(docker.program(), script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let executable = fs::Permissions::from_mode(0o755);
                fs::set_permissions(docker.program(), executable).unwrap();
                // Another test that starts a process can still have the new file open
                until(|| Command::new(docker.program()).arg("ps").output().is_ok());
            }
            docker
        }

        pub fn program(&self) -> PathBuf {
            let name = if cfg!(windows) {
                "docker.cmd"
            } else {
                "docker"
            };
            self.0.path().join(name)
        }

        /// The state and the status of the container `mc`, or nothing if it does not exist.
        pub fn answer(&self, state: &str) {
            let line = if state.is_empty() {
                String::new()
            } else {
                format!("mc\t{state}\t\tmc\t{}\n", self.1.display())
            };
            fs::write(self.0.path().join("ps.txt"), line).unwrap();
        }

        /// Docker is closed. With `opens`, somebody opens it after the first question.
        pub fn close(&self, opens: bool) {
            let error = "Cannot connect to the Docker daemon. Is the docker daemon running?\n";
            fs::write(self.0.path().join("closed.txt"), error).unwrap();
            if opens {
                fs::write(self.0.path().join("opens.txt"), "").unwrap();
            }
        }

        pub fn write(&self, name: &str, text: &str) {
            fs::write(self.0.path().join(name), text).unwrap();
        }

        pub fn remove(&self, name: &str) {
            fs::remove_file(self.0.path().join(name)).unwrap();
        }

        pub fn calls(&self) -> String {
            let calls = fs::read_to_string(self.0.path().join("calls.txt"));
            calls.unwrap_or_default().replace('\r', "")
        }
    }

    #[test]
    fn a_backup_is_not_good_if_the_container_opens_again_in_the_middle() {
        let server = tempfile::tempdir().unwrap();
        let fake = FakeDocker::new(server.path());
        let file = |name: &str, text: &str| fs::write(fake.0.path().join(name), text).unwrap();
        let talk = Talk::Docker {
            docker: Docker::at(&fake.program()),
            container: "mc".into(),
        };
        let marker = server.path().join(MARKER_FILE);
        file("started.txt", "10:00");
        assert_eq!(talk.while_saved(&marker, || Ok(())), Ok(()));
        let result = talk.while_saved(&marker, || {
            file("started.txt", "10:05");
            file("error.txt", "connection refused");
            Ok(())
        });
        assert!(matches!(result, Err(WorkError::CannotSave(_))));
        assert!(!marker.exists());

        // The same container, but it does not answer
        fs::remove_file(fake.0.path().join("error.txt")).unwrap();
        let result = talk.while_saved(&marker, || {
            file("error.txt", "connection refused");
            Ok(())
        });
        assert!(matches!(result, Err(WorkError::SavingIsOff(_))));
        assert!(marker.exists());
    }

    #[test]
    fn backs_up_while_docker_is_closed_but_not_if_it_opens_in_the_middle() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mc server");
        let world = folder.join("data/world");
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), "level").unwrap();
        let compose =
            "services: { mc: { image: itzg/minecraft-server, volumes: ['./data:/data'] } }";
        fs::write(folder.join("compose.yaml"), compose).unwrap();
        let servers = scan(root.path()).unwrap();
        let server = &servers[0];
        let docker = FakeDocker::new(&folder);
        let manager = Manager {
            docker: Docker::at(&docker.program()),
            ..Default::default()
        };
        let result = || {
            until(|| manager.check(&servers)[0].result.is_some());
            let result = manager.check(&servers).remove(0).result.unwrap();
            manager.forget_result(server);
            result.error
        };

        docker.close(false);
        manager.back_up(server, false).unwrap();
        assert_eq!(result(), None);
        let backups = manager.backups(server).unwrap();
        assert_eq!(backups.len(), 1);
        // It replaces the world, so a container that starts would do more harm
        assert_eq!(
            manager.restore(server, &backups[0].file_name),
            Err(WorkError::DockerClosed)
        );

        docker.close(true);
        manager.back_up(server, false).unwrap();
        assert_eq!(result(), Some(WorkError::WorldChanged));
        assert_eq!(manager.backups(server).unwrap(), backups);
    }

    #[test]
    fn a_world_that_changes_while_docker_is_closed_has_no_good_backup() {
        let data = tempfile::tempdir().unwrap();
        let world = data.path().join("world");
        fs::create_dir(&world).unwrap();
        fs::write(world.join("level.dat"), "level").unwrap();
        let fake = FakeDocker::new(data.path());
        fake.close(false);
        let docker = Docker::at(&fake.program());
        let backups = data.path().join("backups");
        let copy = |progress: &mut dyn FnMut(Progress)| {
            draft_of_closed(
                Some(&docker),
                data.path(),
                "world",
                &backups,
                "a.zip",
                progress,
            )
        };
        assert!(copy(&mut |_| {}).is_ok());
        // The game writes this file when it opens the world. On Linux, a container can go on
        // without Docker.
        let result = copy(&mut |_| fs::write(world.join("session.lock"), "").unwrap());
        assert_eq!(result.unwrap_err(), WorkError::WorldChanged);
    }

    #[test]
    fn starts_and_stops_a_server_with_docker() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mc server");
        fs::create_dir(&folder).unwrap();
        let compose = "services: { mc: { image: itzg/minecraft-server, container_name: mc } }";
        fs::write(folder.join("compose.yaml"), compose).unwrap();
        let servers = scan(root.path()).unwrap();
        let server = &servers[0];
        let docker = FakeDocker::new(&folder);
        let manager = Manager {
            docker: Docker::at(&docker.program()),
            ..Default::default()
        };
        let state = || manager.check(&servers).remove(0);
        let start = || manager.start(server, &servers, &StartRequest::default());
        assert_eq!(state().status, Status::Stopped(None));

        // A copy of the folder has the same project, and Compose would replace the original
        let other = tempfile::tempdir().unwrap();
        let line = format!("mc\trunning\tUp\tmc\tmc\t{}\n", other.path().display());
        fs::write(docker.0.path().join("ps.txt"), line).unwrap();
        assert_eq!(state().status, Status::Stopped(None));
        assert_eq!(start().unwrap(), None);
        until(|| state().error.as_deref() == Some("code:sameProject"));
        assert!(!docker.calls().contains(" up "));
        docker.answer("");

        // Docker says why it could not start
        fs::write(docker.0.path().join("error.txt"), "no such image\n").unwrap();
        assert_eq!(start().unwrap(), None);
        until(|| state().error.as_deref() == Some("no such image"));
        assert_eq!(state().status, Status::Stopped(None));
        fs::remove_file(docker.0.path().join("error.txt")).unwrap();

        assert_eq!(start().unwrap(), None);
        docker.answer("running\tUp 1 minute (healthy)");
        until(|| state().status == Status::Running);
        assert_eq!(state().control, Control::Docker);
        assert_eq!(state().error, None);
        assert_eq!(start().unwrap(), Some(StartProblem::AlreadyRunning));
        // Docker keeps it open without the app
        assert!(!manager.needs_app().is_some());

        // The window is closed, and the app measures the container once a minute
        fs::write(docker.0.path().join("stats.txt"), "50.00%\t1.5GiB / 4GiB\n").unwrap();
        manager.measure();
        manager.measure();
        let history = manager.usage_history(server, 10);
        assert_eq!(history.points.len(), 1);
        assert_eq!(history.memory.unwrap().average, 1536);
        assert_eq!(docker.calls().matches("stats ").count(), 1);

        until(|| lock(&manager.servers).jobs.is_empty());
        let console = |id, number| manager.console(server, id, number).unwrap();
        until(|| console(0, 0).lines == ["from docker"]);
        assert!(manager.send(server, "list all").unwrap().is_some());

        manager.stop(server).unwrap();
        manager.close_children();
        // The app waits until Docker has the order
        until(|| manager.closing() == Closing::Done);
        docker.answer("exited\tExited (0) 1 second ago");
        until(|| state().status == Status::Stopped(None));
        let calls = docker.calls();
        let calls: Vec<_> = calls.lines().map(str::trim).collect();
        let up = "compose --ansi never --progress plain up --detach";
        let calls: Vec<_> = calls.iter().map(|call| call.replace('"', "")).collect();
        assert_eq!(calls[0], "compose config --format json");
        assert_eq!(calls.iter().filter(|call| *call == up).count(), 2);
        assert!(calls.contains(&"logs --follow --tail 500 mc".to_owned()));
        assert!(calls.contains(&"exec mc rcon-cli list all".to_owned()));
        let last = &calls[calls.len() - 3..];
        assert_eq!(last[0], "exec mc rcon-cli save-all flush");
        assert_eq!(
            last[1],
            "compose --ansi never --progress plain --project-name mc stop --timeout 3600"
        );
        assert_eq!(last[2], "stop -t 3600 mc");
    }
}
