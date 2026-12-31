//! The landscapes behind the menu of Minecraft, for the banner of a server.
//!
//! They belong to Mojang, so the app does not contain them. It reads them from the game that is
//! installed on the computer.

use std::{cmp::Reverse, fs, io, path::Path};

use crate::{
    files,
    game_assets::{self, game_folder},
    png,
};

/// The menu turns inside a cube. These are the sides around the player, without the sky and the
/// ground.
const SIDES: usize = 4;
/// The ones of Minecraft 26.3 have 1024 pixels and up to 1.4 MB.
const LARGEST: u64 = 8 << 20;
const MOST_PIXELS: u32 = 4096;

/// The names of the landscapes of every version that is installed, the newest ones first. Several
/// versions share one.
pub fn game_views() -> io::Result<Vec<String>> {
    game_folder().map_or_else(|| Ok(Vec::new()), |game| views_of(&game))
}

/// The PNG file of a landscape, or nothing if it is not there any more.
pub fn game_view(name: &str) -> io::Result<Option<Vec<u8>>> {
    game_folder().map_or(Ok(None), |game| view_of(&game, name))
}

fn views_of(game: &Path) -> io::Result<Vec<String>> {
    let files = match fs::read_dir(game.join("assets/indexes")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        files => files?,
    };
    let mut indexes = Vec::new();
    for file in files {
        let Ok(name) = file?.file_name().into_string() else {
            continue;
        };
        if let Some(id) = name.strip_suffix(".json") {
            // The old ones have the name of a version, such as `1.12`, and no landscape
            let number: u32 = id.parse().unwrap_or_default();
            indexes.push((Reverse(number), id.to_owned()));
        }
    }
    indexes.sort_unstable();

    let mut views: Vec<String> = Vec::new();
    for (_, id) in indexes {
        // A damaged index is not worth the other ones
        let Some(index) = game_assets::read_index(game, &id) else {
            continue;
        };
        for side in 0..SIDES {
            let name = format!("minecraft/textures/gui/title/background/panorama_{side}.png");
            let Some(hash) = index.hash_of(&name) else {
                continue;
            };
            let is_new = !views.iter().any(|view| view == hash);
            if is_new && game_assets::file_of(game, hash).is_some_and(|file| file.is_file()) {
                views.push(hash.to_owned());
            }
        }
    }
    Ok(views)
}

fn view_of(game: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let Some(file) = game_assets::file_of(game, name) else {
        return Ok(None);
    };
    let bytes = match files::read(&file, LARGEST) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        bytes => bytes?,
    };
    // A small file can become a very large picture
    let is_good = png::size(&bytes).is_some_and(|(width, height)| width.max(height) <= MOST_PIXELS);
    Ok(is_good.then_some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        [png::START, &width.to_be_bytes(), &height.to_be_bytes()].concat()
    }

    /// Writes an index with a landscape for each checksum.
    fn add_index(game: &Path, id: &str, hashes: &[&str]) {
        let objects: Vec<_> = hashes
            .iter()
            .enumerate()
            .map(|(side, hash)| {
                format!(
                    r#""minecraft/textures/gui/title/background/panorama_{side}.png": {{ "hash": "{hash}" }}"#
                )
            })
            .collect();
        let folder = game.join("assets/indexes");
        fs::create_dir_all(&folder).unwrap();
        let text = format!(r#"{{ "objects": {{ {} }} }}"#, objects.join(", "));
        fs::write(folder.join(format!("{id}.json")), text).unwrap();
    }

    fn add_file(game: &Path, hash: &str, bytes: &[u8]) {
        let file = game_assets::file_of(game, hash).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }

    #[test]
    fn the_newest_landscapes_come_first_and_only_once() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        // The last two are the sky and the ground
        add_index(game, "9", &["aa01", "aa02", "aa03", "aa04", "aa05", "aa06"]);
        add_index(game, "29", &["bb01", "aa02"]);
        add_index(game, "1.12", &[]);
        fs::write(game.join("assets/indexes/30.json"), "not json").unwrap();
        for hash in ["aa01", "aa02", "aa03", "aa05", "aa06", "bb01"] {
            add_file(game, hash, b"");
        }
        // The launcher has not downloaded `aa04`
        assert_eq!(views_of(game).unwrap(), ["bb01", "aa02", "aa01", "aa03"]);
    }

    #[test]
    fn a_computer_without_the_game_has_no_landscapes() {
        let game = tempfile::tempdir().unwrap();
        assert_eq!(views_of(game.path()).unwrap(), Vec::<String>::new());
        assert_eq!(view_of(game.path(), "aa01").unwrap(), None);
    }

    #[test]
    fn reads_only_a_picture_of_the_game() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        add_file(game, "aa01", &picture(1024, 1024));
        add_file(game, "aa02", &picture(60_000, 60_000));
        add_file(game, "aa03", b"{}");
        fs::write(game.join("private"), picture(16, 16)).unwrap();
        assert_eq!(view_of(game, "aa01").unwrap(), Some(picture(1024, 1024)));
        for name in ["aa02", "aa03", "../private", "..", "a", "", "é1"] {
            assert_eq!(view_of(game, name).unwrap(), None, "{name}");
        }
    }
}
