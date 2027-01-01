use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    compose, files,
    launch::{Program, find_program},
    log4shell::Log4Shell,
    network::Listens,
    old_games, properties,
    version::{self, numbers},
};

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
    pub log4shell: Log4Shell,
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

/// The server in a folder, if it is one. It only reads files.
pub fn detect(path: &Path) -> Option<Server> {
    let server = match compose_file(path) {
        Some(file) => detect_docker(path, &file),
        None => detect_native(path),
    }?;
    Some(Server {
        log4shell: Log4Shell::of(&server),
        ..server
    })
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
        log4shell: Log4Shell::default(),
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
        log4shell: Log4Shell::default(),
    })
}

/// The file that the app starts says more than the folders, because another loader or another version
/// can have left them here.
fn native_loader(path: &Path) -> (Loader, Option<String>) {
    let (jar, arguments) = match find_program(path) {
        Some(Program::Jar(jar)) => (Some(jar), None),
        Some(Program::ArgsFile(file)) => (None, Some(file)),
        None => (None, None),
    };
    let jar = jar.as_deref();
    if let Some(version) = jar.and_then(|jar| old_games::version_of(&path.join(jar))) {
        return (Loader::Vanilla, Some(version.to_owned()));
    }
    let own = only_child(&path.join("versions"));
    if arguments.is_some_and(|file| file.starts_with(NEOFORGE)) {
        return (Loader::NeoForge, own);
    }
    let named = jar.and_then(version::in_file_name);
    let starts =
        |names: &[&str]| jar.is_some_and(|jar| names.iter().any(|name| jar.starts_with(name)));
    if starts(&["paper", "purpur", "folia"]) {
        return (Loader::Paper, named.or(own));
    }
    if starts(&["spigot", "craftbukkit"]) {
        return (Loader::Unknown, named.or(own));
    }
    let is_forge = starts(&["forge-", "minecraftforge-"]);
    // Forge names its folder "<minecraft>-<forge>"
    let folder = loader_version(path, FORGE);
    let minecraft = folder.as_deref().and_then(|folder| folder.split_once('-'));
    let minecraft = minecraft.map(|(minecraft, _)| minecraft.to_owned());
    // A name such as `server.jar` says nothing
    let agrees = |version: &Option<String>| named.is_none() || named == *version;
    if is_forge || (folder.is_some() && agrees(&minecraft)) {
        let version = named.or(minecraft);
        return (Loader::Forge, version.or_else(|| old_file_of_mojang(path)));
    }
    // Before its first start, nothing else says the version
    let is_possible = own.is_none() || agrees(&own);
    if is_possible && loader_version(path, NEOFORGE).is_some() {
        return (Loader::NeoForge, named.or(own));
    }
    let has_fabric = || {
        path.join(".fabric").is_dir() || path.join("libraries/net/fabricmc/fabric-loader").is_dir()
    };
    if starts(&["fabric-server", "quilt-server"]) || (is_possible && has_fabric()) {
        let version = named.or(own).or_else(|| old_file_of_mojang(path));
        return (Loader::Fabric, version);
    }
    if path.join("config/paper-global.yml").is_file() || path.join("paper.yml").is_file() {
        return (Loader::Paper, named.or(own));
    }
    // The app knows the old files of Mojang, and this is not one of them
    let is_new = own
        .as_ref()
        .is_some_and(|version| !old_games::is_old(version));
    if is_new && agrees(&own) {
        return (Loader::Vanilla, own);
    }
    (Loader::Unknown, named.or(own))
}

