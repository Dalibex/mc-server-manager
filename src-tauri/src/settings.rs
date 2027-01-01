use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use mcsm_core::json_file;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub servers_folder: Option<PathBuf>,
    /// The app has said where it goes when its window closes.
    pub knows_tray: bool,
    /// The last version of the app that it has tried to install.
    pub tried_update: Option<String>,
    #[serde(deserialize_with = "known_or_default")]
    pub panel: PanelOrder,
    #[serde(flatten)]
    pub preferences: Preferences,
    /// What another version of the app wrote. It stays in the file.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// How the user orders the servers in the side panel. Only the interface uses it, and no folder
/// moves on the disk.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PanelOrder {
    #[serde(deserialize_with = "known_ones")]
    pub groups: Vec<PanelGroup>,
    /// The folders of the servers without a group.
    #[serde(deserialize_with = "known_ones")]
    pub loose: Vec<PathBuf>,
    /// The same as in the settings. The interface does not send it back.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Another version of the app can write one with other fields, and the user made it by hand.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PanelGroup {
    pub id: u32,
    pub name: String,
    pub is_closed: bool,
    /// Their folders. Some can be missing now.
    #[serde(deserialize_with = "known_ones")]
    pub servers: Vec<PathBuf>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// What the user chooses for the whole app.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    /// Mojang receives the names or the identifiers of the players to find their skins.
    pub show_skins: bool,
    #[serde(deserialize_with = "known_or_default")]
    pub theme: Theme,
    #[serde(deserialize_with = "known_or_default")]
    pub accent: Accent,
    #[serde(deserialize_with = "known_or_default")]
    pub language: Language,
    /// The app goes on in the hidden icons after the window closes, also without servers.
    pub stay_in_tray: bool,
    /// GitHub receives a request at the start and once a day.
    pub find_updates: bool,
    /// Only the interface uses it.
    pub animations: bool,
    /// The blur and the shadows. Only the interface uses it.
    pub effects: bool,
    /// The page can use the graphics card. Only Windows lets the app choose.
    pub hardware_acceleration: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

/// The main color of the app. Only the interface uses it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accent {
    #[default]
    Amethyst,
    Emerald,
    Diamond,
    Lapis,
    Redstone,
    Gold,
    Copper,
    Iron,
    Netherite,
    Cherry,
}

/// The code of a language, or `system`. Only the interface knows which ones there are, so a new one
/// changes nothing here.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Language(String);

impl Default for Language {
    fn default() -> Self {
        Self("system".into())
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            show_skins: true,
            theme: Theme::default(),
            accent: Accent::default(),
            language: Language::default(),
            stay_in_tray: true,
            find_updates: true,
            animations: true,
            effects: true,
            hardware_acceleration: true,
        }
    }
}

/// Another version of the app can write a value that this one does not know.
fn known_or_default<'a, T, D>(from: D) -> Result<T, D::Error>
where
    T: Default + DeserializeOwned,
    D: Deserializer<'a>,
{
    let value = Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// A strange one in a list does not take the others with it.
fn known_ones<'a, T, D>(from: D) -> Result<Vec<T>, D::Error>
where
    T: DeserializeOwned,
    D: Deserializer<'a>,
{
    let all: Vec<Value> = known_or_default(from)?;
    Ok(all
        .into_iter()
        .filter_map(|one| serde_json::from_value(one).ok())
        .collect())
}

/// Two commands can change the file at once, and each one keeps what the other wrote.
pub fn change(file: &Path, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut settings: Settings = match json_file::load(file) {
        // With an error here, the user could not choose a folder again. The old file stays, because
        // it can have something of use.
        Err(error) if is_damaged(&error) => {
            fs::rename(file, file.with_extension("json.old"))?;
            Settings::default()
        }
        settings => settings?,
    };
    change(&mut settings);
    json_file::save(file, &settings)
}

fn is_damaged(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::FileTooLarge
    )
}

#[cfg(test)]
mod tests {
    use mcsm_core::json_file::{load, save};

    use super::*;

    #[test]
    fn keeps_settings_between_runs_and_does_not_hide_a_damaged_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/settings.json");
        assert_eq!(load::<Settings>(&file).unwrap(), Settings::default());

        let settings = Settings {
            servers_folder: Some("servers".into()),
            knows_tray: true,
            tried_update: Some("0.3.0".into()),
            panel: PanelOrder {
                groups: vec![PanelGroup {
                    id: 1,
                    name: "Con amigos".into(),
                    is_closed: true,
                    servers: vec!["servers/a b".into()],
                    other: Map::new(),
                }],
                loose: vec!["servers/ñ".into()],
                other: Map::new(),
            },
            preferences: Preferences {
                show_skins: false,
                theme: Theme::Light,
                accent: Accent::Copper,
                language: Language("en".into()),
                stay_in_tray: false,
                find_updates: false,
                animations: false,
                effects: false,
                hardware_acceleration: false,
            },
            other: Map::new(),
        };
        save(&file, &settings).unwrap();
        save(&file, &settings).unwrap();
        assert_eq!(load::<Settings>(&file).unwrap(), settings);

