use std::{
    io,
    path::{Path, PathBuf},
};

use crate::{files, network::Listens};

pub const FILE: &str = "server.properties";
/// The ones that Java ignores at the start of a line and around the name of an option.
const SPACES: [char; 3] = [' ', '\t', '\u{c}'];
/// Java has three ends for a line: these two, and both together.
const LINE_ENDS: [char; 2] = ['\r', '\n'];

/// The text of the `server.properties` file of a server, or nothing if it cannot be read.
pub fn read(folder: &Path) -> String {
    try_read(folder).unwrap_or_default()
}

/// A server that has never started has no file yet, and that is not an error.
pub fn try_read(folder: &Path) -> io::Result<String> {
    match read_file(&folder.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        text => text,
    }
}

/// The text of a file like that one, with each option in one line.
pub fn read_file(file: &Path) -> io::Result<String> {
    let text = decode(files::read(file, files::LARGEST)?);
    Ok(entries(&text).map(|entry| entry.line + "\n").collect())
}

/// The game tries UTF-8 first. Old versions write the file in Latin-1.
pub fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| error.as_bytes().iter().copied().map(char::from).collect())
}

/// An option of the file, a comment or an empty line.
pub struct Entry<'a> {
    /// All its lines, as they are in the file.
    pub raw: &'a str,
    /// The same as one line. A line that ends with `\` goes on in the next one: the game never
    /// writes it like that, but a person can.
    pub line: String,
}

/// Finds the options of a file as Java does.
pub fn entries(text: &str) -> impl Iterator<Item = Entry<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut line = String::new();
        let mut size = 0;
        loop {
            let after = &rest[size..];
            let end = after.find(LINE_ENDS).unwrap_or(after.len());
            let is_both = after[end..].starts_with("\r\n");
            size = (size + end + 1 + usize::from(is_both)).min(rest.len());
            let part = after[..end].trim_start_matches(SPACES);
            let is_comment = line.is_empty() && is_comment(part);
            line.push_str(part);
            let slashes = part.bytes().rev().take_while(|byte| *byte == b'\\');
            if is_comment || slashes.count() % 2 == 0 {
                break;
            }
            line.pop();
        }
        let raw;
        (raw, rest) = rest.split_at(size);
        Some(Entry { raw, line })
    })
}

fn is_comment(line: &str) -> bool {
    line.starts_with(['#', '!'])
}

/// The name and the value of the line of an option. Both still have their codes.
pub fn split(line: &str) -> Option<(&str, &str)> {
    if line.is_empty() || is_comment(line) {
        return None;
    }
    let mut is_escaped = false;
    let end = line.find(|letter| {
        let is_end = !is_escaped && (SPACES.contains(&letter) || matches!(letter, '=' | ':'));
        is_escaped = letter == '\\' && !is_escaped;
        is_end
    });
    let (name, value) = line.split_at(end.unwrap_or(line.len()));
    let value = value.trim_start_matches(SPACES);
    let value = value.strip_prefix(['=', ':']).unwrap_or(value);
    Some((name, value.trim_start_matches(SPACES)))
}

/// The port where the server listens.
pub fn port(text: &str) -> u16 {
    get(text, "server-port")
        .and_then(|port| port.parse().ok())
        .unwrap_or(25565)
}

/// From where the server accepts players.
pub fn listens(text: &str) -> Listens {
    Listens::of(get(text, "server-ip").map(unescape).as_deref())
}

/// Whether the server does not answer to the server list. As the game does: only `true`, also in
/// capital letters, is true.
pub fn hides_status(text: &str) -> bool {
    get(text, "enable-status").is_some_and(|value| !value.eq_ignore_ascii_case("true"))
}

/// Reads one value from a text of `read`, where each option has one line. The last one wins.
pub fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.split(LINE_ENDS)
        .filter_map(|line| split(line.trim_start_matches(SPACES)))
        .rfind(|(name, _)| unescape(name) == key)
        .map(|(_, value)| value)
}

/// The value of `level-name`, as it is. Use `world_folder` to read the world.
pub fn world_name(data: &Path) -> String {
    get(&read(data), "level-name")
        .map(unescape)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "world".to_owned())
}

/// Where the world is. A name that leads out of the server, or to another computer, is an error, so
/// that a folder from a stranger cannot make the app read there.
pub fn world_folder(data: &Path) -> io::Result<PathBuf> {
    Ok(data.join(safe_world(&world_name(data))?))
}

