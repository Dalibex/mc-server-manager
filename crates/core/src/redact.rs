//! Takes what is private out of a text that the user can publish to ask for help. When it cannot be
//! sure, it takes out too much.

use std::{
    net::{Ipv4Addr, Ipv6Addr},
    ops::Range,
    path::Path,
};

const ADDRESS: &str = "<ip>";
const USER: &str = "<user>";
const SECRET: &str = "<hidden>";
const SEPARATORS: [char; 2] = ['/', '\\'];
/// The parts of the names of options with a secret value.
const SECRETS: [&str; 7] = [
    "password", "passwd", "secret", "token", "apikey", "api_key", "api-key",
];
/// The same, but only as a whole part of a name, or at the end of one, such as `mysqlpass`.
const SHORT_SECRETS: [&str; 3] = ["pass", "pwd", "passphrase"];
/// The words that end like them and have no password.
const OTHER_WORDS: [&str; 7] = [
    "compass",
    "bypass",
    "surpass",
    "trespass",
    "overpass",
    "underpass",
    "renderpass",
];
/// What comes after them in a link is as good as a password.
const SECRET_LINKS: [&str; 3] = [
    "/webhooks/",
    "hooks.slack.com/services/",
    "api.telegram.org/bot",
];
/// Players write their password in some commands, such as `/login`.
const COMMANDS: [&str; 3] = [
    "issued server command:",
    "command exception:",
    "unhandled exception executing '",
];
/// How far from an address the app looks for the rest of the word. A line can be huge.
const LONGEST_WORD: usize = 120;
const LONGEST_LINK: usize = 500;

/// `home` is the folder of the user, which can be in an unusual place.
pub fn redact(text: &str, home: Option<&Path>) -> String {
    // The home of a service can be the whole disk
    let home = home
        .filter(|home| home.parent().is_some())
        .map(|home| home.to_string_lossy().into_owned());
    let mut clean = String::with_capacity(text.len());
    for line in text.lines() {
        let mut line = line.to_owned();
        if let Some(home) = &home {
            line = without_folder(&line, home);
            line = without_folder(&line, &home.replace('\\', "/"));
        }
        line = without_users(&line);
        line = without_command(&line);
        line = without_keys_of_links(&line);
        line = without_users_of_links(&line);
        line = without_secrets(&line);
        clean.push_str(&without_addresses(&line));
        clean.push('\n');
    }
    clean
}

fn without_folder(line: &str, folder: &str) -> String {
    let mut parts = line.split(folder);
    let mut clean = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let goes_on = part.starts_with(|next: char| next.is_alphanumeric() || "-_".contains(next));
        clean.push_str(if goes_on { folder } else { USER });
        clean.push_str(part);
    }
    clean
}

/// Takes the name out of `C:\Users\<name>`, `/home/<name>`, `/media/<name>` and similar ones. A name
/// can have spaces, so without anything after it, the rest of the line goes away too.
fn without_users(line: &str) -> String {
    // It has the same length, so a place in one is the same place in the other
    let small = line.to_ascii_lowercase();
    let mut clean = String::with_capacity(line.len());
    let (mut index, mut copied) = (0, 0);
    while let Some(found) = small[index..].find(SEPARATORS) {
        index += found + 1;
        let Some(size) = folder_of_users(&small[index..]) else {
            continue;
        };
        let name = index + size;
        let is_end = |letter| SEPARATORS.contains(&letter) || "\"<>|:*?\t".contains(letter);
        let length = line[name..].find(is_end).unwrap_or(line.len() - name);
        if length > 0 {
            clean.push_str(&line[copied..name]);
            clean.push_str(USER);
            copied = name + length;
            index = copied;
        }
    }
    clean + &line[copied..]
}

/// The length of `users/`, `home/` or `media/` at the start of a text. Some programs write each `\`
/// twice.
fn folder_of_users(text: &str) -> Option<usize> {
    let folders = ["users", "home", "media"];
    let rest = folders.iter().find_map(|one| text.strip_prefix(one))?;
    let rest = rest.strip_prefix(SEPARATORS)?;
    let rest = rest.strip_prefix(SEPARATORS).unwrap_or(rest);
    Some(text.len() - rest.len())
}

