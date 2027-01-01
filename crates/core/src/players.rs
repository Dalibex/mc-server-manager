//! The players that a server remembers.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, hash_map::Entry},
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{files, json_file, ping::Players, properties, world::TICKS_IN_A_SECOND};

const NAMES_FILE: &str = "usercache.json";
/// The game writes this instead of the name of a player who hides it.
pub const HIDDEN_NAME: &str = "Anonymous Player";
/// Where the world keeps one file for each player, in new and old versions of the game.
const FOLDERS: [&str; 2] = ["players/data", "playerdata"];
/// The same for the statistics. Minecraft 26.1 moved them.
const STATS_FOLDERS: [&str; 2] = ["players/stats", "stats"];
/// The file has a line for each kind of item that the player has used, and mods bring thousands.
const LARGEST_STATS: u64 = 4 << 20;
/// Who played less than this and has no name says nothing.
const SHORTEST_UNKNOWN: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownPlayer {
    pub name: String,
    pub uuid: Option<String>,
    /// When the server saved the player for the last time, in seconds since 1970. Without it, the
    /// server knows the name, but the player has not joined this world.
    pub last_seen: Option<u64>,
}

/// The cache of the names of a server, as it is in the file.
pub fn remembered(data: &Path) -> io::Result<Vec<Value>> {
    json_file::load_list(&data.join(NAMES_FILE))
}

/// How long a player has been in a world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerTime {
    /// The server forgets it one month after its last use.
    pub name: Option<String>,
    pub uuid: String,
    /// In seconds.
    pub played: u64,
    /// The same as in `KnownPlayer`.
    pub last_seen: Option<u64>,
}

