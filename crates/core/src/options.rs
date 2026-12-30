//! The options of the game that the user can change: `server.properties` and the lists of players.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{self, Read},
    ops::RangeInclusive,
    path::Path,
    process::{Command, Stdio},
    thread,
};

use serde::Serialize;
use serde_json::Value;

use crate::properties;

/// The picture of the server in the list of the game.
const ICON_FILE: &str = "server-icon.png";
const LARGEST_ICON: u64 = 256 * 1024;

/// What the app checks before it writes an option. With a wrong value, the game goes back to its
/// own default or does not start.
enum Kind {
    /// Any text in one line. It can be the word `true`, such as a seed.
    Text,
    /// The app does not know this option, or it is a switch. Each version of the game adds some,
    /// and the value in the file tells them apart.
    ByValue,
    /// The message of the server, which has two lines at most.
    Message,
    Number(RangeInclusive<i64>),
    /// Before Minecraft 1.14, the file has the position in the list instead of the name.
    OneOf([&'static str; 4]),
}

/// Passwords, such as the one of RCON. They never leave the core.
fn is_secret(key: &str) -> bool {
    ["password", "secret", "token"]
        .iter()
        .any(|word| key.contains(word))
}

// https://minecraft.wiki/w/Server.properties
fn kind(key: &str) -> Kind {
    match key {
        "motd" => Kind::Message,
        "server-port" | "query.port" | "rcon.port" => Kind::Number(1..=65534),
        "max-players" => Kind::Number(1..=10_000),
        "view-distance" | "simulation-distance" => Kind::Number(2..=32),
        "entity-broadcast-range-percentage" => Kind::Number(10..=1000),
        "function-permission-level" => Kind::Number(1..=4),
        "op-permission-level" => Kind::Number(0..=4),
        "max-world-size" => Kind::Number(1..=29_999_984),
        "management-server-port" => Kind::Number(0..=65534),
        "chat-spam-threshold-seconds"
        | "command-spam-threshold-seconds"
        | "player-idle-timeout"
        | "rate-limit"
        | "spawn-protection"
        | "status-heartbeat-interval"
        | "text-filtering-version" => Kind::Number(0..=i64::from(i32::MAX)),
        "max-chained-neighbor-updates"
        | "network-compression-threshold"
        | "pause-when-empty-seconds" => Kind::Number(-1..=i64::from(i32::MAX)),
        "max-tick-time" => Kind::Number(-1..=i64::MAX),
        "difficulty" => Kind::OneOf(["peaceful", "easy", "normal", "hard"]),
        "gamemode" => Kind::OneOf(["survival", "creative", "adventure", "spectator"]),
        "level-name"
        | "level-seed"
        | "level-type"
        | "resource-pack"
        | "resource-pack-prompt"
        | "resource-pack-sha1"
        | "server-ip" => Kind::Text,
        _ => Kind::ByValue,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PlayerLists {
    pub whitelist: Vec<String>,
    pub operators: Vec<String>,
    pub banned: Vec<String>,
}

/// The options in the file of a server. Each version of the game has its own ones.
pub fn read(data: &Path) -> io::Result<BTreeMap<String, String>> {
    let bytes = match fs::read(data.join(properties::FILE)) {
        // The server creates it the first time that it starts
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        bytes => bytes?,
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut options = BTreeMap::new();
    for entry in entries(text.as_bytes()) {
        let entry = joined(&entry.concat());
        if let Some((key, value)) = split(&entry)
            && !is_secret(key)
        {
            options.insert(key.to_owned(), properties::unescape(value));
        }
    }
    Ok(options)
}

/// Changes some options and keeps the rest of the file, byte by byte. The server must be closed,
/// because it writes the file again.
pub fn write(data: &Path, changes: &BTreeMap<String, String>) -> io::Result<()> {
    let old = read(data)?;
    for (key, value) in changes {
        // An option that is not in the file does not exist in this version of the game
        let is_valid = old.get(key).is_some_and(|old| is_valid(key, old, value));
        if !is_valid {
            let text = format!("\"{value}\" is not valid for {key}");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, text));
        }
    }
    // A link must stay a link
    let file = data.join(properties::FILE).canonicalize()?;
    let bytes = fs::read(&file)?;
    let mut result = Vec::with_capacity(bytes.len());
    for entry in entries(&bytes) {
        let line = entry.concat();
        let text = joined(&line);
        let change = split(&text).and_then(|(key, _)| changes.get_key_value(key));
        let Some((key, value)) = change else {
            result.extend(line);
            continue;
        };
        result.extend(format!("{key}={}", escape(value)).bytes());
        let end = line.iter().rposition(|byte| !b"\r\n".contains(byte));
        result.extend(&line[end.map_or(0, |last| last + 1)..]);
    }
    let temporary = file.with_extension("properties.tmp");
    // An earlier error can have left it, without permission to write in it
    let _ = fs::remove_file(&temporary);
    let result = replace(&file, &temporary, &result);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn replace(file: &Path, temporary: &Path, bytes: &[u8]) -> io::Result<()> {
    let permissions = fs::metadata(file)?.permissions();
    if permissions.readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // The file has the RCON password, so nobody else can read the new one either
    fs::write(temporary, "")?;
    fs::set_permissions(temporary, permissions)?;
    fs::write(temporary, bytes)?;
    fs::rename(temporary, file)
}

fn is_valid(key: &str, old: &str, value: &str) -> bool {
    const SWITCH: [&str; 2] = ["true", "false"];
    let is_text = |lines| {
        value.split('\n').count() <= lines
            && value.len() <= 2000
            && !value.contains(|letter: char| letter.is_control() && letter != '\n')
    };
    match kind(key) {
        Kind::ByValue if SWITCH.contains(&old) => SWITCH.contains(&value),
        Kind::Text | Kind::ByValue => is_text(1),
        Kind::Message => is_text(2),
        Kind::Number(range) => value.parse().is_ok_and(|number| range.contains(&number)),
        Kind::OneOf(names) => names.contains(&value) || ["0", "1", "2", "3"].contains(&value),
    }
}

/// Opens the file in the text editor of the system. It shows the passwords too, so the app warns
/// the user before.
pub fn open_file(data: &Path) -> io::Result<()> {
    let file = data.join(properties::FILE);
    // The editor would offer to create it
    fs::metadata(&file)?;
    let mut command = if cfg!(windows) {
        let system = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        // Windows has no program for this kind of file until the user chooses one
        Command::new(Path::new(&system).join(r"System32\notepad.exe"))
    } else {
        Command::new("xdg-open")
    };
    let mut editor = command
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // On Linux, a program that has ended stays in the list until somebody waits for it
    thread::spawn(move || editor.wait());
    Ok(())
}

/// The picture of a server, if it has one that the game can show.
pub fn server_icon(data: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(data.join(ICON_FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let mut bytes = Vec::new();
    file.take(LARGEST_ICON + 1).read_to_end(&mut bytes)?;
    let is_image = bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() as u64 <= LARGEST_ICON;
    Ok(is_image.then_some(bytes))
}

/// The names in the lists of players. A missing file is an empty list.
pub fn player_lists(data: &Path) -> io::Result<PlayerLists> {
    let names = |file: &str| -> io::Result<Vec<String>> {
        let list: Value = match fs::read(data.join(file)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            bytes => serde_json::from_slice(&bytes?)?,
        };
        let players = list.as_array().into_iter().flatten();
        let mut names: Vec<_> = players
            .filter_map(|player| player["name"].as_str().map(str::to_owned))
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    };
    Ok(PlayerLists {
        whitelist: names("whitelist.json")?,
        operators: names("ops.json")?,
        banned: names("banned-players.json")?,
    })
}

/// The lines of each option. A line that ends with `\` goes on in the next one. The game never
/// writes it like that, but a person can.
fn entries(bytes: &[u8]) -> Vec<Vec<&[u8]>> {
    let mut entries: Vec<Vec<&[u8]>> = Vec::new();
    let mut goes_on = false;
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        // Not the spaces, because `\` before one keeps that space
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        let first = text.trim_ascii_start().first();
        let is_comment = !goes_on && first.is_some_and(|byte| b"#!".contains(byte));
        match entries.last_mut() {
            Some(entry) if goes_on => entry.push(line),
            _ => entries.push(vec![line]),
        }
        let slashes = text.iter().rev().take_while(|byte| **byte == b'\\');
        goes_on = !is_comment && slashes.count() % 2 == 1;
    }
    entries
}

/// Writes the lines of an option as one. The spaces at the start of the others do not count.
fn joined(entry: &[u8]) -> String {
    let text = String::from_utf8_lossy(entry);
    let mut lines = text.lines();
    let mut one = lines.next().unwrap_or_default().to_owned();
    for line in lines {
        one.pop();
        one.push_str(line.trim_start());
    }
    one
}

fn split(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with(['#', '!']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}

/// Old versions read the file as Latin-1 and new ones as UTF-8. Codes work in all of them.
fn escape(value: &str) -> String {
    let mut text = String::new();
    // The game ignores the spaces before the value, and some messages use them to look centered
    if value.starts_with(' ') {
        text.push('\\');
    }
    for letter in value.chars() {
        match letter {
            '\\' => text.push_str("\\\\"),
            '\n' => text.push_str("\\n"),
            ' '..='~' => text.push(letter),
            _ => {
                for unit in letter.encode_utf16(&mut [0; 2]) {
                    text.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        let owned = pairs.iter();
        owned
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn changes_only_the_lines_of_the_user() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        // The name of the level is in Latin-1
        let before = b"#Minecraft\r\nmotd=Hola \\u00f1 \\: a\r\nlevel-name=mu\xf1eco\r\nrcon.password=secret\r\n#pvp=true\r\npvp=true";
        fs::write(&file, before).unwrap();
        let options = read(data.path()).unwrap();
        let shown = [
            ("motd", "Hola ñ : a"),
            ("level-name", "mu\u{fffd}eco"),
            ("pvp", "true"),
        ];
        assert_eq!(options, changes(&shown));

        let motd = "\u{a7}6Año \\ 😀";
        write(data.path(), &changes(&[("motd", motd), ("pvp", "false")])).unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            b"#Minecraft\r\nmotd=\\u00a76A\\u00f1o \\\\ \\ud83d\\ude00\r\nlevel-name=mu\xf1eco\r\nrcon.password=secret\r\n#pvp=true\r\npvp=false"
        );
        assert_eq!(read(data.path()).unwrap()["motd"], motd);
    }

    #[test]
    fn a_protected_file_stays_as_it_is() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        fs::write(&file, "motd=a\n").unwrap();
        let writable = fs::metadata(&file).unwrap().permissions();
        let mut protected = writable.clone();
        protected.set_readonly(true);
        fs::set_permissions(&file, protected).unwrap();
        let change = changes(&[("motd", "b")]);
        assert!(write(data.path(), &change).is_err());
        assert_eq!(fs::read_dir(data.path()).unwrap().count(), 1);
        fs::set_permissions(&file, writable).unwrap();
        write(data.path(), &change).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "motd=b\n");
    }

    #[test]
    fn rejects_wrong_values_and_hidden_options() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        let text = "motd=a\nserver-port=1\nmax-players=2\npvp=true\nhardcore=false\ndifficulty=easy\nlevel-seed=\nrcon.password=old\nmanagement-server-secret=old\n";
        fs::write(&file, text).unwrap();
        for (key, value) in [
            ("motd", "a\nb\nenable-rcon=true"),
            ("motd", "a\rb"),
            ("level-seed", "1\nenable-rcon=true"),
            ("hardcore", "maybe"),
            ("max-tick-time", "60000"),
            ("management-server-secret", "new"),
            ("server-port", "0"),
            ("server-port", "70000"),
            ("max-players", "many"),
            ("pvp", "yes"),
            ("difficulty", "4"),
            ("rcon.password", "new"),
        ] {
            let result = write(data.path(), &changes(&[(key, value)]));
            assert!(result.is_err(), "{key}={value}");
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert!(is_valid("difficulty", "easy", "hard") && is_valid("gamemode", "0", "1"));
        assert!(
            !read(data.path())
                .unwrap()
                .values()
                .any(|value| value == "old")
        );
    }

    #[test]
    fn keeps_the_two_lines_and_the_spaces_of_a_message() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        fs::write(&file, "motd=One\\n\\u00a7aTwo\n").unwrap();
        assert_eq!(read(data.path()).unwrap()["motd"], "One\n\u{a7}aTwo");

        let motd = "   \u{a7}lCentered\n  below";
        write(data.path(), &changes(&[("motd", motd)])).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "motd=\\   \\u00a7lCentered\\n  below\n"
        );
        assert_eq!(read(data.path()).unwrap()["motd"], motd);
    }

    #[test]
    fn an_option_in_several_lines_is_one() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        let text = "! note \\\n# note \\\nmotd=Hello \\\r\n   big \\\r\n  world\r\nlevel-seed=a\\\\\npvp=true\n";
        fs::write(&file, text).unwrap();
        let options = read(data.path()).unwrap();
        assert_eq!(options["motd"], "Hello big world");
        assert_eq!(options["level-seed"], "a\\");
        write(data.path(), &changes(&[("pvp", "false")])).unwrap();
        let after = text.replace("pvp=true", "pvp=false");
        assert_eq!(fs::read_to_string(&file).unwrap(), after);
        write(data.path(), &changes(&[("motd", "Bye")])).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "! note \\\n# note \\\nmotd=Bye\r\nlevel-seed=a\\\\\npvp=false\n"
        );
    }

    #[test]
    fn a_space_at_the_end_does_not_join_two_options() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        fs::write(&file, "motd=Hi\\ \nlevel-seed=1\n").unwrap();
        assert_eq!(read(data.path()).unwrap()["level-seed"], "1");
        write(data.path(), &changes(&[("motd", "Bye")])).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "motd=Bye\nlevel-seed=1\n"
        );
    }