/// Decodes a value. The file has codes such as `\u00f1`.
pub fn unescape(value: &str) -> String {
    let mut units: Vec<u16> = Vec::new();
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        let letter = match letter {
            '\\' => match letters.next() {
                Some('u') => {
                    let code: String = letters.by_ref().take(4).collect();
                    units.push(u16::from_str_radix(&code, 16).unwrap_or(0xfffd));
                    continue;
                }
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('f') => '\u{c}',
                Some(letter) => letter,
                None => break,
            },
            letter => letter,
        };
        units.extend_from_slice(letter.encode_utf16(&mut [0; 2]));
    }
    String::from_utf16_lossy(&units)
}

/// Checks a `level-name`, which comes from a file, and returns it with `/` between folders.
pub fn safe_world(name: &str) -> io::Result<String> {
    let clean = if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name.to_owned()
    };
    if is_safe(&clean) && !clean.contains(char::is_control) {
        Ok(clean)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("level-name=\"{name}\" is not a folder inside the server"),
        ))
    }
}

/// Whether a path with `/` stays inside the folder where it is used.
pub fn is_safe(name: &str) -> bool {
    !name.contains('\\')
        && name.split('/').all(|part| {
            // Windows gives `:` another meaning, and ignores a dot or a space at the end
            let is_strange = part.contains(':') || part.ends_with(['.', ' ']);
            !matches!(part, "" | "." | "..") && !(cfg!(windows) && is_strange)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_is_always_inside_its_server() {
        let data = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let text = format!("level-name={name}\n");
            std::fs::write(data.path().join(FILE), text).unwrap();
            world_folder(data.path())
        };
        let inside = data.path().join("saves/world");
        assert_eq!(folder("saves/world").unwrap(), inside);
        for name in ["../private", "/etc", "//192.0.2.1/share/x", "a/../../b"] {
            assert!(folder(name).is_err(), "{name}");
        }
        if cfg!(windows) {
            for name in [r"C:\\Users", r"\\\\192.0.2.1\\share", r"..\\private"] {
                assert!(folder(name).is_err(), "{name}");
            }
        }
    }

    /// The values come from `java.util.Properties`, in Java 26.
    #[test]
    fn reads_a_file_as_the_game_does() {
        let data = tempfile::tempdir().unwrap();
        let value = |bytes: &[u8], key: &str| {
            std::fs::write(data.path().join(FILE), bytes).unwrap();
            get(&try_read(data.path()).unwrap(), key).map(unescape)
        };
        for (text, key, expected) in [
            ("a=1\na=2\n", "a", "2"),
            ("a: 1", "a", "1"),
            ("a 1", "a", "1"),
            ("a\t = 1", "a", "1"),
            ("a:=1", "a", "=1"),
            ("a==1", "a", "=1"),
            ("a=1  \n", "a", "1  "),
            ("a=1\rb=2\r", "b", "2"),
            ("a=one \\\n   two\nb=3", "a", "one two"),
            ("a=one \\\r\n   two\nb=3", "b", "3"),
            ("a=1\\\n\nb=2", "b", "2"),
            ("a=1\\\n#b=2", "a", "1#b=2"),
            ("\\\n#a=1\\\na=2", "a", "2"),
            ("#a=1\\\na=2", "a", "2"),
            ("a\\=b=1", "a=b", "1"),
            ("a\\ b=1", "a b", "1"),
            ("\\u0061=1", "a", "1"),
            ("a", "a", ""),
            ("a=1\\", "a", "1"),
            ("  !a=1\n\u{c} a=2", "a", "2"),
            ("a=1\\\\\nb=2", "a", "1\\"),
            ("a=x\\\\\\\n  y", "a", "x\\y"),
            ("a=muñeco", "a", "muñeco"),
        ] {
            let found = value(text.as_bytes(), key);
            assert_eq!(found.as_deref(), Some(expected), "{text:?}");
        }
        // Old versions of the game write it in Latin-1
        let found = value(b"a=mu\xf1eco", "a");
        assert_eq!(found.as_deref(), Some("muñeco"));
    }

    #[test]
    fn reads_values_and_ignores_comments_and_similar_keys() {
        let text = "#server-port=1\nquery.server-port=2\r\nserver-port = 25570\r\nmotd=a=b\n";
        assert_eq!(get(text, "server-port"), Some("25570"));
        assert_eq!(get(text, "motd"), Some("a=b"));
        assert_eq!(get(text, "missing"), None);
    }
}
