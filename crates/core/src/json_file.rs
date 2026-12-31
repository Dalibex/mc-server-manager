//! Settings in JSON files.

use std::{io, path::Path};

use serde::{Serialize, de::DeserializeOwned};

use crate::files;
pub(crate) use crate::files::replace;

/// A missing file means default settings. A damaged one is an error, so that it is not overwritten.
pub fn load<T: Default + DeserializeOwned>(file: &Path) -> io::Result<T> {
    match files::read(file, files::LARGEST) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

pub fn save<T: Serialize>(file: &Path, settings: &T) -> io::Result<()> {
    replace(file, serde_json::to_vec_pretty(settings)?)
}