    #[test]
    fn a_text_can_be_the_word_of_a_switch() {
        assert!(is_valid("level-seed", "true", "other") && is_valid("motd", "false", "Hello"));
        assert!(!is_valid("pvp", "true", "other"));
        assert!(is_valid("option-of-a-mod", "", "any text"));
    }

    #[test]
    fn reads_only_an_icon_that_the_game_can_show() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join(ICON_FILE);
        assert_eq!(server_icon(data.path()).unwrap(), None);
        fs::write(&file, "text").unwrap();
        assert_eq!(server_icon(data.path()).unwrap(), None);
        let icon = b"\x89PNG\r\n\x1a\nrest";
        fs::write(&file, icon).unwrap();
        assert_eq!(server_icon(data.path()).unwrap().unwrap(), icon);
    }

    #[test]
    fn reads_the_names_of_the_players() {
        let data = tempfile::tempdir().unwrap();
        let text = r#"[{"uuid":"1","name":"zoe"},{"uuid":"2","name":"Ana","level":4}]"#;
        fs::write(data.path().join("ops.json"), text).unwrap();
        let lists = player_lists(data.path()).unwrap();
        assert_eq!(lists.operators, ["Ana", "zoe"]);
        assert!(lists.whitelist.is_empty());
        fs::write(data.path().join("whitelist.json"), "[{").unwrap();
        assert!(player_lists(data.path()).is_err());
    }
}
