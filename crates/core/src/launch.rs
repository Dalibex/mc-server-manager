use std::{
    ffi::OsString,
    fs, io,
    path::Path,
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use sysinfo::System;

use crate::{
    Server,
    detect::{FORGE, NEOFORGE, loader_version},
    files,
    java::{self, Java},
    json_file,
    log4shell::Fix,
    port::free_port,
    properties,
    version::numbers,
};

/// The file of the app inside the folder of a server.
const SETTINGS_FILE: &str = "gestor.json";
const JVM_ARGS_FILE: &str = "user_jvm_args.txt";

/// What the user chose for one server. Without a value, the app decides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LaunchSettings {
    /// Its main version, such as 21.
    pub java: Option<u32>,
    pub memory_mb: Option<u32>,
    pub extra_args: String,
    pub backups: BackupSettings,
}

/// The automatic backups of one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BackupSettings {
    /// Minutes with players between two backups. Without a value, there are none.
    pub every_minutes: Option<u32>,
    /// The app deletes the oldest automatic ones after this number.
    pub keep: u32,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            every_minutes: None,
            keep: 10,
        }
    }
}

/// What the user has just changed in `LaunchSettings`. Without a value, that one stays as it is in
/// the file. An empty value inside another one leaves the choice to the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LaunchChanges {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub java: Option<Option<u32>>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_args: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backups: Option<BackupSettings>,
}

/// Tells a `null` from a value that is not there.
fn present<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<u32>>, D::Error> {
    Option::deserialize(value).map(Some)
}

/// How the app will start a server, and what the user can choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    pub settings: LaunchSettings,
    pub installed: Vec<Java>,
    pub java: Option<Java>,
    /// The one that the app uses without the choice of the user.
    pub recommended_java: Option<Java>,
    /// The oldest Java that this version of Minecraft accepts, if the app knows it.
    pub needed_java: Option<u32>,
    pub memory: Memory,
    /// The memory without the choice of the user.
    pub default_memory: Memory,
    pub total_mb: u32,
    /// The options for Java in the file of the modpack. The app uses them too.
    pub file_args: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Memory {
    pub mb: u32,
    pub source: MemorySource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "from", content = "file", rename_all = "camelCase")]
pub enum MemorySource {
    User,
    /// A file that comes with the server.
    File(String),
    /// The app proposes it, because no file says it.
    App,
}

/// What Java has to run in the folder of the server.
#[derive(Debug, PartialEq, Eq)]
pub enum Program {
    /// Forge and NeoForge list their arguments in a file.
    ArgsFile(String),
    Jar(String),
}

pub fn load_settings(folder: &Path) -> io::Result<LaunchSettings> {
    json_file::load(&folder.join(SETTINGS_FILE))
}

/// `own_java` is the folder with the versions of Java that the app downloaded.
pub fn launch_options(server: &Server, own_java: Option<&Path>) -> io::Result<LaunchOptions> {
    let settings = load_settings(&server.path)?;
    let (total_mb, _) = memory_of_computer()?;
    Ok(choose(
        server,
        settings,
        java::installed(own_java),
        total_mb,
    ))
}

pub fn save_settings(folder: &Path, changes: &LaunchChanges) -> io::Result<()> {
    change_file(folder, |file| {
        if let Value::Object(changes) = serde_json::to_value(changes)? {
            file.extend(changes);
        }
        Ok(())
    })
}

/// Two changes at once would use the same temporary file, and one would undo the other.
static CHANGING: Mutex<()> = Mutex::new(());

/// The whole file of the app in the folder of a server.
pub fn read_file(folder: &Path) -> io::Result<Map<String, Value>> {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    json_file::load(&folder.join(SETTINGS_FILE))
}

/// Several parts of the app keep something in the same file. Each one changes only its own part, and
/// what another version of the app wrote stays there.
pub fn change_file(
    folder: &Path,
    change: impl FnOnce(&mut Map<String, Value>) -> io::Result<()>,
) -> io::Result<()> {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    must_exist(folder)?;
    let path = folder.join(SETTINGS_FILE);
    let mut file = json_file::load(&path)?;
    change(&mut file)?;
    json_file::save(&path, &file)
}

