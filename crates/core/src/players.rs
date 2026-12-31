//! The players that a server remembers.

use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::Value;

use crate::{files, properties};

const NAMES_FILE: &str = "usercache.json";
/// Where the world keeps one file for each player, in new and old versions of the game.
const FOLDERS: [&str; 2] = ["players/data", "playerdata"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownPlayer {
    pub name: String,
    pub uuid: Option<String>,
    /// When the server saved the player for the last time, in seconds since 1970. Without it, the
    /// server knows the name, but the player has not joined this world.
    pub last_seen: Option<u64>,
}

/// The server forgets a name one month after its last use, so the list has no older players.
pub fn known(data: &Path) -> io::Result<Vec<KnownPlayer>> {
    let list: Value = match files::read(&data.join(NAMES_FILE), files::LARGEST) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        bytes => serde_json::from_slice(&bytes?)?,
    };
    let world = properties::world_folder(data).ok();
    let mut players: Vec<_> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|player| {
            let uuid = player["uuid"].as_str().filter(|uuid| is_uuid(uuid));
            Some(KnownPlayer {
                name: player["name"].as_str()?.to_owned(),
                uuid: uuid.map(str::to_owned),
                last_seen: uuid.and_then(|uuid| last_seen(world.as_deref()?, uuid)),
            })
        })
        .collect();
    players.sort_by_key(|player| {
        (
            u64::MAX - player.last_seen.unwrap_or(0),
            player.name.to_lowercase(),
        )
    });
    Ok(players)
}

/// Reads the answer of `list uuids`, such as `There are 1 of a max of 10 players online: Ana (…)`, or
/// the one of `list`. It is nothing if the server answers in another way, which some mods change.
pub fn online(answer: &str) -> Option<Vec<KnownPlayer>> {
    let (count, names) = answer.split_once(':')?;
    if !count.contains(|letter: char| letter.is_ascii_digit()) {
        return None;
    }
    let names = names.split([',', '\n']).map(str::trim);
    names
        .filter(|name| !name.is_empty())
        .map(|entry| {
            let with_uuid = entry
                .strip_suffix(')')
                .and_then(|entry| entry.split_once(" ("));
            let (name, uuid) = match with_uuid {
                Some((name, uuid)) if is_uuid(uuid) => (name, Some(uuid.to_owned())),
                _ => (entry, None),
            };
            is_name(name).then(|| KnownPlayer {
                name: name.to_owned(),
                uuid,
                last_seen: None,
            })
        })
        .collect()
}

/// With the Geyser plugin, some names start with a dot or a star.
fn is_name(text: &str) -> bool {
    let name = text.strip_prefix(['.', '*']).unwrap_or(text);
    (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// It becomes part of a path.
fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

fn last_seen(world: &Path, uuid: &str) -> Option<u64> {
    let modified = FOLDERS.iter().find_map(|folder| {
        let file = world.join(folder).join(format!("{uuid}.dat"));
        fs::metadata(file).ok()?.modified().ok()
    });
    let time = |time: SystemTime| Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs());
    modified.and_then(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_last_players_first() {
        let data = tempfile::tempdir().unwrap();
        assert!(known(data.path()).unwrap().is_empty());

        let uuid = |digit: &str| format!("0000000{digit}-0000-4000-8000-000000000000");
        let names = [("Never", "1"), ("Old", "2"), ("New", "3")];
        let list: Vec<_> = names
            .iter()
            .map(|(name, digit)| serde_json::json!({ "name": name, "uuid": uuid(digit) }))
            .chain([
                serde_json::json!({ "name": "Strange", "uuid": "../../../../../../world/level.dat__" }),
                serde_json::json!({ "uuid": uuid("4") }),
            ])
            .collect();
        fs::write(data.path().join(NAMES_FILE), Value::from(list).to_string()).unwrap();
        fs::write(data.path().join("server.properties"), "level-name=my world").unwrap();
        for (folder, digit, seconds) in [("playerdata", "2", 100), ("players/data", "3", 200)] {
            let folder = data.path().join("my world").join(folder);
            fs::create_dir_all(&folder).unwrap();
            let file = fs::File::create(folder.join(format!("{}.dat", uuid(digit)))).unwrap();
            let time = UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            file.set_modified(time).unwrap();
        }

        let players = known(data.path()).unwrap();
        let shown: Vec<_> = players
            .iter()
            .map(|player| (player.name.as_str(), player.last_seen))
            .collect();
        assert_eq!(
            shown,
            [
                ("New", Some(200)),
                ("Old", Some(100)),
                ("Never", None),
                ("Strange", None)
            ]
        );
        assert_eq!(players[3].uuid, None);

        fs::write(data.path().join(NAMES_FILE), "[{").unwrap();
        assert!(known(data.path()).is_err());
    }

    #[test]
    fn reads_the_answers_of_the_game() {
        let names = |answer| {
            let players = online(answer)?;
            let names = players.into_iter();
            Some(
                names
                    .map(|player| (player.name, player.uuid.is_some()))
                    .collect::<Vec<_>>(),
            )
        };
        let uuid = "853c80ef-3c37-49fd-aa49-938b674adae6";
        let two =
            format!("There are 2 of a max of 10 players online: Ana ({uuid}), .Leo_1 ({uuid})");
        assert_eq!(
            names(&two),
            Some(vec![("Ana".into(), true), (".Leo_1".into(), true)])
        );
        // Before Minecraft 1.13
        assert_eq!(
            names("There are 1/20 players online:\nAna"),
            Some(vec![("Ana".into(), false)])
        );
        assert_eq!(
            names("There are 0 of a max of 2 players online: "),
            Some(Vec::new())
        );
        for strange in [
            "Unknown command",
            "Usage: /list",
            "There are 1 players online: [VIP] Ana",
        ] {
            assert_eq!(names(strange), None, "{strange}");
        }
    }
}
