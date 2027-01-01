//! The options of a server with Docker, in the Compose file of the user. The app changes only the
//! text of a value, because a file that is written again from its data loses its comments.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    io,
    ops::{Range, RangeInclusive},
    path::{Path, PathBuf},
    slice,
};

use serde::Serialize;
use sha2::{Digest, Sha256};
use yaml_rust2::{
    Yaml,
    parser::{Event, Parser},
    scanner::{Marker, TScalarStyle},
};

use crate::{compose, detect, download::hex, files, options};

/// What the app checks before it writes an option.
enum Kind {
    /// An amount such as `4G` or `4096M`.
    Memory,
    /// The game reads it, and knows only `true`.
    Switch,
    /// The image reads it, and knows more words.
    ImageSwitch,
    /// It has the same rules as that option of `server.properties`.
    Property(&'static str),
    Text,
}

// https://docker-minecraft-server.readthedocs.io/en/latest/variables/
/// The only options that leave the core, because others have passwords.
const OPTIONS: [(&str, Kind); 13] = [
    ("MEMORY", Kind::Memory),
    ("MAX_PLAYERS", Kind::Property("max-players")),
    ("DIFFICULTY", Kind::Property("difficulty")),
    ("MOTD", Kind::Property("motd")),
    ("VIEW_DISTANCE", Kind::Property("view-distance")),
    ("PVP", Kind::Switch),
    ("ENABLE_WHITELIST", Kind::ImageSwitch),
    ("ONLINE_MODE", Kind::Switch),
    ("SIMULATION_DISTANCE", Kind::Property("simulation-distance")),
    ("ENABLE_COMMAND_BLOCK", Kind::Switch),
    ("ALLOW_FLIGHT", Kind::Switch),
    ("JVM_OPTS", Kind::Text),
    ("USE_AIKAR_FLAGS", Kind::ImageSwitch),
];

const SKIP: &str = "SKIP_SERVER_PROPERTIES";
const OVERRIDE: &str = "OVERRIDE_SERVER_PROPERTIES";
const CUSTOM: &str = "CUSTOM_SERVER_PROPERTIES";

/// With them, the image takes options from places that the app does not know.
const LOADERS: [&str; 3] = [
    "LOAD_ENV_FROM_FILE",
    "LOAD_ENV_FROM_ARCHIVE",
    "LOAD_ENV_FROM_GENERIC_PACK",
];

/// The options that can decide another one, whatever that one says.
fn deciders(name: &str) -> &'static [&'static str] {
    match name {
        "MEMORY" => &["MAX_MEMORY", "INIT_MEMORY", "JVM_OPTS"],
        "ENABLE_WHITELIST" => &[SKIP, OVERRIDE, CUSTOM, "WHITELIST", "WHITELIST_FILE"],
        "TYPE" | "VERSION" | "JVM_OPTS" | "USE_AIKAR_FLAGS" => &[],
        // They end in `server.properties`. With the first two, the image does not write that file,
        // and it writes the custom ones after these.
        _ => &[SKIP, OVERRIDE, CUSTOM],
    }
}

/// Whether an option decides others with this value. Without a value, the app cannot see it.
fn decides(decider: &str, value: Option<&str>) -> bool {
    let Some(value) = value else { return true };
    match decider {
        "JVM_OPTS" => value.split_whitespace().any(sets_memory),
        "WHITELIST" | "WHITELIST_FILE" => !value.is_empty(),
        SKIP => is_on(value),
        OVERRIDE => !value.is_empty() && !is_on(value),
        // The amounts of memory, also without a text, because then the image leaves it to Java. And the
        // custom properties of another file, where the app does not look for their names.
        _ => true,
    }
}

fn sets_memory(java_option: &str) -> bool {
    let starts = ["-Xmx", "-Xms", "-XX:MaxHeapSize="];
    starts.iter().any(|start| java_option.starts_with(start))
}

/// Whether the custom properties have the one that an option writes. Each one has a line.
fn has_property(custom: &str, option: &str) -> bool {
    let property = match option {
        "ENABLE_WHITELIST" => "white-list".to_owned(),
        _ => option.to_lowercase().replace('_', "-"),
    };
    let mut names = custom.lines().filter_map(|line| line.split_once('='));
    names.any(|(name, _)| name.trim() == property)
}

/// The words that the image understands.
fn is_on(value: &str) -> bool {
    ["true", "yes", "on", "1"].contains(&&*value.to_lowercase())
}

/// Compose reads them after the other file, and without a request.
pub const OVERRIDES: [&str; 4] = [
    "compose.override.yml",
    "compose.override.yaml",
    "docker-compose.override.yml",
    "docker-compose.override.yaml",
];

/// A file from a stranger can name the same large file many times.
const MOST_FILES: usize = 20;

/// Why the app cannot change an option. The user can still do it in the text editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "camelCase")]
pub enum Obstacle {
    /// Its value comes from a variable of the user.
    Variable,
    /// Another file gives it to the container too, or the app cannot find out.
    Elsewhere,
    /// Its text has a form where a change could reach more than this option.
    Shape,
    /// This other option can decide, whatever the value says.
    Overruled(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComposeOption {
    /// Nothing if the option is not in the file, or if its value is not there.
    pub value: Option<String>,
    pub obstacle: Option<Obstacle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComposeOptions {
    /// It changes with any change of the file.
    pub stamp: String,
    /// The type of the server. The app only shows it, because a change can damage the world.
    pub kind: ComposeOption,
    /// The version of the game, which the app only shows too.
    pub version: ComposeOption,
    pub options: BTreeMap<&'static str, ComposeOption>,
}

/// The options of the file that Compose uses in the folder of a server.
pub fn read(server: &Path) -> io::Result<ComposeOptions> {
    let text = files::read_text(&file_of(server)?, compose::LARGEST)?;
    let file = ComposeFile::of(&text)?;
    let others = OtherFiles::of(server, &file);
    let has_room = file.has_room();
    let option = |name| file.option(&others, has_room, name);
    Ok(ComposeOptions {
        stamp: stamp_of(&text),
        kind: option("TYPE"),
        version: option("VERSION"),
        options: OPTIONS.map(|(name, _)| (name, option(name))).into(),
    })
}

/// Changes some options and keeps the rest of the file, byte by byte, with a copy of the file before
/// the change. The stamp says which text the user saw, so that nothing is lost if another program
/// has changed the file. The server must be closed.
pub fn write(server: &Path, stamp: &str, changes: &BTreeMap<String, String>) -> io::Result<()> {
    // A link must stay a link
    let path = file_of(server)?.canonicalize()?;
    let old = files::read_text(&path, compose::LARGEST)?;
    if stamp_of(&old) != stamp {
        return Err(io::Error::other("code:fileChanged"));
    }
    let file = ComposeFile::of(&old)?;
    let others = OtherFiles::of(server, &file);
    let has_room = file.has_room();
    let not_safe = || io::Error::other("code:notSafe");
    let mut wanted = Vec::new();
    for (name, value) in changes {
        let known = OPTIONS.iter().find(|(known, _)| known == name);
        let Some((name, _)) = known.filter(|_| is_valid(name, value)) else {
            let text = format!("\"{value}\" is not valid for {name}");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, text));
        };
        if file.option(&others, has_room, name).obstacle.is_some() {
            return Err(not_safe());
        }
        // Compose replaces `$NAME`, and the image changes `\n` for the end of a line
        let value = value.replace('\n', "\\n").replace('$', "$$");
        wanted.push((*name, value));
    }
    let new = file.change(&wanted).ok_or_else(not_safe)?;
    if new == old {
        return Ok(());
    }
    files::keep_old(&path, &old)?;
    files::replace(&path, new)
}

fn file_of(server: &Path) -> io::Result<PathBuf> {
    detect::compose_file(server).ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn stamp_of(text: &str) -> String {
    hex(&Sha256::digest(text))
}

fn kind(name: &str) -> Option<&'static Kind> {
    let mut options = OPTIONS.iter();
    options.find_map(|(known, kind)| (*known == name).then_some(kind))
}

fn is_valid(name: &str, value: &str) -> bool {
    const MEGABYTES: RangeInclusive<u64> = 512..=1 << 20;
    // For some programs they end a line, and others refuse the whole file
    if value.contains(['\u{2028}', '\u{2029}', '\u{feff}', '\u{fffe}', '\u{ffff}']) {
        return false;
    }
    match kind(name) {
        Some(Kind::Memory) => {
            let unit = |unit, size: u64| Some((value.strip_suffix(unit)?, size));
            let amount = unit('G', 1024).or_else(|| unit('M', 1));
            amount.is_some_and(|(number, size)| {
                let number = number.parse::<u32>().ok();
                // A number can have a sign
                value.starts_with(|first: char| first.is_ascii_digit())
                    && number.is_some_and(|number| MEGABYTES.contains(&(u64::from(number) * size)))
            })
        }
        Some(Kind::Switch | Kind::ImageSwitch) => matches!(value, "true" | "false"),
        Some(Kind::Property(property)) => options::is_valid(property, "", value),
        Some(Kind::Text) => value.len() <= 2000 && !value.contains(char::is_control),
        None => false,
    }
}

/// What the other files say about the options of the container.
#[derive(Default)]
struct OtherFiles {
    /// The options that they have, and whether each one decides others.
    options: BTreeSet<(&'static str, bool)>,
    /// They can have any option: the app cannot read one, or does not know which ones count.
    is_unknown: bool,
}

impl OtherFiles {
    fn of(folder: &Path, file: &ComposeFile) -> Self {
        let service = file
            .server()
            .map_or(&Yaml::BadValue, |(_, service)| service);
        let files = &service["env_file"];
        let files = files.as_vec().map_or(slice::from_ref(files), Vec::as_slice);
        let mut others = Self {
            // The other service or file can have options that decide the ones of this file. The parser
            // does not join the parts that a `<<` names.
            is_unknown: !service["extends"].is_badvalue()
                || !service["<<"].is_badvalue()
                || !file.documents[0]["include"].is_badvalue()
                || LOADERS.iter().any(|name| file.has(name))
                || files.len() > MOST_FILES,
            ..Self::default()
        };
        // Compose can use other files instead of this one
        let is_other = |line: &str| words(line).any(|(word, _)| word == "COMPOSE_FILE");
        others.look(&folder.join(".env"), is_other, false);
        for file in files.iter().take(MOST_FILES) {
            if let Some(path) = file.as_str().or_else(|| file["path"].as_str()) {
                // Compose reads `~` as the folder of the user
                if compose::is_remote(path) || path.starts_with('~') || path.contains('$') {
                    others.is_unknown = true;
                } else {
                    others.look(&folder.join(path), |_| false, true);
                }
            }
        }
        let is_unclear = |line: &str| {
            let is_link = |word| ["env_file", "extends", "include"].contains(&word);
            line.contains("!override")
                || line.contains("!reset")
                || words(line).any(|(word, _)| is_link(word))
        };
        for name in OVERRIDES {
            others.look(&folder.join(name), is_unclear, true);
        }
        others
    }

