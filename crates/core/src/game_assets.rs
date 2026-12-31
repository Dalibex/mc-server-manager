//! The files that the launcher of Minecraft keeps apart from the `.jar` files, such as the
//! languages and the pictures of the menu. Each one has its checksum as a name, and an index says
//! which one it is.

use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
};

use serde::{Deserialize, de::DeserializeOwned};

use crate::files;

pub fn game_folder() -> Option<PathBuf> {
    let parent = env::var_os(if cfg!(windows) { "APPDATA" } else { "HOME" })?;
    Some(Path::new(&parent).join(".minecraft"))
}

/// The index has thousands of files.
#[derive(Deserialize)]
pub struct Index {
    objects: HashMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    hash: String,
}

/// `id` is the name of an index, such as `29`.
pub fn read_index(game: &Path, id: &str) -> Option<Index> {
    // This name can come from a file, and must not lead to another folder
    let is_plain = id
        .chars()
        .all(|letter| letter.is_ascii_alphanumeric() || "-_.".contains(letter));
    is_plain.then(|| read_json(&game.join(format!("assets/indexes/{id}.json"))))?
}

impl Index {
    /// The checksum of a file, such as `minecraft/lang/es_es.json`.
    pub fn hash_of(&self, name: &str) -> Option<&str> {
        self.objects.get(name).map(|asset| asset.hash.as_str())
    }
}

/// Where the launcher keeps the file with a checksum, or nothing if it is not one.
pub fn file_of(game: &Path, hash: &str) -> Option<PathBuf> {
    if !hash.chars().all(|letter| letter.is_ascii_hexdigit()) {
        return None;
    }
    let folder = game.join("assets/objects").join(hash.get(..2)?);
    Some(folder.join(hash))
}

pub fn read_json<T: DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&files::read(file, files::LARGEST).ok()?).ok()
}
