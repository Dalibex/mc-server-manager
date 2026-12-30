use std::{
    io::{self, Read},
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use crate::{
    Server,
    status::{Reason, Status, same_folder},
};

const LIMIT: Duration = Duration::from_secs(5);
const FORMAT: &str = "{{.Names}}\t{{.State}}\t{{.Status}}\t{{.Label \"com.docker.compose.service\"}}\t{{.Label \"com.docker.compose.project.working_dir\"}}";

#[derive(Debug)]
pub struct Container {
    pub name: String,
    pub state: String,
    pub status: String,
    /// The name in the Compose file that created it.
    pub service: String,
    /// The folder of that Compose file.
    pub folder: PathBuf,
}

/// Lists all the containers. The error is the status of every server with Docker.
pub fn containers() -> Result<Vec<Container>, Status> {
    let mut command = Command::new("docker");
    command.args(["ps", "--all", "--format", FORMAT]);
    match output_within(&mut command, LIMIT) {
        Ok(output) if output.status.success() => Ok(read(&String::from_utf8_lossy(&output.stdout))),
        Ok(output) => Err(explain(&String::from_utf8_lossy(&output.stderr))),
        Err(error) => Err(match error.kind() {
            io::ErrorKind::NotFound => Status::Unknown(Reason::DockerMissing),
            io::ErrorKind::TimedOut => Status::Unknown(Reason::DockerSilent),
            _ => Status::Unknown(Reason::Other(error.to_string())),
        }),
    }
}

/// Finds the container of a server, by its Compose file or by its name.
pub fn find<'a>(containers: &'a [Container], server: &Server) -> Option<&'a Container> {
    let same_file = |container: &&Container| {
        Some(container.service.as_str()) == server.service.as_deref()
            && same_folder(&container.folder, &server.path)
    };
    // A copy of the folder has the same name inside, but the container belongs to the original
    let same_name = |container: &&Container| {
        Some(container.name.as_str()) == server.container.as_deref()
            && (same_folder(&container.folder, &server.path) || !container.folder.is_dir())
    };
    let is_off = |container: &&Container| {
        !["running", "restarting", "paused"].contains(&container.state.as_str())
    };
    containers
        .iter()
        .filter(same_file)
        .min_by_key(is_off)
        .or_else(|| containers.iter().find(same_name))
}

fn read(output: &str) -> Vec<Container> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::to_owned);
            Some(Container {
                name: fields.next()?,
                state: fields.next()?,
                status: fields.next()?,
                service: fields.next()?,
                folder: fields.next()?.into(),
            })
        })
        .collect()
}

/// Turns the error text of the `docker` command into a status.
fn explain(error: &str) -> Status {
    let closed = [
        "cannot find the file specified",
        "no such file or directory",
        "connection refused",
        "cannot connect to the docker daemon",
        "docker daemon is not running",
    ];
    let text = error.to_lowercase();
    // With any other error, the servers may be running
    if !text.contains("denied") && closed.iter().any(|sign| text.contains(sign)) {
        Status::Stopped(Some(Reason::DockerStopped))
    } else {
        Status::Unknown(Reason::Other(error.trim().to_owned()))
    }
}

/// Runs a command and ends it if it takes too long. Docker can hang while it starts.
fn output_within(command: &mut Command, limit: Duration) -> io::Result<Output> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without this flag, a console window appears for a moment
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());
    let deadline = Instant::now() + limit;
    let receive = |stream: Receiver<Vec<u8>>| {
        stream.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    };
    let (Ok(stdout), Ok(stderr)) = (receive(stdout), receive(stderr)) else {
        let _ = child.kill();
        child.wait()?;
        return Err(io::ErrorKind::TimedOut.into());
    };
    Ok(Output {
        status: child.wait()?,
        stdout,
        stderr,
    })
}

fn read_in_background(stream: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stream) = stream {
            let _ = stream.read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_server_among_the_other_containers() {
        let root = tempfile::tempdir().unwrap();
        for folder in ["original", "copy"] {
            std::fs::create_dir(root.path().join(folder)).unwrap();
            std::fs::write(
                root.path().join(folder).join("compose.yaml"),
                "services:\n  mc:\n    image: itzg/minecraft-server\n    container_name: survival\n",
            )
            .unwrap();
        }
        let [copy, original] = &crate::scan(root.path()).unwrap()[..] else {
            panic!("there are two servers");
        };
        let find = |lines: &[&str], server| {
            let folder = original.path.display().to_string();
            let containers = read(&lines.join("\n").replace("HERE", &folder));
            assert_eq!(containers.len(), lines.len());
            find(&containers, server).map(|container| container.status.clone())
        };
        let up = Some("Up 2 hours (healthy)".to_owned());

        // The backups come from the same file, and `docker compose run` leaves old containers
        let lines = [
            "backups\trunning\tUp 2 hours\tbackups\tHERE",
            "run-1\texited\tExited (0) 1 hour ago\tmc\tHERE",
            "survival\trunning\tUp 2 hours (healthy)\tmc\tHERE",
            "other\tcreated\tCreated\t\t",
        ];
        assert_eq!(find(&lines, original), up);
        assert_eq!(find(&lines, copy), None);

        // The user moved the folder after the container was created
        let moved = ["survival\trunning\tUp 2 hours (healthy)\tmc\t/moved/from/here"];
        assert_eq!(find(&moved, original), up);

        // The user gave the service another name in the file after that
        let renamed = ["survival\trunning\tUp 2 hours (healthy)\told-name\tHERE"];
        assert_eq!(find(&renamed, original), up);
        assert_eq!(find(&renamed, copy), None);
    }

    #[test]
    fn tells_a_closed_docker_from_other_errors() {
        for closed in [
            "failed to connect to the docker API at npipe:////./pipe/dockerDesktopLinuxEngine; check if the path is correct and if the daemon is running: open //./pipe/dockerDesktopLinuxEngine: The system cannot find the file specified.",
            "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
        ] {
            assert_eq!(
                explain(closed),
                Status::Stopped(Some(Reason::DockerStopped))
            );
        }
        // The servers can be running in these cases
        for other in [
            "permission denied while trying to connect to the docker API at unix:///var/run/docker.sock",
            "error during connect: Get \"http://%2F%2F.%2Fpipe%2FdockerDesktopLinuxEngine/v1.51/containers/json\": EOF",
        ] {
            assert_eq!(
                explain(&format!("{other}\n")),
                Status::Unknown(Reason::Other(other.to_owned()))
            );
        }
    }

    #[test]
    fn ends_a_command_that_takes_too_long() {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("ping");
            command.args(["-n", "30", "127.0.0.1"]);
            command
        } else {
            let mut command = Command::new("sleep");
            command.arg("30");
            command
        };
        let start = Instant::now();
        let error = output_within(&mut command, Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
