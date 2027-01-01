//! The skins of the players, from a copy on disk or from the official Mojang services.

use std::{
    error::Error,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Deserialize;
use ureq::Agent;

use crate::png;

const NAMES: &str = "https://api.minecraftservices.com";
const PROFILES: &str = "https://sessionserver.mojang.com";
const TEXTURES: &str = "https://textures.minecraft.net";
const USER_AGENT: &str = "skin-viewer";
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
const REQUEST_LIMIT: Duration = Duration::from_secs(10);
/// Mojang counts the requests of each address in periods of two minutes.
const PAUSE: Duration = Duration::from_secs(2 * 60);
/// After a request that did not reach Mojang.
const OFFLINE_PAUSE: Duration = Duration::from_secs(30);
/// How long a copy is used without asking again.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_JSON: u64 = 64 * 1024;
const MAX_IMAGE: u64 = 64 * 1024;

/// The skins of the players, kept in a folder of this computer.
pub struct Skins {
    folder: PathBuf,
    hosts: Hosts,
    agent: Agent,
    pause: Mutex<Option<Pause>>,
}

/// No request goes out for a while, because Mojang said that there were too many or because the last
/// one did not reach it.
#[derive(Clone, Copy)]
struct Pause {
    until: Instant,
    is_offline: bool,
}

/// An account of the game, as Mojang knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Account {
    /// The 32 digits, without hyphens and in lowercase.
    pub uuid: String,
    pub name: String,
}

/// Where each service is, so that the tests can use a local one.
struct Hosts {
    names: String,
    profiles: String,
    textures: String,
}

/// Who is asked for, after the checks that make both texts safe in a path and in a url.
struct Player {
    name: String,
    /// Only of a real account. A server in offline mode invents UUIDs that Mojang does not know.
    uuid: Option<String>,
}

impl Player {
    fn new(name: &str, uuid: Option<&str>) -> Option<Self> {
        if !is_account_name(name) {
            return None;
        }
        let uuid = match uuid {
            Some(uuid) => Some(plain_uuid(uuid)?),
            None => None,
        };
        Some(Self {
            name: name.to_owned(),
            // The first digit of the third group is the version, and accounts have version 4
            uuid: uuid.filter(|uuid| uuid.as_bytes()[12] == b'4'),
        })
    }

    /// The prefix keeps a name apart from a UUID, so that nobody gets the image of another.
    fn file_name(&self) -> String {
        match &self.uuid {
            Some(uuid) => uuid.clone(),
            None => format!("name-{}", self.name.to_ascii_lowercase()),
        }
    }
}

/// What the disk remembers about a player.
struct Cached {
    skin: Option<Vec<u8>>,
    is_fresh: bool,
}

