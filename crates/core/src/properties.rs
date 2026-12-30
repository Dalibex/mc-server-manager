use std::{fs, io, path::Path};

pub const FILE: &str = "server.properties";

/// The text of the `server.properties` file of a server, or nothing if it cannot be read.
pub fn read(folder: &Path) -> String {
    try_read(folder).unwrap_or_default()
}

/// A server that has never started has no file yet, and that is not an error.
pub fn try_read(folder: &Path) -> io::Result<String> {
    match fs::read(folder.join(FILE)) {
        // Lossy: old servers can have this file in Latin-1
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

/// The port where the server listens.
pub fn port(text: &str) -> u16 {
    get(text, "server-port")
        .and_then(|port| port.parse().ok())
        .unwrap_or(25565)
}

/// Reads one value from the text of a `server.properties` file.
pub fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with(['#', '!']))
        .find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim())
        })
}

/// The folder of the world, inside the folder of the server.
pub fn world_name(data: &Path) -> String {
    get(&read(data), "level-name")
        .map(unescape)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "world".to_owned())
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

#[cfg(test)]
mod tests {
    use super::get;

    #[test]
    fn reads_values_and_ignores_comments_and_similar_keys() {
        let text = "#server-port=1\nquery.server-port=2\r\nserver-port = 25570\r\nmotd=a=b\n";
        assert_eq!(get(text, "server-port"), Some("25570"));
        assert_eq!(get(text, "motd"), Some("a=b"));
        assert_eq!(get(text, "missing"), None);
    }
}
