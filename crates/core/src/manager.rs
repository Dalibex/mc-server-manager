use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, PoisonError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    Runtime, Server,
    launch::{self, LaunchOptions},
    ping, properties,
    rcon::Rcon,
    status::{Checked, Monitor, Reason, Status},
};

/// The lines of the console that the app keeps for each server.
const LINES: usize = 1000;
/// The lines that explain why a server closed.
const LAST_LINES: usize = 15;
/// A large modpack needs time to save, so the app waits before it offers to end the process.
const SLOW_STOP: Duration = Duration::from_secs(3 * 60);

/// Starts and stops the servers. The ones that it starts are its children, and it reads their
/// console. It can also see the ones that another program started.
#[derive(Default)]
pub struct Manager {
    monitor: Monitor,
    children: HashMap<PathBuf, Running>,
    /// The servers that the app asked to stop.
    stopping: HashMap<PathBuf, Stopping>,
    /// The last lines of the servers that closed by themselves.
    failures: HashMap<PathBuf, String>,
    /// The process of each open server in the last check, and how the app can stop it.
    open: HashMap<PathBuf, (u32, Control)>,
    exit: Exit,
}

struct Running {
    process: Child,
    console: ChildStdin,
    lines: Arc<Mutex<VecDeque<String>>>,
    readers: Vec<JoinHandle<()>>,
    port: u16,
    was_ready: bool,
}

struct Stopping {
    since: Instant,
    /// The process from another program. When it is gone, the server has closed.
    process: Option<u32>,
}

#[derive(Default, PartialEq)]
enum Exit {
    #[default]
    No,
    /// The app closes when its servers have closed.
    Waiting,
    Now,
}

/// What the app does after the user asked to close it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    Cancelled,
    Waiting,
    Done,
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
}

/// How the app can stop a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Control {
    /// The app started it.
    Console,
    /// Another program started it, but it has a remote console.
    Rcon,
    None,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StartRequest {
    /// Instead of the port in the files of the server.
    pub port: Option<u16>,
    pub allow_low_memory: bool,
    /// The user knows that the hidden Java process is not this server.
    pub allow_hidden_java: bool,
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
    /// A Java process that the app cannot identify can be this server.
    MaybeRunning,
    NoProgram,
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
}

impl Manager {
    /// Returns one state for each server, in the same order.
    pub fn check(&mut self, servers: &[Server]) -> Vec<ServerState> {
        self.notice_closed_servers();
        let ports = self
            .children
            .iter()
            .map(|(path, child)| (path.clone(), child.port))
            .collect();
        let found = self.monitor.check(servers, &ports);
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
            .map(|(server, found)| self.describe(server, found, &consoles))
            .collect()
    }

