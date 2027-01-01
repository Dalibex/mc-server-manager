//! The whitelist of a closed server. An open one writes the file by itself, after its own commands.

use std::{
    io,
    path::{Path, PathBuf},
};

use md5::{Digest, Md5};
use serde_json::{Value, json};

use crate::{
    files,
    options::old_names,
    players,
    properties::{self, unescape},
    skins::{Account, is_account_name, plain_uuid},
    version::is_before,
};

const FILE: &str = "whitelist.json";
/// Before 1.7.6.
pub const OLD_FILE: &str = "white-list.txt";

/// What the files of a server say about somebody who the user wants in the list.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Listed,
    /// Not in the list, but nobody else has to say the identifier.
    Known(Account),
    /// Only Mojang knows the identifier.
    Unknown,
}

/// Looks for a player in the files of a server. `today` is such as `20261230`.
pub fn find(data: &Path, name: &str, today: &str) -> io::Result<Found> {
    if !is_account_name(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let entries = read(data)?;
    if !checks_accounts(data)? {
        let uuid = offline_uuid(name);
        let is_listed = entries
            .iter()
            .any(|entry| readable_uuid(entry).as_ref() == Some(&uuid));
        return Ok(if is_listed {
            Found::Listed
        } else {
            let name = name.to_owned();
            Found::Known(Account { uuid, name })
        });
    }
    let is_listed = |entry: &Value| {
        is_account_named(entry, name) && readable_uuid(entry).is_some_and(|uuid| is_account(&uuid))
    };
    if entries.iter().any(is_listed) {
        return Ok(Found::Listed);
    }
    Ok(cached(data, name, today).map_or(Found::Unknown, Found::Known))
}

/// Adds a player, unless their identifier is already there. The server must be closed, because it
/// writes the file again.
pub fn add(data: &Path, account: &Account) -> io::Result<()> {
    let mut entries = read(data)?;
    let own = entries
        .iter_mut()
        .find(|entry| uuid_of(entry).as_ref() == Some(&account.uuid));
    match own {
        Some(entry) if readable_uuid(entry).is_some() && entry["name"] == *account.name => {
            return Ok(());
        }
        // The player has changed their name, or the game cannot read the identifier
        Some(entry) => {
            entry["uuid"] = with_hyphens(&account.uuid).into();
            entry["name"] = account.name.as_str().into();
        }
        None => entries.push(json!({
            "uuid": with_hyphens(&account.uuid),
            "name": account.name,
        })),
    }
    write(data, &entries)
}

/// Removes a player with all their identifiers. Any name can be in the file, such as the ones of
/// the Geyser plugin.
pub fn remove(data: &Path, name: &str) -> io::Result<()> {
    let mut entries = read(data)?;
    let has_accounts = checks_accounts(data)?;
    let count = entries.len();
    entries.retain(|entry| {
        let is_same = if has_accounts {
            is_account_named(entry, name)
        } else {
            entry["name"] == *name
        };
        !is_same
    });
    if entries.len() == count {
        return Ok(());
    }
    write(data, &entries)
}

/// Whether the lists of a version have only names, if its number says it.
pub fn has_names(version: Option<&str>) -> Option<bool> {
    is_before(version, &[1, 7, 6])
}

/// Before 1.7.6, the list has only names, and nobody has to look for an identifier. Without a version,
/// the file that is there says it.
pub fn is_of_names(data: &Path, version: Option<&str>) -> bool {
    has_names(version).unwrap_or_else(|| data.join(OLD_FILE).exists() && !data.join(FILE).exists())
}

/// Adds a player to a list of names. The game writes them in small letters, and only finds those.
pub fn add_name(data: &Path, name: &str) -> io::Result<()> {
    if !is_account_name(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut names = old_names(&data.join(OLD_FILE))?;
    if names.iter().any(|other| other.eq_ignore_ascii_case(name)) {
        return Ok(());
    }
    names.push(name.to_ascii_lowercase());
    write_names(data, &names)
}

/// Removes a player from a list of names.
pub fn remove_name(data: &Path, name: &str) -> io::Result<()> {
    let mut names = old_names(&data.join(OLD_FILE))?;
    let count = names.len();
    names.retain(|other| !other.eq_ignore_ascii_case(name));
    if names.len() == count {
        return Ok(());
    }
    write_names(data, &names)
}

fn write_names(data: &Path, names: &[String]) -> io::Result<()> {
    let lines: String = names.iter().map(|name| format!("{name}\n")).collect();
    files::replace(&place_of(data, OLD_FILE)?, lines)
}

/// The entries of the list. A missing file is an empty one. A damaged one is an error, so that
/// nobody overwrites it.
pub fn read(data: &Path) -> io::Result<Vec<Value>> {
    let bytes = match files::read(&data.join(FILE), files::LARGEST) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        bytes => bytes?,
    };
    serde_json::from_slice(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "code:damagedWhitelist"))
}