        // From before the preferences
        fs::write(&file, r#"{ "serversFolder": "servers" }"#).unwrap();
        let old = load::<Settings>(&file).unwrap();
        assert_eq!(old.servers_folder, Some("servers".into()));
        assert_eq!(old.preferences, Preferences::default());
        assert_eq!(old.panel, PanelOrder::default());

        fs::write(&file, "{").unwrap();
        assert!(load::<Settings>(&file).is_err());
    }

    #[test]
    fn a_damaged_file_does_not_block_the_next_change() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        // A power cut can leave an empty file, or one with zeros
        for damaged in ["{ \"serversFolder\": ", "", "\0\0", "[]"] {
            fs::write(&file, damaged).unwrap();
            change(&file, |settings| {
                settings.servers_folder = Some("servers".into());
            })
            .unwrap();
            let expected = Settings {
                servers_folder: Some("servers".into()),
                ..Default::default()
            };
            assert_eq!(load::<Settings>(&file).unwrap(), expected);
            let kept = fs::read_to_string(folder.path().join("settings.json.old")).unwrap();
            assert_eq!(kept, damaged);
        }
    }

    #[test]
    fn a_file_that_is_not_damaged_stays_after_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        fs::create_dir(&file).unwrap();
        assert!(change(&file, |_| {}).is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        assert!(file.is_dir());
    }

    #[test]
    fn an_unknown_theme_or_language_is_the_one_of_the_system() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        let text =
            r#"{ "serversFolder": "servers", "theme": "pink", "language": 5, "showSkins": false }"#;
        fs::write(&file, text).unwrap();
        let settings = load::<Settings>(&file).unwrap();
        assert_eq!(settings.servers_folder, Some("servers".into()));
        let expected = Preferences {
            show_skins: false,
            ..Default::default()
        };
        assert_eq!(settings.preferences, expected);
    }

    #[test]
    fn a_strange_order_of_the_panel_does_not_block_the_other_settings() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        for panel in ["null", "[]", r#"{ "groups": [{ "id": -1 }] }"#] {
            let text = format!(r#"{{ "serversFolder": "servers", "panel": {panel} }}"#);
            fs::write(&file, text).unwrap();
            let settings = load::<Settings>(&file).unwrap();
            assert_eq!(settings.servers_folder, Some("servers".into()), "{panel}");
            assert_eq!(settings.panel, PanelOrder::default(), "{panel}");
        }
    }

    #[test]
    fn a_group_of_another_version_keeps_its_name_and_its_servers() {
        let group: PanelGroup =
            serde_json::from_str(r#"{ "id": 2, "name": "Fabric", "servers": ["a"], "color": 1 }"#)
                .unwrap();
        let expected = PanelGroup {
            id: 2,
            name: "Fabric".into(),
            is_closed: false,
            servers: vec!["a".into()],
            other: Map::from_iter([("color".to_owned(), 1.into())]),
        };
        assert_eq!(group, expected);
    }

    #[test]
    fn what_another_version_wrote_stays_after_a_change() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        let text = r#"{
            "serversFolder": "servers",
            "map": { "isOn": true },
            "panel": {
                "groups": [{ "id": 1, "name": "A", "servers": ["a"], "color": 1 }, { "id": "x" }],
                "loose": ["b", 7],
                "columns": 2
            },
            "theme": "dark"
        }"#;
        fs::write(&file, text).unwrap();
        change(&file, |settings| settings.knows_tray = true).unwrap();
        let after: Value = load(&file).unwrap();
        assert_eq!(after["map"]["isOn"], true);
        assert_eq!(after["panel"]["columns"], 2);
        assert_eq!(after["theme"], "dark");
        assert_eq!(after["knowsTray"], true);
        // A strange group or server does not take the others with it
        assert_eq!(after["panel"]["groups"].as_array().unwrap().len(), 1);
        assert_eq!(after["panel"]["groups"][0]["color"], 1);
        assert_eq!(after["panel"]["loose"], serde_json::json!(["b"]));
    }

    /// `src/api.ts` repeats this shape by hand.
    #[test]
    fn the_interface_can_read_the_order_of_the_panel() {
        let shape = serde_json::json!({
            "groups": [{ "id": 1, "name": "Fabric", "isClosed": true, "servers": ["a"] }],
            "loose": ["b"]
        });
        let panel: PanelOrder = serde_json::from_value(shape.clone()).unwrap();
        assert_eq!(serde_json::to_value(panel).unwrap(), shape);
    }

    /// `src/api.ts` repeats this shape by hand.
    #[test]
    fn the_interface_can_read_the_settings() {
        let shape = serde_json::json!({
            "serversFolder": null,
            "knowsTray": false,
            "triedUpdate": null,
            "panel": { "groups": [], "loose": [] },
            "showSkins": true,
            "theme": "system",
            "accent": "amethyst",
            "language": "system",
            "stayInTray": true,
            "findUpdates": true,
            "animations": true,
            "effects": true,
            "hardwareAcceleration": true
        });
        assert_eq!(serde_json::to_value(Settings::default()).unwrap(), shape);
    }
}