    /// Looks for the options in a file, out of the comments. A line that only looks like it has one
    /// is enough to leave that option to the user.
    fn look(&mut self, file: &Path, is_unclear: impl Fn(&str) -> bool, has_options: bool) {
        let bytes = match files::read(file, compose::LARGEST) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(_) => return self.is_unknown = true,
        };
        let text = String::from_utf8_lossy(&bytes);
        let lines = text
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'));
        let (mut has_java, mut has_memory) = (false, false);
        for line in lines {
            self.is_unknown |= is_unclear(line);
            // Nothing else that this file says would matter
            if self.is_unknown {
                return;
            }
            if !has_options {
                continue;
            }
            for (word, rest) in words(line) {
                has_java |= word == "JVM_OPTS";
                has_memory |= ["Xmx", "Xms", "MaxHeapSize"]
                    .iter()
                    .any(|start| word.starts_with(start));
                self.is_unknown |= LOADERS.contains(&word);
                if let Some(name) = watched(word) {
                    let value = value_in(rest);
                    self.options.insert((name, decides(name, value.as_deref())));
                }
            }
        }
        // The options for Java can go on in the next lines
        if has_java && has_memory {
            self.options.insert(("JVM_OPTS", true));
        }
    }

    fn have(&self, name: &str) -> bool {
        self.options.iter().any(|(other, _)| *other == name)
    }
}

/// The names in a line, and what goes after each one.
fn words(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let is_part = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    let mut start = 0;
    line.split_inclusive(move |letter| !is_part(letter))
        .map(move |piece| {
            let word = piece.trim_end_matches(|letter| !is_part(letter));
            let rest = &line[start + word.len()..];
            start += piece.len();
            (word, rest)
        })
}

/// The names that matter in another file.
fn watched(word: &str) -> Option<&'static str> {
    let shown = OPTIONS.iter().map(|(name, _)| *name);
    let own = shown.chain(["TYPE", "VERSION"]);
    let mut all = own.flat_map(|name| deciders(name).iter().copied().chain([name]));
    all.find(|name| *name == word)
}

/// The value after a name, such as in `NAME="value" # note`, or nothing if the app cannot see it.
fn value_in(rest: &str) -> Option<String> {
    // Only the start matters, and a line can be the whole file
    let rest: String = rest.chars().take(200).collect();
    let is_quote = |letter| letter == '"' || letter == '\'';
    let value = rest.trim_start_matches(|letter| letter == ' ' || is_quote(letter));
    let value = match value.strip_prefix('=') {
        Some(value) => value,
        // The value is in the next lines, or on the computer
        None => value
            .strip_prefix(':')
            .filter(|value| !value.trim().is_empty())?,
    };
    let value = value.trim().trim_start_matches(is_quote);
    let value = value.split(is_quote).next()?;
    let value = value.split(" #").next()?.trim();
    (!value.contains('$')).then(|| value.to_owned())
}

/// The value as the interface shows it.
fn shown(name: &str, value: String) -> String {
    match kind(name) {
        Some(Kind::Switch) => (value.to_lowercase() == "true").to_string(),
        Some(Kind::ImageSwitch) => is_on(&value).to_string(),
        Some(Kind::Property("motd")) => value.replace("\\n", "\n"),
        // The image also takes capital letters
        Some(Kind::Property("difficulty")) => value.to_lowercase(),
        _ => value,
    }
}

enum Found {
    Nothing,
    Value(String),
    Variable,
    /// It is a name for another part of the file, or it is not a text.
    Unreadable,
    /// All the options are in another part of the file.
    Hidden,
}

/// What is around the options, if a change there cannot reach another part of the file.
struct Around<'a> {
    /// The name of the service.
    title: &'a Node,
    server: &'a Node,
    /// With its name.
    environment: Option<(&'a Node, &'a Node)>,
}

/// The place for new options.
struct Room {
    at: usize,
    /// The start of a new environment, if there is none.
    title: String,
    /// What goes before each option.
    start: String,
    is_list: bool,
}

/// A Compose file, which the app reads once for all its options.
struct ComposeFile<'a> {
    source: Source<'a>,
    documents: Vec<Yaml>,
    /// The places of the same data. A file with several documents has none.
    root: Option<Node>,
}

impl<'a> ComposeFile<'a> {
    /// Fails without one server, and only one.
    fn of(text: &'a str) -> io::Result<Self> {
        // The error of the parser would be in English, and the page of the server already shows it
        let documents = compose::load(text).map_err(|_| io::Error::other("code:brokenFile"))?;
        let file = Self {
            source: Source::new(text),
            documents,
            root: parse(text),
        };
        let is_server = |(_, service): &(&Yaml, &Yaml)| compose::is_server(service);
        match file.services().filter(is_server).count() {
            0 => Err(io::ErrorKind::NotFound.into()),
            1 => Ok(file),
            _ => Err(io::Error::other("code:twoServers")),
        }
    }

    fn services(&self) -> impl Iterator<Item = (&Yaml, &Yaml)> {
        let services = self.documents.first().map(|doc| &doc["services"]);
        services.and_then(Yaml::as_hash).into_iter().flatten()
    }

    /// The name and the data of the service with the image.
    fn server(&self) -> Option<(&Yaml, &Yaml)> {
        self.services()
            .find(|(_, service)| compose::is_server(service))
    }

    /// What the file says about an option, and whether the app can change it.
    fn option(&self, others: &OtherFiles, has_room: bool, name: &str) -> ComposeOption {
        let found = self.find(name);
        let decider = deciders(name).iter().find(|decider| {
            let here = match self.find(decider) {
                Found::Nothing | Found::Hidden => false,
                Found::Value(custom) if **decider == CUSTOM => has_property(&custom, name),
                Found::Value(value) => decides(decider, Some(&value)),
                Found::Variable | Found::Unreadable => decides(decider, None),
            };
            here || others.options.contains(&(**decider, true))
        });
        let obstacle = match (&found, decider) {
            _ if others.is_unknown => Some(Obstacle::Elsewhere),
            (_, Some(decider)) => Some(Obstacle::Overruled(decider)),
            _ if others.have(name) => Some(Obstacle::Elsewhere),
            (Found::Variable, _) => Some(Obstacle::Variable),
            (Found::Nothing, _) if has_room => None,
            (Found::Value(_), _) if self.replace(name, "x").is_some() => None,
            _ => Some(Obstacle::Shape),
        };
        ComposeOption {
            value: match found {
                // The one of the other file can count instead
                Found::Value(value) if obstacle != Some(Obstacle::Elsewhere) => {
                    Some(shown(name, value))
                }
                _ => None,
            },
            obstacle,
        }
    }

