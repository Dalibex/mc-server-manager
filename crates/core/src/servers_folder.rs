//! Creates the folder for the servers, for a user who has none yet.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::game_assets::game_folder;

/// Where the app can create it. The interface names one, and never gives a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// The folder of the user, and not their documents: OneDrive copies those to the internet, and
    /// it would hold the files of a world while the server writes them.
    Home,
    /// Next to the game, if it is installed.
    Minecraft,
}

/// A folder that the app offers to create.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub place: Place,
    pub path: PathBuf,
}

/// The folders that the app can create, the recommended one first.
pub fn servers_folders() -> Vec<Offer> {
    offers(env::home_dir(), game_folder())
}

fn offers(home: Option<PathBuf>, game: Option<PathBuf>) -> Vec<Offer> {
    let home = home.filter(|home| home.is_dir());
    let game = game.filter(|game| game.is_dir());
    let in_home = home.map(|home| Offer {
        place: Place::Home,
        path: home.join("Minecraft Servers"),
    });
    let in_game = game.map(|game| Offer {
        place: Place::Minecraft,
        path: game.join("servers"),
    });
    in_home.into_iter().chain(in_game).collect()
}

/// Creates the folder, and returns its path. One that is already there is as good.
pub fn create_servers_folder(place: Place) -> io::Result<PathBuf> {
    let offer = servers_folders()
        .into_iter()
        .find(|offer| offer.place == place);
    let path = offer.ok_or(io::ErrorKind::NotFound)?.path;
    create(&path)?;
    Ok(path)
}

fn create(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_a_place_that_exists() {
        let root = tempfile::tempdir().unwrap();
        let (home, game) = (root.path().to_owned(), root.path().join(".minecraft"));
        let paths = |home: &Path, game: &Path| -> Vec<_> {
            let found = offers(Some(home.to_owned()), Some(game.to_owned()));
            found.into_iter().map(|offer| offer.path).collect()
        };
        // Without the game, a folder for it would be strange
        assert_eq!(paths(&home, &game), [home.join("Minecraft Servers")]);
        fs::create_dir(&game).unwrap();
        assert_eq!(
            paths(&home, &game),
            [home.join("Minecraft Servers"), game.join("servers")]
        );
        assert!(offers(None, None).is_empty());
        assert_eq!(names(&home), [".minecraft"], "nothing before the user asks");
    }

    #[test]
    fn a_folder_that_exists_keeps_its_servers() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Minecraft Servers");
        create(&path).unwrap();
        fs::create_dir(path.join("Old")).unwrap();
        create(&path).unwrap();
        assert_eq!(names(&path), ["Old"]);

        let file = root.path().join("file");
        fs::write(&file, "mine").unwrap();
        assert!(create(&file).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
    }

    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// `src/api.ts` repeats this shape by hand.
    #[test]
    fn the_interface_can_read_an_offer() {
        let offer = Offer {
            place: Place::Home,
            path: "folder".into(),
        };
        assert_eq!(
            serde_json::to_value(offer).unwrap(),
            serde_json::json!({ "place": "home", "path": "folder" })
        );
    }
}
