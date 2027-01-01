use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;

use crate::{
    Server,
    process::output_within,
    status::{Reason, Status, processors, same_folder},
};

/// For a question that Docker answers at once.
const SHORT: Duration = Duration::from_secs(5);
/// To download an image.
const LONG: Duration = Duration::from_secs(60 * 60);
/// Docker ends the process when this time is over, and the world would lose data. The app
/// offers to do it much earlier, but only the user decides.
const STOP_SECONDS: &str = "3600";
const FORMAT: &str = "{{.Names}}\t{{.State}}\t{{.Status}}\t{{.Label \"com.docker.compose.service\"}}\t{{.Label \"com.docker.compose.project\"}}\t{{.Label \"com.docker.compose.project.working_dir\"}}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    pub name: String,
    pub state: String,
    pub status: String,
    /// The name in the Compose file that created it.
    pub service: String,
    /// Compose finds its containers by this name, and two folders can have the same one.
    pub project: String,
    /// The folder of that Compose file.
    pub folder: PathBuf,
}

/// The interface explains it.
const SAME_PROJECT: &str = "code:sameProject";

/// The `docker` command.
#[derive(Debug, Clone)]
pub struct Docker(OsString);

impl Default for Docker {
    fn default() -> Self {
        Self("docker".into())
    }
}

impl Docker {
    #[cfg(test)]
    pub fn at(program: &Path) -> Self {
        Self(program.into())
    }

    /// Lists all the containers. The error is the status of every server with Docker.
    pub fn containers(&self) -> Result<Vec<Container>, Status> {
        let mut command = Command::new(&self.0);
        command.args(["ps", "--all", "--format", FORMAT]);
        match output_within(&mut command, SHORT) {
            Ok(output) if output.status.success() => {
                Ok(read(&String::from_utf8_lossy(&output.stdout)))
            }
            Ok(output) => Err(explain(&String::from_utf8_lossy(&output.stderr))),
            Err(error) => Err(match error.kind() {
                io::ErrorKind::NotFound => Status::Unknown(Reason::DockerMissing),
                io::ErrorKind::TimedOut => Status::Unknown(Reason::DockerSilent),
                _ => Status::Unknown(Reason::Other(error.to_string())),
            }),
        }
    }

    /// Creates and starts the containers of a Compose file, and downloads what is missing.
    pub fn start(&self, folder: &Path) -> Result<(), String> {
        self.check(folder)?;
        self.compose(folder, &["up", "--detach"])
    }

    /// Says why a Compose file could not start, also while its containers run.
    pub fn check(&self, folder: &Path) -> Result<(), String> {
        let config = ["compose", "config", "--format", "json"];
        let config: Value = serde_json::from_str(&self.run(Some(folder), config, SHORT)?)
            .map_err(|error| error.to_string())?;
        let containers = self.containers().map_err(|_| "docker ps".to_owned())?;
        // Compose would replace the containers of the other folder, even if they are running
        let is_other = |container: &Container| {
            // A folder that is not there was moved, unless its container is running
            Some(container.project.as_str()) == config["name"].as_str()
                && (container.folder.is_dir() || container.state == "running")
                && !same_folder(&container.folder, folder)
        };
        if containers.iter().any(is_other) {
            return Err(SAME_PROJECT.into());
        }
        Ok(())
    }

    /// Saves the world and stops the containers of a Compose file.
    pub fn stop(&self, folder: &Path, container: &Container) -> Result<(), String> {
        let name = &container.name;
        // The image waits only one minute for the server, so save most of the world before.
        // Without RCON it fails, and the server still saves when it stops.
        let _ = self.command(name, "save-all flush", Duration::from_secs(3 * 60));
        // Without a project, Compose did not create it
        if !container.project.is_empty() {
            // The folder can have another name since then
            let project = ["--project-name", &container.project];
            let stop = ["stop", "--timeout", STOP_SECONDS];
            self.compose(folder, &[&project[..], &stop[..]].concat())?;
        }
        // Compose does not see it if its service has another name now. It does nothing if the
        // container has stopped.
        let stop = ["stop", "-t", STOP_SECONDS, name];
        self.run(None, stop, LONG + LONG).map(drop)
    }

    /// Runs a command of the game and returns its answer. The image has RCON on by default.
    pub fn command(&self, container: &str, text: &str, limit: Duration) -> Result<String, String> {
        self.run(None, ["exec", container, "rcon-cli", text], limit)
    }

    /// When the container started. It changes if the container closes and opens again.
    pub fn started(&self, container: &str) -> Result<String, String> {
        let started = ["inspect", "--format", "{{.State.StartedAt}}", container];
        self.run(None, started, SHORT)
    }

    /// Docker needs one or two seconds to measure a container.
    pub fn usage(&self, container: &str) -> Result<DockerUsage, String> {
        let format = "{{.CPUPerc}}\t{{.MemUsage}}";
        let stats = ["stats", "--no-stream", "--format", format, container];
        let started = self.started(container)?;
        let stats = self.run(None, stats, SHORT + SHORT)?;
        let (cpu, memory) = stats.split_once('\t').unwrap_or_default();
        let (used, limit) = memory.split_once('/').unwrap_or_default();
        Ok(DockerUsage {
            started,
            memory_mb: megabytes(used),
            memory_limit_mb: megabytes(limit),
            cpu_permille: permille(cpu, processors()),
        })
    }

    /// The command that writes the console of a container until it stops.
    pub fn logs(&self, container: &str) -> Command {
        let mut command = Command::new(&self.0);
        command.args(["logs", "--follow", "--tail", "500", container]);
        command
    }

