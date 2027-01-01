//! Creates a vanilla server without Docker, with the game from the site of Mojang.

use std::{
    cmp::Reverse,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha1::{Digest, Sha1};
use ureq::Agent;

use crate::{
    download::{self, STALL_LIMIT, hex, is_plain_path},
    files,
    launch::{self, LaunchChanges},
    log4shell::Fix,
    old_games, options, properties,
    version::numbers,
};

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
/// Only links of these sites are downloaded.
const SITES: [&str; 3] = [
    "https://piston-meta.mojang.com/",
    "https://piston-data.mojang.com/",
    "https://launcher.mojang.com/",
];
const USER_AGENT: &str = "minecraft-server-downloader";
/// The first test version that needs nothing against the Log4Shell hole is newer than 1.18.1. The app
/// knows how to protect the releases, but not the test versions before it.
const SAFE_SNAPSHOTS: &str = "2021-12-10T08:23:00+00:00";
/// Much more than the lists of versions and the game have today.
const LARGEST_LIST: u64 = 8 << 20;
const LARGEST_GAME: u64 = 512 << 20;
/// The new server grows inside this folder, in the folder of servers. No server can have this name.
const STAGING: &str = ".mcsm-new-server";
/// One level more, because the app lists a folder with `server.jar` as a server.
const INSIDE: &str = "server";
const LONGEST_NAME: usize = 60;

/// What the user chooses for a new server.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewServer {
    /// The name of its folder.
    pub name: String,
    pub version: String,
    pub memory_mb: u32,
    pub port: u16,
    pub accepts_eula: bool,
}

/// How much of the game has arrived, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Arrived {
    pub done: u64,
    pub size: u64,
}

/// The versions of the game that the app offers, from the newest one to the oldest one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameVersions {
    pub releases: Vec<String>,
    /// The test versions.
    pub snapshots: Vec<String>,
    /// The ones with the Log4Shell hole, which the app closes when it starts the server.
    pub protected: Vec<String>,
}

/// Why a name cannot be the one of a server. The rules are the same on both systems, so that a
/// server can move to the other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NameProblem {
    Empty,
    TooLong,
    /// It has a letter that Windows does not accept.
    Letters,
    /// Linux hides a folder that starts with a dot.
    DotAtStart,
    /// Windows drops a dot at the end.
    DotAtEnd,
    /// Java writes the address of a file inside a `.jar` with `!/`. After a folder that ends in `!`,
    /// it looks for the `.jar` in the wrong place, and the game does not start.
    MarkAtEnd,
    /// Windows gives another meaning to names such as `CON`.
    Reserved,
    /// There is already something with that name.
    Taken,
}

/// Why a server could not be created. The interface translates the codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "camelCase")]
pub enum CreateError {
    Name(NameProblem),
    /// The user has changed their mind.
    Cancelled,
    /// The app already creates another one.
    Busy,
    /// The site of Mojang did not answer, or the connection ended in the middle.
    NoAnswer(String),
    /// What arrived is not what Mojang announces.
    Damaged(String),
    DiskFull,
    NoPermission,
    /// The folder of servers is not there.
    NoFolder,
    /// Something that the app did not make has the name of its temporary folder.
    Blocked,
    /// A part of the path of the folder of servers ends in `!`, like a name in `MarkAtEnd`.
    MarkInFolder,
    Other(String),
}

impl From<io::Error> for CreateError {
    fn from(error: io::Error) -> Self {
        use io::ErrorKind as Kind;
        match error.kind() {
            Kind::StorageFull | Kind::QuotaExceeded => Self::DiskFull,
            Kind::PermissionDenied | Kind::ReadOnlyFilesystem => Self::NoPermission,
            Kind::InvalidData => Self::Damaged(error.to_string()),
            _ => Self::Other(error.to_string()),
        }
    }
}

/// An error that already has its explanation.
impl From<String> for CreateError {
    fn from(text: String) -> Self {
        Self::Other(text)
    }
}

fn damaged(message: impl ToString) -> CreateError {
    CreateError::Damaged(message.to_string())
}

/// An error of the connection, and not of the disk.
fn no_answer(error: io::Error) -> CreateError {
    match error.kind() {
        io::ErrorKind::InvalidData => damaged(error),
        _ => CreateError::NoAnswer(error.to_string()),
    }
}

/// Where the files come from. The tests have their own.
trait Site {
    /// Reads a small file whole.
    fn read(&self, link: &str) -> io::Result<Vec<u8>>;
    fn open(&self, link: &str, size: u64) -> io::Result<impl Read>;
}

struct Mojang(Agent);

impl Mojang {
    /// Its links lead to the file itself, so a redirect is not followed: it could go anywhere.
    fn new() -> Self {
        Self(download::agent(USER_AGENT, 0, true, STALL_LIMIT))
    }
}

impl Site for Mojang {
    fn read(&self, link: &str) -> io::Result<Vec<u8>> {
        download::read(&self.0, link, LARGEST_LIST)
    }

    fn open(&self, link: &str, size: u64) -> io::Result<impl Read> {
        download::open(&self.0, link, size)
    }
}

fn is_trusted(link: &str) -> bool {
    let mut paths = SITES.iter().filter_map(|site| link.strip_prefix(site));
    paths.next().is_some_and(is_plain_path)
}

fn check_link(link: &str) -> Result<&str, CreateError> {
    if is_trusted(link) {
        Ok(link)
    } else {
        Err(damaged("a link is not from Mojang"))
    }
}

fn read_list<T: DeserializeOwned>(json: &[u8]) -> Result<T, CreateError> {
    serde_json::from_slice(json).map_err(damaged)
}