/// Without this, a server that somebody deleted or renamed would come back as an empty folder.
fn must_exist(folder: &Path) -> io::Result<()> {
    if folder.is_dir() {
        Ok(())
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

fn choose(
    server: &Server,
    settings: LaunchSettings,
    installed: Vec<Java>,
    total_mb: u32,
) -> LaunchOptions {
    let needed_java = server
        .minecraft_version
        .as_deref()
        .and_then(java::needed_by);
    let recommended_java = java::best(&installed, needed_java).cloned();
    let java = installed
        .iter()
        .find(|java| Some(java.major) == settings.java)
        .cloned()
        .or_else(|| recommended_java.clone());
    let default_memory = default_memory(&server.path, total_mb);
    let memory = settings
        .memory_mb
        .map_or(default_memory.clone(), |mb| Memory {
            mb,
            source: MemorySource::User,
        });
    LaunchOptions {
        settings,
        installed,
        java,
        recommended_java,
        needed_java,
        memory,
        default_memory,
        total_mb,
        file_args: file_args(&server.path),
    }
}

/// The total memory and the free memory, in megabytes.
pub fn memory_of_computer() -> io::Result<(u32, u32)> {
    let mut system = System::new().map_err(io::Error::other)?;
    system.refresh_memory();
    let megabytes = |bytes: u64| u32::try_from(bytes >> 20).unwrap_or(u32::MAX);
    Ok((
        megabytes(system.total_memory()),
        megabytes(system.available_memory()),
    ))
}

/// Before 1.3, the game has no argument for the port, and only reads the one in its file.
pub fn takes_a_port(server: &Server) -> bool {
    let version = server.minecraft_version.as_deref();
    version.is_none_or(|version| numbers(version)[..] >= [1, 3][..])
}

/// The arguments for Java, or nothing if the folder has no server that the app can start.
pub fn arguments(
    server: &Server,
    options: &LaunchOptions,
    port: Option<u16>,
) -> Option<Vec<OsString>> {
    let folder = &server.path;
    let program = find_program(folder)?;
    let mut arguments: Vec<String> = Vec::new();
    let has_file = matches!(program, Program::ArgsFile(_)) && folder.join(JVM_ARGS_FILE).is_file();
    let is_in_file = options.memory.source == MemorySource::File(JVM_ARGS_FILE.to_owned());
    if has_file {
        arguments.push(format!("@{JVM_ARGS_FILE}"));
    }
    // The last value wins. The first memory cannot be larger than the maximum.
    if !(has_file && is_in_file) {
        let mb = options.memory.mb;
        if has_file {
            arguments.push(format!("-Xms{mb}M"));
        }
        arguments.push(format!("-Xmx{mb}M"));
    }
    // The app reads the console as UTF-8
    arguments.extend(["file", "stdout", "stderr"].map(|name| format!("-D{name}.encoding=UTF-8")));
    // Java uses the last value, and stops reading options at a `-jar` of the user
    let fix = Fix::for_server(server).map(Fix::argument);
    arguments.extend(fix.clone());
    arguments.extend(split(&options.settings.extra_args));
    arguments.extend(fix);
    match program {
        Program::ArgsFile(file) => arguments.push(format!("@{file}")),
        Program::Jar(jar) => arguments.extend(["-jar".to_owned(), jar]),
    }
    arguments.push("nogui".to_owned());
    if let Some(port) = port {
        arguments.extend(["--port".to_owned(), port.to_string()]);
    }
    Some(arguments.into_iter().map(OsString::from).collect())
}

pub fn accepted_eula(folder: &Path) -> bool {
    let is_true = |value: &str| value.eq_ignore_ascii_case("true");
    properties::read_file(&folder.join("eula.txt"))
        .is_ok_and(|text| properties::get(&text, "eula").is_some_and(is_true))
}

/// Only after the user has accepted it: <https://aka.ms/MinecraftEULA>
pub fn accept_eula(folder: &Path) -> io::Result<()> {
    must_exist(folder)?;
    files::replace(&folder.join("eula.txt"), "eula=true\n")
}

/// What the app starts in the folder of a server, if there is something.
pub fn find_program(folder: &Path) -> Option<Program> {
    let file = if cfg!(windows) {
        "win_args.txt"
    } else {
        "unix_args.txt"
    };
    for loader in [NEOFORGE, FORGE] {
        if let Some(version) = loader_version(folder, loader) {
            let path = format!("{loader}/{version}/{file}");
            // Before Minecraft 1.17, Forge has no such file
            if folder.join(&path).is_file() {
                return Some(Program::ArgsFile(path));
            }
        }
    }
    find_jar(folder).map(Program::Jar)
}

fn find_jar(folder: &Path) -> Option<String> {
    let mut jars: Vec<String> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".jar") && !name.contains("installer"))
        .collect();
    // An older version can damage the world, so compare the numbers and not the text
    jars.sort_by_cached_key(|jar| (numbers(jar), jar.clone()));
    // Fabric and old versions of Forge keep the original `server.jar` next to their own file
    let known = [
        "fabric-server",
        "quilt-server",
        "forge-",
        "paper",
        "purpur",
        "folia",
        "spigot",
        "server.jar",
    ];
    known
        .iter()
        .find_map(|start| jars.iter().rfind(|jar| jar.starts_with(start)))
        .or(match &jars[..] {
            [only] => Some(only),
            _ => None,
        })
        .cloned()
}

