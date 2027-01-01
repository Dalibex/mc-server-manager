use std::{
    collections::{HashMap, HashSet},
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

use crate::{
    Runtime, Server,
    docker::{self, Container, Docker},
    network::Listens,
    ping::{self, Players, Question},
    properties,
};

/// What a server is doing now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "camelCase")]
pub enum Status {
    /// Players can join.
    Running,
    Starting,
    /// The app asked it to save and close.
    Stopping(Option<Reason>),
    Stopped(Option<Reason>),
    Unknown(Reason),
}

/// The interface translates each reason. `Other` has the text of another program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "camelCase")]
pub enum Reason {
    NotResponding,
    SlowStop,
    /// It closed by itself. The text has the last lines of its console.
    Closed(String),
    Paused,
    /// A Java process of another user, or of an administrator, hides its folder.
    HiddenJava,
    /// The Compose file has an error.
    BrokenFile,
    DockerMissing,
    DockerStopped,
    DockerSilent,
    Other(String),
}

/// Checks without an answer, in a row, before a server that was running counts as not responding.
const SILENT_CHECKS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub status: Status,
    /// Its number tells one start from the next.
    pub process: Option<u32>,
    pub port: Option<u16>,
    /// From where it accepts players since it started. Nothing without a process.
    pub listens: Option<Listens>,
    /// It does not answer to the server list, because of an option of the game.
    pub hides_status: bool,
    /// The container, open or not.
    pub container: Option<Container>,
    pub players: Option<Players>,
    /// Without Docker. `Manager::docker_usage` is slower.
    pub usage: Option<Usage>,
}

/// Finds out what each server is doing. It remembers which ones were running, because a server
/// that does not answer can be one that starts or one that hangs.
#[derive(Debug, Default)]
pub struct Monitor {
    running: HashMap<PathBuf, Seen>,
    /// The Java processes that did not show their folder.
    hidden: HashSet<u32>,
    /// The same, for `usages`. It has its own, so that a check still tries again.
    hidden_from_usages: HashSet<u32>,
    /// How much processor each Java process had used the last time.
    processor: HashMap<u32, Measured>,
}

#[derive(Debug)]
struct Measured {
    cpu_ms: u64,
    at: Instant,
    permille: Option<u32>,
}

/// Two measures that are closer than this one say little.
const SHORTEST_MEASURE: Duration = Duration::from_secs(1);
/// After a longer time, such as with the window minimized, the average says nothing about now.
const LONGEST_MEASURE: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct Seen {
    process: u32,
    door: Option<Door>,
    silent_checks: u32,
}

/// Where a server answers.
#[derive(Debug, Clone, Copy)]
struct Door {
    address: SocketAddr,
    /// From where the other computers can reach it.
    listens: Listens,
    /// With `enable-status=false`, the open port is the only sign.
    hides_status: bool,
    question: Question,
}

enum Found {
    /// The process exists. Its number tells one start from the next.
    Process {
        id: u32,
        door: Option<Door>,
        ready: Ready,
        players: Option<Players>,
        usage: Option<Usage>,
    },
    Settled(Status),
}

#[derive(PartialEq)]
enum Ready {
    No,
    /// Something answers at the door. It can be another server with the same port.
    Answered,
    /// Docker checked this container.
    Healthy,
}

impl Monitor {
    /// Looks at each server, and returns the results in the same order.
    /// `ports` has the servers that do not use the port in their files.
    pub fn check(
        &mut self,
        servers: &[Server],
        ports: &HashMap<PathBuf, u16>,
        docker: &Docker,
    ) -> Vec<Checked> {
        let uses = |runtime| servers.iter().any(|server| server.runtime == runtime);
        let java = if uses(Runtime::Native) {
            java_processes(&mut self.hidden).map(|java| self.measure(java))
        } else {
            Ok(Vec::new())
        };
        let containers = if uses(Runtime::Docker) {
            docker.containers()
        } else {
            Ok(Vec::new())
        };
        let found: Vec<_> = servers
            .iter()
            .map(|server| {
                let found = match server.runtime {
                    Runtime::Native => java.as_ref().map(|java| {
                        let seen = self.running.get(&server.path);
                        find_java(server, java, seen, ports.get(&server.path).copied())
                    }),
                    Runtime::Docker => containers
                        .as_ref()
                        .map(|containers| find_container(server, containers)),
                }
                .unwrap_or_else(|status| Found::Settled(status.clone()));
                (server.path.as_path(), found)
            })
            .collect();
        let processes: Vec<_> = found
            .iter()
            .map(|(_, found)| match found {
                Found::Process {
                    id,
                    door,
                    players,
                    usage,
                    ..
                } => (Some(*id), *door, players.clone(), *usage),
                Found::Settled(_) => (None, None, None, None),
            })
            .collect();
        let container = |server: &Server| docker::find(containers.as_ref().ok()?, server).cloned();
        self.settle(found)
            .into_iter()
            .zip(processes)
            .zip(servers)
            .map(
                |((status, (process, door, players, usage)), server)| Checked {
                    // The answer of a shared port can belong to another server
                    players: players.filter(|_| status == Status::Running),
                    status,
                    process,
                    port: door.map(|door| door.address.port()),
                    listens: door.map(|door| door.listens),
                    hides_status: door.is_some_and(|door| door.hides_status),
                    container: container(server),
                    usage,
                },
            )
            .collect()
    }

