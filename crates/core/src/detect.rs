use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{compose, files, network::Listens, properties, version::numbers};

pub const FORGE: &str = "libraries/net/minecraftforge/forge";
pub const NEOFORGE: &str = "libraries/net/neoforged/neoforge";
/// In the order in which Compose looks for them.
const COMPOSE_FILES: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
    "docker-compose.yaml",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Docker,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
    Paper,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub name: String,
    pub path: PathBuf,
    pub runtime: Runtime,
    pub loader: Loader,
    pub minecraft_version: Option<String>,
    /// The port on this computer. A Compose file can leave it out or hide it in a variable.
    pub port: Option<u16>,
    /// From where it accepts players, as its files say.
    #[serde(skip)]
    pub listens: Listens,
    pub container: Option<String>,
    /// The name of the server in its Compose file.
    pub service: Option<String>,
    /// The folder with `server.properties` and the world, if the app can reach it.
    pub data: Option<PathBuf>,
    /// Why the folder could not be read completely. The server is still listed.
    pub problem: Option<String>,
}

/// Lists the servers in the direct subfolders of `root`. It only reads files.
pub fn scan(root: &Path) -> io::Result<Vec<Server>> {
    let mut servers: Vec<Server> = fs::read_dir(root)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|path| detect(&path))
        .collect();
    servers.sort_by_key(|server| server.name.to_lowercase());
    Ok(servers)
}

/// The file that Compose uses in the folder of a server.
pub fn compose_file(server: &Path) -> Option<PathBuf> {
    COMPOSE_FILES
        .iter()
        .map(|name| server.join(name))
        .find(|file| file.is_file())
}

fn detect(path: &Path) -> Option<Server> {
    match compose_file(path) {
        Some(file) => detect_docker(path, &file),
        None => detect_native(path),
    }
}

fn detect_docker(path: &Path, file: &Path) -> Option<Server> {
    let service = files::read_text(file, compose::LARGEST)
        .map_err(|error| error.to_string())
        .and_then(|text| compose::minecraft_service(&text));
    let (service, problem) = match service {
        Ok(service) => (service?, None),
        Err(error) => (compose::MinecraftService::default(), Some(error)),
    };
    Some(Server {
        name: folder_name(path),
        path: path.to_owned(),
        runtime: Runtime::Docker,
        loader: match service.kind.as_deref().map(str::to_uppercase).as_deref() {
            Some("FABRIC") => Loader::Fabric,
            Some("FORGE") => Loader::Forge,
            Some("NEOFORGE") => Loader::NeoForge,
            Some("PAPER") => Loader::Paper,
            Some("VANILLA") => Loader::Vanilla,
            None if problem.is_none() => Loader::Vanilla,
            _ => Loader::Unknown,
        },
        minecraft_version: service.version,
        port: service.port,
        listens: service.listens,
        container: service.container,
        service: service.service,
        // An absolute path replaces the folder of the server
        data: service.data.map(|folder| path.join(folder)),
        problem,
    })
}

fn detect_native(path: &Path) -> Option<Server> {
    if !path.join(properties::FILE).is_file() && !path.join("server.jar").is_file() {
        return None;
    }
    let text = properties::try_read(path);
    let (loader, minecraft_version) = native_loader(path);
    Some(Server {
        name: folder_name(path),
        path: path.to_owned(),
        runtime: Runtime::Native,
        loader,
        minecraft_version,
        port: text.as_deref().ok().map(properties::port),
        listens: text
            .as_deref()
            .map_or(Listens::Unknown, properties::listens),
        container: None,
        service: None,
        data: Some(path.to_owned()),
        problem: text
            .err()
            .map(|error| format!("{}: {error}", properties::FILE)),
    })
}

fn native_loader(path: &Path) -> (Loader, Option<String>) {
    let libraries = path.join("libraries/net");
    // Forge names its folder "<minecraft>-<forge>"
    if let Some(version) = loader_version(path, FORGE) {
        let minecraft = version.split_once('-').map(|(minecraft, _)| minecraft);
        return (Loader::Forge, minecraft.map(str::to_owned));
    }
    let version = only_child(&path.join("versions"));
    if loader_version(path, NEOFORGE).is_some() {
        return (Loader::NeoForge, version);
    }
    if path.join(".fabric").is_dir() || libraries.join("fabricmc/fabric-loader").is_dir() {
        return (Loader::Fabric, version);
    }
    if path.join("config/paper-global.yml").is_file() || path.join("paper.yml").is_file() {
        return (Loader::Paper, version);
    }
    match version {
        Some(version) => (Loader::Vanilla, Some(version)),
        None => (Loader::Unknown, None),
    }
}

/// The version of a loader that a server uses, from the folders of its libraries.
pub fn loader_version(server: &Path, loader: &str) -> Option<String> {
    let mut versions: Vec<String> = fs::read_dir(server.join(loader))
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    versions.sort_by_cached_key(|version| numbers(version));
    // After an update, the old version is still there. The installer writes the new one in its script.
    let scripts: String = ["run.bat", "run.sh"]
        .iter()
        .filter_map(|script| files::read_text(&server.join(script), files::LARGEST).ok())
        .collect();
    versions
        .iter()
        .rfind(|version| scripts.contains(&format!("{loader}/{version}/")))
        .or(versions.last())
        .cloned()
}