/// Only Forge and NeoForge read that file.
fn file_args(folder: &Path) -> String {
    if !matches!(find_program(folder), Some(Program::ArgsFile(_))) {
        return String::new();
    }
    let bytes = files::read(&folder.join(JVM_ARGS_FILE), files::LARGEST).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines = text.lines().map(str::trim);
    let lines: Vec<_> = lines.filter(|line| !line.starts_with('#')).collect();
    lines.join(" ").trim().to_owned()
}

fn default_memory(folder: &Path, total_mb: u32) -> Memory {
    let from = |file: &str| {
        let bytes = files::read(&folder.join(file), files::LARGEST).ok()?;
        Some(Memory {
            mb: maximum_memory(&String::from_utf8_lossy(&bytes))?,
            source: MemorySource::File(file.to_owned()),
        })
    };
    let scripts = || {
        let mut names: Vec<String> = fs::read_dir(folder)
            .ok()?
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| {
                [".bat", ".cmd", ".sh"]
                    .iter()
                    .any(|end| name.ends_with(end))
            })
            .collect();
        names.sort_unstable();
        names.iter().find_map(|name| from(name))
    };
    from(JVM_ARGS_FILE).or_else(scripts).unwrap_or(Memory {
        mb: proposed_memory(total_mb),
        source: MemorySource::App,
    })
}

/// The memory for a server that says nothing about it.
fn proposed_memory(total_mb: u32) -> u32 {
    (total_mb / 2).min(4096)
}

/// What the app proposes for a new server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub memory_mb: u32,
    pub total_mb: u32,
    pub port: Option<u16>,
}

/// `servers` are the ones of the list, which keep their ports.
pub fn propose(servers: &[Server]) -> io::Result<Proposal> {
    let (total_mb, _) = memory_of_computer()?;
    Ok(Proposal {
        memory_mb: proposed_memory(total_mb),
        total_mb,
        port: free_port(servers),
    })
}

/// Reads the last `-Xmx` of a file of arguments or of a script, in megabytes.
fn maximum_memory(text: &str) -> Option<u32> {
    let value = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .filter_map(|word| word.trim_matches('"').strip_prefix("-Xmx"))
        .next_back()?;
    let digits = value.trim_end_matches(|letter: char| letter.is_ascii_alphabetic());
    let number: u64 = digits.parse().ok()?;
    let bytes = match value[digits.len()..].to_ascii_lowercase().as_str() {
        "" => number,
        "k" => number.checked_mul(1 << 10)?,
        "m" => number.checked_mul(1 << 20)?,
        "g" => number.checked_mul(1 << 30)?,
        _ => return None,
    };
    u32::try_from(bytes >> 20).ok().filter(|mb| *mb > 0)
}