fn without_command(line: &str) -> String {
    let small = line.to_ascii_lowercase();
    let ends = COMMANDS
        .iter()
        .filter_map(|text| Some(small.find(text)? + text.len()));
    let Some(end) = ends.min() else {
        return line.to_owned();
    };
    let gap = if small[..end].ends_with(':') { " " } else { "" };
    format!("{}{gap}{SECRET}", &line[..end])
}

/// Takes out the end of the links that let anybody write in a chat.
fn without_keys_of_links(line: &str) -> String {
    let mut line = line.to_owned();
    for name in SECRET_LINKS {
        let small = line.to_ascii_lowercase();
        let mut clean = String::with_capacity(line.len());
        let mut index = 0;
        while let Some(found) = small[index..].find(name) {
            let start = index + found + name.len();
            let length = word_after(&line[start..]);
            clean.push_str(&line[index..start]);
            clean.push_str(if length > 0 { SECRET } else { "" });
            index = start + length;
        }
        line = clean + &line[index..];
    }
    line
}

/// Takes out the user and the password of `mysql://user:password@computer`.
fn without_users_of_links(line: &str) -> String {
    let mut clean = String::with_capacity(line.len());
    let mut index = 0;
    while let Some(found) = line[index..].find("://") {
        let start = index + found + 3;
        clean.push_str(&line[index..start]);
        index = start;
        let link = &line[start..start + word_after(&line[start..])];
        if let Some(end) = end_of_user(link) {
            clean.push_str(SECRET);
            index = start + end;
        }
    }
    clean + &line[index..]
}

/// Where the `@` after the user and the password of a link is.
fn end_of_user(link: &str) -> Option<usize> {
    let computer = &link[..link.find('/').unwrap_or(link.len())];
    let port = computer.rsplit_once(':').map_or("", |(_, port)| port);
    // A password with a `/`
    let is_port = port.chars().all(|letter| letter.is_ascii_digit());
    let rest = if is_port { None } else { link.find('@') };
    computer.rfind('@').or(rest)
}

/// The length of the word at the start of a text. A line can be one huge word.
fn word_after(text: &str) -> usize {
    let is_near =
        |(_, letter): &(usize, char)| !letter.is_whitespace() && !"\"'<>".contains(*letter);
    let mut letters = text.char_indices().take(LONGEST_LINK);
    let mut last = letters.by_ref().take_while(is_near).last();
    last.take()
        .map_or(0, |(index, letter)| index + letter.len_utf8())
}

fn without_secrets(line: &str) -> String {
    let is_word = |letter: char| letter.is_ascii_alphanumeric() || "-_.".contains(letter);
    let mut clean = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find(is_word) {
        let length = rest[start..].find(|letter| !is_word(letter));
        let (word, after) = rest.split_at(length.map_or(rest.len(), |length| start + length));
        clean.push_str(word);
        rest = after;
        if let Some(value) = secret_after(&word[start..], after) {
            clean.push_str(&after[..value.start]);
            clean.push_str(SECRET);
            rest = &after[value.end..];
        }
    }
    clean + rest
}

fn is_secret(name: &str) -> bool {
    let small = name.to_ascii_lowercase();
    if SECRETS.iter().any(|secret| small.contains(secret)) {
        return true;
    }
    if !SHORT_SECRETS.iter().any(|secret| small.contains(secret)) {
        return false;
    }
    // `db-pass`, `db.pass` and `dbPass` have the same parts
    let mut parts = String::new();
    let mut is_after_small = false;
    for letter in name.chars() {
        if is_after_small && letter.is_ascii_uppercase() {
            parts.push(' ');
        }
        is_after_small = letter.is_ascii_lowercase();
        parts.push(if "-_.".contains(letter) { ' ' } else { letter });
    }
    let parts = parts.to_ascii_lowercase();
    parts.split(' ').any(|part| {
        let is_other = OTHER_WORDS.iter().any(|word| part.ends_with(word));
        SHORT_SECRETS.contains(&part) || (part.ends_with("pass") && !is_other)
    })
}