impl Skins {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            hosts: Hosts {
                names: NAMES.to_owned(),
                profiles: PROFILES.to_owned(),
                textures: TEXTURES.to_owned(),
            },
            agent: agent(true),
            pause: Mutex::new(None),
        }
    }

    /// The PNG file of the skin, or nothing if the player has none.
    pub fn get(&self, name: &str, uuid: Option<&str>) -> io::Result<Option<Vec<u8>>> {
        let Some(player) = Player::new(name, uuid) else {
            return Ok(None);
        };
        let file_name = player.file_name();
        match read_copy(&self.folder.join(&file_name)) {
            Some(copy) if copy.is_fresh => Ok(copy.skin),
            old => match self.download(&player) {
                Ok(skin) => {
                    // The copy only saves requests, so the skin is given also if it cannot be kept
                    let _ = self.write_copy(&file_name, skin.as_deref().unwrap_or_default());
                    Ok(skin)
                }
                Err(error) => old.map(|copy| copy.skin).ok_or(error),
            },
        }
    }

    fn download(&self, player: &Player) -> io::Result<Option<Vec<u8>>> {
        let uuid = match &player.uuid {
            Some(uuid) => uuid.clone(),
            None => match self.look_up(&player.name)? {
                Some(account) => account.uuid,
                None => return Ok(None),
            },
        };
        let url = format!("{}/session/minecraft/profile/{uuid}", self.hosts.profiles);
        let Some(profile) = self.request(&url, MAX_JSON)? else {
            return Ok(None);
        };
        let Some(link) = skin_link(&profile)? else {
            return Ok(None);
        };
        let texture =
            texture_name(&link).ok_or_else(|| invalid("the skin is not on the Mojang host"))?;
        let url = format!("{}/texture/{texture}", self.hosts.textures);
        let image = self
            .request(&url, MAX_IMAGE)?
            .ok_or_else(|| invalid("the skin is not there"))?;
        if !is_skin(&image) {
            return Err(invalid("the image is not a skin"));
        }
        Ok(Some(image))
    }

    /// The account with this name. The user waits for it, so it also tries right after a request
    /// that did not reach Mojang. The interface explains the errors.
    pub(crate) fn account(&self, name: &str) -> io::Result<Account> {
        if !is_account_name(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.pause().take_if(|pause| pause.is_offline);
        match self.look_up(name) {
            Ok(Some(account)) => Ok(account),
            Ok(None) => Err(io::Error::other("code:noAccount")),
            Err(error) if error.kind() == io::ErrorKind::NetworkUnreachable => {
                Err(io::Error::other("code:noInternet"))
            }
            Err(_) => Err(io::Error::other("code:mojangBusy")),
        }
    }

    /// The account with this name, if there is one.
    fn look_up(&self, name: &str) -> io::Result<Option<Account>> {
        #[derive(Deserialize)]
        struct Found {
            id: String,
            name: String,
        }

        let url = format!("{}/minecraft/profile/lookup/name/{name}", self.hosts.names);
        let Some(json) = self.request(&url, MAX_JSON)? else {
            return Ok(None);
        };
        let found: Found = serde_json::from_slice(&json)?;
        let uuid =
            plain_uuid(&found.id).ok_or_else(|| invalid("the UUID of the account is not one"))?;
        let name = found.name;
        Ok(Some(Account { uuid, name }))
    }

    /// One request to Mojang. Nothing if it has no such thing.
    fn request(&self, url: &str, limit: u64) -> io::Result<Option<Vec<u8>>> {
        let pause = *self.pause();
        if let Some(pause) = pause.filter(|pause| Instant::now() < pause.until) {
            return Err(if pause.is_offline {
                not_reached("the last request did not reach Mojang")
            } else {
                too_many_requests()
            });
        }
        let mut response = self.agent.get(url).call().map_err(|error| {
            // Without a connection, each player of a long list would wait for its own limit
            self.wait(OFFLINE_PAUSE, true);
            not_reached(error)
        })?;
        match response.status().as_u16() {
            200 => response
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map(Some)
                .map_err(ureq::Error::into_io),
            204 | 404 => Ok(None),
            429 => {
                self.wait(PAUSE, false);
                Err(too_many_requests())
            }
            status => Err(io::Error::other(format!("Mojang answered {status}"))),
        }
    }

    /// Several requests can fail at once, and the longest pause counts.
    fn wait(&self, time: Duration, is_offline: bool) {
        let until = Instant::now() + time;
        let mut pause = self.pause();
        if pause.is_none_or(|pause| pause.until < until) {
            *pause = Some(Pause { until, is_offline });
        }
    }

    fn pause(&self) -> MutexGuard<'_, Option<Pause>> {
        self.pause.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Through a temporary file of its own, because two threads can ask for the same player.
    /// An empty file says that the player has no skin.
    fn write_copy(&self, file_name: &str, bytes: &[u8]) -> io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(&self.folder)?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let temporary = self
            .folder
            .join(format!("{file_name}.{}-{number}.tmp", process::id()));
        let result = File::options()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .and_then(|mut file| file.write_all(bytes))
            .and_then(|()| fs::rename(&temporary, self.folder.join(file_name)));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn agent(https_only: bool) -> Agent {
    Agent::config_builder()
        .https_only(https_only)
        .user_agent(USER_AGENT)
        .max_redirects(0)
        // The status says what happened, such as that there is no such account
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_global(Some(REQUEST_LIMIT))
        .build()
        .into()
}

/// A damaged copy counts as none.
fn read_copy(file: &Path) -> Option<Cached> {
    let file = File::open(file).ok()?;
    let modified = file.metadata().and_then(|metadata| metadata.modified());
    let is_fresh = modified.is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age < FRESH));
    let mut bytes = Vec::new();
    // One byte more than a skin can have, so that a larger file is not taken as one
    file.take(MAX_IMAGE + 1).read_to_end(&mut bytes).ok()?;
    let skin = if bytes.is_empty() {
        None
    } else if is_skin(&bytes) {
        Some(bytes)
    } else {
        return None;
    };
    Some(Cached { skin, is_fresh })
}