/// A version in the list of Mojang.
#[derive(Deserialize)]
struct Version {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    /// The file that says where the game is, and its SHA-1.
    url: String,
    sha1: String,
    #[serde(rename = "releaseTime")]
    time: String,
}

impl Version {
    fn is_snapshot(&self) -> bool {
        self.kind == "snapshot"
    }

    fn is_offered(&self) -> bool {
        // It becomes the name of a folder
        let is_plain = self.id.len() <= 40
            && self.id.split('.').all(|part| {
                let mut letters = part.bytes();
                letters
                    .next()
                    .is_some_and(|letter| letter.is_ascii_alphanumeric())
                    && letters
                        .all(|letter| letter.is_ascii_alphanumeric() || b"-_".contains(&letter))
            });
        let is_kind = match self.kind.as_str() {
            // Mojang has no server file for the ones before
            "release" => numbers(&self.id) >= vec![1, 2, 5],
            "snapshot" => *self.time > *SAFE_SNAPSHOTS,
            _ => false,
        };
        is_plain && is_kind
    }
}

/// The ones that the app offers.
fn offered(site: &impl Site) -> Result<Vec<Version>, CreateError> {
    #[derive(Deserialize)]
    struct Manifest {
        versions: Vec<Version>,
    }
    let json = site.read(MANIFEST).map_err(no_answer)?;
    let mut versions = read_list::<Manifest>(&json)?.versions;
    versions.retain(Version::is_offered);
    Ok(versions)
}

fn choose(versions: Vec<Version>) -> Result<GameVersions, CreateError> {
    let (mut snapshots, mut releases): (Vec<_>, Vec<_>) =
        versions.into_iter().partition(Version::is_snapshot);
    if releases.is_empty() {
        return Err(damaged("no versions"));
    }
    // By date, an old family can have a correction after a newer one
    releases.sort_by_cached_key(|version| Reverse(numbers(&version.id)));
    // Their names do not say their order
    snapshots.sort_by(|one, other| other.time.cmp(&one.time));
    let names = |list: Vec<Version>| -> Vec<_> { list.into_iter().map(|one| one.id).collect() };
    let releases = names(releases);
    let protected = releases.iter().filter(|id| Fix::of(id).is_some());
    Ok(GameVersions {
        protected: protected.cloned().collect(),
        releases,
        snapshots: names(snapshots),
    })
}

/// Asks Mojang for the versions of the game.
pub fn game_versions() -> Result<GameVersions, CreateError> {
    choose(offered(&Mojang::new())?)
}

/// The file of the game for servers.
#[derive(Deserialize)]
struct Game {
    sha1: String,
    size: u64,
    url: String,
}

/// Each file has the checksum of the next one, from the list that Mojang gives with its certificate.
fn find_game(site: &impl Site, version: &str) -> Result<Game, CreateError> {
    #[derive(Deserialize)]
    struct Details {
        downloads: Downloads,
    }
    #[derive(Deserialize)]
    struct Downloads {
        server: Game,
    }
    let mut versions = offered(site)?.into_iter();
    let version = versions
        .find(|one| one.id == version)
        .ok_or_else(|| damaged(format!("{version} is not in the list")))?;
    let json = site.read(check_link(&version.url)?).map_err(no_answer)?;
    if !hex(&Sha1::digest(&json)).eq_ignore_ascii_case(&version.sha1) {
        return Err(damaged("the version has a wrong checksum"));
    }
    let game = read_list::<Details>(&json)?.downloads.server;
    check_link(&game.url)?;
    if game.size > LARGEST_GAME {
        return Err(damaged("the game is too large"));
    }
    // The app must recognize this file each time that it starts the server, to protect it
    if old_games::is_old(&version.id)
        && old_games::with_size(game.size) != Some(version.id.as_str())
    {
        return Err(damaged("the app does not know this file of an old version"));
    }
    Ok(game)
}

/// The path that a server with this name will have in the folder `root`, or why it cannot have it.
pub fn check_name(root: &Path, name: &str) -> Result<PathBuf, CreateError> {
    let name = name.trim();
    if let Some(problem) = problem_of(name) {
        return Err(CreateError::Name(problem));
    }
    if ends_in_mark(root) || root.canonicalize().is_ok_and(|real| ends_in_mark(&real)) {
        return Err(CreateError::MarkInFolder);
    }
    let entries = fs::read_dir(root).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => CreateError::NoFolder,
        _ => error.into(),
    })?;
    // Linux tells apart two names that Windows cannot
    let plain = name.to_lowercase();
    let mut names = entries.flatten().map(|entry| entry.file_name());
    let place = root.join(name);
    if names.any(|other| other.to_string_lossy().to_lowercase() == plain)
        // Windows also has short names for the folders
        || fs::symlink_metadata(&place).is_ok()
    {
        return Err(CreateError::Name(NameProblem::Taken));
    }
    Ok(place)
}

/// Whether the path has a folder where Java does not find the files of the game.
fn ends_in_mark(path: &Path) -> bool {
    let mut parts = path.iter();
    parts.any(|part| part.to_string_lossy().ends_with('!'))
}

/// What is wrong with a name in any folder.
fn problem_of(name: &str) -> Option<NameProblem> {
    let is_strange = |letter: char| r#"/\:*?"<>|"#.contains(letter) || letter.is_control();
    if name.is_empty() {
        Some(NameProblem::Empty)
    } else if name.chars().count() > LONGEST_NAME {
        Some(NameProblem::TooLong)
    } else if name.contains(is_strange) {
        Some(NameProblem::Letters)
    } else if name.starts_with('.') {
        Some(NameProblem::DotAtStart)
    } else if name.ends_with('.') {
        Some(NameProblem::DotAtEnd)
    } else if name.ends_with('!') {
        Some(NameProblem::MarkAtEnd)
    } else if is_reserved(name) {
        Some(NameProblem::Reserved)
    } else {
        None
    }
}

