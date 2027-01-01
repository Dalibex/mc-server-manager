//! The options of the game that the user can change: `server.properties` and the lists of players.

use std::{collections::BTreeMap, io, ops::RangeInclusive, path::Path};

use serde::Serialize;
use serde_json::Value;

use crate::{
    files, json_file,
    properties::{self, unescape},
    whitelist,
};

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
    let key = key.to_lowercase();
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
    let text = properties::try_read(data)?;
    let mut options = BTreeMap::new();
    for entry in properties::entries(&text) {
        let Some((key, value)) = properties::split(&entry.line) else {
            continue;
        };
        let key = unescape(key);
        if !is_secret(&key) {
            options.insert(key, unescape(value));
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
    let bytes = files::read(&file, files::LARGEST)?;
    let is_utf8 = std::str::from_utf8(&bytes).is_ok();
    let text = properties::decode(bytes);
    let mut result = String::with_capacity(text.len());
    for entry in properties::entries(&text) {
        let option = properties::split(&entry.line);
        let change = option.and_then(|(key, _)| Some((key, changes.get(&unescape(key))?)));
        let Some((key, value)) = change else {
            result.push_str(entry.raw);
            continue;
        };
        let end = entry.raw.trim_end_matches(['\r', '\n']).len();
        result += &format!("{key}={}{}", escape(value), &entry.raw[end..]);
    }
    let bytes = if is_utf8 {
        result.into_bytes()
    } else {
        // Each letter was one byte, and the new values have only ASCII
        result.chars().map(|letter| letter as u8).collect()
    };
    files::replace(&file, bytes)
}

pub fn is_valid(key: &str, old: &str, value: &str) -> bool {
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

/// The names in the lists of players. A missing file is an empty list.
pub fn player_lists(data: &Path, version: Option<&str>) -> io::Result<PlayerLists> {
    // A server that had a newer version still has its files, and does not read them
    let has_old_ones = whitelist::has_names(version) == Some(true);
    type Read = fn(&Path) -> io::Result<Vec<Value>>;
    let names = |file: &str, read: Read, old_file: &str| -> io::Result<Vec<String>> {
        let mut names = if has_old_ones || !data.join(file).exists() {
            old_names(&data.join(old_file))?
        } else {
            read(data)?
                .iter()
                .filter_map(|player| player["name"].as_str().map(str::to_owned))
                .collect()
        };
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    };
    Ok(PlayerLists {
        whitelist: names("whitelist.json", whitelist::read, whitelist::OLD_FILE)?,
        operators: names(
            "ops.json",
            |data| json_file::load_list(&data.join("ops.json")),
            "ops.txt",
        )?,
        banned: names(
            "banned-players.json",
            |data| json_file::load_list(&data.join("banned-players.json")),
            "banned-players.txt",
        )?,
    })
}

/// Before 1.7.6, each line has a player. In the list of the banned ones, more things go after it.
pub fn old_names(file: &Path) -> io::Result<Vec<String>> {
    let bytes = match files::read(file, files::LARGEST) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        bytes => bytes?,
    };
    let text = String::from_utf8_lossy(&bytes);
    let names = text
        .lines()
        .map(|line| line.split('|').next().unwrap_or(line).trim());
    let names = names.filter(|name| !name.is_empty() && !name.starts_with('#'));
    Ok(names.map(str::to_owned).collect())
}

/// Old versions read the file as Latin-1 and new ones as UTF-8. Codes work in all of them.
pub fn escape(value: &str) -> String {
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
    use std::fs;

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
            ("level-name", "muñeco"),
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
    fn hides_a_password_with_any_spelling() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        let text =
            "botToken=x\nrcon.p\\u0061ssword=x\nrcon.pass\\\n  word: x\nAPI_SECRET x\npvp=true\n";
        fs::write(&file, text).unwrap();
        let options = read(data.path()).unwrap();
        assert_eq!(options, changes(&[("pvp", "true")]));
        assert!(write(data.path(), &changes(&[("botToken", "y")])).is_err());
    }

    #[test]
    fn the_other_lines_stay_byte_by_byte() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("server.properties");
        for name in [&b"mu\xf1eco"[..], "muñeco".as_bytes()] {
            let text = |motd: &[u8]| {
                let start = b"  # \t\r\rlevel-name :".as_slice();
                let end = b"  \n\nseed\\=a b\\\n\n";
                [start, name, end, motd, b"\rpvp  true"].concat()
            };
            fs::write(&file, text(b"motd: a")).unwrap();
            write(data.path(), &changes(&[("motd", "b ")])).unwrap();
            assert_eq!(fs::read(&file).unwrap(), text(b"motd=b "));
            assert_eq!(read(data.path()).unwrap()["motd"], "b ");
        }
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
    fn reads_the_names_of_the_players() {
        let data = tempfile::tempdir().unwrap();
        let text = r#"[{"uuid":"1","name":"zoe"},{"uuid":"2","name":"Ana","level":4}]"#;
        fs::write(data.path().join("ops.json"), text).unwrap();
        fs::write(data.path().join("ops.txt"), "Old").unwrap();
        let lists = player_lists(data.path(), Some("1.21")).unwrap();
        assert_eq!(lists.operators, ["Ana", "zoe"]);
        assert!(lists.whitelist.is_empty());
        for damaged in ["", "[{", "{}"] {
            fs::write(data.path().join("whitelist.json"), damaged).unwrap();
            let error = player_lists(data.path(), None).unwrap_err();
            assert_eq!(error.to_string(), "code:damagedWhitelist", "{damaged:?}");
        }
        // The Compose file of a server can have this, and it is not an old version
        fs::write(data.path().join("whitelist.json"), text).unwrap();
        for version in ["LATEST", "SNAPSHOT", "${VERSION}"] {
            let lists = player_lists(data.path(), Some(version)).unwrap();
            assert_eq!(lists.operators, ["Ana", "zoe"], "{version}");
            assert_eq!(lists.whitelist, ["Ana", "zoe"], "{version}");
        }
        // After a change to an older version, the newer files are still there
        let lists = player_lists(data.path(), Some("1.7.2")).unwrap();
        assert_eq!(lists.operators, ["Old"]);
        assert!(lists.whitelist.is_empty());
    }
}