/// The name of the only subfolder. With several, the version in use is not known.
fn only_child(path: &Path) -> Option<String> {
    let mut folders = fs::read_dir(path)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir());
    let first = folders.next()?;
    folders
        .next()
        .is_none()
        .then(|| first.file_name().to_string_lossy().into_owned())
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, text: &str) {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    #[test]
    fn lists_servers_by_name_and_ignores_other_folders() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "zeta/server.properties", "server-port=25570");
        write(
            root.path(),
            "Alfa/docker-compose.yml",
            "services:\n  mc:\n    image: itzg/minecraft-server\n    environment: { TYPE: FABRIC, VERSION: '26.3' }\n",
        );
        write(root.path(), "backups/world.zip", "");
        write(
            root.path(),
            "web/compose.yaml",
            "services:\n  db:\n    image: postgres\n",
        );
        write(root.path(), "server.properties", "");

        let servers = scan(root.path()).unwrap();

        let names: Vec<_> = servers.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, ["Alfa", "zeta"]);
        assert_eq!(servers[0].runtime, Runtime::Docker);
        assert_eq!(servers[0].loader, Loader::Fabric);
        assert_eq!(servers[0].minecraft_version.as_deref(), Some("26.3"));
        assert_eq!(servers[1].runtime, Runtime::Native);
        assert_eq!(servers[1].port, Some(25570));
        assert_eq!(servers[0].port, None);
        assert_eq!(servers[0].service.as_deref(), Some("mc"));
    }

    #[test]
    fn reads_the_file_that_compose_uses() {
        let root = tempfile::tempdir().unwrap();
        for (file, version) in [
            ("docker-compose.yaml", "1"),
            ("docker-compose.yml", "2"),
            ("compose.yml", "3"),
            ("compose.yaml", "4"),
        ] {
            let image = "services: { mc: { image: itzg/minecraft-server, environment: ";
            let text = format!("{image}[VERSION={version}] }} }}");
            write(root.path(), &format!("mc/{file}"), &text);
            let servers = scan(root.path()).unwrap();
            assert_eq!(servers[0].minecraft_version.as_deref(), Some(version));
        }
    }

    #[test]
    fn reads_the_loader_of_native_servers() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "forge/server.properties", "");
        write(
            root.path(),
            "forge/libraries/net/minecraftforge/forge/1.20.1-47.4.20/win_args.txt",
            "",
        );
        // An update leaves the old version, and its number is lower even if its text is not
        write(root.path(), "updated/server.properties", "");
        for version in ["1.20.1-47.4.9", "1.20.1-47.4.10", "1.21.1-52.0.1"] {
            write(root.path(), &format!("updated/{FORGE}/{version}/a"), "");
        }
        write(root.path(), "vanilla/server.jar", "");
        write(root.path(), "vanilla/versions/1.21.4/server.jar", "");
        write(root.path(), "unsure/server.jar", "");
        write(root.path(), "unsure/versions/1.21.4/a", "");
        write(root.path(), "unsure/versions/1.21.5/a", "");

        let servers = scan(root.path()).unwrap();

        assert_eq!(servers[0].loader, Loader::Forge);
        assert_eq!(servers[0].minecraft_version.as_deref(), Some("1.20.1"));
        assert_eq!(servers[1].minecraft_version, None);
        assert_eq!(servers[2].minecraft_version.as_deref(), Some("1.21.1"));
        assert_eq!(servers[3].loader, Loader::Vanilla);
        assert_eq!(servers[3].minecraft_version.as_deref(), Some("1.21.4"));
        let run = format!("java @{FORGE}/1.20.1-47.4.10/win_args.txt");
        write(root.path(), "updated/run.bat", &run);
        let version = loader_version(&root.path().join("updated"), FORGE);
        assert_eq!(version.as_deref(), Some("1.20.1-47.4.10"));
    }

    #[test]
    fn keeps_a_server_with_a_broken_compose_file_and_says_why() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "roto/docker-compose.yml",
            "services: [unclosed",
        );
        let servers = scan(root.path()).unwrap();
        assert!(servers[0].problem.is_some());
        assert_eq!(servers[0].loader, Loader::Unknown);
    }

    #[test]
    fn a_hostile_file_does_not_hide_the_other_servers() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "a/compose.yaml", &"- ".repeat(6000));
        write(root.path(), "b/compose.yaml", &"#".repeat((1 << 20) + 1));
        write(
            root.path(),
            "c/server.properties",
            &"#".repeat((16 << 20) + 1),
        );
        write(root.path(), "d/server.properties", "");
        let servers = scan(root.path()).unwrap();
        let problems = servers.iter().map(|server| server.problem.is_some());
        assert_eq!(problems.collect::<Vec<_>>(), [true, true, true, false]);
    }

    #[test]
    fn says_when_the_options_of_a_server_cannot_be_read() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "roto/server.jar", "");
        fs::create_dir(root.path().join("roto/server.properties")).unwrap();
        write(root.path(), "nuevo/server.jar", "");
        let servers = scan(root.path()).unwrap();
        assert_eq!(servers[0].problem, None);
        assert_eq!(servers[0].port, Some(25565));
        assert!(
            servers[1]
                .problem
                .as_ref()
                .unwrap()
                .contains("server.properties")
        );
        assert_eq!(servers[1].port, None, "the usual port would be a guess");
    }

    #[test]
    fn fails_when_the_folder_does_not_exist() {
        let root = tempfile::tempdir().unwrap();
        assert!(scan(&root.path().join("missing")).is_err());
    }
}
