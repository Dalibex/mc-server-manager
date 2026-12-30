//! Downloads a Java from the Eclipse Temurin builds of the Adoptium project.

use std::{
    env,
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::{Agent, BodyReader};
use zip::ZipArchive;

const API: &str = "https://api.adoptium.net/v3/assets/latest";
/// Only links of the Adoptium project are downloaded.
const DOWNLOADS: &str = "https://github.com/adoptium/";
/// Inside the folder of the app. The lock lets only one installation use the other two.
const LOCK_FILE: &str = ".lock";
const DOWNLOAD_FILE: &str = ".download";
const UNPACK_FOLDER: &str = ".unpack";
const USER_AGENT: &str = "java-downloader";
const CONNECT_LIMIT: Duration = Duration::from_secs(15);
/// The longest silence of a connection. A slow download that goes on has no limit.
const STALL_LIMIT: Duration = Duration::from_secs(30);

/// A Java runtime that Temurin offers for this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
    pub version: String,
    pub size: u64,
    #[serde(skip)]
    link: String,
    #[serde(skip)]
    checksum: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn parse(json: &[u8]) -> io::Result<Option<Release>> {
    #[derive(Deserialize)]
    struct Asset {
        binary: Binary,
        version: Version,
    }
    #[derive(Deserialize)]
    struct Binary {
        package: Package,
    }
    #[derive(Deserialize)]
    struct Package {
        checksum: String,
        link: String,
        size: u64,
    }
    #[derive(Deserialize)]
    struct Version {
        openjdk_version: String,
    }

    let assets: Vec<Asset> = serde_json::from_slice(json)?;
    Ok(assets.into_iter().next().map(|asset| Release {
        version: asset.version.openjdk_version,
        size: asset.binary.package.size,
        link: asset.binary.package.link,
        checksum: asset.binary.package.checksum,
    }))
}

/// A path that could reach another repository, also after GitHub reads it, is refused.
fn is_trusted(link: &str) -> bool {
    let Some(path) = link.strip_prefix(DOWNLOADS) else {
        return false;
    };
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

/// The latest JRE of a main version, such as 21. `None` if Temurin has none for this system.
pub fn find(major: u32) -> io::Result<Option<Release>> {
    let os = match env::consts::OS {
        os @ ("windows" | "linux") => os,
        _ => return Ok(None),
    };
    let architecture = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        _ => return Ok(None),
    };
    let url = format!(
        "{API}/{major}/hotspot?architecture={architecture}&image_type=jre&os={os}&vendor=eclipse"
    );
    let mut response = agent(true, STALL_LIMIT)
        .get(url)
        .call()
        .map_err(ureq::Error::into_io)?;
    let json = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(ureq::Error::into_io)?;
    parse(&json)
}

/// Downloads and unpacks a release inside `folder`, and returns the home folder of that Java.
/// `progress` gets the bytes downloaded so far.
pub fn install(
    release: &Release,
    folder: &Path,
    progress: &mut dyn FnMut(u64),
) -> io::Result<PathBuf> {
    if !is_trusted(&release.link) {
        return Err(invalid("the download link is not from Adoptium"));
    }
    install_from(release, folder, progress, || {
        open_link(&agent(true, STALL_LIMIT), &release.link, release.size)
    })
}

fn agent(https_only: bool, stall_limit: Duration) -> Agent {
    Agent::config_builder()
        .https_only(https_only)
        .user_agent(USER_AGENT)
        .timeout_resolve(Some(CONNECT_LIMIT))
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_per_write(Some(stall_limit))
        .timeout_per_read(Some(stall_limit))
        .build()
        .into()
}

/// GitHub answers with a redirect to another of its hosts, that is followed.
fn open_link(agent: &Agent, link: &str, size: u64) -> io::Result<BodyReader<'static>> {
    let response = agent.get(link).call().map_err(ureq::Error::into_io)?;
    let body = response.into_body();
    if body.content_length().is_some_and(|length| length != size) {
        return Err(invalid("the download has another size"));
    }
    Ok(body.into_reader())
}