    /// What the open servers without Docker use now. It asks nothing to the servers, and the next
    /// check does not notice it.
    pub fn usages(&mut self, servers: &[Server]) -> Vec<(PathBuf, Usage)> {
        let java = java_processes(&mut self.hidden_from_usages).unwrap_or_default();
        let java = self.measure(java);
        let native = servers
            .iter()
            .filter(|server| server.runtime == Runtime::Native);
        native
            .filter_map(|server| {
                let is_here = |folder: &PathBuf| same_folder(folder, &server.path);
                let java = java
                    .iter()
                    .find(|java| java.folder.as_ref().is_some_and(is_here))?;
                Some((server.path.clone(), java.usage))
            })
            .collect()
    }

    /// The computer only tells the time that a process has used since it started, so the use of
    /// the processor comes from two checks.
    fn measure(&mut self, mut java: Vec<JavaProcess>) -> Vec<JavaProcess> {
        let now = Instant::now();
        let mut before = std::mem::take(&mut self.processor);
        for java in &mut java {
            let mut measured = Measured {
                cpu_ms: java.cpu_ms,
                at: now,
                permille: None,
            };
            // Another process can get the number of one that has ended, and starts from zero
            if let Some(last) = before.remove(&java.id)
                && last.cpu_ms <= java.cpu_ms
            {
                let time = now - last.at;
                if time < SHORTEST_MEASURE {
                    measured = last;
                } else if time <= LONGEST_MEASURE {
                    measured.permille = Some(permille(java.cpu_ms - last.cpu_ms, time));
                }
            }
            java.usage.cpu_permille = measured.permille;
            self.processor.insert(java.id, measured);
        }
        java
    }

    fn settle(&mut self, found: Vec<(&Path, Found)>) -> Vec<Status> {
        let mut servers_by_port = HashMap::new();
        for (_, found) in &found {
            if let Found::Process {
                door: Some(door), ..
            } = found
            {
                *servers_by_port.entry(door.address.port()).or_insert(0) += 1;
            }
        }
        found
            .into_iter()
            .map(|(server, found)| self.judge(server, found, &servers_by_port))
            .collect()
    }

