//! What the downloads of Java and of the game have in common.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    thread,
    time::Duration,
};

use sha2::Digest;
use ureq::{Agent, Body, BodyReader};

const CONNECT_LIMIT: Duration = Duration::from_secs(15);
/// The longest silence of a connection. A slow download that goes on has no limit.
pub const STALL_LIMIT: Duration = Duration::from_secs(30);

pub fn agent(user_agent: &str, redirects: u32, https_only: bool, stall_limit: Duration) -> Agent {
    Agent::config_builder()
        .https_only(https_only)
        .user_agent(user_agent)
        .max_redirects(redirects)
        .timeout_resolve(Some(CONNECT_LIMIT))
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_per_write(Some(stall_limit))
        .timeout_per_read(Some(stall_limit))
        .build()
        .into()
}

/// An agent without redirects returns them as an answer, and they are not what somebody asked for.
fn ask(agent: &Agent, link: &str) -> io::Result<Body> {
    let response = agent.get(link).call().map_err(ureq::Error::into_io)?;
    if !response.status().is_success() {
        return Err(invalid("the answer is a redirect"));
    }
    Ok(response.into_body())
}

/// Reads a whole answer, up to `limit` bytes.
pub fn read(agent: &Agent, link: &str, limit: u64) -> io::Result<Vec<u8>> {
    ask(agent, link)?
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(ureq::Error::into_io)
}

/// Begins to download a file with a known size.
pub fn open(agent: &Agent, link: &str, size: u64) -> io::Result<BodyReader<'static>> {
    let body = ask(agent, link)?;
    if body.content_length().is_some_and(|length| length != size) {
        return Err(invalid("the download has another size"));
    }
    Ok(body.into_reader())
}

/// Writes the download to a new file, and checks its size and its checksum.
pub fn save<D: Digest>(
    source: impl Read,
    to: &Path,
    size: u64,
    checksum: &str,
    progress: &mut dyn FnMut(u64),
) -> io::Result<File> {
    let mut source = source.take(size);
    let mut file = File::create_new(to)?;
    let mut hash = D::new();
    let mut chunk = vec![0; 64 * 1024];
    let mut done = 0;
    loop {
        let length = match source.read(&mut chunk) {
            Ok(0) => break,
            Ok(length) => length,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        file.write_all(&chunk[..length])?;
        hash.update(&chunk[..length]);
        done += length as u64;
        progress(done);
    }
    if done != size {
        return Err(invalid("the download ended too soon"));
    }
    if !hex(&hash.finalize()).eq_ignore_ascii_case(checksum) {
        return Err(invalid("the download has a wrong checksum"));
    }
    Ok(file)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The path of a link, without its host. One that could lead to another place, also after the host
/// reads it, is refused.
pub fn is_plain_path(path: &str) -> bool {
    path.split('/').all(|part| {
        let part = part.to_ascii_lowercase();
        !matches!(part.replace("%2e", ".").as_str(), "" | "." | "..")
            && !part.contains("%2f")
            && !part.contains("%5c")
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-+%".contains(&byte))
    })
}

/// Gives a folder a name that nobody has. It never replaces what is there. An antivirus can hold the
/// folder or a new file open for a moment, and then Windows refuses the move.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        // Somebody can take the name while the app waits
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        match move_folder(from, to) {
            Err(error) if is_held(&error) && tries < 20 => {
                tries += 1;
                thread::sleep(Duration::from_millis(250));
            }
            result => return result,
        }
    }
}

/// Windows gives one error for a file inside the folder, and another one for the folder itself.
fn is_held(error: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    error.kind() == io::ErrorKind::PermissionDenied
        || (cfg!(windows) && error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// On Linux, a folder can only take the place of an empty one, and never of a file.
#[cfg(not(windows))]
fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// The one of `std` also replaces a file.
#[cfg(windows)]
fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let folder = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = to.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    // Windows reads a long path only in this form, and some drives of other programs do not have it
    let full = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(&full(from)), wide(&full(folder).join(name)));
    // SAFETY: both texts end in a zero, and live longer than the call
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds a folder for a moment without sharing it, as a program that looks at it can do.
    #[cfg(windows)]
    #[test]
    fn a_move_waits_for_who_holds_the_folder() {
        use std::os::windows::fs::OpenOptionsExt;

        /// Without it, Windows does not open a folder.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let root = tempfile::tempdir().unwrap();
        let (from, to) = (root.path().join("from"), root.path().join("to"));
        fs::create_dir(&from).unwrap();
        let mut options = File::options();
        options.read(true).share_mode(0);
        let options = options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        let held = options.open(&from).unwrap();
        let error = move_folder(&from, &to).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        let program = thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            drop(held);
        });
        rename(&from, &to).unwrap();
        program.join().unwrap();
        assert!(to.is_dir() && !from.exists());
    }

    #[test]
    fn a_move_never_replaces_what_is_there() {
        for what in ["file", "empty folder", "full folder"] {
            let root = tempfile::tempdir().unwrap();
            let (from, to) = (root.path().join("from"), root.path().join("to"));
            fs::create_dir(&from).unwrap();
            fs::write(from.join("new"), "new").unwrap();
            if what == "file" {
                fs::write(&to, "mine").unwrap();
            } else {
                fs::create_dir(&to).unwrap();
            }
            if what == "full folder" {
                fs::write(to.join("mine"), "mine").unwrap();
            }
            let start = std::time::Instant::now();
            assert!(rename(&from, &to).is_err(), "{what}");
            assert!(
                start.elapsed() < Duration::from_secs(1),
                "it is of no use to wait"
            );
            assert_eq!(to.is_file(), what == "file");
            assert_eq!(to.join("mine").is_file(), what == "full folder");
            assert!(!to.join("new").exists());
            assert!(from.join("new").is_file());
        }
    }
}