fn install_from<R: Read>(
    release: &Release,
    folder: &Path,
    progress: &mut dyn FnMut(u64),
    open: impl FnOnce() -> io::Result<R>,
) -> io::Result<PathBuf> {
    let version = &release.version;
    if !version
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-+".contains(&byte))
    {
        return Err(invalid("the version cannot be the name of a folder"));
    }
    let home = folder.join(format!("temurin-{version}-jre"));
    fs::create_dir_all(folder)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(LOCK_FILE))?;
    lock.lock()?;
    // With the lock held, these can only be from an installation that did not end
    remove_leftovers(folder);
    if is_java_home(&home) {
        return Ok(home);
    }

    let _leftovers = Leftovers(folder);
    let archive = folder.join(DOWNLOAD_FILE);
    save(open()?, &archive, release, progress)?;
    let staging = folder.join(UNPACK_FOLDER);
    fs::create_dir(&staging)?;
    unpack(File::open(&archive)?, &release.link, &staging)?;
    let unpacked = only_folder(&staging)?;
    if !is_java_home(&unpacked) {
        return Err(invalid("there is no Java in the archive"));
    }
    if home.exists() {
        fs::remove_dir_all(&home)?;
    }
    rename(&unpacked, &home)?;
    Ok(home)
}

/// Deletes the temporary files when the installation ends, also with an error.
struct Leftovers<'a>(&'a Path);

impl Drop for Leftovers<'_> {
    fn drop(&mut self) {
        remove_leftovers(self.0);
    }
}

fn remove_leftovers(folder: &Path) {
    // What cannot be deleted now makes the next creation fail, or is deleted the next time
    let _ = fs::remove_file(folder.join(DOWNLOAD_FILE));
    let _ = fs::remove_dir_all(folder.join(UNPACK_FOLDER));
}

fn is_java_home(folder: &Path) -> bool {
    let program = format!("java{}", env::consts::EXE_SUFFIX);
    folder.join("bin").join(program).is_file() && folder.join("release").is_file()
}

/// Writes the download to a file, and checks its size and its SHA-256.
fn save(
    source: impl Read,
    to: &Path,
    release: &Release,
    progress: &mut dyn FnMut(u64),
) -> io::Result<()> {
    let mut source = source.take(release.size);
    let mut file = File::create_new(to)?;
    let mut hash = Sha256::new();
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
    if done != release.size {
        return Err(invalid("the download ended too soon"));
    }
    if !hex(&hash.finalize()).eq_ignore_ascii_case(&release.checksum) {
        return Err(invalid("the download has a wrong checksum"));
    }
    Ok(())
}

fn unpack(archive: File, link: &str, into: &Path) -> io::Result<()> {
    if link.ends_with(".zip") {
        return unpack_zip(archive, into);
    }
    #[cfg(target_os = "linux")]
    if link.ends_with(".tar.gz") {
        return unpack_tar(archive, into);
    }
    Err(invalid("unknown kind of archive"))
}

fn unpack_zip(archive: File, into: &Path) -> io::Result<()> {
    let mut zip = ZipArchive::new(BufReader::new(archive))?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        if entry.is_symlink() {
            return Err(invalid("a zip of Java has no link"));
        }
        let path = into.join(safe_path(Path::new(entry.name()?.as_ref()))?);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
        } else {
            write_file(&mut entry, &path)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn unpack_tar(archive: File, into: &Path) -> io::Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(archive)));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        if kind.is_pax_global_extensions() {
            continue;
        }
        let path = safe_path(&entry.path()?)?;
        // Writing through a link would end in another place than the path says
        if path
            .ancestors()
            .any(|part| !part.as_os_str().is_empty() && into.join(part).is_symlink())
        {
            return Err(invalid("a path goes through a link"));
        }
        let target = into.join(&path);
        if kind.is_dir() {
            fs::create_dir_all(&target)?;
        } else if kind.is_file() {
            let mode = entry.header().mode()?;
            let file = write_file(&mut entry, &target)?;
            // The owner can always delete it
            file.set_permissions(fs::Permissions::from_mode((mode & 0o777) | 0o600))?;
        } else if kind.is_symlink() {
            let to = entry
                .link_name()?
                .ok_or_else(|| invalid("a link without a target"))?;
            check_link(&path, &to)?;
            create_parent(&target)?;
            symlink(to, &target)?;
        } else {
            return Err(invalid("the archive has an unexpected kind of entry"));
        }
    }
    Ok(())
}