/// Where the value of a secret option is in the text after its name.
fn secret_after(name: &str, after: &str) -> Option<Range<usize>> {
    let is_secret = is_secret(name);
    let is_option = name.starts_with('-');
    let is_flag = is_secret && is_option && after.starts_with(' ');
    let value = if is_flag || name.eq_ignore_ascii_case("bearer") {
        after
    } else {
        // `TokenException: the reason` and `Token.java:55` say what failed
        let small = name.to_ascii_lowercase();
        let is_code = [".java", "exception", "error"].map(|end| small.ends_with(end));
        if !is_secret || is_code.contains(&true) {
            return None;
        }
        let text = after.strip_prefix(['"', '\'']).unwrap_or(after);
        let value = text.trim_start().strip_prefix(['=', ':'])?;
        if value.starts_with(':') {
            return None;
        }
        value
    }
    .trim_start();
    let start = after.len() - value.len();
    let length = match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].find(quote).map_or(value.len(), |end| end + 2),
        // After an option of Java there are others
        _ if is_option => value.find(char::is_whitespace).unwrap_or(value.len()),
        // A password can have spaces
        _ => value.len(),
    };
    Some(start..start + length)
}

fn without_addresses(line: &str) -> String {
    let is_long = |letter: char| letter.is_ascii_hexdigit() || ":.".contains(letter);
    let is_short = |letter: char| letter.is_ascii_digit() || letter == '.';
    replace_runs(
        &replace_runs(line, is_long, long_address),
        is_short,
        short_address,
    )
}

/// Looks for an address in each piece of a line that only has some letters. `find` gets the line and
/// where the piece is in it, and answers with the place of the address in the piece.
fn replace_runs(
    line: &str,
    is_part: fn(char) -> bool,
    find: fn(&str, Range<usize>) -> Option<Range<usize>>,
) -> String {
    let mut clean = String::with_capacity(line.len());
    let mut index = 0;
    while let Some(found) = line[index..].find(is_part) {
        let start = index + found;
        let length = line[start..].find(|letter| !is_part(letter));
        let end = length.map_or(line.len(), |length| start + length);
        let run = &line[start..end];
        clean.push_str(&line[index..start]);
        if let Some(address) = find(line, start..end) {
            clean.push_str(&run[..address.start]);
            clean.push_str(ADDRESS);
            clean.push_str(&run[address.end..]);
        } else {
            clean.push_str(run);
        }
        index = end;
    }
    clean + &line[index..]
}

fn long_address(line: &str, place: Range<usize>) -> Option<Range<usize>> {
    let run = &line[place.clone()];
    let is_empty = !run.contains(|letter: char| letter.is_ascii_hexdigit());
    // `Foo::bad` is a name in a program
    let is_name =
        run.starts_with("::") && line[..place.start].ends_with(|one: char| one.is_alphanumeric());
    if is_empty || is_name {
        return None;
    }
    let start = usize::from(run.starts_with(':') && !run.starts_with("::"));
    // After it there can be the end of a sentence, or a port, which old versions of Java write
    // without brackets
    let ends = [
        run.len(),
        run.trim_end_matches('.').len(),
        run.trim_end_matches([':', '.']).len(),
        run.rfind(':').unwrap_or_default(),
    ];
    let is_address = |end: &usize| {
        let address = run.get(start..*end);
        address.is_some_and(|address| address.parse::<Ipv6Addr>().is_ok())
    };
    ends.into_iter().find(is_address).map(|end| start..end)
}

fn short_address(line: &str, place: Range<usize>) -> Option<Range<usize>> {
    let run = &line[place.clone()];
    let address = run.trim_matches('.');
    address.parse::<Ipv4Addr>().ok()?;
    let before = &line[..place.start];
    // Some mods have a version such as 15.2.0.27. It is in the name of their file, or between bars
    // in the list of the report, and who helps needs it.
    if before.ends_with('|') || is_in_a_jar(line, place) {
        return None;
    }
    let start = run.find(address)?;
    Some(start..start + address.len())
}

