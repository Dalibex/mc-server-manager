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