    fn has(&self, name: &str) -> bool {
        !matches!(self.find(name), Found::Nothing | Found::Hidden)
    }

    fn find(&self, name: &str) -> Found {
        let server = self.root.as_ref().and_then(server_in);
        let Some(environment) = server.and_then(|(_, server)| server.get("environment")) else {
            return Found::Nothing;
        };
        let value = match &environment.content {
            Content::Alias => return Found::Hidden,
            Content::Text(..) => return Found::Nothing,
            Content::Map(_) => match environment.get(name) {
                None => return Found::Nothing,
                Some(value) if value.is_null() => return Found::Variable,
                Some(value) => match &value.content {
                    Content::Text(text, TScalarStyle::Plain) => compose::as_compose_passes_it(text),
                    Content::Text(text, _) => text.clone(),
                    _ => return Found::Unreadable,
                },
            },
            Content::List(items) => {
                let mut texts = items.iter().rev().filter_map(Node::text);
                match texts.find(|item| name_in(item) == name) {
                    None => return Found::Nothing,
                    // Without a value, Compose takes the one of this computer
                    Some(item) if item == name => return Found::Variable,
                    Some(item) => item[name.len() + 1..].to_owned(),
                }
            }
        };
        without_variables(&value).map_or(Found::Variable, Found::Value)
    }

    fn around(&self) -> Option<Around<'_>> {
        let root = self.root.as_ref()?;
        let services = root.get("services")?;
        let (title, server) = server_in(root)?;
        let parents = [root, services, server];
        let is_simple = parents.into_iter().all(|node| self.source.is_simple(node));
        (is_simple && !self.has_heirs()).then(|| Around {
            title,
            server,
            environment: server.pair("environment"),
        })
    }

    /// Whether another service takes its options from this one.
    fn has_heirs(&self) -> bool {
        let Some((name, _)) = self.server() else {
            return true;
        };
        self.services().any(|(_, service)| {
            let parent = &service["extends"];
            parent == name || parent["service"] == *name
        })
    }

    /// The place of the value of an option, and its new text.
    fn replace(&self, name: &str, value: &str) -> Option<(Range<usize>, String)> {
        let (_, environment) = self.around()?.environment?;
        if !self.source.is_simple(environment) || environment.pair("<<").is_some() {
            return None;
        }
        let (old, new) = match &environment.content {
            Content::List(items) => {
                let is_same = |item: &&Node| item.text().is_some_and(|text| name_in(text) == name);
                let mut same = items.iter().filter(is_same);
                let old = same.next()?;
                // Only the last one counts, and the user can think that it is the other
                if same.next().is_some() {
                    return None;
                }
                (old, format!("{name}={value}"))
            }
            _ => (environment.get(name)?, value.to_owned()),
        };
        let Content::Text(_, style) = &old.content else {
            return None;
        };
        Some((self.source.place(old)?, quote(&new, *style)))
    }

    /// Where a new option goes: after the last one, or in a new environment after the image.
    fn room(&self) -> Option<Room> {
        let source = &self.source;
        let Around {
            title,
            server,
            environment,
        } = self.around()?;
        // What goes before the first option. The file says how many spaces it uses.
        let inside = |entry: &Node| {
            let margin = source.margin(entry)?;
            let step = margin.len().checked_sub(source.margin(title)?.len())?;
            let end = source.line_end(entry)?;
            Some(format!("{end}{margin}{}", " ".repeat(step)))
        };
        let Some((key, environment)) = environment else {
            // The new environment would hide the one of another part of the file
            if server.pair("<<").is_some() {
                return None;
            }
            let (image, image_name) = server.pair("image")?;
            source.place(image_name)?;
            let (end, margin) = (source.line_end(image)?, source.margin(image)?);
            return Some(Room {
                at: source.end_of(image)?,
                title: format!("{end}{margin}environment:"),
                start: inside(image)?,
                is_list: false,
            });
        };
        if environment.is_null() && !environment.is_special {
            let line = &source.lines[source.line_of(key)];
            let rest = &source.text[source.place(key)?.end..line.end];
            let rest = rest.trim_start().strip_prefix(':')?.trim_start();
            // A `~` also says that it is empty
            return (rest.is_empty() || rest.starts_with('#')).then_some(Room {
                at: line.end,
                title: String::new(),
                start: inside(key)?,
                is_list: false,
            });
        }
        if !source.is_simple(environment) || environment.pair("<<").is_some() {
            return None;
        }
        let (last, is_list) = match &environment.content {
            Content::Map(items) => (items.iter().nth_back(1)?, false),
            Content::List(items) => (items.last()?, true),
            _ => return None,
        };
        let line = source.line_of(last);
        if source.line(line)?.contains('\t') {
            return None;
        }
        let at = source.end_of(last)?;
        // Without an end, the last line of a long text would get one. Compose sees it as a change of
        // that text, and the parser of the app does not.
        let is_long = at > source.lines[line].end;
        if is_long && at == source.text.len() {
            return None;
        }
        Some(Room {
            at,
            title: String::new(),
            start: format!("{}{}", source.line_end(last)?, source.margin(last)?),
            is_list,
        })
    }

    /// Whether the app can add an option. Every new one goes to the same place, so one is enough.
    fn has_room(&self) -> bool {
        let mut names = OPTIONS.iter().map(|(name, _)| *name);
        let new = names.find(|name| matches!(self.find(name), Found::Nothing));
        new.is_none_or(|name| self.change(&[(name, "x".to_owned())]).is_some())
    }

    /// Changes or adds some options, and keeps the rest of the text byte by byte. It gives nothing if
    /// the app cannot be sure about the result.
    fn change(&self, changes: &[(&str, String)]) -> Option<String> {
        let is_new = |name: &str| matches!(self.find(name), Found::Nothing);
        let (added, changed): (Vec<_>, Vec<_>) = changes.iter().partition(|(name, _)| is_new(name));
        let changed = changed
            .iter()
            .map(|(name, value)| self.replace(name, value));
        let mut edits: Vec<_> = changed.collect::<Option<_>>()?;
        if !added.is_empty() {
            let room = self.room()?;
            let mut new = room.title;
            for (name, value) in added {
                new += &room.start;
                new += &if room.is_list {
                    quote(&format!("{name}={value}"), TScalarStyle::Plain)
                } else {
                    format!("{name}: {}", quote(value, TScalarStyle::Plain))
                };
            }
            edits.push((room.at..room.at, new));
        }
        // From the end, so that the other places do not move
        edits.sort_by_key(|(place, _)| Reverse(place.start));
        let mut text = self.source.text.to_owned();
        for (place, new) in edits {
            text.replace_range(place, &new);
        }
        let is_right = ComposeFile::of(&text).is_ok_and(|new| {
            let has = |(name, value): &(&str, String)| {
                matches!(new.find(name), Found::Value(found) if Some(&found) == without_variables(value).as_ref())
            };
            changes.iter().all(has) && self.is_same_except(&new, changes)
        });
        is_right.then_some(text)
    }

    /// Whether two texts are the same file for Compose, except for some options with a new value. The
    /// app finds the place of a value by itself, and this proves that it was the right one.
    fn is_same_except(&self, new: &ComposeFile, changes: &[(&str, String)]) -> bool {
        let (Some((old_rest, mut environment)), Some((new_rest, new_environment))) =
            (self.without_environment(), new.without_environment())
        else {
            return false;
        };
        for (name, value) in changes {
            let item = Yaml::String(format!("{name}={value}"));
            let (key, value) = (Yaml::String((*name).into()), Yaml::String(value.clone()));
            match &mut environment {
                Yaml::Hash(map) => match map.get_mut(&key) {
                    Some(old) => *old = value,
                    None => drop(map.insert(key, value)),
                },
                Yaml::Array(items) => {
                    let is_same =
                        |item: &&mut Yaml| item.as_str().is_some_and(|text| name_in(text) == *name);
                    match items.iter_mut().find(is_same) {
                        Some(old) => *old = item,
                        None => items.push(item),
                    }
                }
                _ => environment = Yaml::Hash([(key, value)].into_iter().collect()),
            }
        }
        old_rest == new_rest && environment == new_environment
    }

    /// The rest of the file, and the environment of the server.
    fn without_environment(&self) -> Option<(Vec<Yaml>, Yaml)> {
        let mut documents = self.documents.clone();
        let key = |name: &str| Yaml::String(name.into());
        let root = documents.first_mut()?.as_mut_hash()?;
        let services = root.get_mut(&key("services"))?.as_mut_hash()?;
        let mut servers = services.iter_mut().map(|(_, service)| service);
        let server = servers.find(|service| compose::is_server(service))?;
        let environment = server.as_mut_hash()?.remove(&key("environment"));
        Some((documents, environment.unwrap_or(Yaml::Null)))
    }
}

/// The name in an option of a list, such as `NAME=value`.
fn name_in(item: &str) -> &str {
    item.split_once('=').map_or(item, |(name, _)| name)
}