/// <https://learn.microsoft.com/windows/win32/fileio/naming-a-file>
fn is_reserved(name: &str) -> bool {
    // `NUL.txt` is the same as `NUL`
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_uppercase();
    let is_numbered = |start: &str| {
        let number = stem.strip_prefix(start).map(|rest| rest.chars());
        number.is_some_and(|mut rest| {
            let digit = rest.next();
            rest.next().is_none() && digit.is_some_and(|one| "0123456789¹²³".contains(one))
        })
    };
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || is_numbered("COM")
        || is_numbered("LPT")
}

/// Creates a server in the folder `root`, and returns its path. Without it, nothing stays there. A
/// true `cancel` stops it.
pub fn create(
    root: &Path,
    plan: &NewServer,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Arrived),
) -> Result<PathBuf, CreateError> {
    create_from(&Mojang::new(), root, plan, cancel, progress)
}

fn create_from(
    site: &impl Site,
    root: &Path,
    plan: &NewServer,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Arrived),
) -> Result<PathBuf, CreateError> {
    build(site, root, plan, cancel, progress).map_err(|error| {
        // A dead connection fails some time after the cancel, and the user is not waiting for it
        match cancel.load(Ordering::SeqCst) {
            true => CreateError::Cancelled,
            false => error,
        }
    })
}

fn build(
    site: &impl Site,
    root: &Path,
    plan: &NewServer,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Arrived),
) -> Result<PathBuf, CreateError> {
    if !(1..=65534).contains(&plan.port) || plan.memory_mb == 0 {
        return Err(CreateError::Other("code:invalid".into()));
    }
    let check_cancel = || match cancel.load(Ordering::SeqCst) {
        true => Err(CreateError::Cancelled),
        false => Ok(()),
    };
    check_name(root, &plan.name)?;
    let staging = Staging::new(root)?;
    let folder = staging.0.join(INSIDE);
    // Before the download, which is of no use if the app cannot write here
    write_files(&folder, plan)?;
    let game = find_game(site, &plan.version)?;
    check_cancel()?;
    // The game keeps its own files here. Until then, it tells the app which version this is, and so
    // which Java it needs. Only a version of the list can be the name of a folder.
    // An old one never uses it, and the app knows its file.
    if !old_games::is_old(&plan.version) {
        fs::create_dir_all(folder.join("versions").join(&plan.version))?;
    }

    let size = game.size;
    progress(Arrived { done: 0, size });
    let mut source = Watched {
        source: site.open(&game.url, size).map_err(no_answer)?,
        cancel,
        failure: None,
    };
    let jar = folder.join("server.jar");
    let mut tell = |done| progress(Arrived { done, size });
    download::save::<Sha1>(&mut source, &jar, size, &game.sha1, &mut tell)
        .map_err(|error| source.failure.take().unwrap_or_else(|| error.into()))?
        // Without this, a power cut can leave a server with an empty game
        .sync_all()?;
    check_cancel()?;
    // Somebody can have used the name in the meantime
    let place = check_name(root, &plan.name)?;
    download::rename(&folder, &place).map_err(|error| {
        let is_taken = fs::symlink_metadata(&place).is_ok();
        let taken = is_taken.then_some(CreateError::Name(NameProblem::Taken));
        taken.unwrap_or_else(|| error.into())
    })?;
    Ok(place)
}

/// The game adds the other files and options when it starts for the first time.
fn write_files(folder: &Path, plan: &NewServer) -> io::Result<()> {
    fs::create_dir(folder)?;
    let message = options::escape(plan.name.trim());
    let options = format!("server-port={}\nmotd={message}\n", plan.port);
    files::replace(&folder.join(properties::FILE), options)?;
    let settings = LaunchChanges {
        memory_mb: Some(Some(plan.memory_mb)),
        ..Default::default()
    };
    launch::save_settings(folder, &settings)?;
    if plan.accepts_eula {
        launch::accept_eula(folder)?;
    }
    Ok(())
}

/// A download that the user can cancel. It keeps why the connection failed, because an error of the
/// disk looks the same later.
struct Watched<'a, R> {
    source: R,
    cancel: &'a AtomicBool,
    failure: Option<CreateError>,
}

impl<R: Read> Read for Watched<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(io::Error::other("cancelled"));
        }
        self.source.read(into).inspect_err(|error| {
            self.failure = Some(CreateError::NoAnswer(error.to_string()));
        })
    }
}

/// The temporary folder. It goes away at the end, also with an error.
struct Staging(PathBuf);

