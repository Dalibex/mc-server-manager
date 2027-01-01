//! Reads and writes the files of a server. Its folder can come from a stranger, so a file can be
//! huge, or a link to another place.

use std::{
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// More than any file that the app reads whole.
pub const LARGEST: u64 = 16 << 20;

/// Reads a plain file, up to `limit` bytes. Half of a file is of no use, so a larger one is an error.
pub fn read(file: &Path, limit: u64) -> io::Result<Vec<u8>> {
    // A pipe would wait for ever, even to open it
    if !fs::metadata(file)?.is_file() {
        let text = "it is not a plain file";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, text));
    }
    let mut bytes = Vec::new();
    File::open(file)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

pub fn read_text(file: &Path, limit: u64) -> io::Result<String> {
    String::from_utf8(read(file, limit)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Writes to a temporary file first, so that a crash cannot leave half a file. A protected file
/// stays as it is.
pub fn replace(file: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // The permissions of a link are not the ones of a file
    let old = fs::symlink_metadata(file).ok().filter(|old| old.is_file());
    put(file, old.map(|old| old.permissions()), bytes.as_ref())
}

/// Writes the text of a file next to it before a change, as `<name>.old`, or `<name>.old-2` and so
/// on. It never replaces a copy, because the user can have no other one. The copy has the same
/// permissions, because it can have passwords. A protected file will not change, so it has none.
pub fn keep_old(file: &Path, text: &str) -> io::Result<()> {
    let permissions = fs::metadata(file)?.permissions();
    for number in 1_u32.. {
        let mut copy = file.as_os_str().to_owned();
        copy.push(".old");
        if number > 1 {
            copy.push(format!("-{number}"));
        }
        let copy = Path::new(&copy);
        match read(copy, LARGEST) {
            Ok(kept) if kept == text.as_bytes() => return Ok(()),
            Ok(_) => {}
            Err(error) => match error.kind() {
                io::ErrorKind::NotFound => return put(copy, Some(permissions), text.as_bytes()),
                // The name is taken: a folder, or a file that is not a copy of the app
                io::ErrorKind::InvalidInput | io::ErrorKind::FileTooLarge => {}
                _ => return Err(error),
            },
        }
    }
    Ok(())
}

fn put(file: &Path, permissions: Option<Permissions>, bytes: &[u8]) -> io::Result<()> {
    if permissions.as_ref().is_some_and(Permissions::readonly) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    // An earlier error can have left it, or it is a link to a file outside the server
    let _ = fs::remove_file(&temporary);
    let new = File::options()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = fill(new, permissions, bytes).and_then(|()| fs::rename(&temporary, file));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn fill(mut new: File, permissions: Option<Permissions>, bytes: &[u8]) -> io::Result<()> {
    // Before the text, because a file with a password can be only for its owner
    if let Some(permissions) = permissions {
        new.set_permissions(permissions)?;
    }
    new.write_all(bytes)?;
    // Without it, a power cut after the rename can leave an empty file
    new.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_a_plain_file_that_is_not_too_large() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        fs::write(&file, "1234").unwrap();
        assert_eq!(read(&file, 4).unwrap(), b"1234");
        let kind = |file: &Path, limit| read(file, limit).unwrap_err().kind();
        assert_eq!(kind(&file, 3), io::ErrorKind::FileTooLarge);
        assert_eq!(kind(folder.path(), 4), io::ErrorKind::InvalidInput);
        assert_eq!(
            kind(&folder.path().join("missing"), 4),
            io::ErrorKind::NotFound
        );
        #[cfg(unix)]
        {
            let pipe = folder.path().join("pipe");
            let made = std::process::Command::new("mkfifo").arg(&pipe).status();
            assert!(made.unwrap().success());
            assert_eq!(kind(&pipe, 4), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_and_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file.txt");
        replace(&file, "old").unwrap();
        let writable = fs::metadata(&file).unwrap().permissions();
        let mut protected = writable.clone();
        protected.set_readonly(true);
        fs::set_permissions(&file, protected).unwrap();
        assert!(replace(&file, "new").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "old");
        fs::set_permissions(&file, writable).unwrap();
        // The rename fails, because the name is the one of a folder
        let taken = folder.path().join("taken");
        fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(replace(&taken, "new").is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    fn never_replaces_an_older_copy() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.yaml");
        let text = |name: &str| fs::read_to_string(folder.path().join(name)).unwrap();
        let count = || fs::read_dir(folder.path()).unwrap().count();
        fs::write(&file, "one").unwrap();
        // The user made this one
        fs::write(folder.path().join("a.yaml.old"), "mine").unwrap();
        keep_old(&file, "one").unwrap();
        assert_eq!(
            (text("a.yaml.old"), text("a.yaml.old-2")),
            ("mine".into(), "one".into())
        );
        keep_old(&file, "one").unwrap();
        assert_eq!(count(), 3);
        // The name of a folder is not free either
        fs::create_dir(folder.path().join("a.yaml.old-3")).unwrap();
        keep_old(&file, "two").unwrap();
        assert_eq!(text("a.yaml.old-4"), "two");
        assert_eq!(
            (text("a.yaml.old"), text("a.yaml.old-2")),
            ("mine".into(), "one".into())
        );
        assert_eq!(count(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_stays_private() {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        fs::write(&file, "password").unwrap();
        fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
        replace(&file, "other").unwrap();
        keep_old(&file, "password").unwrap();
        for name in ["file", "file.old"] {
            let new = fs::metadata(folder.path().join(name)).unwrap();
            assert_eq!(new.permissions().mode() & 0o777, 0o600, "{name}");
        }
    }
}