fn write(data: &Path, entries: &[Value]) -> io::Result<()> {
    files::replace(&place_of(data, FILE)?, serde_json::to_vec_pretty(entries)?)
}

/// Where a file is. A link must stay a link.
fn place_of(data: &Path, name: &str) -> io::Result<PathBuf> {
    let file = data.join(name);
    match file.canonicalize() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(file),
        found => found,
    }
}

/// The account that the server remembers with this name. It only saves a request, so a damaged file
/// counts as empty.
fn cached(data: &Path, name: &str, today: &str) -> Option<Account> {
    let players = players::remembered(data).unwrap_or_default();
    let mut own = players
        .iter()
        .filter(|entry| is_account_named(entry, name) && is_fresh(entry, today));
    own.find_map(|entry| {
        Some(Account {
            uuid: uuid_of(entry).filter(|uuid| is_account(uuid))?,
            name: entry["name"].as_str()?.to_owned(),
        })
    })
}

/// Somebody else can have the name after a while, so each player of the cache has an end, such as
/// `2026-12-30 20:00:00 +0100`.
fn is_fresh(entry: &Value, today: &str) -> bool {
    let end = entry["expiresOn"].as_str().and_then(|end| end.get(..10));
    end.map(|day| day.replace('-', "")).is_some_and(|day| {
        day.len() == today.len() && day.bytes().all(|byte| byte.is_ascii_digit()) && *day >= *today
    })
}

/// Whether the server asks Mojang for each player who joins. Without that, the identifier comes from
/// the exact name, so `ana` and `Ana` are two players.
fn checks_accounts(data: &Path) -> io::Result<bool> {
    // The game takes any other text as no
    Ok(properties::get(&properties::try_read(data)?, "online-mode")
        .map(unescape)
        .is_none_or(|value| value.eq_ignore_ascii_case("true")))
}

/// Mojang does not give the same name in another case to somebody else.
fn is_account_named(entry: &Value, name: &str) -> bool {
    entry["name"]
        .as_str()
        .is_some_and(|other| other.to_lowercase() == name.to_lowercase())
}

/// The first digit of the third group is the version. Accounts have 4, and the identifiers that the
/// game invents have 3.
fn is_account(uuid: &str) -> bool {
    uuid.as_bytes()[12] == b'4'
}

fn uuid_of(entry: &Value) -> Option<String> {
    plain_uuid(entry["uuid"].as_str()?)
}

/// The same, only if the game can read it. It needs the hyphens in their place.
fn readable_uuid(entry: &Value) -> Option<String> {
    let text = entry["uuid"].as_str()?;
    plain_uuid(text).filter(|uuid| with_hyphens(uuid).eq_ignore_ascii_case(text))
}

