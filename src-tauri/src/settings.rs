use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub servers_folder: Option<PathBuf>,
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
        };
        save(&file, &settings).unwrap();
        save(&file, &settings).unwrap();
        assert_eq!(load::<Settings>(&file).unwrap(), settings);

        fs::write(&file, "{").unwrap();
        assert!(load::<Settings>(&file).is_err());
    }
}
