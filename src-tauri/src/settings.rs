use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub servers_folder: Option<PathBuf>,
    /// The app has said where it goes when its window closes.
    pub knows_tray: bool,
    #[serde(flatten)]
    pub preferences: Preferences,
}

/// What the user chooses for the whole app.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    /// Mojang receives the names or the identifiers of the players to find their skins.
    pub show_skins: bool,
    pub theme: Theme,
    pub language: Language,
    /// The app goes on in the hidden icons after the window closes, also without servers.
    pub stay_in_tray: bool,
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
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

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
            preferences: Preferences {
                show_skins: false,
                theme: Theme::Light,
                language: Language::En,
                stay_in_tray: false,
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

    /// `src/api.ts` repeats this shape by hand.
    #[test]
    fn the_interface_can_read_the_settings() {
        let shape = serde_json::json!({
            "serversFolder": null,
            "knowsTray": false,
            "showSkins": true,
            "theme": "system",
            "language": "system",
            "stayInTray": true
        });
        assert_eq!(serde_json::to_value(Settings::default()).unwrap(), shape);
    }
}