/// The identifier that the game gives to a name without asking anybody: a UUID of version 3.
fn offline_uuid(name: &str) -> String {
    let mut bytes = Md5::digest(format!("OfflinePlayer:{name}"));
    bytes[6] = bytes[6] & 0x0f | 0x30;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn with_hyphens(uuid: &str) -> String {
    let parts = [0..8, 8..12, 12..16, 16..20, 20..32];
    parts.map(|part| &uuid[part]).join("-")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::*;

    const ONLINE: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";
    const PLAIN: &str = "069a79f444e94726a5befca90e38aaf5";
    /// The one that the game gives to `Notch` in a server without account check.
    const OFFLINE: &str = "b50ad385-829d-3141-a216-7e7d7539ba7f";
    const PLAIN_OFFLINE: &str = "b50ad385829d3141a2167e7d7539ba7f";

    const TODAY: &str = "20261231";

    #[test]
    fn a_server_from_before_1_7_6_has_a_list_of_names() {
        for (version, is_old) in [
            (Some("1.2.5"), true),
            (Some("1.7.5"), true),
            (Some("1.7.6"), false),
            (Some("1.12.2"), false),
            (Some("26.4.1"), false),
            (None, false),
        ] {
            let data = Data::new("");
            assert_eq!(is_of_names(data.0.path(), version), is_old, "{version:?}");
        }
        let data = Data::new("");
        data.write(OLD_FILE, "");
        assert!(is_of_names(data.0.path(), None));
        let list = || fs::read_to_string(data.0.path().join(OLD_FILE)).unwrap();
        add_name(data.0.path(), "Notch").unwrap();
        add_name(data.0.path(), "jeb_").unwrap();
        add_name(data.0.path(), "NOTCH").unwrap();
        assert_eq!(list(), "notch\njeb_\n");
        remove_name(data.0.path(), "Notch").unwrap();
        remove_name(data.0.path(), "Alex").unwrap();
        assert_eq!(list(), "jeb_\n");
        assert!(add_name(data.0.path(), "a\nb").is_err());
        assert!(!data.0.path().join(FILE).exists());
    }

    struct Data(tempfile::TempDir);

    impl Data {
        fn new(properties: &str) -> Self {
            let data = Self(tempfile::tempdir().unwrap());
            data.write(properties::FILE, properties);
            data
        }

        fn write(&self, name: &str, text: impl AsRef<[u8]>) {
            fs::write(self.0.path().join(name), text).unwrap();
        }

        fn cache(&self, players: &[(&str, &str)]) {
            let players = players.iter();
            let list = players.map(|(name, uuid)| {
                json!({ "name": name, "uuid": uuid, "expiresOn": "2027-01-30 20:00:00 +0100" })
            });
            self.write("usercache.json", Value::from_iter(list).to_string());
        }

        fn list(&self) -> Value {
            serde_json::from_slice(&fs::read(self.0.path().join(FILE)).unwrap()).unwrap()
        }

        fn find(&self, name: &str) -> Found {
            find(self.0.path(), name, TODAY).unwrap()
        }
    }

    fn account(name: &str, uuid: &str) -> Account {
        Account {
            uuid: uuid.to_owned(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn a_server_without_account_check_gives_its_own_identifiers() {
        let data = Data::new("online-mode=false\n");
        let known = Found::Known(account("Notch", PLAIN_OFFLINE));
        assert_eq!(data.find("Notch"), known);
        // The identifier comes from the name, so the cache has nothing to say
        data.cache(&[("Notch", ONLINE), ("NOTCH", OFFLINE)]);
        assert_eq!(data.find("Notch"), known);
        // The game reads any other text as no
        let data = Data::new("online-mode=no\n");
        assert_eq!(data.find("Notch"), known);
        for properties in ["", "online-mode=true", "online-mode=TRUE"] {
            assert_eq!(Data::new(properties).find("Notch"), Found::Unknown);
        }
    }

    #[test]
    fn without_account_check_the_capital_letters_make_another_player() {
        let data = Data::new("online-mode=false\n");
        let add_new = |name: &str| {
            let Found::Known(account) = data.find(name) else {
                panic!("{name} is not new");
            };
            assert_eq!(account.name, name);
            add(data.0.path(), &account).unwrap();
            assert_eq!(data.find(name), Found::Listed);
        };
        let names = || {
            let list = data.list();
            let entries = list.as_array().unwrap().iter();
            entries
                .map(|entry| entry["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        add_new("ana");
        add_new("Ana");
        assert_eq!(names(), ["ana", "Ana"]);
        assert_ne!(data.list()[0]["uuid"], data.list()[1]["uuid"]);
        remove(data.0.path(), "ana").unwrap();
        assert_eq!(names(), ["Ana"]);
        // With the identifier of the account, the player could not join
        data.write(FILE, json!([{ "uuid": ONLINE, "name": "Ana" }]).to_string());
        add_new("Ana");
    }

    #[test]
    fn uses_only_the_right_identifiers_of_the_cache() {
        let data = Data::new("online-mode=true\n");
        data.cache(&[("Notch", OFFLINE), ("Notch", ONLINE)]);
        assert_eq!(data.find("notch"), Found::Known(account("Notch", PLAIN)));
        data.cache(&[("Notch", OFFLINE)]);
        assert_eq!(data.find("Notch"), Found::Unknown);
        // The cache only saves a request
        data.write("usercache.json", "[{");
        assert_eq!(data.find("Notch"), Found::Unknown);
    }

    #[test]
    fn asks_again_when_the_cache_is_too_old() {
        let data = Data::new("");
        for (end, found) in [
            (Some("2027-01-30 20:00:00 +0100"), true),
            (Some("2026-12-31 00:00:00 +0000"), true),
            (Some("2026-12-30 23:59:59 +0000"), false),
            (Some("tomorrow, or later"), false),
            (Some(""), false),
            (None, false),
        ] {
            let entry = json!({ "name": "Notch", "uuid": ONLINE, "expiresOn": end });
            data.write("usercache.json", json!([entry]).to_string());
            let is_known = data.find("Notch") != Found::Unknown;
            assert_eq!(is_known, found, "{end:?}");
        }
    }

    #[test]
    fn repairs_an_identifier_that_the_game_cannot_read() {
        for (mode, plain, right) in [("true", PLAIN, ONLINE), ("false", PLAIN_OFFLINE, OFFLINE)] {
            let data = Data::new(&format!("online-mode={mode}"));
            let entry = json!({ "uuid": plain, "name": "Notch", "note": 1 });
            data.write(FILE, json!([entry]).to_string());
            assert_ne!(data.find("Notch"), Found::Listed);
            add(data.0.path(), &account("Notch", plain)).unwrap();
            let entry = json!({ "uuid": right, "name": "Notch", "note": 1 });
            assert_eq!(data.list(), json!([entry]));
            assert_eq!(data.find("Notch"), Found::Listed);
        }
    }

    #[test]
    fn a_protected_file_stays_as_it_is() {
        let data = Data::new("");
        let file = data.0.path().join(FILE);
        let text = json!([{ "uuid": OFFLINE, "name": "Ana" }]).to_string();
        data.write(FILE, &text);
        let writable = fs::metadata(&file).unwrap().permissions();
        let mut protected = writable.clone();
        protected.set_readonly(true);
        fs::set_permissions(&file, protected).unwrap();
        for result in [
            add(data.0.path(), &account("Notch", PLAIN)),
            remove(data.0.path(), "Ana"),
        ] {
            let kind = result.unwrap_err().kind();
            assert_eq!(kind, io::ErrorKind::PermissionDenied);
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        // Nothing else is left next to it
        assert_eq!(fs::read_dir(data.0.path()).unwrap().count(), 2);
        fs::set_permissions(&file, writable).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link() {
        let data = Data::new("");
        let shared = tempfile::tempdir().unwrap();
        let target = shared.path().join("shared.json");
        fs::write(&target, "[]").unwrap();
        let link = data.0.path().join(FILE);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        add(data.0.path(), &account("Notch", PLAIN)).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        let shared: Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
        assert_eq!(shared, json!([{ "uuid": ONLINE, "name": "Notch" }]));
    }

    #[test]
    fn a_name_is_not_any_text() {
        let data = Data::new("online-mode=false\n");
        for name in [
            "",
            "seventeen_letters",
            "../up",
            "a b",
            ".Ana",
            "año",
            "a\n",
        ] {
            let error = find(data.0.path(), name, TODAY).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
        }
    }

    #[test]
    fn creates_a_missing_file_only_for_a_player() {
        let data = Data::new("");
        remove(data.0.path(), "Notch").unwrap();
        assert!(!data.0.path().join(FILE).exists());
        add(data.0.path(), &account("Notch", PLAIN)).unwrap();
        assert_eq!(data.list(), json!([{ "uuid": ONLINE, "name": "Notch" }]));
        assert_eq!(data.find("Notch"), Found::Listed);
    }

    #[test]
    fn keeps_what_it_does_not_change() {
        let data = Data::new("");
        let ana = json!({ "uuid": "00000000-0000-4000-8000-00000000000a", "name": "Ana", "note": [1, null] });
        let strange = json!({ "name": 5 });
        data.write(FILE, json!([ana, strange, "text"]).to_string());
        add(data.0.path(), &account("Notch", PLAIN)).unwrap();
        let notch = json!({ "uuid": ONLINE, "name": "Notch" });
        assert_eq!(data.list(), json!([ana, strange, "text", notch]));
        remove(data.0.path(), "Notch").unwrap();
        assert_eq!(data.list(), json!([ana, strange, "text"]));
    }

    #[test]
    fn the_same_name_in_another_case_is_the_same_player() {
        let data = Data::new("online-mode=true\n");
        // The second one is of the time without account check
        let text = json!([
            { "uuid": ONLINE, "name": "Notch" },
            { "uuid": OFFLINE, "name": "notch" },
            { "uuid": "x", "name": ".Bedrock" }
        ])
        .to_string();
        data.write(FILE, &text);
        assert_eq!(data.find("NOTCH"), Found::Listed);
        // The user pressed the button twice
        add(data.0.path(), &account("Notch", PLAIN)).unwrap();
        assert_eq!(fs::read_to_string(data.0.path().join(FILE)).unwrap(), text);

        remove(data.0.path(), "nOtCh").unwrap();
        assert_eq!(data.list(), json!([{ "uuid": "x", "name": ".Bedrock" }]));
        // The interface shows this name, so it must be possible to remove it
        remove(data.0.path(), ".bedrock").unwrap();
        assert_eq!(data.list(), json!([]));
    }

    #[test]
    fn an_identifier_of_the_other_mode_does_not_count() {
        let data = Data::new("online-mode=true\n");
        let old = json!({ "uuid": OFFLINE, "name": "Notch" });
        data.write(FILE, json!([old]).to_string());
        assert_eq!(data.find("Notch"), Found::Unknown);
        add(data.0.path(), &account("Notch", PLAIN)).unwrap();
        let new = json!({ "uuid": ONLINE, "name": "Notch" });
        assert_eq!(data.list(), json!([old, new]));
    }

    #[test]
    fn a_player_with_a_new_name_is_there_once() {
        let data = Data::new("");
        let old = json!([{ "uuid": ONLINE.to_uppercase(), "name": "Old", "note": 1 }]);
        data.write(FILE, old.to_string());
        add(data.0.path(), &account("Notch", PLAIN)).unwrap();
        let new = json!([{ "uuid": ONLINE, "name": "Notch", "note": 1 }]);
        assert_eq!(data.list(), new);
    }

    #[test]
    fn never_changes_a_damaged_file() {
        for damaged in ["", "[{", "{}", "null", "[] []", "\u{feff}[]"] {
            let data = Data::new("");
            data.write(FILE, damaged);
            let results = [
                find(data.0.path(), "Notch", TODAY).map(drop),
                add(data.0.path(), &account("Notch", PLAIN)),
                remove(data.0.path(), "Notch"),
            ];
            for result in results {
                let error = result.unwrap_err().to_string();
                assert_eq!(error, "code:damagedWhitelist", "{damaged:?}");
            }
            let after = fs::read_to_string(data.0.path().join(FILE)).unwrap();
            assert_eq!(after, damaged);
        }
    }
}
