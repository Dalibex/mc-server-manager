//! The wide picture of a server at the start of the app. The game does not use it.

use std::{fs, io, path::Path};

use crate::{files, png};

/// Next to the settings that the app keeps in the folder of the server.
const FILE: &str = "gestor-banner.png";
/// `BANNER` in `src/crop.ts` has the same one.
const SIZE: (u32, u32) = (1024, 320);
/// More than all its pixels without compression.
const LARGEST: u64 = 2 << 20;

fn is_banner(bytes: &[u8]) -> bool {
    bytes.len() as u64 <= LARGEST && png::size(bytes) == Some(SIZE)
}

/// The PNG file of the banner, or nothing if the user has not chosen any.
pub fn server_banner(server: &Path) -> io::Result<Option<Vec<u8>>> {
    match files::read(&server.join(FILE), LARGEST) {
        Ok(bytes) => Ok(is_banner(&bytes).then_some(bytes)),
        Err(error) => match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::FileTooLarge => Ok(None),
            _ => Err(error),
        },
    }
}

pub fn save_server_banner(server: &Path, banner: &[u8]) -> io::Result<()> {
    if !is_banner(banner) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Without this, a server that somebody deleted would come back as an empty folder
    if !server.is_dir() {
        return Err(io::ErrorKind::NotFound.into());
    }
    files::replace(&server.join(FILE), banner)
}

pub fn remove_server_banner(server: &Path) -> io::Result<()> {
    match fs::remove_file(server.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        [png::START, &width.to_be_bytes(), &height.to_be_bytes()].concat()
    }

    #[test]
    fn keeps_the_banner_that_the_user_chooses() {
        let folder = tempfile::tempdir().unwrap();
        let server = folder.path().join("Isla ñandú");
        fs::create_dir(&server).unwrap();
        assert_eq!(server_banner(&server).unwrap(), None);
        // There is nothing to remove
        remove_server_banner(&server).unwrap();

        let banner = picture(1024, 320);
        save_server_banner(&server, &banner).unwrap();
        assert_eq!(server_banner(&server).unwrap(), Some(banner));
        remove_server_banner(&server).unwrap();
        assert_eq!(server_banner(&server).unwrap(), None);
    }

    #[test]
    fn refuses_a_file_that_is_not_a_banner() {
        let server = tempfile::tempdir().unwrap();
        let server = server.path();
        let good = picture(1024, 320);
        save_server_banner(server, &good).unwrap();
        let too_heavy = [good.clone(), vec![0; LARGEST as usize]].concat();
        for bad in [&b"text"[..], &picture(60_000, 60_000), &too_heavy] {
            let error = save_server_banner(server, bad).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(server_banner(server).unwrap(), Some(good));
        // The folder of a server can come from another person
        for bad in [&picture(60_000, 60_000), &too_heavy] {
            fs::write(server.join(FILE), bad).unwrap();
            assert_eq!(server_banner(server).unwrap(), None);
        }
    }

    #[test]
    fn does_not_bring_back_a_deleted_server() {
        let folder = tempfile::tempdir().unwrap();
        let server = folder.path().join("deleted");
        let error = save_server_banner(&server, &picture(1024, 320)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!server.exists());
    }
}
