use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use mcsm_core::json_file;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub servers_folder: Option<PathBuf>,
    /// The app has said where it goes when its window closes.
    pub knows_tray: bool,
    /// The last version of the app that it has tried to install.
    pub tried_update: Option<String>,
    #[serde(flatten)]
    pub preferences: Preferences,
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
    pub language: Language,
    /// The app goes on in the hidden icons after the window closes, also without servers.
    pub stay_in_tray: bool,
    /// GitHub receives a request at the start and once a day.
    pub find_updates: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

/// Only the interface uses it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    System,
    En,
    Es,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            show_skins: true,
            theme: Theme::default(),
            language: Language::default(),
            stay_in_tray: true,
            find_updates: true,
        }
    }
}

/// Another version of the app can write a value that this one does not know.
fn known_or_default<'a, T, D>(from: D) -> Result<T, D::Error>
where
    T: Default + DeserializeOwned,
    D: Deserializer<'a>,
{
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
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
            preferences: Preferences {
                show_skins: false,
                theme: Theme::Light,
                language: Language::En,
                stay_in_tray: false,
                find_updates: false,
            },
        };
        save(&file, &settings).unwrap();
        save(&file, &settings).unwrap();
        assert_eq!(load::<Settings>(&file).unwrap(), settings);

        // From before the preferences
        fs::write(&file, r#"{ "serversFolder": "servers" }"#).unwrap();
        let old = load::<Settings>(&file).unwrap();
        assert_eq!(old.servers_folder, Some("servers".into()));
        assert_eq!(old.preferences, Preferences::default());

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

    /// `src/api.ts` repeats this shape by hand.
    #[test]
    fn the_interface_can_read_the_settings() {
        let shape = serde_json::json!({
            "serversFolder": null,
            "knowsTray": false,
            "triedUpdate": null,
            "showSkins": true,
            "theme": "system",
            "language": "system",
            "stayInTray": true,
            "findUpdates": true
        });
        assert_eq!(serde_json::to_value(Settings::default()).unwrap(), shape);
    }
}
