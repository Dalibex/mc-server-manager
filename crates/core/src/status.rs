use std::{
    collections::HashMap,
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use serde::Serialize;
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

use crate::{Runtime, Server, docker, ping, properties};

/// What a server is doing now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "camelCase")]
pub enum Status {
    /// Players can join.
    Running,
    Starting,
    Stopped(Option<Reason>),
    Unknown(Reason),
}

/// The interface translates each reason. `Other` has the text of another program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "camelCase")]
pub enum Reason {
    NotResponding,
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

/// Finds out what each server is doing. It remembers which ones were running, because a server
/// that does not answer can be one that starts or one that hangs.
#[derive(Debug, Default)]
pub struct Monitor {
    running: HashMap<PathBuf, Seen>,
}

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
    /// With `enable-status=false`, the open port is the only sign.
    hides_status: bool,
}

enum Found {
    /// The process exists. Its number tells one start from the next.
    Process {
        id: u32,
        door: Option<Door>,
        ready: Ready,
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
    /// Returns one status for each server, in the same order.
    pub fn check(&mut self, servers: &[Server]) -> Vec<Status> {
        let uses = |runtime| servers.iter().any(|server| server.runtime == runtime);
        let java = if uses(Runtime::Native) {
            java_processes()
        } else {
            Ok(Vec::new())
        };
        let containers = if uses(Runtime::Docker) {
            docker::containers()
        } else {
            Ok(Vec::new())
        };
        let found = servers
            .iter()
            .map(|server| {
                let found = match server.runtime {
                    Runtime::Native => java
                        .as_ref()
                        .map(|java| find_java(server, java, self.running.get(&server.path))),
                    Runtime::Docker => containers
                        .as_ref()
                        .map(|containers| find_container(server, containers)),
                }
                .unwrap_or_else(|status| Found::Settled(status.clone()));
                (server.path.as_path(), found)
            })
            .collect();
        self.settle(found)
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
            Found::Process { id, door, ready } => (id, door, ready),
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

/// The number of each Java process and its working folder, if the app can read it.
fn java_processes() -> Result<Vec<(u32, Option<PathBuf>)>, Status> {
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
    // Only for Java, because the folder needs access to the memory of the process on Windows
    let folders = names.with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&java), true, folders);
    Ok(java
        .iter()
        .filter_map(|id| {
            // A process that has just ended is no longer in the list
            let process = system.process(*id)?;
            // On Linux, it stays there without a folder until its parent notices the end
            let ended = [ProcessStatus::Zombie, ProcessStatus::Dead].contains(&process.status());
            (!ended).then(|| (id.as_u32(), process.cwd().map(Path::to_owned)))
        })
        .filter(|(id, folder)| folder.is_some() || !is_in_container(*id))
        .collect())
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

fn find_java(server: &Server, java: &[(u32, Option<PathBuf>)], seen: Option<&Seen>) -> Found {
    let is_here = |folder: &PathBuf| same_folder(folder, &server.path);
    if let Some((id, _)) = java
        .iter()
        .find(|(_, folder)| folder.as_ref().is_some_and(is_here))
    {
        // A running server keeps its port, even if the user changes the file
        let door = seen
            .filter(|seen| seen.process == *id)
            .and_then(|seen| seen.door)
            .unwrap_or_else(|| Door::of(server));
        return Found::Process {
            id: *id,
            door: Some(door),
            ready: door.ask(),
        };
    }
    Found::Settled(if java.iter().any(|(_, folder)| folder.is_none()) {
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
                address: (Ipv4Addr::LOCALHOST, port).into(),
                hides_status: false,
            });
            let ready = if container.status.contains("(healthy)") {
                Ready::Healthy
            } else {
                // The image checks its health every 30 seconds, so ask the server too
                door.map_or(Ready::No, Door::ask)
            };
            if ready == Ready::No && container.status.contains("(health: starting)") {
                return Found::Settled(Status::Starting);
            }
            Found::Process { id: 0, door, ready }
        }
        "restarting" => Found::Settled(Status::Starting),
        "paused" => Found::Settled(Status::Unknown(Reason::Paused)),
        _ => Found::Settled(Status::Stopped(None)),
    }
}

impl Door {
    /// Reads where a server without Docker listens.
    fn of(server: &Server) -> Self {
        let text = properties::read(&server.path);
        let ip = properties::get(&text, "server-ip")
            .and_then(|ip| ip.parse().ok())
            .filter(|ip: &IpAddr| !ip.is_unspecified())
            .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        Self {
            address: SocketAddr::new(ip, properties::port(&text)),
            hides_status: properties::get(&text, "enable-status") == Some("false"),
        }
    }

    fn ask(self) -> Ready {
        let answers = if self.hides_status {
            ping::port_is_open(self.address)
        } else {
            ping::answers(self.address)
        };
        if answers { Ready::Answered } else { Ready::No }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        path::Path,
        process::{Child, Command, Stdio},
        sync::mpsc,
        thread,
        time::Duration,
    };

    use super::*;
    use crate::scan;

    /// Not a test. A copy of this program with the name `java` runs it to look like a server.
    #[test]
    #[ignore = "the other tests run it as a separate process"]
    fn pretend_to_be_java() {
        println!("ready");
        // It ends when the test that started it ends
        let _ = std::io::stdin().read(&mut [0]);
    }

    struct Java(Child);

    impl Java {
        fn start(folder: &Path, programs: &Path) -> Self {
            let program = programs.join(format!("java{}", std::env::consts::EXE_SUFFIX));
            if !program.exists() {
                let this = std::env::current_exe().unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink(this, &program).unwrap();
                #[cfg(not(unix))]
                fs::copy(this, &program).unwrap();
            }
            let mut child = Command::new(program)
                .args(["--ignored", "--exact", "--nocapture"])
                .arg("status::tests::pretend_to_be_java")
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
    struct Answers(Option<thread::JoinHandle<()>>, mpsc::Sender<()>);

    impl Answers {
        fn on(listener: &TcpListener) -> Self {
            let listener = listener.try_clone().unwrap();
            listener.set_nonblocking(true).unwrap();
            let (stop, stopped) = mpsc::channel();
            let thread = thread::spawn(move || {
                while stopped.try_recv().is_err() {
                    if let Ok((mut stream, _)) = listener.accept() {
                        stream.set_nonblocking(false).unwrap();
                        let mut length = [0];
                        stream.read_exact(&mut length).unwrap();
                        let mut handshake = vec![0; length[0].into()];
                        stream.read_exact(&mut handshake).unwrap();
                        assert_eq!(handshake.last(), Some(&1), "asks for the status");
                        let mut request = [0; 2];
                        stream.read_exact(&mut request).unwrap();
                        assert_eq!(request, [1, 0]);
                        stream.write_all(b"\x04\x00\x02{}").unwrap();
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
        let mut check = || <[Status; 2]>::try_from(monitor.check(&servers)).unwrap();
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

    /// Waits for a program that needs time on a busy computer.
    fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..20 {
            if done() {
                return;
            }
        }
        panic!("it took too long");
    }

    #[test]
    fn does_not_call_a_server_stopped_when_a_java_process_is_hidden() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("mc")).unwrap();
        fs::write(root.path().join("mc/server.jar"), "").unwrap();
        let server = &scan(root.path()).unwrap()[0];
        let judge = |java: &[(u32, Option<PathBuf>)]| {
            Monitor::default().settle(vec![(&server.path, find_java(server, java, None))])
        };
        let elsewhere = Some(root.path().to_owned());
        assert_eq!(judge(&[(7, elsewhere.clone())]), [Status::Stopped(None)]);
        assert_eq!(
            judge(&[(7, elsewhere), (8, None)]),
            [Status::Unknown(Reason::HiddenJava)]
        );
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
            address: (Ipv4Addr::LOCALHOST, 25565).into(),
            hides_status: false,
        });
        let process = |ready| Found::Process { id: 1, door, ready };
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