    fn judge(
        &mut self,
        server: &Path,
        found: Found,
        servers_by_port: &HashMap<u16, u32>,
    ) -> Status {
        let (id, door, ready) = match found {
            Found::Process {
                id, door, ready, ..
            } => (id, door, ready),
            Found::Settled(status) => {
                // After an error, the server can still be the one that was running
                if !matches!(status, Status::Unknown(_)) {
                    self.running.remove(server);
                }
                return status;
            }
        };
        let shares_port =
            door.is_some_and(|door| servers_by_port.get(&door.address.port()) > Some(&1));
        let was_running = self
            .running
            .get(server)
            .is_some_and(|seen| seen.process == id);
        let ready = match ready {
            Ready::No => false,
            // Two servers with one port: the answer comes from the one that was running before
            Ready::Answered => !shares_port || was_running,
            Ready::Healthy => true,
        };
        if ready {
            let seen = Seen {
                process: id,
                door,
                silent_checks: 0,
            };
            self.running.insert(server.to_owned(), seen);
            return Status::Running;
        }
        match self.running.get_mut(server) {
            Some(seen) if seen.process == id => {
                seen.silent_checks += 1;
                if seen.silent_checks < SILENT_CHECKS {
                    Status::Running
                } else {
                    Status::Unknown(Reason::NotResponding)
                }
            }
            _ => Status::Starting,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JavaProcess {
    id: u32,
    /// The working folder, if the app can read it.
    folder: Option<PathBuf>,
    /// The time of all its threads together.
    cpu_ms: u64,
    usage: Usage,
}

/// What a server uses of the computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub memory_mb: u32,
    /// Thousandths of the whole processor. The first check has nothing to compare with.
    pub cpu_permille: Option<u32>,
    /// The maximum that the game got when the app started it.
    pub limit_mb: Option<u32>,
    /// In seconds since 1970.
    pub started: u64,
}

fn permille(cpu_ms: u64, time: Duration) -> u32 {
    let share = cpu_ms as f64 / time.as_millis() as f64 / processors();
    (share * 1000.0).round().clamp(0.0, 1000.0) as u32
}

/// The processors that programs see, with two for a core that runs two threads.
pub(crate) fn processors() -> f64 {
    thread::available_parallelism().map_or(1, usize::from) as f64
}

/// `hidden` has the processes that did not show it in the last check.
fn java_processes(hidden: &mut HashSet<u32>) -> Result<Vec<JavaProcess>, Status> {
    let mut system =
        System::new().map_err(|error| Status::Unknown(Reason::Other(error.to_string())))?;
    let names = ProcessRefreshKind::nothing().without_tasks();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, names);
    let mut java: Vec<_> = system
        .processes()
        .iter()
        .filter(|(_, process)| process.name().to_string_lossy().starts_with("java"))
        .map(|(id, _)| *id)
        .collect();
    java.sort_unstable();
    let mut attempts = 0;
    loop {
        // Only for Java, because the folder needs access to the memory of the process on Windows
        let folders = names.with_cwd(UpdateKind::Always).with_memory().with_cpu();
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&java), true, folders);
        let found: Vec<_> = java
            .iter()
            .filter_map(|id| {
                // A process that has just ended is no longer in the list
                let process = system.process(*id)?;
                // On Linux, it stays there without a folder until its parent notices the end
                let ended = [ProcessStatus::Zombie, ProcessStatus::Dead];
                let memory_mb = u32::try_from(process.memory() >> 20).unwrap_or(u32::MAX);
                (!ended.contains(&process.status())).then(|| JavaProcess {
                    id: id.as_u32(),
                    folder: process.cwd().map(Path::to_owned),
                    cpu_ms: process.accumulated_cpu_time(),
                    usage: Usage {
                        memory_mb,
                        cpu_permille: None,
                        limit_mb: None,
                        started: process.start_time(),
                    },
                })
            })
            .filter(|java| java.folder.is_some() || !is_in_container(java.id))
            .collect();
        let without_folder = || found.iter().filter(|java| java.folder.is_none());
        // A process has no folder for a moment while it starts or ends
        attempts += 1;
        if attempts == 5 || without_folder().all(|java| hidden.contains(&java.id)) {
            *hidden = without_folder().map(|java| java.id).collect();
            return Ok(found);
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// When a process started, if it is still open.
pub fn started(process: u32) -> Option<u64> {
    let id = Pid::from_u32(process);
    let mut system = System::new().ok()?;
    let nothing = ProcessRefreshKind::nothing().without_tasks();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, nothing);
    system.process(id).map(sysinfo::Process::start_time)
}

/// On Linux, the processes of the containers are also in the list of the computer.
fn is_in_container(process: u32) -> bool {
    fs::read_to_string(format!("/proc/{process}/cgroup")).is_ok_and(|text| {
        ["docker", "containerd", "libpod"]
            .iter()
            .any(|name| text.contains(name))
    })
}

/// Compares the real folders, because a program can write the same path in several ways.
pub(crate) fn same_folder(one: &Path, other: &Path) -> bool {
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

fn find_java(
    server: &Server,
    java: &[JavaProcess],
    seen: Option<&Seen>,
    port: Option<u16>,
) -> Found {
    let is_here = |folder: &PathBuf| same_folder(folder, &server.path);
    if let Some(java) = java
        .iter()
        .find(|java| java.folder.as_ref().is_some_and(is_here))
    {
        // A running server keeps its port, even if the user changes the file
        let door = seen
            .filter(|seen| seen.process == java.id)
            .and_then(|seen| seen.door)
            .unwrap_or_else(|| Door::of(server, port));
        let (ready, players) = door.ask();
        return Found::Process {
            id: java.id,
            door: Some(door),
            ready,
            players,
            usage: Some(java.usage),
        };
    }
    Found::Settled(if java.iter().any(|java| java.folder.is_none()) {
        Status::Unknown(Reason::HiddenJava)
    } else {
        Status::Stopped(None)
    })
}

fn find_container(server: &Server, containers: &[docker::Container]) -> Found {
    let Some(container) = docker::find(containers, server) else {
        // Without its Compose file, the app does not know which container to look for
        return Found::Settled(match server.problem {
            Some(_) => Status::Unknown(Reason::BrokenFile),
            None => Status::Stopped(None),
        });
    };
    match container.state.as_str() {
        "running" => {
            let door = server.port.map(|port| Door {
                address: (server.listens.from_here(), port).into(),
                listens: server.listens,
                hides_status: false,
                question: Question::of(server.minecraft_version.as_deref()),
            });
            let (answer, players) = door.map_or((Ready::No, None), Door::ask);
            // The image checks its health every 30 seconds, so the answer can arrive before
            let ready = if container.status.contains("(healthy)") {
                Ready::Healthy
            } else {
                answer
            };
            if ready == Ready::No && container.status.contains("(health: starting)") {
                return Found::Settled(Status::Starting);
            }
            Found::Process {
                id: 0,
                door,
                ready,
                players,
                usage: None,
            }
        }
        "restarting" => Found::Settled(Status::Starting),
        "paused" => Found::Settled(Status::Unknown(Reason::Paused)),
        _ => Found::Settled(Status::Stopped(None)),
    }
}

impl Door {
    /// Reads where a server without Docker listens.
    fn of(server: &Server, port: Option<u16>) -> Self {
        let text = properties::read(&server.path);
        let listens = properties::listens(&text);
        let port = port.unwrap_or_else(|| properties::port(&text));
        Self {
            address: (listens.from_here(), port).into(),
            listens,
            hides_status: properties::hides_status(&text),
            question: Question::of(server.minecraft_version.as_deref()),
        }
    }

    fn ask(self) -> (Ready, Option<Players>) {
        if self.hides_status {
            let is_open = ping::port_is_open(self.address);
            return (if is_open { Ready::Answered } else { Ready::No }, None);
        }
        let answer = match self.question {
            Question::Packet => ping::ask(self.address),
            old => ping::ask_old(self.address, old).map(Some),
        };
        match answer {
            Ok(players) => (Ready::Answered, players),
            Err(_) => (Ready::No, None),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        fs,
        io::{self, Read, Write},
        net::{TcpListener, TcpStream},
        path::Path,
        process::{Child, Command, Stdio},
        sync::{
            Arc,
            atomic::{AtomicU32, Ordering},
            mpsc,
        },
    };

    use super::*;
    use crate::scan;

    /// Not a test. A copy of this program with the name `java` runs it to look like a server.
    #[test]
    #[ignore = "the other tests run it as a separate process"]
    fn pretend_to_be_java() {
        println!("ready");
        let mut saves = true;
        // It ends with `stop`, or when the test that started it ends
        for line in std::io::stdin().lines() {
            let line = line.unwrap();
            if line == "stop" {
                println!("[Server thread/INFO]: Stopping server");
                break;
            }
            if line == "done" {
                println!("[Server thread/INFO]: Done (3.1s)! For help, type \"help\"");
            }
            if line == "horse" {
                println!(
                    "[Server thread/WARN]: Encountered an unexpected exception (vehicle of Steve) moved wrongly!"
                );
            }
            if line == "crash" {
                println!("[Server thread/ERROR]: Encountered an unexpected exception");
                break;
            }
            if line == "save-off" {
                saves = false;
                println!("[Server thread/INFO]: Automatic saving is now disabled");
            }
            if line == "save-on" {
                let text = if saves {
                    "Saving is already turned on"
                } else {
                    "Automatic saving is now enabled"
                };
                saves = true;
                println!("[Server thread/INFO]: {text}");
            }
            if line == "open rcon" {
                println!("[Server thread/INFO]: RCON running on 1");
            }
            println!("]: command {line}");
            if line == "save-all flush" {
                // A test can decide when the world is saved
                while Path::new("hold").exists() {
                    thread::sleep(Duration::from_millis(10));
                }
                // The game writes this file in each save
                if let Ok(level) = fs::read("world/level.dat") {
                    fs::write("world/level.dat", level).unwrap();
                }
                println!("[Server thread/INFO]: <Bob> ]: Saved the game");
                thread::sleep(Duration::from_millis(200));
                let answer = fs::read_to_string("answer");
                for text in answer.as_deref().unwrap_or("Saved the game").split('|') {
                    println!("[Server thread/INFO]: {text}");
                }
            }
        }
        thread::sleep(Duration::from_millis(300));
        println!("saved");
    }

    /// The command that runs a copy of this program with the name `java`.
    pub(crate) fn fake_java(programs: &Path) -> Command {
        let program = programs.join(format!("java{}", std::env::consts::EXE_SUFFIX));
        if !program.exists() {
            let this = std::env::current_exe().unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(this, &program).unwrap();
            #[cfg(not(unix))]
            fs::copy(this, &program).unwrap();
        }
        let mut command = Command::new(program);
        command
            .args(["--ignored", "--exact", "--nocapture"])
            .arg("status::tests::pretend_to_be_java");
        command
    }

    struct Java(Child);

    impl Java {
        fn start(folder: &Path, programs: &Path) -> Self {
            let mut child = fake_java(programs)
                .current_dir(folder)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
            Self(child)
        }
    }

    impl Drop for Java {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Answers like a Minecraft server until it is dropped.
    pub(crate) struct Answers(Option<thread::JoinHandle<()>>, mpsc::Sender<()>);

    fn answer(mut stream: TcpStream, text: &str) -> io::Result<()> {
        stream.set_nonblocking(false)?;
        let mut length = [0];
        stream.read_exact(&mut length)?;
        let mut handshake = vec![0; length[0].into()];
        stream.read_exact(&mut handshake)?;
        assert_eq!(handshake.last(), Some(&1), "asks for the status");
        let mut request = [0; 2];
        stream.read_exact(&mut request)?;
        assert_eq!(request, [1, 0]);
        let length = text.len() as u8;
        stream.write_all(&[length + 2, 0, length])?;
        stream.write_all(text.as_bytes())
    }

    impl Answers {
        pub(crate) fn on(listener: &TcpListener) -> Self {
            Self::with(
                listener,
                r#"{"version":{"name":"1.21.4"},"players":{"online":1,"max":5},"description":"Friends"}"#,
            )
        }

        pub(crate) fn with(listener: &TcpListener, text: &'static str) -> Self {
            Self::with_text(listener, || text.to_owned())
        }

        pub(crate) fn with_players(listener: &TcpListener, online: Arc<AtomicU32>) -> Self {
            Self::with_text(listener, move || {
                let online = online.load(Ordering::SeqCst);
                format!(r#"{{"players":{{"online":{online},"max":5}}}}"#)
            })
        }

        /// The text is short, so that its length is one byte.
        fn with_text(listener: &TcpListener, text: impl Fn() -> String + Send + 'static) -> Self {
            Self::each(listener, move |stream| answer(stream, &text()))
        }

        /// As a server of Minecraft 1.4.7 with a player.
        pub(crate) fn of_1_4(listener: &TcpListener) -> Self {
            Self::each(listener, |mut stream| {
                stream.set_nonblocking(false)?;
                // All of it, or the end of this stream would take the answer with it
                let _ = stream.read(&mut [0; 256])?;
                let text: Vec<u16> = "§1\x0051\x001.4.7\0A\x001\x0020".encode_utf16().collect();
                let mut bytes = vec![0xff];
                bytes.extend((text.len() as u16).to_be_bytes());
                bytes.extend(text.into_iter().flat_map(u16::to_be_bytes));
                stream.write_all(&bytes)
            })
        }

        fn each(
            listener: &TcpListener,
            reply: impl Fn(TcpStream) -> io::Result<()> + Send + 'static,
        ) -> Self {
            let listener = listener.try_clone().unwrap();
            listener.set_nonblocking(true).unwrap();
            let (stop, stopped) = mpsc::channel();
            let thread = thread::spawn(move || {
                while stopped.try_recv().is_err() {
                    if let Ok((stream, _)) = listener.accept() {
                        // Another test can look whether this port is free
                        let _ = reply(stream);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            });
            Self(Some(thread), stop)
        }
    }

    impl Drop for Answers {
        fn drop(&mut self) {
            let _ = self.1.send(());
            let _ = self.0.take().unwrap().join();
        }
    }

    #[test]
    fn follows_a_server_without_docker() {
        let programs = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let folder = root.path().join("mi server ñ");
        // Every server has the same port, so the port does not tell which one is running
        for folder in [&folder, &root.path().join("otro")] {
            fs::create_dir(folder).unwrap();
            fs::write(
                folder.join("server.properties"),
                format!("server-port={port}"),
            )
            .unwrap();
        }
        let servers = scan(root.path()).unwrap();
        let mut monitor = Monitor::default();
        let mut check = || {
            let found = monitor.check(&servers, &HashMap::new(), &Docker::default());
            <[Status; 2]>::try_from(Vec::from_iter(found.into_iter().map(|found| found.status)))
                .unwrap()
        };
        let silent = Status::Unknown(Reason::NotResponding);
        assert_eq!(check(), [Status::Stopped(None), Status::Stopped(None)]);

        let java = Java::start(&folder, programs.path());
        assert_eq!(check(), [Status::Starting, Status::Stopped(None)]);
        assert_eq!(check(), [Status::Starting, Status::Stopped(None)]);

        let answers = Answers::on(&listener);
        until(|| check() == [Status::Running, Status::Stopped(None)]);

        // The second server cannot use the port, so the answer is not its own
        let other = Java::start(&root.path().join("otro"), programs.path());
        assert_eq!(check(), [Status::Running, Status::Starting]);
        drop(other);
        drop(answers);

        // One slow answer is not a problem yet
        assert_eq!(check(), [Status::Running, Status::Stopped(None)]);
        assert_eq!(check(), [Status::Running, Status::Stopped(None)]);
        assert_eq!(check(), [silent, Status::Stopped(None)]);

        let answers = Answers::on(&listener);
        until(|| check() == [Status::Running, Status::Stopped(None)]);
        drop(answers);

        // Another process in the same folder is a new start
        drop(java);
        let java = Java::start(&folder, programs.path());
        assert_eq!(check(), [Status::Starting, Status::Stopped(None)]);

        // The new port and the hidden status only apply after a restart
        let answers = Answers::on(&listener);
        until(|| check() == [Status::Running, Status::Stopped(None)]);
        let new_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = new_listener.local_addr().unwrap().port();
        let text = format!("server-port={port}\nserver-ip=0.0.0.0\nenable-status=false");
        fs::write(folder.join("server.properties"), text).unwrap();
        for _ in 0..SILENT_CHECKS {
            assert_eq!(check(), [Status::Running, Status::Stopped(None)]);
        }
        drop(answers);
        drop(java);
        let java = Java::start(&folder, programs.path());
        assert_eq!(check(), [Status::Running, Status::Stopped(None)]);

        drop(java);
        assert_eq!(check(), [Status::Stopped(None), Status::Stopped(None)]);
    }

    /// Waits for a program that sends enough to fill `message`. Other tests can connect only to
    /// see whether the port is free.
    pub(crate) fn accept(listener: &TcpListener, message: &mut [u8]) -> TcpStream {
        loop {
            let (mut stream, _) = listener.accept().unwrap();
            if stream.read_exact(message).is_ok() {
                return stream;
            }
        }
    }

    /// Waits for a program that needs time on a busy computer. With all the tests at once, Windows
    /// needs some seconds only to open the first one.
    pub(crate) fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..600 {
            if done() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("it took too long");
    }

    #[test]
    fn does_not_call_a_server_stopped_when_a_java_process_is_hidden() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("mc")).unwrap();
        fs::write(root.path().join("mc/server.jar"), "").unwrap();
        let server = &scan(root.path()).unwrap()[0];
        let judge = |java: &[JavaProcess]| {
            Monitor::default().settle(vec![(&server.path, find_java(server, java, None, None))])
        };
        let java = |id, folder| JavaProcess {
            id,
            folder,
            cpu_ms: 0,
            usage: Usage::default(),
        };
        let elsewhere = java(7, Some(root.path().to_owned()));
        assert_eq!(
            judge(std::slice::from_ref(&elsewhere)),
            [Status::Stopped(None)]
        );
        assert_eq!(
            judge(&[elsewhere, java(8, None)]),
            [Status::Unknown(Reason::HiddenJava)]
        );
    }

    #[test]
    fn measures_the_processor_between_two_checks() {
        let mut monitor = Monitor::default();
        let mut measure = |id, cpu_ms| {
            let java = JavaProcess {
                id,
                folder: None,
                cpu_ms,
                usage: Usage::default(),
            };
            let last = monitor.measure(vec![java]);
            // The next check happens two seconds later
            for measured in monitor.processor.values_mut() {
                measured.at -= Duration::from_secs(2);
            }
            last[0].usage.cpu_permille
        };
        let one_processor = (1000.0 / processors()).round() as u32;
        assert_eq!(measure(7, 5000), None);
        assert!(measure(7, 7000).unwrap().abs_diff(one_processor) <= 2);
        assert_eq!(measure(7, 7000), Some(0));
        // Another process with the same number, and then with another one
        assert_eq!(measure(7, 10), None);
        assert_eq!(measure(8, 20), None);

        // Two checks almost at once give the same result, and an old one gives none
        for (age, permille) in [(0, Some(42)), (60, None)] {
            let measured = Measured {
                cpu_ms: 10,
                at: Instant::now() - Duration::from_secs(age),
                permille: Some(42),
            };
            monitor.processor.insert(9, measured);
            let java = JavaProcess {
                id: 9,
                folder: None,
                cpu_ms: 500,
                usage: Usage::default(),
            };
            let measured = monitor.measure(vec![java]);
            assert_eq!(measured[0].usage.cpu_permille, permille);
        }
    }

    fn docker_server(root: &Path, compose: &str) -> Server {
        fs::write(root.join("compose.yaml"), compose).unwrap();
        scan(root.parent().unwrap()).unwrap().remove(0)
    }

    fn container(folder: &Path, state: &str, status: &str) -> [docker::Container; 1] {
        [docker::Container {
            name: "survival".into(),
            state: state.into(),
            status: status.into(),
            service: "mc".into(),
            project: "mc".into(),
            folder: folder.to_owned(),
        }]
    }

    #[test]
    fn reads_the_state_of_a_container() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("survival");
        fs::create_dir(&folder).unwrap();
        let server = docker_server(
            &folder,
            "services: { mc: { image: itzg/minecraft-server } }",
        );
        let mut monitor = Monitor::default();
        let mut judge = |state: &str, status: &str| {
            let found = find_container(&server, &container(&folder, state, status));
            monitor.settle(vec![(&folder, found)]).remove(0)
        };
        let silent = Status::Unknown(Reason::NotResponding);
        for (state, status, expected) in [
            ("created", "Created", Status::Stopped(None)),
            ("running", "Up 3 minutes (unhealthy)", Status::Starting),
            ("running", "Up 4 minutes (healthy)", Status::Running),
            ("running", "Up 9 minutes (unhealthy)", Status::Running),
            ("running", "Up 9 minutes (unhealthy)", Status::Running),
            ("running", "Up 9 minutes (unhealthy)", silent),
            (
                "running",
                "Up 1 second (health: starting)",
                Status::Starting,
            ),
            ("running", "Up 3 minutes (unhealthy)", Status::Starting),
            (
                "restarting",
                "Restarting (1) 5 seconds ago",
                Status::Starting,
            ),
            (
                "paused",
                "Up 9 minutes (Paused)",
                Status::Unknown(Reason::Paused),
            ),
            ("exited", "Exited (0) 1 second ago", Status::Stopped(None)),
        ] {
            assert_eq!(judge(state, status), expected, "{state}: {status}");
        }

        let broken = docker_server(&folder, "services: [unclosed");
        let found = find_container(&broken, &container(Path::new("/other"), "running", "Up"));
        assert_eq!(
            monitor.settle(vec![(&folder, found)]),
            [Status::Unknown(Reason::BrokenFile)]
        );
    }

    #[test]
    fn a_healthy_container_does_not_answer_for_another_server() {
        let door = Some(Door {
            address: ([127, 0, 0, 1], 25565).into(),
            listens: Listens::Everywhere,
            hides_status: false,
            question: Question::default(),
        });
        let process = |ready| Found::Process {
            id: 1,
            door,
            ready,
            players: None,
            usage: None,
        };
        let found = vec![
            (Path::new("docker"), process(Ready::Healthy)),
            (Path::new("native"), process(Ready::Answered)),
        ];
        assert_eq!(
            Monitor::default().settle(found),
            [Status::Running, Status::Starting]
        );
    }
}