/// Before 1.18, a loader does not make the folder `versions`, and keeps the file of Mojang next to its
/// own. Its usual name wins over a copy of the version before an update.
fn old_file_of_mojang(path: &Path) -> Option<String> {
    let usual = path.join("server.jar");
    if usual.is_file() {
        return old_games::version_of(&usual).map(str::to_owned);
    }
    let files = fs::read_dir(path).ok()?.flatten().map(|file| file.path());
    let mut jars = files.filter(|file| file.extension().is_some_and(|end| end == "jar"));
    let version = jars.find_map(|jar| old_games::version_of(&jar));
    version.map(str::to_owned)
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
    use std::fs::File;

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
    fn tells_the_version_and_the_hole_of_an_old_server() {
        const MOJANG_1_12_2: u64 = 30_222_121;
        const MOJANG_1_16_5: u64 = 37_962_360;
        let of = |files: &[(&str, u64)]| {
            let root = tempfile::tempdir().unwrap();
            write(root.path(), "mc/server.properties", "");
            for (file, size) in files {
                write(root.path(), &format!("mc/{file}"), "");
                let file = File::options()
                    .write(true)
                    .open(root.path().join("mc").join(file));
                file.unwrap().set_len(*size).unwrap();
            }
            let server = scan(root.path()).unwrap().remove(0);
            let version = server.minecraft_version.unwrap_or_default();
            (server.loader, version, server.log4shell)
        };
        let is = |loader, version: &str, hole| (loader, version.to_owned(), hole);

        // The name of the file on the site of Mojang, and the one that most people give it
        for name in ["minecraft_server.1.12.2.jar", "server.jar"] {
            let own = is(Loader::Vanilla, "1.12.2", Log4Shell::Closed);
            assert_eq!(of(&[(name, MOJANG_1_12_2)]), own);
            // Another version was here before
            assert_eq!(of(&[(name, MOJANG_1_12_2), ("versions/1.21/a", 0)]), own);
        }
        assert_eq!(
            of(&[("server.jar", 1_408_470)]),
            is(Loader::Vanilla, "1.2.5", Log4Shell::None)
        );
        assert_eq!(
            of(&[("server.jar", 5)]),
            is(Loader::Unknown, "", Log4Shell::None)
        );

        // The program is the one of the loader, and only the loader can close the hole
        let forge = is(Loader::Forge, "1.12.2", Log4Shell::Open);
        let universal = ("forge-1.12.2-14.23.5.2768-universal.jar", 5);
        assert_eq!(
            of(&[universal, ("minecraft_server.1.12.2.jar", MOJANG_1_12_2)]),
            forge
        );
        let fabric = [
            ("fabric-server-launch.jar", 5),
            ("server.jar", MOJANG_1_16_5),
            (".fabric/a", 0),
        ];
        assert_eq!(of(&fabric), is(Loader::Fabric, "1.16.5", Log4Shell::Open));
        let paper_1_16_5 = is(Loader::Paper, "1.16.5", Log4Shell::Open);
        assert_eq!(of(&[("paper-1.16.5-794.jar", 5)]), paper_1_16_5);
        let other = is(Loader::Unknown, "1.12.2", Log4Shell::Open);
        assert_eq!(of(&[("mohist-1.12.2-333-server.jar", 5)]), other);
        // The folder of Forge stays there without its file
        let old_forge = format!("{FORGE}/1.16.5-36.2.39/a");
        let vanilla = [
            (&old_forge[..], 0),
            ("minecraft_server.1.16.5.jar", MOJANG_1_16_5),
        ];
        assert_eq!(
            of(&vanilla),
            is(Loader::Vanilla, "1.16.5", Log4Shell::Closed)
        );
        // The app starts NeoForge, and not the old file next to it
        let system = if cfg!(windows) { "win" } else { "unix" };
        let neoforge = format!("{NEOFORGE}/21.1.77/{system}_args.txt");
        let neoforge = [(&neoforge[..], 0), ("server.jar", MOJANG_1_16_5)];
        assert_eq!(of(&neoforge), is(Loader::NeoForge, "", Log4Shell::None));
        // An update that has not started yet, with a copy of the file before it
        let updated = [("server.jar", 5), ("server-1.16.5.jar", MOJANG_1_16_5)];
        assert_eq!(of(&updated), is(Loader::Unknown, "", Log4Shell::None));
        let downgraded = [("paper-1.16.5-794.jar", 5), ("versions/1.21.4/a", 0)];
        assert_eq!(of(&downgraded), paper_1_16_5);
        // A new server says its version after its first start, and an old one never
        let unknown = is(Loader::Unknown, "", Log4Shell::Unknown);
        assert_eq!(of(&[("server.jar", 5), ("world/level.dat", 1)]), unknown);
        let neoforge = [neoforge[0], ("world/level.dat", 1)];
        assert_eq!(of(&neoforge), is(Loader::NeoForge, "", Log4Shell::None));
        let updated = [
            ("server.jar", 5),
            ("world/level.dat", 1),
            ("versions/1.21.1/a", 0),
            ("versions/1.21.4/a", 0),
        ];
        assert_eq!(of(&updated), is(Loader::Unknown, "", Log4Shell::None));
        let hybrid = format!("{NEOFORGE}/21.1.77/a");
        let hybrid = [
            ("youer-1.21.1-5.jar", 5),
            (&hybrid[..], 0),
            ("versions/1.21.1/a", 0),
        ];
        assert_eq!(of(&hybrid), is(Loader::NeoForge, "1.21.1", Log4Shell::None));
        let hybrid = [hybrid[0], hybrid[1]];
        assert_eq!(of(&hybrid), is(Loader::NeoForge, "1.21.1", Log4Shell::None));
        let renamed = [("fabric-1.16.5.jar", 5), (".fabric/a", 0)];
        assert_eq!(of(&renamed), is(Loader::Fabric, "1.16.5", Log4Shell::Open));
        let left = [("spigot-1.16.5.jar", 5), (".fabric/a", 0)];
        assert_eq!(of(&left), is(Loader::Unknown, "1.16.5", Log4Shell::Open));
        // The name of the file says more than what another loader or version left here
        let spigot = [("spigot-1.16.5.jar", 5), ("versions/1.21.4/a", 0)];
        assert_eq!(of(&spigot), is(Loader::Unknown, "1.16.5", Log4Shell::Open));
        let paper = [("paper-1.17.1-411.jar", 5), (&old_forge[..], 0)];
        assert_eq!(of(&paper), is(Loader::Paper, "1.17.1", Log4Shell::Closed));
        // Other names of Paper, and a hybrid that has the folder of Forge
        let purpur = [
            ("purpur-1.21.4-2416.jar", 5),
            ("config/paper-global.yml", 0),
        ];
        assert_eq!(of(&purpur), is(Loader::Paper, "1.21.4", Log4Shell::None));
        let forge_folder = format!("{FORGE}/1.20.1-47.4.20/a");
        let mohist = [("mohist-1.20.1-921.jar", 5), (&forge_folder[..], 0)];
        assert_eq!(of(&mohist), is(Loader::Forge, "1.20.1", Log4Shell::None));
        let vanilla = [("server-1.21.4.jar", 5), ("versions/1.21.4/a", 0)];
        assert_eq!(of(&vanilla), is(Loader::Vanilla, "1.21.4", Log4Shell::None));
        // An old file that Mojang did not make
        let changed = [("server.jar", 5), ("versions/1.16.5/a", 0)];
        assert_eq!(of(&changed), is(Loader::Unknown, "1.16.5", Log4Shell::Open));
        // Both loaders are here, and the app starts NeoForge
        let args = format!("{NEOFORGE}/21.1.77/{system}_args.txt");
        let both = [
            (&args[..], 0),
            (&old_forge[..], 0),
            ("versions/1.21.1/a", 0),
        ];
        assert_eq!(of(&both), is(Loader::NeoForge, "1.21.1", Log4Shell::None));
        // A new version of Fabric, with copies of the file before it
        let fabric = [
            ("fabric-server-launch.jar", 5),
            ("server.jar", 5),
            ("server-1.16.5.jar", MOJANG_1_16_5),
            ("server.jar.old", MOJANG_1_16_5),
        ];
        assert_eq!(of(&fabric), is(Loader::Fabric, "", Log4Shell::None));
        // An option for Java changes nothing of the loader
        let new_forge = format!("{FORGE}/1.18-38.0.14/a");
        assert_eq!(
            of(&[(&new_forge, 0)]),
            is(Loader::Forge, "1.18", Log4Shell::Closed)
        );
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
