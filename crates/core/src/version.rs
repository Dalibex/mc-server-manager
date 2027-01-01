/// The numbers of a version or of a file name, to compare them: 1.21.10 is newer than 1.21.9.
pub fn numbers(text: &str) -> Vec<u64> {
    text.split(|letter: char| !letter.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect()
}

/// Whether a version is from before another one. Nobody knows it of `LATEST`, which a Compose file can
/// have, or without a version.
pub fn is_before(version: Option<&str>, limit: &[u64]) -> Option<bool> {
    let numbers = numbers(version?);
    (!numbers.is_empty()).then(|| numbers[..] < *limit)
}

/// Before 1.5, the game does not say when it has written the whole world.
pub fn saves_late(version: Option<&str>) -> bool {
    is_before(version, &[1, 5]) == Some(true)
}

/// The version of the game in the name of the file of a loader, such as `forge-1.12.2-14.23.5.jar`.
pub fn in_file_name(file: &str) -> Option<String> {
    let name = file.strip_suffix(".jar")?;
    let mut parts = name.split(['-', '_']);
    let found = parts.find_map(|part| {
        // Fabric writes `mc.1.16.5`
        let part = part.strip_prefix("mc.").unwrap_or(part);
        let numbers: Vec<u32> = part
            .split('.')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        // Since 2026, the first number is the year
        let is_game = matches!(numbers[..], [1 | 26.., _] | [1 | 26.., _, _]);
        is_game.then_some(part)
    });
    found.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_game_in_the_name_of_a_loader() {
        for (file, version) in [
            ("forge-1.12.2-14.23.5.2768-universal.jar", Some("1.12.2")),
            (
                "minecraftforge-universal-1.6.4-9.11.1.1345.jar",
                Some("1.6.4"),
            ),
            (
                "fabric-server-mc.1.16.5-loader.0.14.9-launcher.0.11.0.jar",
                Some("1.16.5"),
            ),
            ("paper-1.16.5-794.jar", Some("1.16.5")),
            ("paper-26.3-278.jar", Some("26.3")),
            (
                "craftbukkit-1.7.10-R0.1-20140808.005431-8.jar",
                Some("1.7.10"),
            ),
            ("spigot-1.8.8.jar", Some("1.8.8")),
            ("server.jar", None),
            ("server-2.0.jar", None),
            ("fabric-server-launch.jar", None),
        ] {
            assert_eq!(in_file_name(file).as_deref(), version, "{file}");
        }
    }
}
