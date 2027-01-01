//! Opens the files and the folder of a server, and some links, in the programs of the system.

use std::{
    env, fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

use serde::Deserialize;

use crate::{detect, properties};

/// The pages that the app can open. The interface chooses one of them, and never sends an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    Hamachi,
    /// Who makes the app.
    Author,
}

impl Link {
    fn address(self) -> &'static str {
        match self {
            Self::Hamachi => "https://vpn.net",
            Self::Author => "https://github.com/Dalibex",
        }
    }
}

/// Opens `server.properties` in the text editor. It shows the passwords too, so the app warns the
/// user before.
pub fn open_file(data: &Path) -> io::Result<()> {
    edit(data.join(properties::FILE))
}

/// Opens the Compose file of a server in the text editor. It can have passwords too.
pub fn open_compose_file(server: &Path) -> io::Result<()> {
    edit(detect::compose_file(server).ok_or(io::ErrorKind::NotFound)?)
}

fn edit(file: PathBuf) -> io::Result<()> {
    // The editor would offer to create it
    fs::metadata(&file)?;
    let mut editor = if cfg!(windows) {
        // Windows has no program for this kind of file until the user chooses one
        Command::new(windows_folder().join(r"System32\notepad.exe"))
    } else {
        Command::new("xdg-open")
    };
    editor.arg(file);
    start(editor)
}

/// Opens the folder in the file manager.
pub fn open_folder(folder: &Path) -> io::Result<()> {
    // For a folder that does not exist, Windows opens another one and gives no error
    fs::read_dir(folder)?;
    start(file_manager(folder))
}

/// Opens the folder with the mods of a server. A link could lead to another computer, and Windows
/// would say there who the user is.
pub fn open_mods(data: &Path) -> io::Result<()> {
    let folder = data.join("mods");
    if fs::symlink_metadata(&folder)?.is_symlink() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    open_folder(&folder)
}

/// Opens a page in the browser of the user.
pub fn open_link(link: Link) -> io::Result<()> {
    start(browser(link.address()))
}

/// Opens the page of a router of this computer in the browser of the user.
pub(crate) fn open_router(router: Ipv4Addr) -> io::Result<()> {
    start(browser(&page_of(router)))
}

/// Routers in a home seldom have a certificate. The ones that have it send the browser to it.
fn page_of(router: Ipv4Addr) -> String {
    format!("http://{router}")
}

fn browser(address: &str) -> Command {
    // Both programs give a link to the browser that the user has chosen
    let mut command = if cfg!(windows) {
        Command::new(windows_folder().join("explorer.exe"))
    } else {
        Command::new("xdg-open")
    };
    command.arg(address);
    command
}

#[cfg(windows)]
fn file_manager(folder: &Path) -> Command {
    use std::{ffi::OsString, os::windows::process::CommandExt};
    // Without the quotes, a comma in the name ends the path
    let mut quoted = OsString::from("\"");
    quoted.push(folder);
    quoted.push("\"");
    let mut command = Command::new(windows_folder().join("explorer.exe"));
    command.raw_arg(quoted);
    command
}

#[cfg(not(windows))]
fn file_manager(folder: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(folder);
    command
}

fn windows_folder() -> PathBuf {
    env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from)
}

fn start(mut command: Command) -> io::Result<()> {
    let mut program = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // On Linux, a program that has ended stays in the list until somebody waits for it
    thread::spawn(move || program.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_a_folder_that_exists() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("server.jar");
        fs::write(&file, "").unwrap();
        assert!(open_folder(&file).is_err());
        assert!(open_folder(&root.path().join("missing")).is_err());
        assert!(open_mods(root.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_open_a_link_to_the_mods() {
        let root = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/", root.path().join("mods")).unwrap();
        let error = open_mods(root.path()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(open_compose_file(root.path()).is_err());
    }

    #[test]
    fn opens_only_the_links_of_the_app() {
        let link: Link = serde_json::from_str(r#""hamachi""#).unwrap();
        let command = browser(link.address());
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, ["https://vpn.net"]);
        let author: Link = serde_json::from_str(r#""author""#).unwrap();
        assert_eq!(author.address(), "https://github.com/Dalibex");
        assert_eq!(page_of([192, 168, 1, 1].into()), "http://192.168.1.1");
        assert!(serde_json::from_str::<Link>(r#""https://example.com""#).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn quotes_the_folder_for_windows() {
        let command = file_manager(Path::new(r"C:\servers\vanilla,1.20"));
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, [r#""C:\servers\vanilla,1.20""#]);
    }
}