/// The text that Compose gives to the container, or nothing if it has a variable. A `$` that is not
/// before a name is a normal letter.
fn without_variables(text: &str) -> Option<String> {
    let mut result = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '$' {
            match letters.peek() {
                Some('$') => drop(letters.next()),
                Some('{' | '_' | 'a'..='z' | 'A'..='Z') => return None,
                _ => {}
            }
        }
        result.push(letter);
    }
    Some(result)
}

/// A value of the file, with the place where its text starts.
struct Node {
    mark: Marker,
    /// It has a name for other parts of the file, or a type. A change could do more than it says.
    is_special: bool,
    content: Content,
}

enum Content {
    Text(String, TScalarStyle),
    /// Each name, and its value after it.
    Map(Vec<Node>),
    List(Vec<Node>),
    /// The value of another part of the file.
    Alias,
}

impl Node {
    fn pairs(&self) -> impl Iterator<Item = (&Self, &Self)> {
        let items = match &self.content {
            Content::Map(items) => items.as_slice(),
            _ => &[],
        };
        items.as_chunks().0.iter().map(|[key, value]| (key, value))
    }

    fn pair(&self, name: &str) -> Option<(&Self, &Self)> {
        self.pairs().find(|(key, _)| key.text() == Some(name))
    }

    fn get(&self, name: &str) -> Option<&Self> {
        self.pair(name).map(|(_, value)| value)
    }

    fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Text(text, _) => Some(text),
            _ => None,
        }
    }

    fn is_null(&self) -> bool {
        const NULL: [&str; 5] = ["~", "null", "Null", "NULL", ""];
        matches!(&self.content, Content::Text(text, TScalarStyle::Plain) if NULL.contains(&&**text))
    }
}

/// Reads the places of a file with one document. `compose::load` has checked its size before.
fn parse(text: &str) -> Option<Node> {
    let mut parser = Parser::new_from_str(text);
    let mut documents = Vec::new();
    // The lists and maps that have not ended
    let mut open: Vec<Node> = Vec::new();
    loop {
        let (event, mark) = parser.next_token().ok()?;
        let new = |content, name, has_type| Node {
            mark,
            is_special: name > 0 || has_type,
            content,
        };
        let node = match event {
            Event::StreamEnd => break,
            Event::SequenceStart(name, tag) => {
                open.push(new(Content::List(Vec::new()), name, tag.is_some()));
                continue;
            }
            Event::MappingStart(name, tag) => {
                open.push(new(Content::Map(Vec::new()), name, tag.is_some()));
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => open.pop()?,
            Event::Scalar(text, style, name, tag) => {
                new(Content::Text(text, style), name, tag.is_some())
            }
            Event::Alias(_) => new(Content::Alias, 0, false),
            _ => continue,
        };
        match open.last_mut().map(|parent| &mut parent.content) {
            Some(Content::Map(items) | Content::List(items)) => items.push(node),
            _ => documents.push(node),
        }
    }
    let document = documents.pop();
    document.filter(|_| documents.is_empty())
}

/// The name and the data of the service with the image.
fn server_in(root: &Node) -> Option<(&Node, &Node)> {
    let has_image = |service: &Node| {
        let image = service.get("image").and_then(Node::text);
        image.is_some_and(compose::is_server_image)
    };
    let mut services = root.get("services")?.pairs();
    services.find(|(_, service)| has_image(service))
}

/// The text of the file, and its lines without their ends.
struct Source<'a> {
    text: &'a str,
    lines: Vec<Range<usize>>,
}

impl<'a> Source<'a> {
    fn new(text: &'a str) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        // The parser counts the lines in the same way
        while let Some(length) = text[start..].find(['\r', '\n']) {
            let end = start + length;
            lines.push(start..end);
            let is_both = text[end..].starts_with("\r\n");
            start = end + 1 + usize::from(is_both);
        }
        lines.push(start..text.len());
        Self { text, lines }
    }

    fn line_of(&self, node: &Node) -> usize {
        node.mark.line().saturating_sub(1)
    }

    fn line(&self, number: usize) -> Option<&'a str> {
        Some(&self.text[self.lines.get(number)?.clone()])
    }

    /// Where the text of a value starts in its line. The parser counts letters and not bytes.
    fn column(&self, node: &Node) -> Option<usize> {
        let line = self.line(self.line_of(node))?;
        let mut places = line.char_indices().map(|(place, _)| place);
        places.nth(node.mark.col())
    }

    /// The place of a text that is whole in one line, with its quotes.
    fn place(&self, node: &Node) -> Option<Range<usize>> {
        let Content::Text(value, style) = &node.content else {
            return None;
        };
        let number = self.line_of(node);
        let line = self.line(number)?;
        // Each program counts a tab in its own way
        if node.is_special || line.contains('\t') {
            return None;
        }
        let column = self.column(node)?;
        let rest = &line[column..];
        let length = match style {
            TScalarStyle::Plain => rest.starts_with(value.as_str()).then_some(value.len())?,
            TScalarStyle::SingleQuoted => length_in_quotes(rest, '\'')?,
            TScalarStyle::DoubleQuoted => length_in_quotes(rest, '"')?,
            TScalarStyle::Literal | TScalarStyle::Folded => return None,
        };
        let start = self.lines[number].start + column;
        Some(start..start + length)
    }

    /// Whether the app can change what is inside: with a line for each value, and for no other part
    /// of the file.
    fn is_simple(&self, node: &Node) -> bool {
        let start = self.column(node).zip(self.line(self.line_of(node)));
        !node.is_special
            && matches!(node.content, Content::Map(_) | Content::List(_))
            && start.is_some_and(|(column, line)| !line[column..].starts_with(['{', '[']))
    }

    /// The spaces before a value, and its `-` in a list.
    fn margin(&self, node: &Node) -> Option<&'a str> {
        let line = self.line(self.line_of(node))?;
        let margin = &line[..self.column(node)?];
        let is_dash = margin.trim_start_matches(' ').trim_end_matches(' ') == "-";
        (margin.trim().is_empty() || is_dash).then_some(margin)
    }

    /// The end of the lines of an entry: its own one, and the ones after it with more spaces.
    fn end_of(&self, entry: &Node) -> Option<usize> {
        let depth = |line: &str| line.len() - line.trim_start_matches(' ').len();
        let first = self.line_of(entry);
        let own = depth(self.line(first)?);
        let mut end = self.lines[first].end;
        for place in &self.lines[first + 1..] {
            let line = &self.text[place.clone()];
            if line.trim().is_empty() {
                continue;
            }
            if depth(line) <= own {
                break;
            }
            end = place.end;
        }
        Some(end)
    }

    /// The end of the line before the one of an entry. The last line of a file can be without it.
    fn line_end(&self, entry: &Node) -> Option<&'a str> {
        let number = self.line_of(entry);
        let before = self.lines.get(number.checked_sub(1)?)?;
        Some(&self.text[before.end..self.lines[number].start])
    }
}

/// The length of a text at the start of a line, with its quotes.
fn length_in_quotes(line: &str, quote: char) -> Option<usize> {
    let mut letters = line.char_indices().skip(1).peekable();
    while let Some((place, letter)) = letters.next() {
        if letter == '\\' && quote == '"' {
            letters.next();
        } else if letter == quote {
            // Two of these are one letter of the text
            let is_letter = quote == '\'' && letters.next_if(|(_, next)| *next == quote).is_some();
            if !is_letter {
                return Some(place + 1);
            }
        }
    }
    None
}

/// Writes a text with the quotes that it had, or with the ones that it needs.
fn quote(text: &str, style: TScalarStyle) -> String {
    match style {
        TScalarStyle::SingleQuoted => format!("'{}'", text.replace('\'', "''")),
        TScalarStyle::Plain if is_plain(text) => text.to_owned(),
        _ => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
    }
}