/// Splits a line of arguments. Double quotes keep the spaces of an argument.
fn split(line: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = None;
    let mut quoted = false;
    for letter in line.chars() {
        match letter {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_with(String::new);
            }
            letter if letter.is_whitespace() && !quoted => arguments.extend(current.take()),
            letter => current.get_or_insert_with(String::new).push(letter),
        }
    }
    arguments.extend(current);
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan;

    fn java(major: u32) -> Java {
        Java {
            program: format!("java-{major}").into(),
            version: major.to_string(),
            major,
        }
    }

    fn server(files: &[(&str, &str)]) -> (tempfile::TempDir, Server) {
        let root = tempfile::tempdir().unwrap();
        for (file, text) in files {
            let file = root.path().join("mc").join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let server = scan(root.path()).unwrap().remove(0);
        (root, server)
    }

    const NO_LOOKUPS: &str = "-Dlog4j2.formatMsgNoLookups=true";

    /// The memory, and the arguments without the ones of every server.
    fn plan(server: &Server, settings: LaunchSettings) -> (Memory, String) {
        let options = choose(server, settings, vec![java(21), java(26)], 32_000);
        assert_eq!(options.java, Some(java(21)));
        let arguments = arguments(server, &options, None).unwrap();
        let arguments: Vec<_> = arguments
            .iter()
            .map(|argument| argument.to_str().unwrap())
            .filter(|argument| !argument.contains(".encoding=") && *argument != NO_LOOKUPS)
            .collect();
        (options.memory, arguments.join(" "))
    }

    #[test]
    fn an_option_of_the_user_does_not_open_the_log4shell_hole() {
        // Without a version, the option does no harm
        for files in [
            &[("versions/1.17.1/a", ""), ("server.jar", "")][..],
            &[("server.jar", "")],
        ] {
            let (_root, server) = server(files);
            for extra in ["-Dlog4j2.formatMsgNoLookups=false", "-jar server.jar nogui"] {
                let settings = LaunchSettings {
                    extra_args: extra.into(),
                    ..Default::default()
                };
                let options = choose(&server, settings, vec![java(21)], 32_000);
                let arguments = arguments(&server, &options, None).unwrap();
                let places = |text: &str| {
                    let mut all = arguments.iter();
                    (all.position(|one| one == text), all.any(|one| one == text))
                };
                let (first, has_another) = places(NO_LOOKUPS);
                let user = places(extra.split(' ').next().unwrap()).0;
                assert!(first < user && has_another, "{arguments:?}");
            }
        }
    }

    const FORGE_FOLDER: &str = "libraries/net/minecraftforge/forge/1.20.1-47.4.20";

    #[test]
    fn respects_the_memory_of_a_modpack_until_the_user_changes_it() {
        let file = format!(
            "{FORGE_FOLDER}/{}_args.txt",
            if cfg!(windows) { "win" } else { "unix" }
        );
        let (_root, server) = server(&[
            ("server.properties", ""),
            (&file, ""),
            ("user_jvm_args.txt", "# -Xmx1G\n-Xms8G\n-Xmx8G\n"),
            ("run.bat", "java -Xmx2G"),
        ]);
        let options = choose(
            &server,
            LaunchSettings {
                java: Some(26),
                ..Default::default()
            },
            vec![java(21), java(26)],
            32_000,
        );
        assert_eq!(options.java, Some(java(26)));
        assert_eq!(options.recommended_java, Some(java(21)));
        assert_eq!(options.file_args, "-Xms8G -Xmx8G");

        let (memory, arguments) = plan(&server, LaunchSettings::default());
        assert_eq!(memory.mb, 8192);
        assert_eq!(
            memory.source,
            MemorySource::File("user_jvm_args.txt".into())
        );
        assert_eq!(arguments, format!("@user_jvm_args.txt @{file} nogui"));

        let settings = LaunchSettings {
            memory_mb: Some(6000),
            extra_args: "-Dname=\"two words\"  -XX:+UseZGC".into(),
            ..Default::default()
        };
        let (memory, arguments) = plan(&server, settings);
        assert_eq!(memory.source, MemorySource::User);
        assert_eq!(
            arguments,
            format!(
                "@user_jvm_args.txt -Xms6000M -Xmx6000M -Dname=two words -XX:+UseZGC @{file} nogui"
            )
        );
    }

    #[test]
    fn uses_the_memory_that_it_shows() {
        let system = if cfg!(windows) { "win" } else { "unix" };
        let file = format!("{FORGE_FOLDER}/{system}_args.txt");
        let (_root, server) = server(&[
            ("server.properties", ""),
            (&file, ""),
            ("user_jvm_args.txt", "# -Xmx4G\n"),
            ("run.bat", "java -Xmx8G @user_jvm_args.txt"),
        ]);
        let (memory, arguments) = plan(&server, LaunchSettings::default());
        assert_eq!(memory.source, MemorySource::File("run.bat".into()));
        assert!(arguments.contains("-Xmx8192M"), "{arguments}");
    }

    #[test]
    fn starts_a_jar_with_the_memory_of_its_script() {
        let (_root, server) = server(&[
            ("server.jar", ""),
            ("versions/1.20.1/server.jar", ""),
            ("start.bat", "java -Xmx12G -jar server.jar nogui\npause"),
        ]);
        let (memory, arguments) = plan(&server, LaunchSettings::default());
        assert_eq!(memory.source, MemorySource::File("start.bat".into()));
        assert_eq!(arguments, "-Xmx12288M -jar server.jar nogui");
    }

    #[test]
    fn finds_the_file_to_start() {
        for (files, expected) in [
            (
                &["server.jar", "fabric-server-launch.jar"][..],
                Some("fabric-server-launch.jar"),
            ),
            (
                &["forge-1.12.2.jar", "minecraft_server.1.12.2.jar"],
                Some("forge-1.12.2.jar"),
            ),
            (
                &["paper-1.21.9-50.jar", "paper-1.21.10-12.jar"],
                Some("paper-1.21.10-12.jar"),
            ),
            (
                &["paper-1.21-99.jar", "paper-1.21-130.jar", "paper.jar"],
                Some("paper-1.21-130.jar"),
            ),
            (
                &["something.jar", "forge-installer.jar"],
                Some("something.jar"),
            ),
            (&["one.jar", "two.jar"], None),
            (&[], None),
        ] {
            let root = tempfile::tempdir().unwrap();
            for file in files {
                fs::write(root.path().join(file), "").unwrap();
            }
            assert_eq!(find_jar(root.path()).as_deref(), expected, "{files:?}");
        }
    }

    #[test]
    fn uses_the_java_of_the_user_while_it_is_installed() {
        let (_root, server) = server(&[("server.jar", "")]);
        let choose = |major| {
            let settings = LaunchSettings {
                java: major,
                ..Default::default()
            };
            choose(&server, settings, vec![java(21), java(26)], 32_000)
        };
        assert_eq!(choose(Some(21)).java, Some(java(21)));
        assert_eq!(choose(Some(8)).java, Some(java(26)));
        let automatic = choose(None);
        assert_eq!(automatic.java, Some(java(26)));
        assert_eq!(automatic.memory.source, MemorySource::App);
        assert_eq!(automatic.memory.mb, 4096);
    }

    #[test]
    fn a_server_that_is_gone_does_not_come_back_as_an_empty_folder() {
        let root = tempfile::tempdir().unwrap();
        let gone = root.path().join("Survival");
        assert!(accept_eula(&gone).is_err());
        assert!(change_file(&gone, |_| Ok(())).is_err());
        assert!(!gone.exists());
    }

    #[test]
    fn needs_the_eula_before_the_first_start() {
        let root = tempfile::tempdir().unwrap();
        assert!(!accepted_eula(root.path()));
        for (text, is_accepted) in [
            ("#comment\neula=false\n", false),
            ("#eula=true\n", false),
            ("eula=TRUE\n", true),
        ] {
            fs::write(root.path().join("eula.txt"), text).unwrap();
            assert_eq!(accepted_eula(root.path()), is_accepted, "{text}");
        }
        fs::write(root.path().join("eula.txt"), "eula=false").unwrap();
        accept_eula(root.path()).unwrap();
        assert!(accepted_eula(root.path()));
    }

    #[test]
    fn a_link_in_the_folder_does_not_damage_a_file_outside() {
        let root = tempfile::tempdir().unwrap();
        let outside = root.path().join("outside");
        fs::write(&outside, "mine").unwrap();
        let server = root.path().join("server");
        fs::create_dir(&server).unwrap();
        for link in ["eula.txt", "eula.txt.tmp", "gestor.json.tmp"] {
            // Windows asks for no permission to make this kind of link
            fs::hard_link(&outside, server.join(link)).unwrap();
        }
        save_settings(&server, &LaunchChanges::default()).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "mine");
        accept_eula(&server).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "mine");
        assert!(accepted_eula(&server));
    }

    #[test]
    fn several_changes_at_once_do_not_fail() {
        let root = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..20 {
                        save_settings(root.path(), &LaunchChanges::default()).unwrap();
                    }
                });
            }
        });
        let settings = load_settings(root.path()).unwrap();
        assert_eq!(settings, LaunchSettings::default());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_change_leaves_the_other_settings_as_they_are() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(SETTINGS_FILE);
        let text =
            r#"{ "java": 21, "memoryMb": 4096, "extraArgs": "-Da", "future": { "a": [1] } }"#;
        fs::write(&file, text).unwrap();
        // The interface sends only what has changed, and an empty value is a change too
        let changes = serde_json::from_str(r#"{ "java": null, "extraArgs": "-Db" }"#).unwrap();
        save_settings(root.path(), &changes).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({
                "java": null,
                "memoryMb": 4096,
                "extraArgs": "-Db",
                "future": { "a": [1] }
            })
        );
    }

    #[test]
    fn two_parts_of_the_app_save_at_once_and_keep_both_changes() {
        let root = tempfile::tempdir().unwrap();
        let change = |changes: LaunchChanges| save_settings(root.path(), &changes).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for mb in 1..=40 {
                    change(LaunchChanges {
                        memory_mb: Some(Some(mb)),
                        ..Default::default()
                    });
                }
            });
            scope.spawn(|| {
                for major in 1..=40 {
                    change(LaunchChanges {
                        java: Some(Some(major)),
                        ..Default::default()
                    });
                }
            });
        });
        let settings = load_settings(root.path()).unwrap();
        assert_eq!((settings.memory_mb, settings.java), (Some(40), Some(40)));
    }
}