/// The server forgets a name one month after its last use, so the list has no older players.
pub fn known(data: &Path) -> io::Result<Vec<KnownPlayer>> {
    let world = properties::world_folder(data).ok();
    let mut players: Vec<_> = names(data)?
        .into_iter()
        .map(|(name, uuid)| KnownPlayer {
            last_seen: uuid
                .as_deref()
                .and_then(|uuid| last_seen(world.as_deref()?, uuid)),
            name,
            uuid,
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

/// The names that the server remembers, with their identifiers.
fn names(data: &Path) -> io::Result<Vec<(String, Option<String>)>> {
    Ok(remembered(data)?
        .iter()
        .filter_map(|player| {
            let uuid = player["uuid"].as_str().filter(|uuid| is_uuid(uuid));
            Some((player["name"].as_str()?.to_owned(), uuid.map(str::to_owned)))
        })
        .collect())
}

/// How long each player has played, with the longest time first. The game counts it in the files of
/// the world, so it also has the time from before the user had the app.
pub fn times(data: &Path) -> io::Result<Vec<PlayerTime>> {
    let Ok(world) = properties::world_folder(data) else {
        return Ok(Vec::new());
    };
    // Without the names, the time is still there
    let names: HashMap<_, _> = names(data)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, uuid)| Some((uuid?, name)))
        .collect();
    let mut times = Vec::new();
    let mut named: HashMap<String, PlayerTime> = HashMap::new();
    for (uuid, played) in played_seconds(&world)? {
        let name = names.get(&uuid);
        if name.is_none() && played <= SHORTEST_UNKNOWN {
            continue;
        }
        let time = PlayerTime {
            name: name.cloned(),
            last_seen: last_seen(&world, &uuid),
            uuid,
            played,
        };
        match name.map(|name| named.entry(name.to_lowercase())) {
            None => times.push(time),
            Some(Entry::Vacant(place)) => drop(place.insert(time)),
            // A player who changes between a real account and an offline one has two files
            Some(Entry::Occupied(mut other)) => other.get_mut().join(time),
        }
    }
    times.extend(named.into_values());
    times.sort_by_cached_key(|time| {
        let name = time.name.as_ref().map(|name| name.to_lowercase());
        (Reverse(time.played), name, time.uuid.clone())
    });
    Ok(times)
}

impl PlayerTime {
    /// Adds another account of the same player. The skin is the one of the last visit.
    fn join(&mut self, other: Self) {
        let played = self.played + other.played;
        if other.last_seen > self.last_seen {
            *self = other;
        }
        self.played = played;
    }
}

/// The time of each identifier in the statistics of a world. The order is always the same, so that
/// two accounts without a date join in the same way each time.
fn played_seconds(world: &Path) -> io::Result<BTreeMap<String, u64>> {
    let mut played = BTreeMap::new();
    for folder in STATS_FOLDERS {
        let files = match fs::read_dir(world.join(folder)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            files => files?,
        };
        for file in files {
            let file = file?.path();
            let name = file.file_name().and_then(|name| name.to_str());
            let uuid = name.and_then(|name| name.strip_suffix(".json"));
            let is_new = |uuid: &&str| is_uuid(uuid) && !played.contains_key(*uuid);
            let Some(uuid) = uuid.filter(is_new) else {
                continue;
            };
            // A damaged file must not hide the other players
            if let Ok(stats) = files::read(&file, LARGEST_STATS)
                && let Some(ticks) = played_ticks(&stats)
            {
                played.insert(uuid.to_owned(), u64::from(ticks) / TICKS_IN_A_SECOND);
            }
        }
    }
    Ok(played)
}

/// The part of the statistics that says how long the player has played. The rest can have thousands
/// of lines, and the app does not keep them in memory. The game counts in 32 bits.
#[derive(Deserialize)]
struct Stats {
    #[serde(default)]
    stats: Groups,
    /// Before Minecraft 1.13.
    #[serde(rename = "stat.playOneMinute")]
    oldest: Option<u32>,
}

#[derive(Default, Deserialize)]
struct Groups {
    #[serde(default, rename = "minecraft:custom")]
    custom: Custom,
}

#[derive(Default, Deserialize)]
struct Custom {
    /// Since Minecraft 1.17.
    #[serde(rename = "minecraft:play_time")]
    play_time: Option<u32>,
    /// Since Minecraft 1.13. It never counted minutes.
    #[serde(rename = "minecraft:play_one_minute")]
    play_one_minute: Option<u32>,
}

fn played_ticks(stats: &[u8]) -> Option<u32> {
    let Stats { stats, oldest } = serde_json::from_slice(stats).ok()?;
    let Custom {
        play_time,
        play_one_minute,
    } = stats.custom;
    play_time.or(play_one_minute).or(oldest)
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

/// A plugin can write lines of text in the place of the names. Then the server tells how many players
/// there are, and not who.
pub fn without_messages(mut players: Players) -> Players {
    let names = &players.names;
    let are_names = names
        .iter()
        .all(|name| name == HIDDEN_NAME || is_name_in_game(name));
    if !are_names || usize::try_from(players.online).is_ok_and(|online| names.len() > online) {
        players.names.clear();
    }
    players
}

/// What the game itself accepts. Without an account, a name can have more than letters.
fn is_name_in_game(text: &str) -> bool {
    (1..=16).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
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

    fn uuid(digit: u32) -> String {
        format!("0000000{digit}-0000-4000-8000-000000000000")
    }

    /// Writes the names of the server.
    fn remember(data: &Path, players: &[(&str, u32)]) {
        let entry =
            |(name, digit): &(&str, u32)| serde_json::json!({ "name": name, "uuid": uuid(*digit) });
        let list: Vec<_> = players.iter().map(entry).collect();
        fs::write(data.join(NAMES_FILE), Value::from(list).to_string()).unwrap();
    }

    fn write_stats(world: &Path, folder: &str, digit: u32, stats: &str) {
        let folder = world.join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{}.json", uuid(digit))), stats).unwrap();
    }

    fn stats(count: &str, ticks: u64) -> String {
        format!(
            r#"{{"stats":{{"minecraft:custom":{{"minecraft:{count}":{ticks},"minecraft:jump":7}}}},"DataVersion":1}}"#
        )
    }

    fn names_and_times(data: &Path) -> Vec<(Option<String>, u64)> {
        let players = times(data).unwrap().into_iter();
        players.map(|player| (player.name, player.played)).collect()
    }

    #[test]
    fn reads_the_time_of_each_player_in_every_format() {
        let data = tempfile::tempdir().unwrap();
        assert_eq!(times(data.path()).unwrap(), []);
        let world = data.path().join("world");
        remember(
            data.path(),
            &[("New", 1), ("Middle", 2), ("Old", 3), ("Moved", 4)],
        );
        write_stats(&world, "stats", 1, &stats("play_time", 20 * 3600));
        write_stats(&world, "stats", 2, &stats("play_one_minute", 20 * 7200));
        write_stats(
            &world,
            "stats",
            3,
            r#"{"stat.jump":3,"stat.playOneMinute":2000}"#,
        );
        // Minecraft 26.1 moved the folder, and an older copy can still be there
        write_stats(&world, "stats", 4, &stats("play_time", 20));
        write_stats(&world, "players/stats", 4, &stats("play_time", 20 * 9000));
        let name = |name: &str| Some(name.to_owned());
        assert_eq!(
            names_and_times(data.path()),
            [
                (name("Moved"), 9000),
                (name("Middle"), 7200),
                (name("New"), 3600),
                (name("Old"), 100)
            ]
        );
    }

    #[test]
    fn a_strange_file_does_not_hide_the_other_players() {
        let data = tempfile::tempdir().unwrap();
        let world = data.path().join("world");
        remember(data.path(), &[("Ana", 1), ("Broken", 2)]);
        write_stats(&world, "stats", 1, &stats("play_time", 200));
        let huge = stats("play_time", 20) + &" ".repeat(LARGEST_STATS as usize);
        for strange in [
            "",
            "{",
            "[]",
            r#"{"stats":7}"#,
            r#"{"stats":{"minecraft:custom":{"minecraft:play_time":-20}}}"#,
            &stats("play_time", u64::MAX),
            &huge,
        ] {
            write_stats(&world, "stats", 2, strange);
            assert_eq!(
                names_and_times(data.path()),
                [(Some("Ana".to_owned()), 10)],
                "{}",
                &strange[..strange.len().min(80)]
            );
        }
        fs::write(world.join("stats/notes.json"), stats("play_time", 200)).unwrap();
        fs::create_dir(world.join("stats").join(format!("{}.json", uuid(5)))).unwrap();
        assert_eq!(times(data.path()).unwrap().len(), 1);

        // The names are damaged, and not the times
        fs::write(data.path().join(NAMES_FILE), "[{").unwrap();
        write_stats(&world, "stats", 1, &stats("play_time", 20 * 61));
        assert_eq!(names_and_times(data.path()), [(None, 61)]);
        fs::write(data.path().join("server.properties"), "level-name=../other").unwrap();
        assert_eq!(times(data.path()).unwrap(), []);
    }

    #[test]
    fn a_player_without_a_name_needs_more_than_a_minute() {
        let data = tempfile::tempdir().unwrap();
        let world = data.path().join("world");
        remember(data.path(), &[("Short", 1)]);
        for (digit, seconds) in [(1, 1), (2, 60), (3, 61)] {
            write_stats(&world, "stats", digit, &stats("play_time", 20 * seconds));
        }
        assert_eq!(
            names_and_times(data.path()),
            [(None, 61), (Some("Short".to_owned()), 1)]
        );
    }

    #[test]
    fn two_accounts_with_one_name_are_one_player() {
        let data = tempfile::tempdir().unwrap();
        let world = data.path().join("world");
        remember(data.path(), &[("ana", 1), ("Ana", 2)]);
        fs::create_dir_all(world.join("playerdata")).unwrap();
        for (digit, seconds) in [(1, 500), (2, 900)] {
            write_stats(&world, "stats", digit, &stats("play_time", 20 * 100));
            let file = world
                .join("playerdata")
                .join(format!("{}.dat", uuid(digit)));
            let time = UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            fs::File::create(file).unwrap().set_modified(time).unwrap();
        }
        let ana = PlayerTime {
            name: Some("Ana".into()),
            uuid: uuid(2),
            played: 200,
            last_seen: Some(900),
        };
        assert_eq!(times(data.path()).unwrap(), [ana]);
    }

    #[test]
    fn a_message_in_the_place_of_the_names_is_not_a_player() {
        let names = |online, names: &[&str]| {
            let names = names.iter().map(|name| (*name).to_owned()).collect();
            let max = 20;
            without_messages(Players { online, max, names }).names
        };
        assert_eq!(names(3, &["Ana", ".Leo_1"]), ["Ana", ".Leo_1"]);
        assert_eq!(names(2, &["Ana", HIDDEN_NAME]), ["Ana", HIDDEN_NAME]);
        // Some servers accept other names, and the game shows them
        assert_eq!(names(3, &["Ana", "Leo-1", "[VIP]Zoe"]).len(), 3);
        assert!(names(3, &["Name_of_17_lettrs", "Ana"]).is_empty());
        assert!(names(3, &["Iñaki", "Ana"]).is_empty());
        assert!(names(3, &["Welcome to my server", "Ana"]).is_empty());
        assert!(names(3, &["", "Ana"]).is_empty());
        assert!(names(3, &["§aShop"]).is_empty());
        // Each line can also look like a name
        assert!(names(1, &["Welcome", "friends"]).is_empty());
        assert!(names(0, &["Welcome"]).is_empty());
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
