//! Settings in JSON files.

use std::{fs, io, path::Path};

use serde::{Serialize, de::DeserializeOwned};

/// A missing file means default settings. A damaged one is an error, so that it is not overwritten.
pub fn load<T: Default + DeserializeOwned>(file: &Path) -> io::Result<T> {
    match fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Writes to a temporary file first, so that a crash cannot leave half a file.
pub fn save<T: Serialize>(file: &Path, settings: &T) -> io::Result<()> {
    replace(file, serde_json::to_vec_pretty(settings)?)
}

pub(crate) fn replace(file: &Path, bytes: Vec<u8>) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = file.with_extension("json.tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(temporary, file)
}