fn create_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent),
        None => Ok(()),
    }
}

/// Never replaces a file that is already there.
fn write_file(source: &mut impl Read, path: &Path) -> io::Result<File> {
    create_parent(path)?;
    let mut file = File::create_new(path)?;
    io::copy(source, &mut file)?;
    // Without this, a power cut can leave an installed Java with empty files
    file.sync_all()?;
    Ok(file)
}

/// The path of an entry, if it can only end inside the folder where it is unpacked.
fn safe_path(path: &Path) -> io::Result<PathBuf> {
    let mut safe = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(name) if is_plain(&name.to_string_lossy()) => safe.push(name),
            _ => return Err(invalid("a path leaves the folder")),
        }
    }
    Ok(safe)
}

/// Windows drops the last dots and spaces of a name, and reads a colon as a data stream.
fn is_plain(name: &str) -> bool {
    !name.contains(':') && !name.ends_with(['.', ' '])
}

/// A link may go up only at its start, and never above the only folder of the archive.
/// A `..` after a name is refused, because that name can be another link.
#[cfg(any(target_os = "linux", test))]
fn check_link(path: &Path, target: &Path) -> io::Result<()> {
    let leaves = || invalid("a link leaves the folder");
    // Neither the name of the link nor the only folder of the archive counts
    let mut up_allowed = path
        .components()
        .count()
        .checked_sub(2)
        .ok_or_else(leaves)?;
    let mut named = false;
    for part in target.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(_) => named = true,
            Component::ParentDir if !named && up_allowed > 0 => up_allowed -= 1,
            _ => return Err(leaves()),
        }
    }
    Ok(())
}

/// Each archive of Temurin holds one folder, with the version in its name.
fn only_folder(staging: &Path) -> io::Result<PathBuf> {
    let mut entries = fs::read_dir(staging)?;
    match (entries.next(), entries.next()) {
        (Some(entry), None) => Ok(entry?.path()),
        _ => Err(invalid("the archive does not hold one folder")),
    }
}

