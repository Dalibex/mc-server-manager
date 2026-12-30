//! The options of the game that the user can change: `server.properties` and the lists of players.

use std::{collections::BTreeMap, fs, io, ops::RangeInclusive, path::Path};

use serde::Serialize;
use serde_json::Value;

use crate::properties;

enum Kind {
    Text,
    Number(RangeInclusive<u32>),
    Switch,
    /// Before Minecraft 1.14, the file has the position in the list instead of the name.
    OneOf([&'static str; 4]),
}

/// The app shows only these ones. The file also has the RCON password, which stays here.
fn kind(key: &str) -> Option<Kind> {
    Some(match key {
        "motd" => Kind::Text,
        "server-port" => Kind::Number(1..=65535),
        "max-players" => Kind::Number(1..=10_000),
        "view-distance" | "simulation-distance" => Kind::Number(2..=32),
        "difficulty" => Kind::OneOf(["peaceful", "easy", "normal", "hard"]),
        "gamemode" => Kind::OneOf(["survival", "creative", "adventure", "spectator"]),
        "pvp" | "white-list" | "online-mode" | "allow-flight" | "enable-command-block" => {
            Kind::Switch
        }
        _ => return None,
    })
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
    for line in text.lines() {
        if let Some((key, value)) = split(line)
            && kind(key).is_some()
        {
            options.insert(key.to_owned(), properties::unescape(value));
        }
    }
    Ok(options)
}

/// Changes some options and keeps the rest of the file, byte by byte. The server must be closed,
/// because it writes the file again.
pub fn write(data: &Path, changes: &BTreeMap<String, String>) -> io::Result<()> {
    for (key, value) in changes {
        if !is_valid(key, value) {
            let text = format!("\"{value}\" is not valid for {key}");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, text));
        }
    }
    // A link must stay a link
    let file = data.join(properties::FILE).canonicalize()?;
    let bytes = fs::read(&file)?;
    let mut result = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let text = String::from_utf8_lossy(line);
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

fn is_valid(key: &str, value: &str) -> bool {
    match kind(key) {
        Some(Kind::Text) => !value.contains(['\n', '\r']) && value.len() <= 500,
        Some(Kind::Number(range)) => value.parse().is_ok_and(|number| range.contains(&number)),
        Some(Kind::Switch) => ["true", "false"].contains(&value),
        Some(Kind::OneOf(names)) => names.contains(&value) || ["0", "1", "2", "3"].contains(&value),
        None => false,
    }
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
    for letter in value.chars() {
        match letter {
            '\\' => text.push_str("\\\\"),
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
        assert_eq!(options, changes(&[("motd", "Hola ñ : a"), ("pvp", "true")]));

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
        fs::write(&file, "motd=a\n").unwrap();
        for (key, value) in [
            ("motd", "a\nenable-rcon=true"),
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
        assert_eq!(fs::read_to_string(&file).unwrap(), "motd=a\n");
        assert!(is_valid("difficulty", "hard") && is_valid("gamemode", "1"));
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