impl Staging {
    fn new(root: &Path) -> Result<Self, CreateError> {
        let folder = root.join(STAGING);
        // The app creates one server at a time, so it is from an attempt that did not end
        remove(&folder)?;
        fs::create_dir(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // An antivirus can hold the game open for a moment. What stays is deleted the next time.
        for _ in 0..10 {
            if remove(&self.0).is_ok() {
                return;
            }
            thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Deletes the temporary folder if it is there. The app never makes a link with that name, and what
/// is behind one is not of the app.
fn remove(folder: &Path) -> Result<(), CreateError> {
    match fs::symlink_metadata(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(found) if !found.is_dir() => Err(CreateError::Blocked),
        // It deletes the links that are inside, and not what they lead to
        Ok(_) => Ok(fs::remove_dir_all(folder)?),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        io::{Cursor, Write},
        net::TcpListener,
    };

    use serde_json::json;

    use super::*;
    use crate::{Loader, scan};

    const GAME: &[u8] = b"the game";
    const GAME_LINK: &str = "https://piston-data.mojang.com/v1/objects/abc/server.jar";

    /// A site of Mojang without internet. It has one version, and the game can be another one than
    /// it announces.
    struct Fake {
        id: String,
        details_link: String,
        details_sha1: Option<String>,
        game: serde_json::Value,
        sent: Vec<u8>,
        /// What happens each time that a piece of the game arrives.
        during: Box<dyn Fn()>,
        /// What happens each time that the app asks for a list.
        on_read: Box<dyn Fn()>,
        opened: RefCell<Vec<String>>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                id: "26.4.1".into(),
                details_link: "https://piston-meta.mojang.com/v1/packages/a/26.4.1.json".into(),
                details_sha1: None,
                game: json!({
                    "sha1": hex(&Sha1::digest(GAME)), "size": GAME.len(), "url": GAME_LINK
                }),
                sent: GAME.to_vec(),
                during: Box::new(|| {}),
                on_read: Box::new(|| {}),
                opened: RefCell::default(),
            }
        }
    }

    impl Fake {
        fn details(&self) -> Vec<u8> {
            json!({ "downloads": { "client": {}, "server": self.game } })
                .to_string()
                .into_bytes()
        }
    }

    struct Pieces<'a>(Cursor<&'a [u8]>, &'a dyn Fn());

    impl Read for Pieces<'_> {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            (self.1)();
            let length = into.len().min(3);
            self.0.read(&mut into[..length])
        }
    }

    impl Site for Fake {
        fn read(&self, link: &str) -> io::Result<Vec<u8>> {
            self.opened.borrow_mut().push(link.to_owned());
            (self.on_read)();
            if link != MANIFEST {
                return Ok(self.details());
            }
            let sha1 = hex(&Sha1::digest(self.details()));
            let version = json!({
                "id": self.id,
                "type": "release",
                "releaseTime": "2026-12-01T10:00:00+00:00",
                "url": self.details_link,
                "sha1": self.details_sha1.as_ref().unwrap_or(&sha1),
            });
            Ok(json!({ "versions": [version] }).to_string().into_bytes())
        }

        fn open(&self, link: &str, _: u64) -> io::Result<impl Read> {
            self.opened.borrow_mut().push(link.to_owned());
            Ok(Pieces(Cursor::new(&self.sent), &*self.during))
        }
    }

    fn plan(name: &str) -> NewServer {
        NewServer {
            name: name.into(),
            version: "26.4.1".into(),
            memory_mb: 3072,
            port: 25570,
            accepts_eula: true,
        }
    }

    fn run(site: &Fake, root: &Path, plan: &NewServer) -> Result<PathBuf, CreateError> {
        create_from(site, root, plan, &AtomicBool::new(false), &mut |_| {})
    }

    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Nothing stays in the folder of servers.
    fn fails(site: &Fake) -> CreateError {
        let root = tempfile::tempdir().unwrap();
        let error = run(site, root.path(), &plan("New")).unwrap_err();
        assert!(names(root.path()).is_empty(), "{:?}", names(root.path()));
        error
    }

    /// The code and a part of the detail.
    fn is_damaged(error: &CreateError, reason: &str) -> bool {
        matches!(error, CreateError::Damaged(detail) if detail.contains(reason))
    }

    #[test]
    fn creates_a_server_that_the_app_can_start() {
        let root = tempfile::tempdir().unwrap();
        let mut arrived = Vec::new();
        let place = create_from(
            &Fake::default(),
            root.path(),
            &plan("  Año nuevo  "),
            &AtomicBool::new(false),
            &mut |now| arrived.push((now.done, now.size)),
        )
        .unwrap();

        assert_eq!(place, root.path().join("Año nuevo"));
        assert_eq!(names(root.path()), ["Año nuevo"]);
        assert_eq!(
            names(&place),
            [
                "eula.txt",
                "gestor.json",
                "server.jar",
                "server.properties",
                "versions"
            ]
        );
        assert_eq!(fs::read(place.join("server.jar")).unwrap(), GAME);
        // Old versions of the game do not read UTF-8 here
        assert_eq!(
            fs::read_to_string(place.join("server.properties")).unwrap(),
            "server-port=25570\nmotd=A\\u00f1o nuevo\n"
        );
        assert!(launch::accepted_eula(&place));
        let settings = launch::load_settings(&place).unwrap();
        assert_eq!(settings.memory_mb, Some(3072));
        assert_eq!(arrived.first(), Some(&(0, 8)));
        assert_eq!(arrived.last(), Some(&(8, 8)));

        let server = scan(root.path()).unwrap().remove(0);
        assert_eq!(server.path, place);
        assert_eq!(server.loader, Loader::Vanilla);
        // Without it, the app would not know which Java to use
        assert_eq!(server.minecraft_version.as_deref(), Some("26.4.1"));
        assert_eq!(server.port, Some(25570));
    }

    #[test]
    fn does_not_accept_the_eula_for_the_user() {
        let root = tempfile::tempdir().unwrap();
        let mut plan = plan("New");
        plan.accepts_eula = false;
        let place = run(&Fake::default(), root.path(), &plan).unwrap();
        assert!(!place.join("eula.txt").exists());
    }

