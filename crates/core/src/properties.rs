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