/// Whether the word around a place is the name of a `.jar` file, and not a link.
fn is_in_a_jar(line: &str, place: Range<usize>) -> bool {
    let is_near = |(_, letter): &(usize, char)| !letter.is_whitespace();
    let before = line[..place.start].char_indices().rev();
    let start = before.take(LONGEST_WORD).take_while(is_near).last();
    let after = line[place.end..].char_indices();
    let end = after.take(LONGEST_WORD).take_while(is_near).last();
    let end = end.map_or(0, |(index, letter)| index + letter.len_utf8());
    let word = &line[start.map_or(place.start, |(index, _)| index)..place.end + end];
    word.contains(".jar") && !word.contains("://")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(line: &str) -> String {
        redact(line, None).trim_end_matches('\n').to_owned()
    }

    #[test]
    fn hides_the_addresses() {
        for (line, expected) in [
            (
                "Steve[/203.0.113.5:51234] logged in",
                "Steve[/<ip>:51234] logged in",
            ),
            ("Can't bind to 192.168.1.20.", "Can't bind to <ip>."),
            (
                "from 10.0.0.1,10.0.0.2 and /0.0.0.0:25565",
                "from <ip>,<ip> and /<ip>:25565",
            ),
            (
                "Alex[/[2001:db8:0:0:0:0:0:1]:51234] logged in",
                "Alex[/[<ip>]:51234] logged in",
            ),
            // Java 8 writes it without brackets
            (
                "Alex[/2001:db8:0:0:0:0:0:1:51234] logged in",
                "Alex[/<ip>:51234] logged in",
            ),
            (
                "address:2001:db8::1:51234, fe80::1c2b%eth0 and ::1.",
                "address:<ip>:51234, <ip>%eth0 and <ip>.",
            ),
            ("::ffff:203.0.113.5 left", "<ip> left"),
            ("http://203.0.113.5/mod.jar", "http://<ip>/mod.jar"),
        ] {
            assert_eq!(clean(line), expected);
        }
    }

    #[test]
    fn keeps_what_only_looks_like_an_address() {
        for line in [
            "Time: 2026-12-31 18:20:33",
            "[18:20:33] [Server thread/INFO]: Done (12.345s)!",
            "Minecraft Version: 1.20.1, 47.4.10",
            "\t\tjei-1.20.1-forge-15.2.0.27.jar |Just Enough Items |jei |15.2.0.27 |",
            "\tat mezz.jei.Foo.bar(Foo.java:12) ~[jei-1.20.1-15.2.0.27.jar%23245!/:15.2.0.27]",
            "Manifest: a1:d4:5e:04:4f:d3:d6:e0:7b:37:97:cf:77:b0:de:ad:4a:47:ce:8c",
            "\tat Foo::bad and std :: net, 999.1.1.1, 1.2.3.4.5",
        ] {
            assert_eq!(clean(line), line);
        }
    }

    #[test]
    fn hides_the_name_of_the_user_in_the_paths() {
        for (line, expected) in [
            (
                r"Exception reading C:\Users\Ana Díaz\Desktop\bmc4\world\level.dat",
                r"Exception reading C:\Users\<user>\Desktop\bmc4\world\level.dat",
            ),
            (
                "Mod File: /c:/users/Jos%C3%A9/mods/a.jar",
                "Mod File: /c:/users/<user>/mods/a.jar",
            ),
            (
                r#""C:\\Users\\ana\\a.txt" and D:\Users\eva\b"#,
                r#""C:\\Users\\<user>\\a.txt" and D:\Users\<user>\b"#,
            ),
            ("in /home/ana/server/logs", "in /home/<user>/server/logs"),
            (
                r"The folder is C:\Users\Ana Díaz",
                r"The folder is C:\Users\<user>",
            ),
            ("/home/", "/home/"),
        ] {
            assert_eq!(clean(line), expected);
        }
        let hide = |line, home| redact(line, Some(Path::new(home)));
        assert_eq!(hide("in /srv/ana/a", "/srv/ana"), "in <user>/a\n");
        assert_eq!(hide("in /srv/anabel", "/srv/ana"), "in /srv/anabel\n");
        #[cfg(windows)]
        assert_eq!(hide("/D:/Ana/a", r"D:\Ana"), "/<user>/a\n");
        assert_eq!(
            hide("a/b/c", "/"),
            "a/b/c\n",
            "the whole disk is not a home"
        );
    }

    #[test]
    fn hides_the_passwords_and_the_tokens() {
        for (line, expected) in [
            ("rcon.password=my long pass", "rcon.password=<hidden>"),
            (
                "[18:20:33] [main/INFO]: rcon.password=my pass",
                "[18:20:33] [main/INFO]: rcon.password=<hidden>",
            ),
            (
                r#"{"discordToken": "abc def", "a": 1}"#,
                r#"{"discordToken": <hidden>, "a": 1}"#,
            ),
            (
                "JVM Flags: 3 total; -Dmy.secret=abc -Xmx4G",
                "JVM Flags: 3 total; -Dmy.secret=<hidden> -Xmx4G",
            ),
            (
                "Launched with --accessToken eyJ.abc --version 1",
                "Launched with --accessToken <hidden> --version 1",
            ),
            (
                "Authorization: Bearer eyJ.abc",
                "Authorization: Bearer <hidden>",
            ),
        ] {
            assert_eq!(clean(line), expected);
        }
        for line in [
            "com.foo.BadTokenException: Cannot parse the file",
            "\tat com.foo.TokenReader.read(TokenReader.java:55)",
            "Token::parse, a token and a password",
            "rcon.password=",
        ] {
            assert_eq!(clean(line), line);
        }
    }

    #[test]
    fn hides_what_the_players_write_in_their_commands() {
        for command in ["/login hunter2", "/register hunter2 hunter2"] {
            let line = format!("[18:20:33 INFO]: Steve issued server command: {command}");
            let expected = "[18:20:33 INFO]: Steve issued server command: <hidden>";
            assert_eq!(clean(&line), expected);
        }
        for (line, expected) in [
            (
                "[18:20:33 ERROR]: Command exception: /login hunter2",
                "[18:20:33 ERROR]: Command exception: <hidden>",
            ),
            (
                "org.bukkit.command.CommandException: Unhandled exception executing 'login hunter2' in plugin A",
                "org.bukkit.command.CommandException: Unhandled exception executing '<hidden>",
            ),
        ] {
            assert_eq!(clean(line), expected);
        }
    }

    #[test]
    fn hides_the_secrets_of_links_and_short_names() {
        for (line, expected) in [
            (
                "Webhook: https://discord.com/api/webhooks/123456/AbC-ghi, ok",
                "Webhook: https://discord.com/api/webhooks/<hidden> ok",
            ),
            (
                "jdbc:mysql://root:hunter2@db.example/luckperms",
                "jdbc:mysql://<hidden>@db.example/luckperms",
            ),
            (
                "jdbc:mysql://root:hun/ter2@db.example/luckperms",
                "jdbc:mysql://<hidden>@db.example/luckperms",
            ),
            ("https://example.com/@ana", "https://example.com/@ana"),
            (
                "http://localhost:8123/@ana ftp://a:b@c",
                "http://localhost:8123/@ana ftp://<hidden>@c",
            ),
            (
                "for URL: https://api.telegram.org/bot123456:AAH-hunter2/sendMessage",
                "for URL: https://api.telegram.org/bot<hidden>",
            ),
            (
                "discord.com/api/webhooks/1/hunter2 failed",
                "discord.com/api/webhooks/<hidden> failed",
            ),
            ("mysqlpass=hunter2", "mysqlpass=<hidden>"),
            ("the userpass: hunter2", "the userpass: <hidden>"),
            ("Config password: my long pass", "Config password: <hidden>"),
            ("db-pass=hunter2", "db-pass=<hidden>"),
            ("the pwd: hunter2 a", "the pwd: <hidden>"),
            ("mysqlPass = hunter2", "mysqlPass = <hidden>"),
            ("in /media/ana/Datos/one", "in /media/<user>/Datos/one"),
            (
                "in /run/media/ana/Datos/one",
                "in /run/media/<user>/Datos/one",
            ),
            (
                "compass: 4, passengers=2, bypass=true, item.recovery_compass=1",
                "compass: 4, passengers=2, bypass=true, item.recovery_compass=1",
            ),
        ] {
            assert_eq!(clean(line), expected);
        }
    }

    #[test]
    fn a_huge_line_takes_no_time() {
        let start = std::time::Instant::now();
        for piece in [
            "/home/a",
            "1.2.3.4,",
            "::1,",
            "token=a ",
            "//",
            "a:",
            "://a:b",
            "-pass= ",
            "/webhooks/",
        ] {
            let line = piece.repeat((1 << 18) / piece.len());
            assert!(!redact(&line, Some(Path::new("/srv/ana"))).is_empty());
        }
        assert!(start.elapsed().as_secs() < 20);
    }
}