    #[test]
    fn half_a_server_is_never_in_the_list() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().to_owned();
        let looks = std::rc::Rc::new(Cell::new(0));
        let count = looks.clone();
        let site = Fake {
            during: Box::new(move || {
                assert!(folder.join(STAGING).is_dir());
                assert_eq!(scan(&folder).unwrap(), []);
                count.set(count.get() + 1);
            }),
            ..Default::default()
        };
        run(&site, root.path(), &plan("New")).unwrap();
        assert!(looks.get() > 2);
        assert_eq!(scan(root.path()).unwrap().len(), 1);
    }

    #[test]
    fn a_cancel_leaves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let user = cancel.clone();
        let site = Fake {
            during: Box::new(move || {
                // The rest of the game would take minutes with a slow connection
                assert!(!user.swap(true, Ordering::SeqCst), "it goes on");
            }),
            ..Default::default()
        };
        let result = create_from(&site, root.path(), &plan("New"), &cancel, &mut |_| {});
        assert_eq!(result, Err(CreateError::Cancelled));
        assert!(names(root.path()).is_empty());

        // Before the game begins to arrive
        let site = Fake::default();
        let result = create_from(&site, root.path(), &plan("New"), &cancel, &mut |_| {});
        assert_eq!(result, Err(CreateError::Cancelled));
        assert!(!site.opened.borrow().contains(&GAME_LINK.to_owned()));
        assert!(names(root.path()).is_empty());
    }

    /// The user cancels while the connection hangs, and then the connection fails.
    struct Hangs<'a> {
        fake: Fake,
        cancel: &'a AtomicBool,
        /// How many requests go well before.
        good: Cell<usize>,
    }

    impl Hangs<'_> {
        fn fail(&self) -> io::Error {
            self.cancel.store(true, Ordering::SeqCst);
            io::Error::new(io::ErrorKind::TimedOut, "timeout: per read")
        }

        fn ask(&self) -> io::Result<()> {
            let left = self.good.get().checked_sub(1).ok_or_else(|| self.fail())?;
            self.good.set(left);
            Ok(())
        }
    }

    impl Site for Hangs<'_> {
        fn read(&self, link: &str) -> io::Result<Vec<u8>> {
            self.ask()?;
            self.fake.read(link)
        }

        fn open(&self, _: &str, _: u64) -> io::Result<impl Read> {
            struct Dies<'a>(&'a Hangs<'a>);
            impl Read for Dies<'_> {
                fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                    Err(self.0.fail())
                }
            }
            self.ask()?;
            Ok(Dies(self))
        }
    }

    #[test]
    fn a_cancel_during_a_dead_connection_is_not_a_failure() {
        // It hangs in the list, in the version, before the game and in the middle of it
        for good in 0..4 {
            let root = tempfile::tempdir().unwrap();
            let cancel = AtomicBool::new(false);
            let site = Hangs {
                fake: Fake::default(),
                cancel: &cancel,
                good: Cell::new(good),
            };
            let result = create_from(&site, root.path(), &plan("New"), &cancel, &mut |_| {});
            assert!(cancel.load(Ordering::SeqCst));
            assert_eq!(result, Err(CreateError::Cancelled), "{good}");
            assert!(names(root.path()).is_empty());
        }
    }

    #[test]
    fn refuses_a_game_that_is_not_the_one_of_mojang() {
        let error = fails(&Fake {
            sent: b"the evil".to_vec(),
            ..Default::default()
        });
        assert!(is_damaged(&error, "checksum"), "{error:?}");

        let error = fails(&Fake {
            sent: b"half".to_vec(),
            ..Default::default()
        });
        assert!(is_damaged(&error, "too soon"), "{error:?}");

        let error = fails(&Fake {
            details_sha1: Some("0".repeat(40)),
            ..Default::default()
        });
        assert!(is_damaged(&error, "version has a wrong"), "{error:?}");

        let error = fails(&Fake {
            game: json!({ "sha1": "0", "size": 1_u64 << 40, "url": GAME_LINK }),
            ..Default::default()
        });
        assert!(is_damaged(&error, "too large"), "{error:?}");
    }

    #[test]
    fn never_opens_a_link_to_another_site() {
        let site = Fake {
            details_link: "https://example.com/26.4.1.json".into(),
            ..Default::default()
        };
        assert!(is_damaged(&fails(&site), "not from Mojang"));
        assert_eq!(*site.opened.borrow(), [MANIFEST]);

        let site = Fake {
            game: json!({ "sha1": "0", "size": 8, "url": "http://piston-data.mojang.com/a.jar" }),
            ..Default::default()
        };
        assert!(is_damaged(&fails(&site), "not from Mojang"));
        assert_eq!(site.opened.borrow().len(), 2);
    }

    #[test]
    fn trusts_only_links_of_mojang() {
        for link in [
            GAME_LINK,
            "https://piston-meta.mojang.com/v1/packages/9e64/26.4.1.json",
            "https://launcher.mojang.com/v1/objects/125e/server.jar",
        ] {
            assert!(is_trusted(link), "{link}");
        }
        for link in [
            "http://piston-data.mojang.com/v1/server.jar",
            "https://piston-data.mojang.com.evil.example/server.jar",
            "https://piston-data.mojang.com@evil.example/server.jar",
            "https://piston-data.mojang.com:8443/server.jar",
            "https://piston-data.mojang.com/../server.jar",
            "https://piston-data.mojang.com/%2E%2e/server.jar",
            "https://piston-data.mojang.com/x%2F..%2F../server.jar",
            "https://piston-data.mojang.com/server.jar?x=1",
            "https://piston-data.mojang.com/x\\server.jar",
            "https://piston-data.mojang.com/",
            "https://mojang.com/server.jar",
        ] {
            assert!(!is_trusted(link), "{link}");
        }
    }

    #[test]
    fn a_lost_connection_leaves_nothing_and_says_why() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::ConnectionReset, "reset"))
            }
        }
        struct Offline(Fake, bool);
        impl Site for Offline {
            fn read(&self, link: &str) -> io::Result<Vec<u8>> {
                if self.1 {
                    return Err(io::Error::other("host not found"));
                }
                self.0.read(link)
            }
            fn open(&self, _: &str, _: u64) -> io::Result<impl Read> {
                Ok(Broken)
            }
        }
        for (is_offline, reason) in [(true, "host not found"), (false, "reset")] {
            let root = tempfile::tempdir().unwrap();
            let site = Offline(Fake::default(), is_offline);
            let cancel = AtomicBool::new(false);
            let result = create_from(&site, root.path(), &plan("New"), &cancel, &mut |_| {});
            assert_eq!(result, Err(CreateError::NoAnswer(reason.into())));
            assert!(names(root.path()).is_empty());
        }
    }

    #[test]
    fn says_when_the_disk_is_the_problem() {
        let explain = |kind: io::ErrorKind| CreateError::from(io::Error::from(kind));
        assert_eq!(explain(io::ErrorKind::StorageFull), CreateError::DiskFull);
        assert_eq!(explain(io::ErrorKind::QuotaExceeded), CreateError::DiskFull);
        assert_eq!(
            explain(io::ErrorKind::PermissionDenied),
            CreateError::NoPermission
        );
        let missing = tempfile::tempdir().unwrap().path().join("missing");
        let site = Fake::default();
        assert_eq!(
            run(&site, &missing, &plan("New")),
            Err(CreateError::NoFolder)
        );
        assert!(!missing.exists());
        assert!(site.opened.borrow().is_empty(), "nothing to download");
    }

    #[cfg(unix)]
    #[test]
    fn says_when_the_folder_is_protected() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let set = |mode| fs::set_permissions(root.path(), fs::Permissions::from_mode(mode));
        set(0o500).unwrap();
        // Nothing is protected from the administrator
        let is_protected = fs::write(root.path().join("x"), "").is_err();
        let result = run(&Fake::default(), root.path(), &plan("New"));
        set(0o700).unwrap();
        if is_protected {
            assert_eq!(result, Err(CreateError::NoPermission));
            assert!(names(root.path()).is_empty());
        }
    }

    #[test]
    fn cleans_what_an_earlier_attempt_left() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join(STAGING).join(INSIDE);
        fs::create_dir_all(old.join("versions/1.21")).unwrap();
        fs::write(old.join("server.jar"), "half").unwrap();
        fs::write(old.join("eula.txt"), "eula=true").unwrap();
        fs::create_dir(root.path().join(".mcsm-new-server-2")).unwrap();
        let mut plan = plan("New");
        plan.accepts_eula = false;

        let place = run(&Fake::default(), root.path(), &plan).unwrap();

        assert_eq!(names(root.path()), [".mcsm-new-server-2", "New"]);
        assert!(!place.join("eula.txt").exists());
        assert_eq!(names(&place.join("versions")), ["26.4.1"]);
    }

    /// Windows asks for permission to make a symbolic link, but not for this other kind.
    fn link(to: &Path, from: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, from).unwrap();
        #[cfg(windows)]
        {
            let mut command = std::process::Command::new("cmd");
            command.args(["/c", "mklink", "/J"]).arg(from).arg(to);
            assert!(command.output().unwrap().status.success());
        }
    }

    #[test]
    fn never_deletes_through_a_link() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("mine"), "mine").unwrap();
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join(STAGING);
        link(outside.path(), &staging);
        let site = Fake::default();
        assert_eq!(
            run(&site, root.path(), &plan("New")),
            Err(CreateError::Blocked)
        );
        assert!(site.opened.borrow().is_empty());
        assert_eq!(names(outside.path()), ["mine"]);
        assert_eq!(names(root.path()), [STAGING]);
        fs::remove_dir(&staging)
            .or_else(|_| fs::remove_file(&staging))
            .unwrap();

        fs::create_dir(&staging).unwrap();
        link(outside.path(), &staging.join("inside"));
        run(&site, root.path(), &plan("New")).unwrap();
        assert_eq!(names(outside.path()), ["mine"]);
        assert_eq!(names(root.path()), ["New"]);
    }

    #[test]
    fn explains_what_is_wrong_with_a_name() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("Ñandú")).unwrap();
        fs::write(root.path().join("file"), "").unwrap();
        for (name, problem) in [
            ("", NameProblem::Empty),
            ("  \t ", NameProblem::Empty),
            (&"a".repeat(61), NameProblem::TooLong),
            ("a/b", NameProblem::Letters),
            ("..\\b", NameProblem::Letters),
            ("C:", NameProblem::Letters),
            ("why?", NameProblem::Letters),
            ("a*", NameProblem::Letters),
            ("\"a\"", NameProblem::Letters),
            ("<a>", NameProblem::Letters),
            ("a|b", NameProblem::Letters),
            ("a\nb", NameProblem::Letters),
            ("a\0b", NameProblem::Letters),
            ("..", NameProblem::DotAtStart),
            (STAGING, NameProblem::DotAtStart),
            ("a.", NameProblem::DotAtEnd),
            ("a. ", NameProblem::DotAtEnd),
            ("¡Hola!", NameProblem::MarkAtEnd),
            ("con", NameProblem::Reserved),
            ("NUL.txt", NameProblem::Reserved),
            ("Com1", NameProblem::Reserved),
            ("LPT³", NameProblem::Reserved),
            ("aux .x", NameProblem::Reserved),
            ("ñANDÚ", NameProblem::Taken),
            ("FILE", NameProblem::Taken),
        ] {
            let expected = Err(CreateError::Name(problem));
            assert_eq!(check_name(root.path(), name), expected, "{name:?}");
        }
        let longest = "ñ".repeat(60);
        for name in ["Ñandú 2", "¡Hola! (1.21)", "com10", "console", &longest] {
            assert_eq!(
                check_name(root.path(), name),
                Ok(root.path().join(name)),
                "{name}"
            );
        }
    }

    #[test]
    fn a_folder_that_exists_stays_as_it_is() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("Old")).unwrap();
        fs::write(root.path().join("Old/world"), "mine").unwrap();
        let site = Fake::default();
        let taken = Err(CreateError::Name(NameProblem::Taken));
        assert_eq!(run(&site, root.path(), &plan("old")), taken);
        assert!(site.opened.borrow().is_empty(), "nothing to download");

        // Somebody creates it during the download
        let folder = root.path().join("New");
        let new = folder.clone();
        let site = Fake {
            during: Box::new(move || fs::create_dir_all(&new).unwrap()),
            ..Default::default()
        };
        assert_eq!(run(&site, root.path(), &plan("New")), taken);
        assert!(names(&folder).is_empty());
        assert_eq!(names(root.path()), ["New", "Old"]);
        assert_eq!(
            fs::read_to_string(root.path().join("Old/world")).unwrap(),
            "mine"
        );
    }

    /// An antivirus holds a file of the new server for a moment, and then `meanwhile` ends.
    #[cfg(windows)]
    fn create_with_antivirus(
        root: &Path,
        meanwhile: impl FnOnce() + Send + 'static,
    ) -> Result<PathBuf, CreateError> {
        use std::os::windows::fs::OpenOptionsExt;

        const ONLY_READ: u32 = 1;
        let held = root.join(STAGING).join(INSIDE).join(properties::FILE);
        let mut meanwhile = Some(meanwhile);
        let mut antivirus = None;
        let result = create_from(
            &Fake::default(),
            root,
            &plan("New"),
            &AtomicBool::new(false),
            &mut |now| {
                if now.done < now.size {
                    return;
                }
                let Some(meanwhile) = meanwhile.take() else {
                    return;
                };
                let mut options = fs::File::options();
                let file = options.read(true).share_mode(ONLY_READ).open(&held);
                let file = file.unwrap();
                antivirus = Some(thread::spawn(move || {
                    thread::sleep(Duration::from_millis(600));
                    meanwhile();
                    drop(file);
                }));
            },
        );
        antivirus.unwrap().join().unwrap();
        result
    }

    #[cfg(windows)]
    #[test]
    fn waits_for_an_antivirus_and_never_replaces_a_file() {
        let root = tempfile::tempdir().unwrap();
        let place = root.path().join("New");
        assert_eq!(create_with_antivirus(root.path(), || {}), Ok(place.clone()));
        assert_eq!(names(root.path()), ["New"]);

        let root = tempfile::tempdir().unwrap();
        let place = root.path().join("New");
        let file = place.clone();
        let write = move || fs::write(file, "notes of the user").unwrap();
        assert_eq!(
            create_with_antivirus(root.path(), write),
            Err(CreateError::Name(NameProblem::Taken))
        );
        assert_eq!(fs::read_to_string(&place).unwrap(), "notes of the user");
        assert_eq!(names(root.path()), ["New"]);
    }

    #[test]
    fn creates_a_server_in_a_long_path() {
        let parent = tempfile::tempdir().unwrap();
        // Windows reads more than 260 letters only in a special form
        let root = parent.path().join("a".repeat(120)).join("b".repeat(120));
        fs::create_dir_all(&root).unwrap();
        let name = "c".repeat(60);
        let place = run(&Fake::default(), &root, &plan(&name)).unwrap();
        assert_eq!(place, root.join(&name));
        assert_eq!(names(&root), [name]);
    }

    #[test]
    fn refuses_a_folder_where_the_game_does_not_find_its_files() {
        let parent = tempfile::tempdir().unwrap();
        for folder in ["Games!/servers", "servers!"] {
            let root = parent.path().join(folder);
            fs::create_dir_all(&root).unwrap();
            let site = Fake::default();
            assert_eq!(
                run(&site, &root, &plan("New")),
                Err(CreateError::MarkInFolder),
                "{folder}"
            );
            assert!(site.opened.borrow().is_empty(), "nothing to download");
            assert!(names(&root).is_empty());
        }
        let root = parent.path().join("Games! 2");
        fs::create_dir(&root).unwrap();
        assert_eq!(check_name(&root, "New"), Ok(root.join("New")));
    }

    #[test]
    fn refuses_a_port_or_a_memory_that_no_server_can_have() {
        let root = tempfile::tempdir().unwrap();
        for (port, memory_mb) in [(0, 1024), (65535, 1024), (25565, 0)] {
            let plan = NewServer {
                port,
                memory_mb,
                ..plan("New")
            };
            let result = run(&Fake::default(), root.path(), &plan);
            assert_eq!(result, Err(CreateError::Other("code:invalid".into())));
        }
    }

    #[test]
    fn a_version_that_mojang_does_not_have_makes_no_folder() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("servers");
        fs::create_dir(&root).unwrap();
        for version in ["../../../../evil", "26.4.2", "1.8.9", ""] {
            let plan = NewServer {
                version: version.into(),
                ..plan("New")
            };
            let looks = parent.path().to_owned();
            let site = Fake {
                during: Box::new(|| panic!("downloaded")),
                on_read: Box::new(move || assert_eq!(names(&looks), ["servers"])),
                ..Default::default()
            };
            let error = run(&site, &root, &plan).unwrap_err();
            assert!(is_damaged(&error, "not in the list"), "{error:?}");
            assert_eq!(names(parent.path()), ["servers"]);
            assert!(names(&root).is_empty());
        }
    }

    /// In the order of the real list, which goes by date. With a third one, it says the year.
    fn versions_of(list: &[(&str, &str, u32)]) -> Result<GameVersions, CreateError> {
        struct List(Vec<u8>);
        impl Site for List {
            fn read(&self, _: &str) -> io::Result<Vec<u8>> {
                Ok(self.0.clone())
            }
            fn open(&self, _: &str, _: u64) -> io::Result<impl Read> {
                Ok(io::empty())
            }
        }
        let versions: Vec<_> = list
            .iter()
            .map(|(id, kind, year)| {
                let time = format!("{year}-06-01T10:00:00+00:00");
                json!({ "id": id, "type": kind, "url": "", "sha1": "", "releaseTime": time })
            })
            .collect();
        let json = json!({ "latest": {}, "versions": versions }).to_string();
        choose(offered(&List(json.into_bytes()))?)
    }

    #[test]
    fn offers_what_mojang_has_for_servers() {
        let found = versions_of(&[
            ("1.21.12", "release", 2027),
            ("26.5-snapshot-2", "snapshot", 2026),
            ("26.4.1", "release", 2026),
            ("26.4-rc-1", "snapshot", 2025),
            ("1.21.11", "release", 2025),
            ("24w14potato", "snapshot", 2024),
            ("1.18.1", "release", 2021),
            ("21w44a", "snapshot", 2021),
            ("1.12.2", "release", 2017),
            ("1.2.5", "release", 2012),
            ("1.2.4", "release", 2012),
            ("../1.21", "release", 2025),
            ("1..21", "release", 2025),
            ("1.21.", "release", 2025),
            ("a/b", "snapshot", 2025),
            ("..", "snapshot", 2025),
            ("-Dx", "snapshot", 2025),
            ("b1.7.3", "old_beta", 2011),
        ])
        .unwrap();
        assert_eq!(
            found.releases,
            ["26.4.1", "1.21.12", "1.21.11", "1.18.1", "1.12.2", "1.2.5"]
        );
        assert_eq!(
            found.snapshots,
            ["26.5-snapshot-2", "26.4-rc-1", "24w14potato"]
        );
        assert_eq!(found.protected, ["1.12.2"]);
        assert!(is_damaged(&versions_of(&[]).unwrap_err(), "no versions"));
    }

    #[test]
    fn an_old_version_is_only_the_file_that_the_app_can_protect() {
        let game = |id: &str, size: u64| {
            let mut site = Fake {
                id: id.to_owned(),
                ..Default::default()
            };
            site.game["size"] = size.into();
            find_game(&site, id).map(|game| game.size)
        };
        assert_eq!(game("1.12.2", 30_222_121).unwrap(), 30_222_121);
        let error = game("1.12.2", 30_222_122).unwrap_err();
        assert!(is_damaged(&error, "does not know"));
        assert!(game("1.18.1", 5).is_ok());
        assert!(game("24w14a", 5).is_ok());
    }

    /// `src/api.ts` repeats these shapes by hand.
    #[test]
    fn the_interface_can_read_the_shapes() {
        let shape = |error: CreateError| serde_json::to_value(error).unwrap();
        assert_eq!(
            shape(CreateError::Name(NameProblem::DotAtEnd)),
            json!({ "code": "name", "detail": "dotAtEnd" })
        );
        assert_eq!(
            shape(CreateError::NoAnswer("x".into())),
            json!({ "code": "noAnswer", "detail": "x" })
        );
        assert_eq!(shape(CreateError::DiskFull), json!({ "code": "diskFull" }));
        let plan: NewServer = serde_json::from_value(json!({
            "name": "a", "version": "26.4.1", "memoryMb": 1, "port": 2, "acceptsEula": false
        }))
        .unwrap();
        assert_eq!(plan.memory_mb, 1);
    }

    /// Answers one request with these bytes.
    fn server(answer: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("http://{}/x", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]).unwrap();
            stream.write_all(answer.as_bytes()).unwrap();
        });
        link
    }

    #[test]
    fn does_not_follow_a_redirect_or_read_a_huge_answer() {
        let agent = || download::agent(USER_AGENT, 0, false, STALL_LIMIT);
        let redirect = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/\r\n\
                        Content-Length: 2\r\n\r\n{}";
        let error = download::read(&agent(), &server(redirect), 9).unwrap_err();
        assert!(error.to_string().contains("redirect"), "{error}");
        let error = download::open(&agent(), &server(redirect), 2)
            .err()
            .unwrap();
        assert!(error.to_string().contains("redirect"), "{error}");

        let answer = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\njson";
        let bytes = download::read(&agent(), &server(answer), 4).unwrap();
        assert_eq!(bytes, b"json");
        assert!(download::read(&agent(), &server(answer), 3).is_err());
    }

    /// It never starts that server.
    #[test]
    #[ignore = "downloads the real game from Mojang"]
    fn downloads_the_newest_version() {
        let root = tempfile::tempdir().unwrap();
        let versions = game_versions().unwrap();
        println!("{:?}", versions);
        let newest = versions.releases[0].clone();
        let plan = NewServer {
            version: newest.clone(),
            ..plan("Real")
        };
        let mut last = Arrived { done: 0, size: 0 };
        let cancel = AtomicBool::new(false);
        let place = create(root.path(), &plan, &cancel, &mut |now| last = now).unwrap();
        assert_eq!(last.done, last.size);
        println!("{} bytes, {:?}", last.size, names(&place));

        let jar = fs::File::open(place.join("server.jar")).unwrap();
        let mut jar = zip::ZipArchive::new(jar).unwrap();
        let mut text = |name: &str| {
            let mut text = String::new();
            jar.by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            text
        };
        // The game uses the folder that the app has made
        println!("{}", text("META-INF/versions.list"));
        assert!(
            text("META-INF/versions.list").contains(&format!("\t{0}/server-{0}.jar", plan.version))
        );
        println!("{}", text("version.json"));
        let server = scan(root.path()).unwrap().remove(0);
        assert_eq!(server.minecraft_version, Some(newest));
        assert_eq!(names(root.path()), ["Real"]);
    }
}