    fn notice_closed_servers(&mut self) {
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
            // Someone can also write `stop` in the game. That is not a failure.
            if !requested && !(exit.success() && child.was_ready) {
                child.wait_for_lines();
                self.failures.insert(path, child.last_lines());
            }
        }
    }

    fn describe(
        &mut self,
        server: &Server,
        found: Checked,
        consoles: &HashMap<u16, u32>,
    ) -> ServerState {
        let path = &server.path;
        let child = self.children.get_mut(path);
        let control = match (&child, server.runtime) {
            (Some(_), _) => Control::Console,
            (None, Runtime::Native)
                if found.process.is_some()
                    && Rcon::of(server)
                        .is_some_and(|rcon| consoles.get(&rcon.port()) == Some(&1)) =>
            {
                Control::Rcon
            }
            _ => Control::None,
        };
        match found.process {
            Some(process) => {
                self.failures.remove(path);
                self.open.insert(path.clone(), (process, control));
            }
            None => {
                self.open.remove(path);
            }
        }
        let is_gone = |stopping: &Stopping| match found.process {
            Some(process) => stopping.process != Some(process),
            None => looks_closed(&found.status),
        };
        if child.is_none() && self.stopping.get(path).is_some_and(is_gone) {
            self.stopping.remove(path);
        }

        let port = found.port.or(match (server.runtime, &found.status) {
            // Docker opens the port before the server is ready
            (Runtime::Docker, Status::Starting) => server.port,
            _ => None,
        });
        let mut status = found.status;
        if let Some(child) = child {
            if status == Status::Running {
                child.was_ready = true;
            } else if looks_closed(&status) {
                // It has just started or has just ended, and the next check will tell
                status = Status::Starting;
            }
        }
        if let Some(stopping) = self.stopping.get(path) {
            let is_slow = stopping.since.elapsed() > SLOW_STOP;
            status = Status::Stopping(is_slow.then_some(Reason::SlowStop));
        } else if looks_closed(&status)
            && let Some(lines) = self.failures.get(path)
        {
            status = Status::Stopped(Some(Reason::Closed(lines.clone())));
        }
        ServerState {
            status,
            port,
            control,
        }
    }

    /// Starts a server, or says what the user has to solve first.
    pub fn start(
        &mut self,
        server: &Server,
        servers: &[Server],
        request: &StartRequest,
    ) -> io::Result<Option<StartProblem>> {
        if self.exit == Exit::Now {
            return Err(io::Error::other("the app is closing"));
        }
        let states = self.check(servers);
        if self.children.contains_key(&server.path) {
            return Ok(Some(StartProblem::AlreadyRunning));
        }
        let options = launch::options(server)?;
        let Some(arguments) = launch::arguments(&server.path, &options, request.port) else {
            return Ok(Some(StartProblem::NoProgram));
        };
        let Some(java) = &options.java else {
            return Ok(Some(StartProblem::NoJava {
                needed: options.needed_java,
            }));
        };
        let (_, free_mb) = launch::memory_of_computer()?;
        if let Some(problem) = find_problem(server, servers, &states, &options, free_mb, request) {
            return Ok(Some(problem));
        }
        let mut command = Command::new(&java.program);
        command.args(arguments);
        self.spawn(&server.path, command, wanted_port(server, request))?;
        // The user wants to continue
        self.exit = Exit::No;
        Ok(None)
    }

    fn spawn(&mut self, folder: &Path, mut command: Command, port: u16) -> io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(crate::CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Ctrl+C in the terminal of the app must not reach the server
            command.process_group(0);
        }
        let mut process = command
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let lines = Arc::new(Mutex::new(VecDeque::new()));
        // A server stops when nobody reads its output
        let readers = vec![
            keep_lines(process.stdout.take(), &lines),
            keep_lines(process.stderr.take(), &lines),
        ];
        let console = process.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        self.failures.remove(folder);
        self.stopping.remove(folder);
        let running = Running {
            process,
            console,
            lines,
            readers,
            port,
            was_ready: false,
        };
        self.children.insert(folder.to_owned(), running);
        Ok(())
    }

    /// Asks a server to save its world and close. `check` tells when it has closed.
    pub fn stop(&mut self, server: &Server) -> io::Result<()> {
        if self.stopping.contains_key(&server.path) {
            return Ok(());
        }
        let mut process = None;
        if let Some(child) = self.children.get_mut(&server.path) {
            child.console.write_all(b"stop\n")?;
            child.console.flush()?;
        } else if let Some((id, Control::Rcon)) = self.open.get(&server.path)
            && let Some(rcon) = Rcon::of(server)
        {
            rcon.send("stop")?;
            process = Some(*id);
        } else {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.stopping
            .insert(server.path.clone(), Stopping::now(process));
        Ok(())
    }

    /// Ends the process without saving. Only for a server of the app, after asking the user.
    pub fn kill(&mut self, server: &Server) -> io::Result<()> {
        match self.children.get_mut(&server.path) {
            Some(child) => child.process.kill(),
            None => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    /// Asks all the servers of the app to save and close, because the app closes too.
    pub fn close_children(&mut self) {
        for (path, child) in &mut self.children {
            if self.stopping.contains_key(path) {
                continue;
            }
            // It fails when the server has just closed
            if child.console.write_all(b"stop\n").is_ok() {
                self.stopping.insert(path.clone(), Stopping::now(None));
            }
        }
        self.exit = Exit::Waiting;
    }

    /// Tells the app whether it can close after `close_children`.
    pub fn closing(&mut self) -> Closing {
        let is_open = self.has_children();
        match self.exit {
            Exit::No => Closing::Cancelled,
            Exit::Waiting if is_open => Closing::Waiting,
            Exit::Waiting | Exit::Now => {
                self.exit = Exit::Now;
                Closing::Done
            }
        }
    }

    /// Whether a server of the app is still open.
    pub fn has_children(&mut self) -> bool {
        self.notice_closed_servers();
        !self.children.is_empty()
    }
}

impl Stopping {
    fn now(process: Option<u32>) -> Self {
        Self {
            since: Instant::now(),
            process,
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

impl Running {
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
        let lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        let skipped = lines.len().saturating_sub(LAST_LINES);
        let last: Vec<_> = lines.iter().skip(skipped).map(String::as_str).collect();
        last.join("\n")
    }
}

fn keep_lines(
    stream: Option<impl Read + Send + 'static>,
    lines: &Arc<Mutex<VecDeque<String>>>,
) -> JoinHandle<()> {
    let lines = Arc::clone(lines);
    thread::spawn(move || {
        let Some(stream) = stream else { return };
        let mut stream = BufReader::new(stream);
        let mut line = Vec::new();
        while matches!(stream.read_until(b'\n', &mut line), Ok(length) if length > 0) {
            let text = String::from_utf8_lossy(&line).trim_end().to_owned();
            line.clear();
            let mut lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
            if lines.len() == LINES {
                lines.pop_front();
            }
            lines.push_back(text);
        }
    })
}

fn wanted_port(server: &Server, request: &StartRequest) -> u16 {
    request
        .port
        .unwrap_or_else(|| properties::port(&properties::read(&server.path)))
}

fn find_problem(
    server: &Server,
    servers: &[Server],
    states: &[ServerState],
    options: &LaunchOptions,
    free_mb: u32,
    request: &StartRequest,
) -> Option<StartProblem> {
    let others = || servers.iter().zip(states);
    let own = others().find(|(other, _)| other.path == server.path);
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
    // A server that starts has not opened its port yet
    let user = others().find(|(_, state)| state.port == Some(port));
    if user.is_some() || is_in_use(port) {
        let is_free =
            |port: &u16| !is_in_use(*port) && others().all(|(_, state)| state.port != Some(*port));
        return Some(StartProblem::PortInUse {
            port,
            server: user.map(|(other, _)| other.path.clone()),
            control: user.map_or(Control::None, |(_, state)| state.control),
            // The hidden process can be this server, already in its port
            free_port: (user.is_some() || !is_hidden)
                .then(|| (port.saturating_add(1)..=port.saturating_add(20)).find(is_free))
                .flatten(),
        });
    }
    let needed_mb = options.memory.mb;
    if needed_mb > free_mb && !request.allow_low_memory {
        return Some(StartProblem::LowMemory { needed_mb, free_mb });
    }
    None
}

/// Windows does not let anyone read a file that the game has locked. Two processes damage a world.
fn world_is_locked(folder: &Path) -> bool {
    const LOCK_VIOLATION: i32 = 33;
    let text = properties::read(folder);
    let world = properties::get(&text, "level-name").unwrap_or("world");
    cfg!(windows)
        && fs::read(folder.join(world).join("session.lock"))
            .is_err_and(|error| error.raw_os_error() == Some(LOCK_VIOLATION))
}

fn is_in_use(port: u16) -> bool {
    // On Windows, a program can open a port that another one uses only for this computer
    ping::port_is_open(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        || TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        scan,
        status::tests::{Answers, fake_java, until},
    };

    /// Two servers with the same port, and the program that pretends to be Java.
    struct World {
        _root: tempfile::TempDir,
        servers: Vec<Server>,
        programs: tempfile::TempDir,
        listener: TcpListener,
        port: u16,
    }

    impl World {
        fn new() -> Self {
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

        fn spawn(&self, manager: &mut Manager, port: u16) {
            let command = fake_java(self.programs.path());
            manager.spawn(&self.servers[0].path, command, port).unwrap();
        }

        fn first(&self, manager: &mut Manager) -> ServerState {
            manager.check(&self.servers).remove(0)
        }

        fn problem(&self, manager: &mut Manager, request: &StartRequest) -> Option<StartProblem> {
            let states = manager.check(&self.servers);
            let options = launch::options(&self.servers[1]).unwrap();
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
        let mut manager = Manager::default();
        assert!(!manager.has_children());
        world.spawn(&mut manager, world.port);
        let state = world.first(&mut manager);
        assert_eq!(state.status, Status::Starting);
        assert_eq!(state.control, Control::Console);
        assert!(manager.has_children());

        let answers = Answers::on(&world.listener);
        until(|| world.first(&mut manager).status == Status::Running);
        drop(answers);

        manager.stop(&world.servers[0]).unwrap();
        // The user presses the button twice
        manager.stop(&world.servers[0]).unwrap();
        let status = world.first(&mut manager).status;
        assert!(matches!(
            status,
            Status::Stopping(None) | Status::Stopped(None)
        ));
        until(|| world.first(&mut manager).status == Status::Stopped(None));
        assert!(!manager.has_children());
        assert!(manager.stop(&world.servers[0]).is_err());
    }

    #[test]
    fn says_why_a_server_closed_by_itself() {
        let world = World::new();
        let mut manager = Manager::default();
        world.spawn(&mut manager, world.port);
        until(|| {
            let lines = manager.children[&world.servers[0].path].last_lines();
            lines.contains("ready")
        });
        manager.kill(&world.servers[0]).unwrap();
        until(|| {
            let state = world.first(&mut manager);
            matches!(state.status, Status::Stopped(Some(Reason::Closed(text))) if text.contains("ready"))
        });

        // A new start forgets the failure
        world.spawn(&mut manager, world.port);
        assert_eq!(world.first(&mut manager).status, Status::Starting);
        manager.close_children();
        until(|| !manager.has_children());
        assert_eq!(world.first(&mut manager).status, Status::Stopped(None));
    }

    #[test]
    fn tells_who_uses_the_port_and_offers_another() {
        let world = World::new();
        let mut manager = Manager::default();
        let request = StartRequest::default();
        world.spawn(&mut manager, world.port);
        // Another test can take the offered port
        until(|| {
            let Some(StartProblem::PortInUse {
                port,
                server,
                control,
                free_port: Some(free_port),
            }) = world.problem(&mut manager, &request)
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
            world.problem(&mut manager, &request).is_none()
        });

        // It starts in the other port, and the app looks for it there
        manager.close_children();
        until(|| !manager.has_children());
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let other_port = other.local_addr().unwrap().port();
        world.spawn(&mut manager, other_port);
        let _answers = Answers::on(&other);
        until(|| world.first(&mut manager).status == Status::Running);
        assert_eq!(world.first(&mut manager).port, Some(other_port));

        // Now another program has the port
        assert!(matches!(
            world.problem(&mut manager, &StartRequest::default()),
            Some(StartProblem::PortInUse { server: None, .. })
        ));
        manager.close_children();
        until(|| !manager.has_children());
    }

    #[test]
    fn checks_the_rest_before_a_start() {
        let world = World::new();
        let server = &world.servers[0];
        let options = launch::options(server).unwrap();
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
                let (mut stream, _) = listener.accept().unwrap();
                let mut log_in = [0; 4 + 10 + 6];
                stream.read_exact(&mut log_in).unwrap();
                assert_eq!(log_in, *b"\x10\0\0\0\x01\0\0\0\x03\0\0\0secret\0\0");
                stream.write_all(b"\x0a\0\0\0").unwrap();
                stream.write_all(&answer.to_le_bytes()).unwrap();
                stream.write_all(b"\x02\0\0\0\0\0").unwrap();
                commands.clear();
                stream.read_to_end(&mut commands).unwrap();
            }
            commands
        });
        let mut manager = Manager::default();
        until(|| world.first(&mut manager).control == Control::Rcon);
        let error = manager.stop(server).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(!error.to_string().contains("secret"));
        assert_eq!(world.first(&mut manager).status, Status::Starting);

        manager.stop(server).unwrap();
        assert_eq!(world.first(&mut manager).status, Status::Stopping(None));
        assert_eq!(
            game.join().unwrap(),
            *b"\x0e\0\0\0\x01\0\0\0\x02\0\0\0stop\0\0"
        );
        java.stdin.take().unwrap().write_all(b"stop\n").unwrap();
        java.wait().unwrap();
        until(|| world.first(&mut manager).status == Status::Stopped(None));
    }

    #[test]
    fn asks_before_a_start_when_a_hidden_process_can_be_the_server() {
        let world = World::new();
        let server = &world.servers[0];
        let options = launch::options(server).unwrap();
        let hidden = ServerState {
            status: Status::Unknown(Reason::HiddenJava),
            port: None,
            control: Control::None,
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
        };
        let mut manager = Manager::default();
        let describe = |manager: &mut Manager, status, process| {
            manager
                .describe(server, checked(status, process), &HashMap::new())
                .status
        };
        let path = server.path.clone();
        for (status, process) in [
            // Closed, but another Java process hides its folder
            (Status::Unknown(Reason::HiddenJava), None),
            // A script opened it again before the app looked
            (Status::Starting, Some(8)),
        ] {
            manager
                .stopping
                .insert(path.clone(), Stopping::now(Some(7)));
            let before = describe(&mut manager, Status::Running, Some(7));
            assert_eq!(before, Status::Stopping(None));
            assert_eq!(describe(&mut manager, status.clone(), process), status);
            assert!(manager.stopping.is_empty());
        }

        // An old failure does not come back after the server was open again
        manager.failures.insert(path, "lines".into());
        let hidden = Status::Unknown(Reason::HiddenJava);
        assert_eq!(
            describe(&mut manager, hidden, None),
            Status::Stopped(Some(Reason::Closed("lines".into())))
        );
        describe(&mut manager, Status::Running, Some(9));
        let closed = describe(&mut manager, Status::Stopped(None), None);
        assert_eq!(closed, Status::Stopped(None));
    }

    #[test]
    fn does_not_use_a_remote_console_that_two_open_servers_share() {
        let world = World::new();
        for server in &world.servers {
            let text = "enable-rcon=true\nrcon.password=secret\nrcon.port=25575";
            fs::write(server.path.join("server.properties"), text).unwrap();
        }
        let mut manager = Manager::default();
        let mut control = |open: u32| {
            let found = Checked {
                status: Status::Running,
                process: Some(7),
                port: None,
            };
            let consoles = HashMap::from([(25575, open)]);
            manager
                .describe(&world.servers[0], found, &consoles)
                .control
        };
        assert_eq!(control(1), Control::Rcon);
        assert_eq!(control(2), Control::None);
    }

    #[test]
    fn a_new_start_cancels_the_exit_of_the_app() {
        let mut manager = Manager::default();
        assert_eq!(manager.closing(), Closing::Cancelled);
        manager.close_children();
        manager.exit = Exit::No;
        assert_eq!(manager.closing(), Closing::Cancelled);
        manager.close_children();
        assert_eq!(manager.closing(), Closing::Done);
        // The app is about to end, so a server would lose its console
        let world = World::new();
        let request = StartRequest::default();
        let start = manager.start(&world.servers[0], &world.servers, &request);
        assert!(start.is_err());
    }
}