/// An antivirus can hold a new file open for a moment, and then Windows refuses the rename.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && tries < 20 => {
                tries += 1;
                thread::sleep(Duration::from_millis(250));
            }
            result => return result,
        }
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Cursor, Write},
        net::TcpListener,
        process::Command,
        time::Instant,
    };

    use sha2::{Digest, Sha256};
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    const LINK: &str = "https://github.com/adoptium/x/releases/download/v/jre.zip";

    /// A zip with these entries. A name that ends with a slash is a folder.
    fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        for (name, content) in entries {
            if name.ends_with('/') {
                zip.add_directory(*name, options).unwrap();
            } else {
                zip.start_file(*name, options).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
        }
        zip.finish().unwrap().into_inner()
    }

    fn java_zip() -> Vec<u8> {
        let program = format!("jdk-21+1-jre/bin/java{}", env::consts::EXE_SUFFIX);
        zip_of(&[
            ("jdk-21+1-jre/", ""),
            (&program, "program"),
            ("jdk-21+1-jre/release", "JAVA_VERSION=\"21\"\n"),
        ])
    }

    fn release_of(archive: &[u8]) -> Release {
        Release {
            version: "21+1-LTS".into(),
            size: archive.len() as u64,
            link: LINK.into(),
            checksum: hex(&Sha256::digest(archive)),
        }
    }

    fn install_bytes(release: &Release, folder: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
        install_from(release, folder, &mut |_| {}, || Ok(bytes))
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Only the lock file stays, and nothing looks installed.
    fn refuses(release: &Release, bytes: &[u8], reason: &str) {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("java");
        let error = install_bytes(release, &folder, bytes).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        assert_eq!(names(&folder), [".lock"]);
        assert_eq!(names(root.path()), ["java"]);
    }

    #[test]
    fn installs_a_java_and_does_not_download_it_again() {
        let folder = tempfile::tempdir().unwrap();
        let archive = java_zip();
        let release = release_of(&archive);

        let mut done = Vec::new();
        let home = install_from(
            &release,
            folder.path(),
            &mut |bytes| done.push(bytes),
            || Ok(&archive[..]),
        )
        .unwrap();

        assert_eq!(home, folder.path().join("temurin-21+1-LTS-jre"));
        assert_eq!(
            fs::read_to_string(home.join("release")).unwrap(),
            "JAVA_VERSION=\"21\"\n"
        );
        assert_eq!(done.last(), Some(&release.size));
        assert_eq!(names(folder.path()), [".lock", "temurin-21+1-LTS-jre"]);

        let again = install_from(
            &release,
            folder.path(),
            &mut |_| {},
            || -> io::Result<&[u8]> { panic!("downloaded again") },
        );
        assert_eq!(again.unwrap(), home);
    }

    #[test]
    fn replaces_what_a_crash_or_a_damage_left() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(".download"), "half").unwrap();
        fs::create_dir_all(folder.path().join(".unpack/jdk/bin")).unwrap();
        fs::create_dir_all(folder.path().join("temurin-21+1-LTS-jre/bin")).unwrap();
        let archive = java_zip();

        let home = install_bytes(&release_of(&archive), folder.path(), &archive).unwrap();

        assert!(home.join("release").is_file());
        assert_eq!(names(folder.path()), [".lock", "temurin-21+1-LTS-jre"]);
    }

    #[test]
    fn refuses_a_wrong_checksum() {
        let archive = java_zip();
        let mut release = release_of(&archive);
        release.checksum = "0".repeat(64);
        refuses(&release, &archive, "checksum");
    }

    #[test]
    fn refuses_a_wrong_size_and_does_not_read_past_it() {
        let archive = java_zip();
        let mut release = release_of(&archive);
        release.size += 1;
        refuses(&release, &archive, "too soon");

        release.size = 10;
        let mut source = Cursor::new(&archive);
        let folder = tempfile::tempdir().unwrap();
        install_from(&release, folder.path(), &mut |_| {}, || Ok(&mut source)).unwrap_err();
        assert_eq!(source.position(), 10);
    }

    #[test]
    fn refuses_a_link_to_another_host() {
        let folder = tempfile::tempdir().unwrap();
        let mut release = release_of(&java_zip());
        release.link = "https://example.com/adoptium/jre.zip".into();
        let error = install(&release, folder.path(), &mut |_| {}).unwrap_err();
        assert!(error.to_string().contains("not from Adoptium"), "{error}");
        assert!(names(folder.path()).is_empty());
    }

    #[test]
    fn refuses_a_version_that_is_not_a_name() {
        let folder = tempfile::tempdir().unwrap();
        let mut release = release_of(&java_zip());
        release.version = "21/../../x".into();
        let error = install_bytes(&release, folder.path(), &java_zip()).unwrap_err();
        assert!(error.to_string().contains("version"), "{error}");
    }

    #[test]
    fn refuses_an_archive_that_leaves_the_folder() {
        for name in [
            "../evil",
            "jdk/../../evil",
            "/evil",
            "jdk/file:stream",
            "jdk/.. /evil",
        ] {
            let archive = zip_of(&[(name, "evil")]);
            refuses(&release_of(&archive), &archive, "leaves the folder");
        }
    }

    #[test]
    fn refuses_a_link_inside_a_zip() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.add_symlink("jdk/link", "../../evil", SimpleFileOptions::default())
            .unwrap();
        let archive = zip.finish().unwrap().into_inner();
        refuses(&release_of(&archive), &archive, "link");
    }

    #[test]
    fn leaves_nothing_after_a_failed_unpack() {
        let broken = b"this is not a zip".to_vec();
        refuses(&release_of(&broken), &broken, "Zip");

        let no_java = zip_of(&[("jdk/release", "x")]);
        refuses(&release_of(&no_java), &no_java, "no Java");

        let two_folders = zip_of(&[("a/release", "x"), ("b/release", "x")]);
        refuses(&release_of(&two_folders), &two_folders, "one folder");
    }

    #[test]
    fn keeps_the_links_of_a_tar_inside_its_folder() {
        let allowed =
            |path: &str, target: &str| check_link(Path::new(path), Path::new(target)).is_ok();
        assert!(allowed(
            "jdk/legal/java.sql/LICENSE",
            "../java.base/LICENSE"
        ));
        assert!(allowed("jdk/lib/server/libjsig.so", "../libjsig.so"));
        assert!(allowed("jdk/man/ja", "ja_JP.UTF-8"));
        assert!(!allowed("jdk/a/link", "/etc/passwd"));
        assert!(!allowed("jdk/a/link", "../../x"));
        assert!(!allowed("jdk/link", ".."));
        assert!(!allowed("jdk/a/link", "b/../../.."));
        assert!(!allowed("jdk", "x"));
    }

    /// An answer of `/v3/assets/latest/21/hotspot` for Windows x64, without the fields not used.
    const ANSWER: &str = r#"[
      {
        "binary": {
          "architecture": "x64",
          "image_type": "jre",
          "installer": {
            "checksum": "edd761b200d7896fc40382bc14c3e077c3d4d3011682157d4db6f487e2bce081",
            "link": "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.msi",
            "size": 35024896
          },
          "os": "windows",
          "package": {
            "checksum": "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1",
            "link": "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip",
            "name": "OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip",
            "size": 49108427
          }
        },
        "release_name": "jdk-21.0.13.1+2",
        "vendor": "eclipse",
        "version": { "major": 21, "openjdk_version": "21.0.13.1+2-LTS" }
      }
    ]"#;

    #[test]
    fn reads_the_answer_of_adoptium() {
        let release = parse(ANSWER.as_bytes()).unwrap().unwrap();
        assert_eq!(release.version, "21.0.13.1+2-LTS");
        assert_eq!(release.size, 49108427);
        assert!(release.link.ends_with("21.0.13.1_2.zip"));
        assert!(release.checksum.starts_with("e15ee1e5"));
        assert!(is_trusted(&release.link));
    }

    #[test]
    fn has_no_release_when_temurin_has_no_jre() {
        assert_eq!(parse(b"[\n]").unwrap(), None);
    }

    #[test]
    fn trusts_only_links_of_adoptium_in_github() {
        for link in [
            "http://github.com/adoptium/x/releases/download/v/a.zip",
            "https://github.com.evil.example/adoptium/a.zip",
            "https://github.com@evil.example/adoptium/a.zip",
            "https://github.com:8443/adoptium/a.zip",
            "https://github.com/adoptium-fake/a.zip",
            "https://github.com/adoptium/../evil/a.zip",
            "https://github.com/adoptium/%2E%2e/evil/a.zip",
            "https://github.com/adoptium/x%2F..%2F../a.zip",
            "https://github.com/adoptium/a.zip?x=1",
            "https://github.com/adoptium/x\\..\\..\\a.zip",
            "https://example.com/a.zip",
        ] {
            assert!(!is_trusted(link), "{link}");
        }
    }

    /// A tar.gz with files and their modes, and then links and their targets.
    /// A file after the links is written through them.
    #[cfg(target_os = "linux")]
    fn tar_of(files: &[(&str, u32)], links: &[(&str, &str)], after: &[&str]) -> Vec<u8> {
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut tar = tar::Builder::new(gzip);
        let file = |tar: &mut tar::Builder<_>, name: &str, mode| {
            let mut header = tar::Header::new_gnu();
            header.set_size(name.len() as u64);
            header.set_mode(mode);
            tar.append_data(&mut header, name, name.as_bytes()).unwrap();
        };
        for (name, mode) in files {
            file(&mut tar, name, *mode);
        }
        for (name, target) in links {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            tar.append_link(&mut header, name, target).unwrap();
        }
        for name in after {
            file(&mut tar, name, 0o644);
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[cfg(target_os = "linux")]
    fn tar_release_of(archive: &[u8]) -> Release {
        Release {
            link: LINK.replace(".zip", ".tar.gz"),
            ..release_of(archive)
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn keeps_the_links_and_permissions_of_a_tar() {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir().unwrap();
        let files = [
            ("jdk/bin/java", 0o755),
            ("jdk/release", 0o444),
            ("jdk/legal/a/LICENSE", 0o644),
        ];
        let links = [("jdk/legal/b/LICENSE", "../a/LICENSE")];
        let archive = tar_of(&files, &links, &[]);

        let home = install_bytes(&tar_release_of(&archive), folder.path(), &archive).unwrap();

        let mode = |name| home.join(name).metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("bin/java"), 0o755);
        assert_eq!(mode("release"), 0o644);
        let license = fs::read_to_string(home.join("legal/b/LICENSE")).unwrap();
        assert_eq!(license, "jdk/legal/a/LICENSE");
        assert!(home.join("legal/b/LICENSE").is_symlink());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn refuses_a_tar_that_leaves_the_folder_with_a_link() {
        let outside = tar_of(&[], &[("jdk/link", "../../evil")], &[]);
        refuses(&tar_release_of(&outside), &outside, "leaves the folder");

        let through = tar_of(&[], &[("jdk/lib", "legal")], &["jdk/lib/file"]);
        refuses(&tar_release_of(&through), &through, "through a link");
    }

    /// Answers one request with these bytes, and then stays silent.
    fn server(answer: &'static str, silence: Duration) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("http://{}/jre.zip", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let length = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
            assert!(
                request.contains("user-agent: java-downloader\r\n"),
                "{request}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
            thread::sleep(silence);
        });
        link
    }

    #[test]
    fn downloads_from_a_link() {
        let link = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\njava",
            Duration::ZERO,
        );
        let mut body = open_link(&agent(false, STALL_LIMIT), &link, 4).unwrap();
        let mut text = String::new();
        body.read_to_string(&mut text).unwrap();
        assert_eq!(text, "java");
    }

    #[test]
    fn refuses_a_download_that_announces_another_size() {
        let link = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\njava!",
            Duration::ZERO,
        );
        let error = open_link(&agent(false, STALL_LIMIT), &link, 4)
            .err()
            .unwrap();
        assert!(error.to_string().contains("size"), "{error}");
    }

    #[test]
    fn stops_a_download_that_stalls() {
        let link = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\njava",
            Duration::from_secs(20),
        );
        let start = Instant::now();
        let mut body = open_link(&agent(false, Duration::from_millis(300)), &link, 8).unwrap();
        let error = body.read_to_end(&mut Vec::new()).unwrap_err();
        assert!(error.to_string().contains("timeout"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn uses_only_https() {
        let error = open_link(&agent(true, STALL_LIMIT), "http://127.0.0.1:9/jre.zip", 4)
            .err()
            .unwrap();
        assert!(error.to_string().contains("https"), "{error}");
    }

    #[test]
    #[ignore = "downloads a real Java from Adoptium"]
    fn downloads_a_java_that_runs() {
        let folder = tempfile::tempdir().unwrap();
        let release = find(21).unwrap().expect("Temurin has a JRE 21");
        let mut done = 0;
        let home = install(&release, folder.path(), &mut |bytes| done = bytes).unwrap();
        assert_eq!(done, release.size);

        let program = home
            .join("bin")
            .join(format!("java{}", env::consts::EXE_SUFFIX));
        let output = Command::new(program).arg("-version").output().unwrap();
        println!("{} ({} bytes)", release.version, release.size);
        println!("{}", String::from_utf8_lossy(&output.stderr));
        let release_file = fs::read_to_string(home.join("release")).unwrap();
        println!(
            "{:?}",
            release_file
                .lines()
                .find(|line| line.starts_with("JAVA_VERSION="))
        );
        println!("{:?}", names(folder.path()));
        assert!(output.status.success());

        let again = install(&release, folder.path(), &mut |_| panic!("downloaded again"));
        assert_eq!(again.unwrap(), home);
    }
}
