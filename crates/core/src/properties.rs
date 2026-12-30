use std::{fs, path::Path};

pub const FILE: &str = "server.properties";

/// The text of the `server.properties` file of a server, or nothing if it cannot be read.
pub fn read(folder: &Path) -> String {
    // Lossy: old servers can have this file in Latin-1
    fs::read(folder.join(FILE))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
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
