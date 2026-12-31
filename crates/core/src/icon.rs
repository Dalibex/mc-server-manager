//! The picture of a server. The game shows it in its list, and the app next to the name.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use serde::Deserialize;

use crate::{png, properties};

const FILE: &str = "server-icon.png";
const LARGEST: u64 = 256 * 1024;
/// The game ignores a picture of another size.
const SIZE: (u32, u32) = (64, 64);
/// The interface explains it.
const NO_FOLDER: &str = "code:noFolder";

/// Where a picture comes from. The game uses the one of the world if the server has none, such as
/// in a world that somebody played alone before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IconPlace {
    Server,
    World,
}

fn is_icon(bytes: &[u8]) -> bool {
    bytes.len() as u64 <= LARGEST && png::size(bytes) == Some(SIZE)
}

/// The PNG file of the picture, or nothing if the game would not show it.
pub fn server_icon(data: &Path, place: IconPlace) -> io::Result<Option<Vec<u8>>> {
    let file = match place {
        IconPlace::Server => data.join(FILE),
        IconPlace::World => match properties::world_folder(data) {
            Ok(world) => world.join("icon.png"),
            // It is not in the server, so its picture is not the one of the server
            Err(_) => return Ok(None),
        },
    };
    let file = match File::open(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let mut bytes = Vec::new();
    file.take(LARGEST + 1).read_to_end(&mut bytes)?;
    Ok(is_icon(&bytes).then_some(bytes))
}

/// The game reads it when the server starts, so it can also change while the server is open.
pub fn save_server_icon(data: &Path, icon: &[u8]) -> io::Result<()> {
    let icon = Some(icon).filter(|icon| is_icon(icon)).and_then(png::sign);
    let icon = icon.ok_or(io::ErrorKind::InvalidInput)?;
    keep_theirs(data)?;
    write(&data.join(FILE), &icon)
}

pub fn remove_server_icon(data: &Path) -> io::Result<()> {
    keep_theirs(data)?;
    match fs::remove_file(data.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Copies a picture that the app did not make, because the user may have no other one.
fn keep_theirs(data: &Path) -> io::Result<()> {
    // With Docker, the folder appears when the server starts for the first time
    if !data.is_dir() {
        return Err(io::Error::other(NO_FOLDER));
    }
    let theirs = match fs::read(data.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        bytes => bytes?,
    };
    if png::is_signed(&theirs) {
        return Ok(());
    }
    for number in 1_u32.. {
        let copy = data.join(match number {
            1 => "server-icon.old.png".to_owned(),
            _ => format!("server-icon.old-{number}.png"),
        });
        match fs::read(&copy) {
            Ok(kept) if kept == theirs => return Ok(()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return write(&copy, &theirs),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Through a temporary file, so that a crash cannot leave half a picture.
fn write(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = file.with_extension("png.tmp");
    // An earlier error can have left it
    let _ = fs::remove_file(&temporary);
    let result = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, file));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(size: [u8; 2], rest: &str) -> Vec<u8> {
        let header = [
            0, 0, 0, size[0], 0, 0, 0, size[1], 8, 6, 0, 0, 0, 1, 1, 1, 1,
        ];
        [png::START, &header, rest.as_bytes()].concat()
    }

    fn names(data: &Path) -> Vec<String> {
        let entries = fs::read_dir(data).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn never_loses_a_picture_that_the_app_did_not_make() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        let put = |text: &str| fs::write(data.join(FILE), icon([64, 64], text)).unwrap();
        let save = |text: &str| save_server_icon(data, &icon([64, 64], text)).unwrap();
        // The ones of the app need no copy
        save("fabric");
        save("paper");
        assert_eq!(names(data), [FILE]);

        put("theirs");
        save("forge");
        let now = server_icon(data, IconPlace::Server).unwrap().unwrap();
        assert!(now.ends_with(b"forge"));
        put("another");
        remove_server_icon(data).unwrap();
        // The same one again needs no other copy
        put("theirs");
        remove_server_icon(data).unwrap();
        assert_eq!(server_icon(data, IconPlace::Server).unwrap(), None);
        let copies = ["server-icon.old-2.png", "server-icon.old.png"];
        assert_eq!(names(data), copies);
        let kept = copies.map(|name| fs::read(data.join(name)).unwrap());
        assert_eq!(kept, ["another", "theirs"].map(|text| icon([64, 64], text)));
        // The user presses the button twice
        remove_server_icon(data).unwrap();
    }

    #[test]
    fn without_a_picture_the_game_shows_the_one_of_the_world() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        fs::write(data.join("server.properties"), "level-name=my world").unwrap();
        fs::create_dir(data.join("my world")).unwrap();
        let theirs = icon([64, 64], "world");
        fs::write(data.join("my world/icon.png"), &theirs).unwrap();
        assert_eq!(server_icon(data, IconPlace::Server).unwrap(), None);
        assert_eq!(server_icon(data, IconPlace::World).unwrap(), Some(theirs));
    }

    #[test]
    fn says_when_the_server_has_no_folder_yet() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("data");
        let error = save_server_icon(&missing, &icon([64, 64], "")).unwrap_err();
        assert_eq!(error.to_string(), NO_FOLDER);
        assert!(!missing.exists());
    }

    #[test]
    fn refuses_what_the_game_cannot_show() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        let large = icon([64, 64], &"a".repeat(256 * 1024));
        for wrong in [
            b"text".to_vec(),
            Vec::new(),
            icon([64, 32], ""),
            icon([128, 128], ""),
            large,
        ] {
            assert!(save_server_icon(data, &wrong).is_err());
            assert!(names(data).is_empty());
            fs::write(data.join(FILE), &wrong).unwrap();
            assert_eq!(server_icon(data, IconPlace::Server).unwrap(), None);
            fs::remove_file(data.join(FILE)).unwrap();
        }
    }
}