/// Whether every program reads the same text without quotes. It can say no without need.
fn is_plain(text: &str) -> bool {
    /// Old programs read them as a switch, and the last one says that there is nothing.
    const WORDS: [&str; 7] = ["yes", "no", "on", "off", "y", "n", "null"];
    let is_amount = text.strip_suffix(['G', 'M']).is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())
    });
    let is_word = text.starts_with(|first: char| first.is_ascii_alphabetic());
    let is_simple = |letter: char| letter.is_ascii_alphanumeric() || " _-./=".contains(letter);
    (is_amount || is_word)
        && text.chars().all(is_simple)
        && !text.ends_with(' ')
        && !WORDS.contains(&&*text.to_lowercase())
        && matches!(Yaml::from_str(text), Yaml::String(_))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const FILE: &str = "compose.yaml";
    const OLD: &str = "compose.yaml.old";

    fn folder(text: &str) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(FILE), text).unwrap();
        folder
    }

    fn text_of(folder: &tempfile::TempDir, file: &str) -> String {
        fs::read_to_string(folder.path().join(file)).unwrap()
    }

    fn write_all(folder: &Path, changes: &[(&str, &str)]) -> io::Result<()> {
        let owned = changes.iter();
        let changes = owned.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        write(folder, &read(folder)?.stamp, &changes.collect())
    }

    /// The text of the file after some changes. It also checks the copy of the text before.
    fn change(text: &str, changes: &[(&str, &str)]) -> String {
        let folder = folder(text);
        write_all(folder.path(), changes).unwrap();
        assert_eq!(text_of(&folder, OLD), text);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
        for (name, value) in changes {
            assert_eq!(option(&folder, name), (Some((*value).to_owned()), None));
        }
        text_of(&folder, FILE)
    }

    fn option(folder: &tempfile::TempDir, name: &str) -> (Option<String>, Option<Obstacle>) {
        let option = read(folder.path()).unwrap().options.remove(name).unwrap();
        (option.value, option.obstacle)
    }

    /// The app does not change this option, and the file stays as it is.
    fn refuse(folder: &tempfile::TempDir, name: &str, obstacle: Obstacle) {
        let text = text_of(folder, FILE);
        let count = fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(option(folder, name).1, Some(obstacle), "{name} in {text}");
        let value = match name {
            "MEMORY" => "4G",
            "MAX_PLAYERS" => "5",
            _ => "true",
        };
        let changes = [(name, value), ("ALLOW_FLIGHT", "true")];
        let error = write_all(folder.path(), &changes).unwrap_err();
        assert_eq!(error.to_string(), "code:notSafe", "{name} in {text}");
        assert_eq!(text_of(folder, FILE), text);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), count);
    }

    /// A file with this environment, whose lines have six spaces.
    fn with(environment: &str) -> String {
        format!(
            "services:\n  mc:\n    image: itzg/minecraft-server\n    environment:\n{environment}    ports:\n      - 25565:25565\n"
        )
    }

    #[test]
    fn changes_only_the_text_of_the_value() {
        let before = "# My server: ñ\r\nx-note: |\r\n  España # not a comment\r\nservices:\r\n  mc:\r\n    image: itzg/minecraft-server # the image\r\n    environment:\r\n      EULA: \"TRUE\"\r\n      MOTD: 'It''s: \"a\" #1'   # shown in the list\r\n\r\n      # Half of the computer\r\n      MEMORY:   4G # more is worse\r\n      MAX_PLAYERS: 20\r\n      \"PVP\": \"true\"\r\n    volumes: [ './data:/data' ]\r\n# the end";
        let after = change(
            before,
            &[
                ("MOTD", "It's: \"b\" #2"),
                ("MEMORY", "6G"),
                ("MAX_PLAYERS", "30"),
                ("PVP", "false"),
            ],
        );
        let expected = before
            .replace("'It''s: \"a\" #1'", "'It''s: \"b\" #2'")
            .replace("4G", "6G")
            .replace("20", "\"30\"")
            .replace("\"true\"", "\"false\"");
        assert_eq!(after, expected);
    }

    #[test]
    fn changes_only_the_text_of_the_value_in_a_list() {
        let before = "services:\n    mc:\n        environment:\n        - EULA=TRUE\n        -   MEMORY=4G   # more is worse\n        - \"MOTD=Hi: \\\"you\\\" #1\" # shown\n        - 'PVP=true'\n        # - PVP=maybe\n        - JVM_OPTS=-Da=b -Dc=d\n        image: itzg/minecraft-server:java21\n";
        let after = change(
            before,
            &[
                ("MEMORY", "2048M"),
                ("MOTD", "Bye"),
                ("PVP", "false"),
                ("JVM_OPTS", "-Da=c -Dc=d"),
            ],
        );
        let expected = before
            .replace("4G", "2048M")
            .replace("Hi: \\\"you\\\" #1", "Bye")
            .replace("PVP=true", "PVP=false")
            .replace("-Da=b", "-Da=c");
        assert_eq!(after, expected);
    }

    #[test]
    fn adds_a_missing_option_after_the_last_one() {
        let map = with("      EULA: \"TRUE\" # yes\n      # MEMORY: 2G\n\n");
        assert_eq!(
            change(&map, &[("MEMORY", "4G"), ("PVP", "false")]),
            map.replace("# yes\n", "# yes\n      MEMORY: 4G\n      PVP: \"false\"\n")
        );
        let list = with("    -   EULA=TRUE\n").replace('\n', "\r\n");
        assert_eq!(
            change(&list, &[("MOTD", "Hi: you"), ("PVP", "false")]),
            list.replace(
                "EULA=TRUE\r\n",
                "EULA=TRUE\r\n    -   \"MOTD=Hi: you\"\r\n    -   PVP=false\r\n"
            )
        );
        // The last value has several lines, and one of them looks like a comment
        let long = with("      WHITELIST: |\n        ana\n\n        # zoe\n\n");
        assert_eq!(
            change(&long, &[("MEMORY", "4G")]),
            long.replace("# zoe\n", "# zoe\n      MEMORY: 4G\n")
        );
    }

    #[test]
    fn the_end_of_the_file_stays_as_it_is() {
        let start = "services:\n  mc:\n    image: itzg/minecraft-server\n    environment:\n";
        for end in ["", "\n", "\n\n", "\n# end", " # note", "\n---\n"] {
            // A second document is another file for Compose
            if end.contains("---") {
                refuse(
                    &folder(&format!("{start}      A: b{end}a: b")),
                    "MEMORY",
                    Obstacle::Shape,
                );
                continue;
            }
            let text = format!("{start}      A: b{end}");
            let note = if end.starts_with(' ') { end } else { "" };
            let rest = &end[note.len()..];
            assert_eq!(
                change(&text, &[("MEMORY", "4G")]),
                format!("{start}      A: b{note}\n      MEMORY: 4G{rest}")
            );
        }
    }

    #[test]
    fn creates_the_environment_that_is_missing() {
        let none = "services:\r\n    mc:\r\n        image: itzg/minecraft-server # it\r\n        tty: true\r\n";
        assert_eq!(
            change(none, &[("MEMORY", "4G"), ("MAX_PLAYERS", "5")]),
            none.replace(
                "# it\r\n",
                "# it\r\n        environment:\r\n            MAX_PLAYERS: \"5\"\r\n            MEMORY: 4G\r\n"
            )
        );
        let end = "services:\n  mc:\n    image: itzg/minecraft-server";
        assert_eq!(
            change(end, &[("MEMORY", "4G")]),
            format!("{end}\n    environment:\n      MEMORY: 4G")
        );
        let empty = with("      # MEMORY: 2G\n");
        assert_eq!(
            change(&empty, &[("MEMORY", "4G")]),
            empty.replace("environment:\n", "environment:\n      MEMORY: 4G\n")
        );
    }

    #[test]
    fn a_hard_text_arrives_as_it_is() {
        let texts = [
            "yes",
            "No",
            "on",
            "OFF",
            "true",
            "null",
            "~",
            "y",
            "nan",
            "Null",
            "NULL",
            "12",
            "1e3",
            "0x10",
            "1_000",
            "12:30:45",
            "2026-12-31",
            "",
            " ",
            "  both  ",
            "a # b",
            "# a",
            "a: b",
            "a:",
            ": a",
            "- a",
            "? a",
            "[a, b]",
            "{a: b}",
            "*a",
            "&a b",
            "!a",
            "|",
            "> a",
            "%a",
            "@a",
            "`a`",
            "'a'",
            "\"a\"",
            "it's \"a\" \\ b\\",
            "\\u0041 \\x",
            "<<",
            "=",
            "---",
            "...",
            "Año ñandú, ¡olé!",
            "\u{a7}6\u{a7}lGold \u{1f600}\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "\u{a0}a\u{a0}",
            "$HOME ${HOME} $$ 5$ $5",
            "plain words, a=b",
        ];
        let styles = [
            with("      JVM_OPTS: plain\n"),
            with("      JVM_OPTS: \"double\" # note\n"),
            with("      JVM_OPTS: 'single' # note\n"),
            with("      A: b\n"),
            with("      - JVM_OPTS=plain # note\n"),
            with("      - \"JVM_OPTS=double\"\n"),
            with("      - 'JVM_OPTS=single'\n"),
            with("      - A=b\n"),
        ];
        for style in &styles {
            for text in texts {
                let changes = [("JVM_OPTS", text.replace('$', "$$"))];
                let after = ComposeFile::of(style).unwrap().change(&changes).unwrap();
                match ComposeFile::of(&after).unwrap().find("JVM_OPTS") {
                    Found::Value(value) => assert_eq!(value, text, "{after}"),
                    _ => panic!("{after}"),
                }
                let is_new = !style.contains("JVM_OPTS");
                let lines = style.lines().count() + usize::from(is_new);
                assert_eq!(after.lines().count(), lines, "{after}");
            }
            let after = change(style, &[("JVM_OPTS", "5$ $HOME ${HOME} $$")]);
            assert!(after.contains("5$$ $$HOME $${HOME} $$$$"), "{after}");
        }
    }

    #[test]
    fn a_text_without_need_has_no_quotes() {
        let plain = with("      JVM_OPTS: a\n");
        for text in ["easy", "4G", "4096M", "Hello big world", "a-b_c/d.e"] {
            let after = change(&plain, &[("JVM_OPTS", text)]);
            assert_eq!(
                after,
                plain.replace("JVM_OPTS: a", &format!("JVM_OPTS: {text}"))
            );
        }
        for text in ["yes", "20", "a: b", "a "] {
            let after = change(&plain, &[("JVM_OPTS", text)]);
            assert!(
                after.contains(&format!("JVM_OPTS: \"{text}\"\n")),
                "{after}"
            );
        }
    }

    #[test]
    fn the_message_can_have_two_lines() {
        // The image changes these two letters for the end of a line
        let before = with("      MOTD: \"One\\\\nTwo\"\n");
        let motd = |text: &str| option(&folder(text), "MOTD").0.unwrap();
        assert_eq!(motd(&before), "One\nTwo");
        assert_eq!(motd(&with("      MOTD: \"One\\nTwo\"\n")), "One\nTwo");
        let after = change(&before, &[("MOTD", "\u{a7}aOne\n Three")]);
        assert_eq!(
            after,
            before.replace("One\\\\nTwo", "\u{a7}aOne\\\\n Three")
        );
    }

    #[test]
    fn refuses_only_the_option_that_it_cannot_change() {
        for (environment, name, obstacle) in [
            ("      MEMORY: ${MEMORY}\n", "MEMORY", Obstacle::Variable),
            (
                "      MEMORY: \"${MEMORY:-4G}\"\n",
                "MEMORY",
                Obstacle::Variable,
            ),
            ("      - MEMORY=$MEMORY\n", "MEMORY", Obstacle::Variable),
            // Compose takes them from the computer
            ("      MEMORY:\n", "MEMORY", Obstacle::Variable),
            ("      MEMORY: ~\n", "MEMORY", Obstacle::Variable),
            ("      - MEMORY\n", "MEMORY", Obstacle::Variable),
            ("      MEMORY: &memory 4G\n", "MEMORY", Obstacle::Shape),
            (
                "      A: &a 4G\n      MEMORY: *a\n",
                "MEMORY",
                Obstacle::Shape,
            ),
            (
                "      - &memory MEMORY=4G\n      - A=b\n",
                "MEMORY",
                Obstacle::Shape,
            ),
            ("      MEMORY: !!str 4G\n", "MEMORY", Obstacle::Shape),
            (
                "      MOTD: |\n        One\n        Two\n",
                "MOTD",
                Obstacle::Shape,
            ),
            ("      MOTD: >-\n        One\n", "MOTD", Obstacle::Shape),
            (
                "      MOTD: \"One\n        Two\"\n",
                "MOTD",
                Obstacle::Shape,
            ),
            ("      MOTD: One\n        Two\n", "MOTD", Obstacle::Shape),
            ("      MEMORY: 4G\t# note\n", "MEMORY", Obstacle::Shape),
            ("      \tMEMORY: 4G\n", "MEMORY", Obstacle::Shape),
            (
                "      - MEMORY=4G\n      - MEMORY=6G\n",
                "MEMORY",
                Obstacle::Shape,
            ),
            // The new line would go after this one
            ("      LEVEL: a\t\n", "MEMORY", Obstacle::Shape),
        ] {
            let folder = folder(&with(environment));
            refuse(&folder, name, obstacle);
            if !environment.contains('\t') {
                assert_eq!(option(&folder, "PVP"), (None, None), "{environment}");
                write_all(folder.path(), &[("PVP", "false")]).unwrap();
                assert!(text_of(&folder, FILE).contains(environment));
            }
        }
    }

    #[test]
    fn refuses_a_new_line_that_would_change_another_value() {
        // This text keeps the empty lines at its end, and the new line would take them away
        let kept = with("      MEMORY: 4G\n      WHITELIST: |+\n        ana\n\n\n");
        // This one has no end of line, and it would get one
        let last = "services:\n  mc:\n    image: itzg/minecraft-server\n    environment:\n      MEMORY: 4G\n      WHITELIST: |\n        ana";
        for text in [kept.as_str(), last] {
            let folder = folder(text);
            refuse(&folder, "PVP", Obstacle::Shape);
            write_all(folder.path(), &[("MEMORY", "6G")]).unwrap();
            assert_eq!(text_of(&folder, FILE), text.replace("4G", "6G"));
        }
    }

    #[test]
    fn refuses_an_environment_that_it_cannot_change() {
        let service = |start: &str, service: &str| {
            format!("{start}services:\n  mc:\n    image: itzg/minecraft-server\n{service}")
        };
        let common = "x-common: &common\n  MEMORY: 4G\n";
        for text in [
            service("", "    environment: { MEMORY: 4G }\n"),
            service("", "    environment: [MEMORY=4G]\n"),
            service("", "    environment: {}\n"),
            service("", "    environment: ~\n"),
            service("", "    environment: &all\n      MEMORY: 4G\n"),
            service("", "    environment: !override\n      MEMORY: 4G\n"),
            service(common, "    environment: *common\n"),
            service(
                common,
                "    environment:\n      <<: *common\n      MEMORY: 6G\n",
            ),
            "services: { mc: { image: itzg/minecraft-server } }".to_owned(),
            "services:\n  mc: { image: itzg/minecraft-server, environment: { MEMORY: 4G } }\n"
                .to_owned(),
            "services:\n  mc: &mc\n    image: itzg/minecraft-server\n    environment:\n      MEMORY: 4G\n  other:\n    <<: *mc\n"
                .to_owned(),
        ] {
            let folder = folder(&text);
            refuse(&folder, "MEMORY", Obstacle::Shape);
            refuse(&folder, "PVP", Obstacle::Shape);
        }
    }

    #[test]
    fn an_option_that_another_file_also_has_is_not_for_the_app() {
        let text = |files: &str| {
            with("      PVP: \"true\"\n").replace("    ports:", &format!("{files}    ports:"))
        };
        let has = |folder: &tempfile::TempDir, file: &str, text: &str| {
            fs::write(folder.path().join(file), text).unwrap();
        };
        for files in [
            "    env_file: mc.env\n",
            "    env_file: [other.env, ./mc.env]\n",
            "    env_file:\n      - path: mc.env\n        required: false\n",
        ] {
            let folder = folder(&text(files));
            assert_eq!(option(&folder, "MEMORY"), (None, None));
            has(
                &folder,
                "mc.env",
                "A=b\r\n# MOTD=old\r\nexport MEMORY=2G\r\n",
            );
            refuse(&folder, "MEMORY", Obstacle::Elsewhere);
            assert_eq!(option(&folder, "MOTD"), (None, None));
            has(&folder, "mc.env", "PVP = false\nMAX_MEMORY=2G");
            refuse(&folder, "PVP", Obstacle::Elsewhere);
            refuse(&folder, "MEMORY", Obstacle::Overruled("MAX_MEMORY"));
        }
        // The app does not know what these ones have
        let many = ["'mc.env'"; 21].join(", ");
        for files in [
            "'${NAME}.env'",
            "'//evil/share/mc.env'",
            "'.'",
            &format!("[{many}]"),
        ] {
            let folder = folder(&text(&format!("    env_file: {files}\n")));
            refuse(&folder, "MEMORY", Obstacle::Elsewhere);
        }
        let overridden = folder(&text(""));
        let other = "services:\n  mc:\n    environment:\n      MEMORY: 2G\n";
        has(&overridden, "compose.override.yaml", other);
        refuse(&overridden, "MEMORY", Obstacle::Elsewhere);
        assert_eq!(option(&overridden, "PVP").1, None);
    }

    #[test]
    fn another_option_of_the_file_can_decide() {
        let (skip, keep) = ("SKIP_SERVER_PROPERTIES", "OVERRIDE_SERVER_PROPERTIES");
        for (environment, name, by) in [
            ("MAX_MEMORY: 6G", "MEMORY", Some("MAX_MEMORY")),
            // Then Java decides, and not the other option
            ("MAX_MEMORY: \"\"", "MEMORY", Some("MAX_MEMORY")),
            ("INIT_MEMORY: 1G", "MEMORY", Some("INIT_MEMORY")),
            ("JVM_OPTS: -Da=b -Xmx6G", "MEMORY", Some("JVM_OPTS")),
            ("JVM_OPTS: \"-Xms1G\"", "MEMORY", Some("JVM_OPTS")),
            // The app cannot see what is there
            ("JVM_OPTS: ${OPTIONS}", "MEMORY", Some("JVM_OPTS")),
            ("JVM_OPTS: -Da=-Xmx6G", "MEMORY", None),
            ("JVM_OPTS: -XX:MaxHeapSize=6g", "MEMORY", Some("JVM_OPTS")),
            // The image writes these ones after the known ones
            (
                "CUSTOM_SERVER_PROPERTIES: |\n        a=pvp\n        max-players=9",
                "MAX_PLAYERS",
                Some("CUSTOM_SERVER_PROPERTIES"),
            ),
            (
                "CUSTOM_SERVER_PROPERTIES: |\n        a=pvp\n        max-players=9",
                "PVP",
                None,
            ),
            (
                "CUSTOM_SERVER_PROPERTIES: white-list=true",
                "ENABLE_WHITELIST",
                Some("CUSTOM_SERVER_PROPERTIES"),
            ),
            (
                "CUSTOM_SERVER_PROPERTIES: \"a=b\\nenable-command-block=true\"",
                "ENABLE_COMMAND_BLOCK",
                Some("CUSTOM_SERVER_PROPERTIES"),
            ),
            (
                "CUSTOM_SERVER_PROPERTIES: ${CUSTOM}",
                "MOTD",
                Some("CUSTOM_SERVER_PROPERTIES"),
            ),
            ("CUSTOM_SERVER_PROPERTIES: memory=1", "MEMORY", None),
            ("WHITELIST: ana", "ENABLE_WHITELIST", Some("WHITELIST")),
            (
                "WHITELIST: |\n        ana",
                "ENABLE_WHITELIST",
                Some("WHITELIST"),
            ),
            (
                "WHITELIST_FILE: /a.json",
                "ENABLE_WHITELIST",
                Some("WHITELIST_FILE"),
            ),
            ("WHITELIST:", "ENABLE_WHITELIST", Some("WHITELIST")),
            ("WHITELIST: \"\"", "ENABLE_WHITELIST", None),
            (&format!("{keep}: \"false\""), "PVP", Some(keep)),
            (&format!("{keep}: ${{KEEP}}"), "MOTD", Some(keep)),
            (&format!("{keep}: \"no\""), "ENABLE_WHITELIST", Some(keep)),
            (&format!("{keep}: \"false\""), "MEMORY", None),
            (&format!("{keep}: \"false\""), "USE_AIKAR_FLAGS", None),
            (&format!("{keep}: \"TRUE\""), "PVP", None),
            (&format!("{keep}: \"\""), "PVP", None),
            (&format!("{skip}: \"yes\""), "MAX_PLAYERS", Some(skip)),
            (&format!("{skip}: \"false\""), "MAX_PLAYERS", None),
        ] {
            let map = with(&format!("      {environment}\n"));
            let folder = folder(&map);
            match by {
                Some(by) => refuse(&folder, name, Obstacle::Overruled(by)),
                None => assert_eq!(option(&folder, name), (None, None), "{environment}"),
            }
        }
        // The value that is there does not count, and the page can still show it
        let both = folder(&with("      - MEMORY=4G\n      - MAX_MEMORY=6G\n"));
        let overruled = Some(Obstacle::Overruled("MAX_MEMORY"));
        assert_eq!(option(&both, "MEMORY"), (Some("4G".into()), overruled));
    }

    #[test]
    fn an_option_of_another_file_can_decide() {
        let text = with("      A: b\n").replace("    ports:", "    env_file: mc.env\n    ports:");
        for (file, text_there, name, by) in [
            ("mc.env", "MAX_MEMORY=", "MEMORY", Some("MAX_MEMORY")),
            ("mc.env", "JVM_XX_OPTS=-Xmx6G", "MEMORY", None),
            (
                "mc.env",
                "JVM_OPTS=-Da=b -Xmx6G",
                "MEMORY",
                Some("JVM_OPTS"),
            ),
            ("mc.env", "JVM_OPTS=-Da=b", "MEMORY", None),
            (
                "mc.env",
                "JVM_OPTS=-Da=b -XX:MaxHeapSize=6g",
                "MEMORY",
                Some("JVM_OPTS"),
            ),
            // The app does not look at what they are
            (
                "mc.env",
                "CUSTOM_SERVER_PROPERTIES=a=b",
                "PVP",
                Some("CUSTOM_SERVER_PROPERTIES"),
            ),
            ("mc.env", "CUSTOM_SERVER_PROPERTIES=a=b", "JVM_OPTS", None),
            ("mc.env", "WHITELIST=", "ENABLE_WHITELIST", None),
            (
                "mc.env",
                "WHITELIST=ana",
                "ENABLE_WHITELIST",
                Some("WHITELIST"),
            ),
            ("mc.env", "WHITELIST", "ENABLE_WHITELIST", Some("WHITELIST")),
            (
                "mc.env",
                "SKIP_SERVER_PROPERTIES='true' # mine",
                "PVP",
                Some("SKIP_SERVER_PROPERTIES"),
            ),
            ("mc.env", "SKIP_SERVER_PROPERTIES=false", "PVP", None),
            (
                "compose.override.yaml",
                "services:\n  mc:\n    environment:\n      OVERRIDE_SERVER_PROPERTIES: \"false\"\n",
                "PVP",
                Some("OVERRIDE_SERVER_PROPERTIES"),
            ),
            (
                "compose.override.yaml",
                "services:\n  mc:\n    environment:\n      - OVERRIDE_SERVER_PROPERTIES=${KEEP}\n",
                "PVP",
                Some("OVERRIDE_SERVER_PROPERTIES"),
            ),
            (
                "compose.override.yaml",
                "services:\n  mc:\n    environment:\n      JVM_OPTS: >-\n        -Da=b\n        -Xmx6G\n",
                "MEMORY",
                Some("JVM_OPTS"),
            ),
        ] {
            let folder = folder(&text);
            fs::write(folder.path().join(file), text_there).unwrap();
            match by {
                Some(by) => refuse(&folder, name, Obstacle::Overruled(by)),
                None => assert_eq!(option(&folder, name), (None, None), "{text_there}"),
            }
        }
    }

    #[test]
    fn leaves_every_option_when_other_files_can_have_any() {
        let plain = with("      PVP: \"true\"\n");
        let in_service =
            |line: &str| plain.replace("    ports:", &format!("    {line}\n    ports:"));
        let service = "services:\n  mc:\n    ";
        for (why, text, file, text_there) in [
            (
                "extends",
                in_service("extends: { file: base.yaml, service: mc }"),
                "",
                String::new(),
            ),
            (
                "include",
                format!("include: [other.yaml]\n{plain}"),
                "",
                String::new(),
            ),
            ("~", in_service("env_file: ~/mc.env"), "", String::new()),
            (
                "env_file of another part",
                format!(
                    "x-base: &base\n  env_file: mc.env\n{}",
                    in_service("<<: *base")
                ),
                "mc.env",
                "MAX_MEMORY=6G\n".into(),
            ),
            (
                // A new environment would hide the one of the other part
                "environment of another part",
                format!(
                    "x-base: &base\n  environment:\n    EULA: \"TRUE\"\n{}",
                    "services:\n  mc:\n    <<: [*base]\n    image: itzg/minecraft-server\n"
                ),
                "",
                String::new(),
            ),
            (
                "LOAD_ENV_FROM_FILE",
                with("      PVP: \"true\"\n      LOAD_ENV_FROM_FILE: /data/a.env\n"),
                "",
                String::new(),
            ),
            (
                "LOAD_ENV_FROM_ARCHIVE",
                with("      - PVP=true\n      - LOAD_ENV_FROM_ARCHIVE=${ARCHIVE}\n"),
                "",
                String::new(),
            ),
            (
                "LOAD_ENV_FROM_GENERIC_PACK in another file",
                in_service("env_file: mc.env"),
                "mc.env",
                "LOAD_ENV_FROM_GENERIC_PACK=true\n".into(),
            ),
            (
                "LOAD_ENV_FROM_FILE in an override",
                plain.clone(),
                "compose.override.yaml",
                format!("{service}environment:\n      LOAD_ENV_FROM_FILE: /data/a.env\n"),
            ),
            (
                "COMPOSE_FILE",
                plain.clone(),
                ".env",
                "A=b\nCOMPOSE_FILE=other.yaml:compose.yaml\n".into(),
            ),
            (
                "override with env_file",
                plain.clone(),
                "compose.override.yaml",
                format!("{service}env_file: mc.env\n"),
            ),
            (
                "override with extends",
                plain.clone(),
                "compose.override.yml",
                format!("{service}extends: other\n"),
            ),
            (
                "override with !override",
                plain.clone(),
                "docker-compose.override.yml",
                format!("{service}environment: !override\n      A: b\n"),
            ),
            (
                "override with !reset",
                plain.clone(),
                "docker-compose.override.yaml",
                format!("{service}environment: !reset null\n"),
            ),
        ] {
            let folder = folder(&text);
            if !file.is_empty() {
                fs::write(folder.path().join(file), text_there).unwrap();
            }
            assert_eq!(
                option(&folder, "PVP"),
                (None, Some(Obstacle::Elsewhere)),
                "{why}"
            );
            refuse(&folder, "MEMORY", Obstacle::Elsewhere);
        }
        let usual = folder(&plain);
        fs::write(usual.path().join(".env"), "# COMPOSE_FILE=a\nTAG=java21\n").unwrap();
        assert_eq!(option(&usual, "PVP"), (Some("true".into()), None));
    }

    #[test]
    fn a_change_does_not_reach_the_services_that_extend_this_one() {
        for extends in [
            "mc",
            "{ service: mc }",
            "{ file: compose.yaml, service: mc }",
        ] {
            let heir = format!("  other:\n    extends: {extends}\n");
            let folder = folder(&(with("      MEMORY: 4G\n") + &heir));
            refuse(&folder, "MEMORY", Obstacle::Shape);
            refuse(&folder, "PVP", Obstacle::Shape);
            assert_eq!(option(&folder, "MEMORY").0.as_deref(), Some("4G"));
        }
        let other = "  other:\n    extends: db\n";
        let folder = folder(&(with("      MEMORY: 4G\n") + other));
        assert_eq!(option(&folder, "MEMORY"), (Some("4G".into()), None));
    }

    #[test]
    fn shows_a_plain_number_as_compose_passes_it() {
        let version = |environment: &str| {
            let options = read(folder(&with(environment)).path()).unwrap();
            options.version.value.unwrap()
        };
        // From `docker compose config`
        for (plain, passed) in [
            ("1.20", "1.2"),
            ("26.10", "26.1"),
            ("1.0", "1"),
            ("1.20.1", "1.20.1"),
            ("020", "16"),
            ("08", "8"),
            ("0x10", "16"),
            ("-0x10", "-16"),
            ("0o17", "15"),
            ("0b11", "3"),
            ("1_000", "1000"),
            ("1e3", "1000"),
            (".5", "0.5"),
            ("+1.20", "1.2"),
            ("1e", "1e"),
            ("0o8", "0o8"),
            ("LATEST", "LATEST"),
            ("True", "true"),
        ] {
            assert_eq!(version(&format!("      VERSION: {plain}\n")), passed);
            assert_eq!(version(&format!("      VERSION: \"{plain}\"\n")), plain);
            assert_eq!(version(&format!("      - VERSION={plain}\n")), plain);
        }
    }

    #[test]
    fn says_why_it_cannot_use_the_file() {
        let two = with("      A: b\n") + "  other:\n    image: itzg/minecraft-server:java8\n";
        for (text, code) in [
            (two.as_str(), "code:twoServers"),
            ("services: [unclosed", "code:brokenFile"),
            (&with("      PVP: a\n      PVP: b\n"), "code:brokenFile"),
        ] {
            let folder = folder(text);
            let error = read(folder.path()).unwrap_err();
            assert_eq!(error.to_string(), code, "{text}");
            let error = write(folder.path(), &stamp_of(text), &BTreeMap::new()).unwrap_err();
            assert_eq!(error.to_string(), code, "{text}");
            assert_eq!(text_of(&folder, FILE), text);
            assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        }
        let other = folder("services:\n  db:\n    image: postgres\n");
        for folder in [other, tempfile::tempdir().unwrap()] {
            let error = read(folder.path()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
        }
    }

    #[test]
    fn refuses_wrong_values_and_other_options() {
        let before = with("      MEMORY: 4G\n      RCON_PASSWORD: old\n");
        let folder = folder(&before);
        for (name, value) in [
            ("MEMORY", "4"),
            ("MEMORY", "G"),
            ("MEMORY", "4 G"),
            ("MEMORY", "4.5G"),
            ("MEMORY", "0G"),
            ("MEMORY", "100M"),
            ("MEMORY", "9999999G"),
            ("MEMORY", "99999999999999999999M"),
            ("MEMORY", "50%"),
            ("MEMORY", "4G\n      EULA: a"),
            ("MAX_PLAYERS", "0"),
            ("MAX_PLAYERS", "many"),
            ("VIEW_DISTANCE", "33"),
            ("SIMULATION_DISTANCE", "1"),
            ("DIFFICULTY", "harder"),
            ("PVP", "yes"),
            ("USE_AIKAR_FLAGS", ""),
            ("JVM_OPTS", "a\nb"),
            ("JVM_OPTS", "a\rb"),
            ("JVM_OPTS", "a\u{2028}b"),
            ("JVM_OPTS", "a\u{85}b"),
            ("JVM_OPTS", "a\u{ffff}b"),
            ("JVM_OPTS", "a\u{0}b"),
            ("MOTD", "a\nb\nc"),
            ("RCON_PASSWORD", "new"),
            ("EULA", "TRUE"),
            ("TYPE", "PAPER"),
            ("VERSION", "1.21"),
        ] {
            // The good one does not reach the file alone
            let result = write_all(folder.path(), &[("DIFFICULTY", "hard"), (name, value)]);
            assert!(result.is_err(), "{name}={value}");
            assert_eq!(text_of(&folder, FILE), before);
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_password_never_leaves_the_core() {
        let names = OPTIONS.map(|(name, _)| name.to_lowercase());
        for word in ["password", "secret", "token", "key"] {
            assert!(!names.iter().any(|name| name.contains(word)), "{word}");
        }
        let text = with(
            "      TYPE: PURPUR\n      VERSION: 1.20\n      RCON_PASSWORD: hidden\n      CF_API_KEY: hidden\n      MY_TOKEN: hidden\n",
        );
        let options = read(folder(&text).path()).unwrap();
        assert_eq!(options.kind.value.as_deref(), Some("PURPUR"));
        assert_eq!(options.version.value.as_deref(), Some("1.2"));
        assert_eq!(options.options.len(), OPTIONS.len());
        assert!(!serde_json::to_string(&options).unwrap().contains("hidden"));
    }

    #[test]
    fn reads_the_words_of_a_switch() {
        for (word, by_game, by_image) in [
            ("\"true\"", "true", "true"),
            ("TRUE", "true", "true"),
            ("yes", "false", "true"),
            ("\"1\"", "false", "true"),
            ("On", "false", "true"),
            ("\"\"", "false", "false"),
            ("other", "false", "false"),
        ] {
            let text = with(&format!(
                "      PVP: {word}\n      ENABLE_WHITELIST: {word}\n"
            ));
            let folder = folder(&text);
            assert_eq!(option(&folder, "PVP").0.as_deref(), Some(by_game), "{word}");
            let whitelist = option(&folder, "ENABLE_WHITELIST").0;
            assert_eq!(whitelist.as_deref(), Some(by_image), "{word}");
        }
        let folder = folder(&with("      DIFFICULTY: HARD\n"));
        assert_eq!(option(&folder, "DIFFICULTY").0.as_deref(), Some("hard"));
    }

    #[test]
    fn does_not_lose_what_another_program_wrote() {
        let folder = folder(&with("      MEMORY: 4G\n"));
        let file = folder.path().join(FILE);
        let stamp = read(folder.path()).unwrap().stamp;
        let theirs = with("      MEMORY: 4G # mine\n");
        fs::write(&file, &theirs).unwrap();
        let changes = BTreeMap::from([("MEMORY".to_owned(), "6G".to_owned())]);
        let error = write(folder.path(), &stamp, &changes).unwrap_err();
        assert_eq!(error.to_string(), "code:fileChanged");
        assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);

        write(folder.path(), &stamp_of(&theirs), &changes).unwrap();
        assert_eq!(text_of(&folder, OLD), theirs);
        // The first copy is the only one of what the user wrote
        write_all(folder.path(), &[("MEMORY", "8G")]).unwrap();
        assert_eq!(text_of(&folder, OLD), theirs);
        let second = text_of(&folder, "compose.yaml.old-2");
        assert_eq!(second, theirs.replace("4G", "6G"));
    }

    #[test]
    fn a_protected_file_stays_as_it_is() {
        let folder = folder(&with("      MEMORY: 4G\n"));
        let file = folder.path().join(FILE);
        let writable = fs::metadata(&file).unwrap().permissions();
        let mut protected = writable.clone();
        protected.set_readonly(true);
        fs::set_permissions(&file, protected).unwrap();
        assert!(write_all(folder.path(), &[("MEMORY", "6G")]).is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        fs::set_permissions(&file, writable).unwrap();
        // Without a copy there is no change
        let taken = format!("{OLD}.tmp");
        fs::create_dir_all(folder.path().join(taken).join("inside")).unwrap();
        assert!(write_all(folder.path(), &[("MEMORY", "6G")]).is_err());
        assert_eq!(text_of(&folder, FILE), with("      MEMORY: 4G\n"));
    }
}
