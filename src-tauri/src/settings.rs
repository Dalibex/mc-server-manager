use std::{fs, io, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub servers_folder: Option<PathBuf>,
}

/// A missing file means default settings. A damaged one is an error, so that it is not overwritten.
pub fn load(file: &Path) -> io::Result<Settings> {
    match fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error),
    }
}

/// Writes to a temporary file first, so that a crash cannot leave half a file.
pub fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = file.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(settings)?)?;
    fs::rename(temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_settings_between_runs_and_does_not_hide_a_damaged_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/settings.json");
        assert_eq!(load(&file).unwrap(), Settings::default());

        let settings = Settings {
            servers_folder: Some("servers".into()),
        };
        save(&file, &settings).unwrap();
        save(&file, &settings).unwrap();
        assert_eq!(load(&file).unwrap(), settings);

        fs::write(&file, "{").unwrap();
        assert!(load(&file).is_err());
    }
}