    /// Removes the closed containers of a Compose file. Its volumes stay, because they can have a world.
    pub fn remove(&self, folder: &Path, container: &Container) -> Result<(), String> {
        // Without a project, Compose did not create it
        if !container.project.is_empty() {
            let project = ["--project-name", &container.project];
            let down = ["down", "--timeout", STOP_SECONDS];
            self.compose(folder, &[&project[..], &down[..]].concat())?;
        }
        // Compose does not see it if its service has another name now. Docker refuses an open one.
        let left = self.containers().map_err(|_| "docker ps".to_owned())?;
        if left.iter().any(|one| one.name == container.name) {
            self.run(None, ["rm", &container.name], LONG)?;
        }
        Ok(())
    }

    /// Whether one of these containers keeps something in a volume without a name of its own. Nobody
    /// finds it after the container goes, and Docker deletes it in its next cleaning.
    pub fn has_nameless_volume(&self, containers: &[&Container]) -> Result<bool, String> {
        if containers.is_empty() {
            return Ok(false);
        }
        let format = "{{range .Mounts}}{{println .Type .Name}}{{end}}";
        let inspect = ["inspect", "--type", "container", "--format", format];
        let names = containers.iter().map(|one| one.name.as_str());
        let mounts = self.run(None, inspect.into_iter().chain(names), SHORT)?;
        let is_nameless =
            |name: &str| name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit());
        Ok(mounts
            .lines()
            .filter_map(|line| line.trim().strip_prefix("volume "))
            .any(is_nameless))
    }

    /// Ends the process without saving.
    pub fn kill(&self, container: &str) -> Result<(), String> {
        self.run(None, ["kill", container], SHORT).map(drop)
    }

    fn compose(&self, folder: &Path, arguments: &[&str]) -> Result<(), String> {
        let plain = ["compose", "--ansi", "never", "--progress", "plain"];
        let arguments = plain.iter().chain(arguments);
        self.run(Some(folder), arguments, LONG + LONG).map(drop)
    }

    /// Returns the output, or the text of the error.
    fn run(
        &self,
        folder: Option<&Path>,
        arguments: impl IntoIterator<Item = impl AsRef<OsStr>>,
        limit: Duration,
    ) -> Result<String, String> {
        let mut command = Command::new(&self.0);
        command.args(arguments);
        if let Some(folder) = folder {
            command.current_dir(folder);
        }
        let output = output_within(&mut command, limit).map_err(|error| error.to_string())?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerUsage {
    pub memory_mb: Option<u32>,
    /// What the container can use. Without a limit of its own, all the memory of Docker.
    pub memory_limit_mb: Option<u32>,
    /// Thousandths of the whole processor.
    pub cpu_permille: Option<u32>,
    /// A date in the format of Docker, such as 2026-12-30T10:00:00.5Z.
    pub started: String,
}

/// Reads a text such as `150.25%`, where 100 % is one of the processors.
fn permille(text: &str, processors: f64) -> Option<u32> {
    let percent: f64 = text.trim().strip_suffix('%')?.parse().ok()?;
    let share = percent * 10.0 / processors;
    share
        .is_finite()
        .then(|| share.round().clamp(0.0, 1000.0) as u32)
}

/// Reads a text such as `1.5GiB`.
fn megabytes(text: &str) -> Option<u32> {
    let amount = text.trim();
    let unit = amount.trim_start_matches(|letter: char| letter.is_ascii_digit() || letter == '.');
    let number: f64 = amount.strip_suffix(unit)?.parse().ok()?;
    let factor = match unit {
        "KiB" => 1.0 / 1024.0,
        "MiB" => 1.0,
        "GiB" => 1024.0,
        "TiB" => 1024.0 * 1024.0,
        _ => return None,
    };
    // A number that is too large becomes the largest one
    Some((number * factor).round() as u32)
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
                project: fields.next()?,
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
            "backups\trunning\tUp 2 hours\tbackups\tmc\tHERE",
            "run-1\texited\tExited (0) 1 hour ago\tmc\tmc\tHERE",
            "survival\trunning\tUp 2 hours (healthy)\tmc\tmc\tHERE",
            "other\tcreated\tCreated\t\t\t",
        ];
        assert_eq!(find(&lines, original), up);
        assert_eq!(find(&lines, copy), None);

        // The user moved the folder after the container was created
        let moved = ["survival\trunning\tUp 2 hours (healthy)\tmc\tmc\t/moved/from/here"];
        assert_eq!(find(&moved, original), up);

        // The user gave the service another name in the file after that
        let renamed = ["survival\trunning\tUp 2 hours (healthy)\told-name\tmc\tHERE"];
        assert_eq!(find(&renamed, original), up);
        assert_eq!(find(&renamed, copy), None);
    }

    #[test]
    fn reads_the_memory_of_a_container() {
        assert_eq!(megabytes("1.5GiB "), Some(1536));
        assert_eq!(megabytes(" 812.4MiB\n"), Some(812));
        assert_eq!(megabytes("0B"), None);
        assert_eq!(megabytes(""), None);
    }

    #[test]
    fn reads_the_processor_of_a_container() {
        assert_eq!(permille("150.25%", 4.0), Some(376));
        assert_eq!(permille("0.00%", 4.0), Some(0));
        // Docker writes this when the container has just stopped
        assert_eq!(permille("--", 4.0), None);
        assert_eq!(permille("NaN%", 4.0), None);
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
}
