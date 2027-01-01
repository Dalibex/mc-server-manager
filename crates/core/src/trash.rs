//! Sends the folder of a server to the trash of the system, from where the user can take it back.
//! It never deletes one for good.

use std::{fs, io, path::Path};

/// How the app sends a folder to the trash. The tests have another way.
pub struct Trash {
    pub takes: fn(&Path, u64) -> bool,
    pub put: fn(&Path) -> io::Result<()>,
}

impl Default for Trash {
    fn default() -> Self {
        Self { takes, put }
    }
}

/// The bytes of a folder. A link counts as nothing, because what it leads to stays.
pub fn size_of(folder: &Path) -> io::Result<u64> {
    let mut bytes = 0;
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                bytes += entry.metadata()?.len();
            }
        }
    }
    Ok(bytes)
}

/// Whether the trash can take a folder with these bytes. A link is not for the trash: nobody knows
/// which of the two the user wants to lose.
pub fn takes(folder: &Path, bytes: u64) -> bool {
    let is_link = fs::symlink_metadata(folder).map_or(true, |found| found.is_symlink());
    !is_link && system::fits(folder, bytes)
}

fn put(folder: &Path) -> io::Result<()> {
    if !takes(folder, size_of(folder)?) {
        return Err(io::Error::other("code:noTrash"));
    }
    system::put(folder)?;
    // The system can say that all went well after the user said no in a question of its own
    if fs::exists(folder)? {
        return Err(failed());
    }
    Ok(())
}

/// The interface explains it.
fn failed() -> io::Error {
    io::Error::other("code:trashFailed")
}

#[cfg(windows)]
mod system {
    use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt, path::Path, ptr};

    use windows_sys::Win32::{
        Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeNameForVolumeMountPointW,
            GetVolumePathNameW,
        },
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::Shell::{
            FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
            FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
        },
    };

    /// The longest path that this part of Windows takes, with its end.
    const LONGEST: usize = 260;
    const FIXED_DRIVE: u32 = 3;

    fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain([0]).collect()
    }

    /// Whether the trash of its disk takes it. Windows deletes for good what does not fit, and what is
    /// in a disk without a trash, such as one of the network.
    pub fn fits(folder: &Path, bytes: u64) -> bool {
        let Some(volume) = volume_of(folder) else {
            return false;
        };
        let key = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{volume}"
        );
        // Without them, Windows has not used this trash yet. Its usual limit is about this part.
        let is_off = number(&key, "NukeOnDelete").is_some_and(|off| off != 0);
        let most = match number(&key, "MaxCapacity") {
            Some(mb) => u64::from(mb) << 20,
            None => size_of_disk(folder) / 20,
        };
        // What `put` cannot take, before anything else goes
        !is_off && bytes < most && wide(folder).len() <= LONGEST
    }

    /// The identifier of a fixed disk, such as `{1234-...}`.
    fn volume_of(folder: &Path) -> Option<String> {
        let mut root = [0u16; LONGEST];
        let mut name = [0u16; 64];
        let folder = wide(folder);
        // SAFETY: each pointer is to a buffer that lives during the call, with its length, and the
        // texts end in zero
        let is_known = unsafe {
            GetVolumePathNameW(folder.as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
                && GetDriveTypeW(root.as_ptr()) == FIXED_DRIVE
                && GetVolumeNameForVolumeMountPointW(
                    root.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                ) != 0
        };
        let name = String::from_utf16_lossy(&name);
        let (start, end) = (name.find('{')?, name.find('}')?);
        is_known.then(|| name[start..=end].to_owned())
    }

    fn size_of_disk(folder: &Path) -> u64 {
        let (folder, mut bytes) = (wide(folder), 0u64);
        // SAFETY: the path ends in zero, and Windows writes only the number that it gets
        let is_known = unsafe {
            GetDiskFreeSpaceExW(
                folder.as_ptr(),
                ptr::null_mut(),
                &raw mut bytes,
                ptr::null_mut(),
            ) != 0
        };
        if is_known { bytes } else { 0 }
    }

    fn number(key: &str, name: &str) -> Option<u32> {
        let (key, name) = (wide(key), wide(name));
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: the texts end in zero, and Windows writes at most `size` bytes in `value`
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                ptr::null_mut(),
                (&raw mut value).cast(),
                &raw mut size,
            )
        };
        (result == 0).then_some(value)
    }

    pub fn put(folder: &Path) -> io::Result<()> {
        // The list of paths ends in two zeros. A star would be a pattern, and no name can have one.
        let mut from = wide(folder);
        if from.len() > LONGEST || !folder.is_absolute() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        from.push(0);
        let flags = FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_NOERRORUI
            | FOF_SILENT
            // If Windows is about to delete it for good, it asks first
            | FOF_WANTNUKEWARNING;
        let mut order = SHFILEOPSTRUCTW {
            hwnd: ptr::null_mut(),
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            pTo: ptr::null(),
            fFlags: flags as u16,
            fAnyOperationsAborted: 0,
            hNameMappings: ptr::null_mut(),
            lpszProgressTitle: ptr::null(),
        };
        // SAFETY: `order` and the list of paths live during the call, and the list ends in two zeros
        let result = unsafe { SHFileOperationW(&raw mut order) };
        if result != 0 || order.fAnyOperationsAborted != 0 {
            return Err(super::failed());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod system {
    use std::{io, path::Path, process::Command, time::Duration};

    use crate::process::output_within;

    /// This trash has no limit, but it needs its program, and some disks have none.
    pub fn fits(folder: &Path, _: u64) -> bool {
        let mut info = Command::new("gio");
        info.args(["info", "--attributes=access::can-trash", "--"]);
        output_within(info.arg(folder), Duration::from_secs(10)).is_ok_and(|output| {
            let answer = String::from_utf8_lossy(&output.stdout);
            let mut lines = answer.lines().map(str::trim);
            lines.any(|line| line == "access::can-trash: TRUE")
        })
    }

    /// The program of the desktop knows where the trash of each disk is. It deletes nothing if there
    /// is none.
    pub fn put(folder: &Path) -> io::Result<()> {
        const LIMIT: Duration = Duration::from_secs(5 * 60);
        let mut command = Command::new("gio");
        command.arg("trash").arg("--").arg(folder);
        match output_within(&mut command, LIMIT) {
            Ok(output) if output.status.success() => Ok(()),
            Ok(_) => Err(super::failed()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(io::Error::other("code:noTrash"))
            }
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_is_in_all_the_folders() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("world/region")).unwrap();
        fs::write(root.path().join("server.jar"), [0; 10]).unwrap();
        fs::write(root.path().join("world/region/r.mca"), [0; 32]).unwrap();
        assert_eq!(size_of(root.path()).unwrap(), 42);
        assert!(size_of(&root.path().join("missing")).is_err());
    }

    #[test]
    fn what_is_too_large_does_not_go() {
        let root = tempfile::tempdir().unwrap();
        if cfg!(windows) {
            assert!(!takes(root.path(), u64::MAX));
        }
        assert!(put(&root.path().join("missing")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_path_that_windows_cannot_send_does_not_go() {
        let root = tempfile::tempdir().unwrap();
        let long = root.path().join("a".repeat(200)).join("b".repeat(60));
        fs::create_dir_all(&long).unwrap();
        assert!(!takes(&long, 0) && put(&long).is_err() && long.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_server_stays() {
        let root = tempfile::tempdir().unwrap();
        let (real, link) = (root.path().join("real"), root.path().join("link"));
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(!takes(&link, 0) && put(&link).is_err());
        assert!(real.is_dir() && fs::symlink_metadata(&link).is_ok());
    }
}