/// Whether an account can have this name. It becomes part of a url.
pub(crate) fn is_account_name(name: &str) -> bool {
    (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The 32 digits of a UUID, without hyphens and in lowercase.
pub(crate) fn plain_uuid(uuid: &str) -> Option<String> {
    let digits = uuid.replace('-', "").to_ascii_lowercase();
    (digits.len() == 32 && digits.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(digits)
}

/// The url of the skin in a profile. Nothing if the player uses a default one.
fn skin_link(profile: &[u8]) -> io::Result<Option<String>> {
    #[derive(Deserialize)]
    struct Profile {
        properties: Vec<Property>,
    }
    #[derive(Deserialize)]
    struct Property {
        name: String,
        value: String,
    }
    #[derive(Deserialize)]
    struct Value {
        textures: Textures,
    }
    #[derive(Deserialize)]
    struct Textures {
        #[serde(rename = "SKIN")]
        skin: Option<Skin>,
    }
    #[derive(Deserialize)]
    struct Skin {
        url: String,
    }

    let profile: Profile = serde_json::from_slice(profile)?;
    let Some(property) = profile
        .properties
        .into_iter()
        .find(|property| property.name == "textures")
    else {
        return Ok(None);
    };
    let value = decode_base64(&property.value)
        .ok_or_else(|| invalid("the textures of the profile are not base64"))?;
    let value: Value = serde_json::from_slice(&value)?;
    Ok(value.textures.skin.map(|skin| skin.url))
}

/// The standard alphabet with padding, which is what Mojang sends. No dependency only for this.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    let padding = text.iter().rev().take_while(|&&byte| byte == b'=').count();
    if !text.len().is_multiple_of(4) || padding > 2 {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0_u32, 0);
    for &digit in &text[..text.len() - padding] {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'a'..=b'z' => digit - b'a' + 26,
            b'0'..=b'9' => digit - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        // Only the last bits are still needed, so the older ones can fall out
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    Some(bytes)
}

/// The name of the image in a url of the texture host of Mojang. Any other url is refused.
fn texture_name(url: &str) -> Option<&str> {
    let address = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let name = address.strip_prefix("textures.minecraft.net/texture/")?;
    (!name.is_empty() && name.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(name)
}

/// A small PNG of 64x64, or of 64x32 like the old skins.
fn is_skin(image: &[u8]) -> bool {
    image.len() as u64 <= MAX_IMAGE && matches!(png::size(image), Some((64, 64 | 32)))
}

fn too_many_requests() -> io::Error {
    io::Error::new(
        io::ErrorKind::ResourceBusy,
        "too many requests to Mojang, try again in two minutes",
    )
}

fn not_reached(reason: impl Into<Box<dyn Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::NetworkUnreachable, reason)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, sync::Arc, thread, time::SystemTime};

    use super::*;

    const ACCOUNT: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";
    const PLAIN: &str = "069a79f444e94726a5befca90e38aaf5";
    const OFFLINE: &str = "b50ad385-829d-3141-a216-7e7d7539ba7f";
    const TEXTURE: &str = "http://textures.minecraft.net/texture/0a1b2c";

    /// A local server in the place of Mojang. It keeps the paths that it is asked for.
    struct Mojang {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    struct Answer {
        path: String,
        status: u16,
        body: Vec<u8>,
    }

    impl Mojang {
        /// A path without an answer gets a server error.
        fn new(answers: Vec<Answer>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&requests);
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut request = Vec::new();
                    let mut part = [0; 1024];
                    while !request.ends_with(b"\r\n\r\n") {
                        let length = stream.read(&mut part).unwrap();
                        assert_ne!(length, 0, "half a request");
                        request.extend_from_slice(&part[..length]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    assert!(
                        request
                            .to_lowercase()
                            .contains("user-agent: skin-viewer\r\n"),
                        "{request}"
                    );
                    let path = request.split(' ').nth(1).unwrap().to_owned();
                    let answer = answers.iter().find(|answer| answer.path == path);
                    seen.lock().unwrap().push(path);
                    let (status, body) =
                        answer.map_or((500, &[][..]), |answer| (answer.status, &answer.body));
                    let head = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\
                         Location: /elsewhere\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    // The client can hang up before the end of an answer that is too large
                    let _ = stream
                        .write_all(head.as_bytes())
                        .and_then(|()| stream.write_all(body));
                }
            });
            Self { url, requests }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    fn skins(folder: &Path, url: &str) -> Skins {
        Skins {
            hosts: Hosts {
                names: url.to_owned(),
                profiles: url.to_owned(),
                textures: url.to_owned(),
            },
            agent: agent(false),
            ..Skins::new(folder.to_owned())
        }
    }

    /// An address where nobody listens.
    fn no_network() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut image = png::START.to_vec();
        image.extend(width.to_be_bytes());
        image.extend(height.to_be_bytes());
        image.extend([8, 6, 0, 0, 0]);
        image
    }

    fn base64(bytes: &[u8]) -> String {
        const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for chunk in bytes.chunks(3) {
            let mut three = [0; 3];
            three[..chunk.len()].copy_from_slice(chunk);
            let number = u32::from_be_bytes([0, three[0], three[1], three[2]]);
            for place in 0..4 {
                if place <= chunk.len() {
                    let digit = (number >> (18 - 6 * place)) & 63;
                    text.push(DIGITS[digit as usize].into());
                } else {
                    text.push('=');
                }
            }
        }
        text
    }

    fn answer(path: impl Into<String>, status: u16, body: impl Into<Vec<u8>>) -> Answer {
        Answer {
            path: path.into(),
            status,
            body: body.into(),
        }
    }

    fn lookup_path(name: &str) -> String {
        format!("/minecraft/profile/lookup/name/{name}")
    }

    fn profile_path() -> String {
        format!("/session/minecraft/profile/{PLAIN}")
    }

    fn lookup(name: &str) -> Answer {
        let json = format!(r#"{{"id":"{PLAIN}","name":"{name}"}}"#);
        answer(lookup_path(name), 200, json)
    }

    fn profile_with(textures: &str) -> Answer {
        let value = base64(format!(r#"{{"textures":{textures}}}"#).as_bytes());
        let json = format!(
            r#"{{"id":"{PLAIN}","name":"Steve","properties":[{{"name":"textures","value":"{value}"}}]}}"#
        );
        answer(profile_path(), 200, json)
    }

    fn profile(link: &str) -> Answer {
        profile_with(&format!(r#"{{"SKIN":{{"url":"{link}"}}}}"#))
    }

    fn texture(status: u16, image: Vec<u8>) -> Answer {
        answer("/texture/0a1b2c", status, image)
    }

    fn make_old(file: &Path) {
        let then = SystemTime::now() - FRESH - Duration::from_secs(60);
        let file = File::options().write(true).open(file).unwrap();
        file.set_modified(then).unwrap();
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_real_account_needs_no_name_lookup() {
        let folder = tempfile::tempdir().unwrap();
        let mojang = Mojang::new(vec![profile(TEXTURE), texture(200, png(64, 64))]);
        let skins = skins(folder.path(), &mojang.url);

        let skin = skins.get("Steve", Some(&ACCOUNT.to_uppercase())).unwrap();

        assert_eq!(skin, Some(png(64, 64)));
        assert_eq!(
            mojang.requests(),
            [profile_path(), "/texture/0a1b2c".into()]
        );
        assert_eq!(names(folder.path()), [PLAIN]);
    }

    #[test]
    fn an_offline_player_is_looked_up_by_name() {
        for uuid in [Some(OFFLINE), None] {
            let folder = tempfile::tempdir().unwrap();
            let mojang = Mojang::new(vec![
                lookup("Steve"),
                profile(TEXTURE),
                texture(200, png(64, 32)),
            ]);
            let skins = skins(folder.path(), &mojang.url);

            let skin = skins.get("Steve", uuid).unwrap();

            assert_eq!(skin, Some(png(64, 32)));
            assert_eq!(
                mojang.requests(),
                [
                    lookup_path("Steve"),
                    profile_path(),
                    "/texture/0a1b2c".into()
                ]
            );
            assert_eq!(names(folder.path()), ["name-steve"]);
        }
    }

    #[test]
    fn an_account_that_does_not_exist_is_remembered() {
        let cases = [
            (None, answer(lookup_path("Nobody"), 404, "{}")),
            (Some(ACCOUNT), answer(profile_path(), 204, "")),
        ];
        for (uuid, missing) in cases {
            let folder = tempfile::tempdir().unwrap();
            let mojang = Mojang::new(vec![missing]);
            let skins = skins(folder.path(), &mojang.url);

            assert_eq!(skins.get("Nobody", uuid).unwrap(), None);
            assert_eq!(skins.get("Nobody", uuid).unwrap(), None);

            assert_eq!(mojang.requests().len(), 1);
        }
    }

    #[test]
    fn a_player_without_a_skin_of_their_own_is_remembered() {
        let folder = tempfile::tempdir().unwrap();
        let mojang = Mojang::new(vec![profile_with("{}")]);
        let skins = skins(folder.path(), &mojang.url);

        assert_eq!(skins.get("Steve", Some(ACCOUNT)).unwrap(), None);
        assert_eq!(skins.get("Steve", Some(ACCOUNT)).unwrap(), None);

        assert_eq!(mojang.requests(), [profile_path()]);
        assert_eq!(fs::read(folder.path().join(PLAIN)).unwrap(), b"");
    }

    #[test]
    fn a_fresh_copy_makes_no_request() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("name-steve"), png(64, 64)).unwrap();
        let mojang = Mojang::new(Vec::new());

        let skin = skins(folder.path(), &mojang.url).get("STEVE", None);

        assert_eq!(skin.unwrap(), Some(png(64, 64)));
        assert_eq!(mojang.requests(), Vec::<String>::new());
    }

    #[test]
    fn an_old_copy_is_asked_for_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(PLAIN);
        fs::write(&file, png(64, 32)).unwrap();
        make_old(&file);
        let mojang = Mojang::new(vec![profile(TEXTURE), texture(200, png(64, 64))]);

        let skin = skins(folder.path(), &mojang.url).get("Steve", Some(ACCOUNT));

        assert_eq!(skin.unwrap(), Some(png(64, 64)));
        assert_eq!(fs::read(&file).unwrap(), png(64, 64));
    }

    #[test]
    fn an_old_copy_is_used_when_the_request_fails() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(PLAIN);
        fs::write(&file, png(64, 64)).unwrap();
        make_old(&file);
        let skins = skins(folder.path(), &no_network());

        let skin = skins.get("Steve", Some(ACCOUNT)).unwrap();

        assert_eq!(skin, Some(png(64, 64)));
        fs::remove_file(&file).unwrap();
        assert!(skins.get("Steve", Some(ACCOUNT)).is_err());
    }

    #[test]
    fn a_damaged_copy_counts_as_missing() {
        let too_large = [png(64, 64), vec![0; MAX_IMAGE as usize]].concat();
        for damaged in [b"half".to_vec(), too_large] {
            let folder = tempfile::tempdir().unwrap();
            fs::write(folder.path().join(PLAIN), damaged).unwrap();
            let mojang = Mojang::new(vec![profile(TEXTURE), texture(200, png(64, 64))]);

            let skin = skins(folder.path(), &mojang.url).get("Steve", Some(ACCOUNT));

            assert_eq!(skin.unwrap(), Some(png(64, 64)));
        }
    }

    #[test]
    fn a_url_of_another_host_is_refused() {
        for link in [
            "http://example.com/texture/0a1b2c",
            "http://textures.minecraft.net.example.com/texture/0a1b2c",
            "http://textures.minecraft.net@example.com/texture/0a1b2c",
            "http://textures.minecraft.net:81/texture/0a1b2c",
            "ftp://textures.minecraft.net/texture/0a1b2c",
            "http://textures.minecraft.net/texture/../0a1b2c",
            "http://textures.minecraft.net/texture/0a1b2c?a=b",
            "http://textures.minecraft.net/texture/",
        ] {
            let folder = tempfile::tempdir().unwrap();
            let mojang = Mojang::new(vec![profile(link)]);
            let skins = skins(folder.path(), &mojang.url);

            let error = skins.get("Steve", Some(ACCOUNT)).unwrap_err();

            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{link}");
            assert_eq!(mojang.requests(), [profile_path()], "{link}");
        }
    }

    #[test]
    fn an_image_that_is_not_a_skin_is_refused() {
        let too_large = [png(64, 64), vec![0; MAX_IMAGE as usize]].concat();
        let mut not_png = png(64, 64);
        not_png[1] = b'J';
        for image in [too_large, not_png, png(64, 48), png(128, 64), Vec::new()] {
            let folder = tempfile::tempdir().unwrap();
            let mojang = Mojang::new(vec![profile(TEXTURE), texture(200, image)]);
            let skins = skins(folder.path(), &mojang.url);

            assert!(skins.get("Steve", Some(ACCOUNT)).is_err());
            assert!(!folder.path().join(PLAIN).exists());
        }
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let folder = tempfile::tempdir().unwrap();
        let mojang = Mojang::new(vec![profile(TEXTURE), texture(302, Vec::new())]);
        let skins = skins(folder.path(), &mojang.url);

        assert!(skins.get("Steve", Some(ACCOUNT)).is_err());

        assert_eq!(
            mojang.requests(),
            [profile_path(), "/texture/0a1b2c".into()]
        );
    }

    #[test]
    fn too_many_requests_pause_the_next_ones() {
        let folder = tempfile::tempdir().unwrap();
        let mojang = Mojang::new(vec![answer(profile_path(), 429, "")]);
        let skins = skins(folder.path(), &mojang.url);
        let kept = folder.path().join("name-alex");
        fs::write(&kept, png(64, 64)).unwrap();
        make_old(&kept);

        let first = skins.get("Steve", Some(ACCOUNT)).unwrap_err();
        let second = skins.get("Nobody", None).unwrap_err();
        let old = skins.get("Alex", None).unwrap();

        assert_eq!(first.kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(second.kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(old, Some(png(64, 64)));
        assert_eq!(mojang.requests(), [profile_path()]);
    }

    #[test]
    fn finds_an_account_with_its_own_spelling() {
        let folder = tempfile::tempdir().unwrap();
        let json = format!(r#"{{"id":"{ACCOUNT}","name":"Steve"}}"#);
        let mojang = Mojang::new(vec![
            answer(lookup_path("steve"), 200, json),
            answer(lookup_path("Nobody"), 404, "{}"),
        ]);
        let skins = skins(folder.path(), &mojang.url);

        let account = skins.account("steve").unwrap();
        assert_eq!((&*account.uuid, &*account.name), (PLAIN, "Steve"));

        let error = skins.account("Nobody").unwrap_err();
        assert_eq!(error.to_string(), "code:noAccount");
        // Another error of Mojang, and a text that is not a name
        let error = skins.account("Alex").unwrap_err();
        assert_eq!(error.to_string(), "code:mojangBusy");
        let error = skins.account("../up").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(mojang.requests().len(), 3);
    }

    #[test]
    fn asks_for_an_account_again_right_after_a_failed_connection() {
        let folder = tempfile::tempdir().unwrap();
        let mut skins = skins(folder.path(), &no_network());
        for _ in 0..2 {
            let error = skins.account("Steve").unwrap_err();
            assert_eq!(error.to_string(), "code:noInternet");
        }
        let mojang = Mojang::new(vec![lookup("Steve")]);
        skins.hosts.names = mojang.url.clone();
        // A long list of skins still waits
        assert!(skins.get("Steve", None).is_err());
        assert_eq!(mojang.requests(), Vec::<String>::new());
        assert_eq!(skins.account("Steve").unwrap().uuid, PLAIN);
    }

    #[test]
    fn an_account_respects_the_limit_of_mojang() {
        let folder = tempfile::tempdir().unwrap();
        let mojang = Mojang::new(vec![answer(lookup_path("Steve"), 429, "")]);
        let skins = skins(folder.path(), &mojang.url);
        for _ in 0..2 {
            let error = skins.account("Steve").unwrap_err();
            assert_eq!(error.to_string(), "code:mojangBusy");
        }
        assert_eq!(mojang.requests().len(), 1);
    }

    #[test]
    fn invalid_names_and_uuids_make_no_request() {
        let folder = tempfile::tempdir().unwrap();
        let mojang = Mojang::new(Vec::new());
        let skins = skins(folder.path(), &mojang.url);

        for name in ["", "seventeen_letters", "../up", "a b", "a?b", "año"] {
            assert_eq!(skins.get(name, None).unwrap(), None, "{name}");
            assert_eq!(skins.get(name, Some(ACCOUNT)).unwrap(), None, "{name}");
        }
        let long = format!("{PLAIN}0");
        for uuid in ["", "069a79f4", "../../../etc", &long, &"g".repeat(32)] {
            assert_eq!(skins.get("Steve", Some(uuid)).unwrap(), None, "{uuid}");
        }

        assert_eq!(mojang.requests(), Vec::<String>::new());
        assert_eq!(names(folder.path()), Vec::<String>::new());
    }

    #[test]
    fn can_be_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Skins>();
    }

    /// The examples of RFC 4648.
    #[test]
    fn decodes_base64() {
        for (text, bytes) in [
            ("", &b""[..]),
            ("Zg==", b"f"),
            ("Zm8=", b"fo"),
            ("Zm9v", b"foo"),
            ("Zm9vYg==", b"foob"),
            ("Zm9vYmE=", b"fooba"),
            ("Zm9vYmFy", b"foobar"),
            ("+/8=", &[0xfb, 0xff]),
        ] {
            assert_eq!(decode_base64(text).as_deref(), Some(bytes), "{text}");
        }
        for text in ["Zg", "Zg=", "Z===", "Zm=v", "Zm 9", "Zm-_"] {
            assert_eq!(decode_base64(text), None, "{text}");
        }
    }
}
