use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;

use crate::version::numbers;

const LIMIT: Duration = Duration::from_millis(500);

/// A server with many mods lists all of them in its answer.
const LONGEST_ANSWER: usize = 4 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Players {
    pub online: u32,
    pub max: u32,
    /// The server gives only some names, and its owner can hide them.
    pub names: Vec<String>,
}

/// How a version of the game asks a server for its status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Question {
    /// Until 1.3
    Byte,
    /// From 1.4 to 1.6
    Bytes,
    #[default]
    Packet,
}

impl Question {
    /// A server that gets the question of another version fills its console with errors.
    pub fn of(version: Option<&str>) -> Self {
        let version = version.map(numbers).unwrap_or_default();
        match version[..] {
            [1, ..4, ..] => Self::Byte,
            [1, 4..7, ..] => Self::Bytes,
            _ => Self::Packet,
        }
    }
}

/// Asks for the status, as the server list of the game does. The error means that there is no
/// answer. A server opens its port before it loads the world, but it only answers when players
/// can join. Not every answer says how many there are.
pub fn ask(address: SocketAddr) -> io::Result<Option<Players>> {
    Ok(read_players(&status(address)?["players"]))
}

/// Without the number of players, the rest says nothing. Zero would say that nobody plays.
fn read_players(players: &Value) -> Option<Players> {
    let number = |name: &str| u32::try_from(players[name].as_u64()?).ok();
    let names = players["sample"].as_array().into_iter().flatten();
    Some(Players {
        online: number("online")?,
        max: number("max").unwrap_or_default(),
        names: names
            .filter_map(|player| player["name"].as_str().map(str::to_owned))
            .collect(),
    })
}

/// The whole answer of a server to the server list.
pub fn status(address: SocketAddr) -> io::Result<Value> {
    let answer = read_status(address)?;
    if !answer.starts_with(b"{") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Some servers send an answer that is not complete, and players can still join
    Ok(serde_json::from_slice(&answer).unwrap_or_default())
}

/// Asks a server from before 1.7. It does not say the names of the players.
/// <https://minecraft.wiki/w/Java_Edition_protocol/Server_List_Ping>
pub fn ask_old(address: SocketAddr, question: Question) -> io::Result<Players> {
    let mut message = vec![0xfe];
    if question != Question::Byte {
        // 1.6 waits for the rest, which has the host and the port. The ones before do not read it.
        let host = old_text("localhost");
        let length = host.len() as u16 + 5;
        message.extend([1, 0xfa]);
        message.extend(old_text("MC|PingHost"));
        message.extend(length.to_be_bytes());
        message.push(78);
        message.extend(host);
        message.extend(u32::from(address.port()).to_be_bytes());
    }
    let mut stream = TcpStream::connect_timeout(&address, LIMIT)?;
    stream.set_write_timeout(Some(LIMIT))?;
    stream.write_all(&message)?;

    // The answer is packet 255, the number of letters, and the text
    let mut stream = Limited {
        stream,
        deadline: Instant::now() + LIMIT,
    };
    let mut start = [0; 3];
    stream.read_exact(&mut start)?;
    let [packet, length @ ..] = start;
    if packet != 0xff {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = vec![0; usize::from(u16::from_be_bytes(length)) * 2];
    stream.read_exact(&mut text)?;
    let (letters, _) = text.as_chunks();
    let letters = letters.iter().map(|pair| u16::from_be_bytes(*pair));
    let text: String = char::decode_utf16(letters)
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    read_old_players(&text).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// A length in letters, and the text with two bytes for each one.
fn old_text(text: &str) -> Vec<u8> {
    let letters: Vec<u16> = text.encode_utf16().collect();
    let length = letters.len() as u16;
    let all = std::iter::once(length).chain(letters);
    all.flat_map(u16::to_be_bytes).collect()
}

/// The two last parts are the players inside and the most that fit. The message of the server goes
/// before them, and it can have any sign.
fn read_old_players(answer: &str) -> Option<Players> {
    let end = if answer.starts_with("§1\0") {
        '\0'
    } else {
        '§'
    };
    let mut parts = answer.rsplit(end);
    let max = parts.next()?.parse().ok()?;
    let online = parts.next()?.parse().ok()?;
    Some(Players {
        online,
        max,
        names: Vec::new(),
    })
}

pub fn port_is_open(address: SocketAddr) -> bool {
    TcpStream::connect_timeout(&address, LIMIT).is_ok()
}

// https://minecraft.wiki/w/Java_Edition_protocol/Server_List_Ping
fn read_status(address: SocketAddr) -> io::Result<Vec<u8>> {
    const HOST: &[u8] = b"localhost";
    let mut stream = TcpStream::connect_timeout(&address, LIMIT)?;
    stream.set_write_timeout(Some(LIMIT))?;

    // Packet 0, protocol 0, host, port, and 1 to ask for the status
    let mut handshake = vec![0, 0, HOST.len() as u8];
    handshake.extend(HOST);
    handshake.extend(address.port().to_be_bytes());
    handshake.push(1);
    let mut message = vec![handshake.len() as u8];
    message.extend(handshake);
    message.extend([1, 0]);
    stream.write_all(&message)?;

    // The answer is its length, packet 0, the length of the text, and the text, which is JSON
    let mut stream = Limited {
        stream,
        deadline: Instant::now() + LIMIT,
    };
    read_length(&mut stream)?;
    let mut packet = [0];
    stream.read_exact(&mut packet)?;
    let length = read_length(&mut stream)?;
    if packet != [0] || length > LONGEST_ANSWER {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = vec![0; length];
    stream.read_exact(&mut text)?;
    Ok(text)
}

/// A length has groups of 7 bits, and all of them except the last one have the first bit on.
fn read_length(stream: &mut impl Read) -> io::Result<usize> {
    let mut length = 0;
    for group in 0..5 {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        length |= usize::from(byte[0] & 0x7f) << (7 * group);
        if byte[0] & 0x80 == 0 {
            return Ok(length);
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

/// A program that answers very slowly must not block the app.
struct Limited {
    stream: TcpStream,
    deadline: Instant,
}

impl Read for Limited {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;
    use crate::status::tests::accept;

    #[test]
    fn a_program_that_is_not_minecraft_does_not_count_and_does_not_block() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            // The first one repeats what it receives, and the second one never ends
            let mut message = [0; 18];
            let mut echo = accept(&listener, &mut message);
            echo.write_all(&message).unwrap();
            let mut endless = accept(&listener, &mut message);
            while endless.write_all(&[0x80]).is_ok() {
                thread::sleep(Duration::from_millis(50));
            }
        });
        assert!(ask(address).is_err());
        let start = Instant::now();
        assert!(ask(address).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn asks_an_old_server_as_its_game_did() {
        // What the real servers answered
        let new = |parts: [&str; 6]| parts.join("\0");
        for (version, answer, players) in [
            ("1.2.5", "A Minecraft Server§0§20".into(), (0, 20)),
            ("1.3.2", "§1 § and more§3§8".into(), (3, 8)),
            (
                "1.4.7",
                new(["§1", "51", "1.4.7", "A Minecraft Server", "2", "20"]),
                (2, 20),
            ),
            (
                "1.6.4",
                new(["§1", "78", "1.6.4", "A § Server", "0", "20"]),
                (0, 20),
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut asked = vec![0; 64];
                let length = stream.read(&mut asked).unwrap();
                stream.write_all(&[0xff]).unwrap();
                stream.write_all(&old_text(&answer)).unwrap();
                asked[..length].to_vec()
            });
            let found = ask_old(address, Question::of(Some(version))).unwrap();
            assert_eq!((found.online, found.max), players, "{version}");
            let asked = server.join().unwrap();
            let port = address.port().to_be_bytes();
            if players.1 == 8 || version == "1.2.5" {
                assert_eq!(asked, [0xfe]);
            } else {
                assert_eq!(asked[..3], [0xfe, 1, 0xfa]);
                // The rest of the message: 7 bytes and two for each letter of the host
                assert_eq!(asked[27..30], [0, 25, 78]);
                assert_eq!(asked[asked.len() - 2..], port);
            }
        }
        assert_eq!(Question::of(Some("1.7.2")), Question::Packet);
        assert_eq!(Question::of(Some("26.4.1")), Question::Packet);
        assert_eq!(Question::of(None), Question::Packet);
        assert_eq!(read_old_players("§1\0"), None);
        assert_eq!(read_old_players("hello"), None);
    }

    #[test]
    fn reads_the_players() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            let icon = "x".repeat(20_000);
            let text = format!(
                r#"{{"favicon":"{icon}","players":{{"max":20,"online":2,"sample":[{{"name":"Ana"}},{{"id":1}}]}}}}"#
            );
            let length = |number: usize| {
                let [low, middle, high] = [number, number >> 7, number >> 14].map(|n| n as u8);
                [low | 0x80, middle | 0x80, high & 0x7f]
            };
            let mut stream = accept(&listener, &mut [0; 18]);
            stream.write_all(&length(text.len() + 4)).unwrap();
            stream.write_all(&[0]).unwrap();
            stream.write_all(&length(text.len())).unwrap();
            stream.write_all(text.as_bytes()).unwrap();
        });
        assert_eq!(
            ask(address).unwrap(),
            Some(Players {
                online: 2,
                max: 20,
                names: vec!["Ana".into()]
            })
        );
    }

    #[test]
    fn an_answer_without_a_number_does_not_mean_nobody() {
        for text in [
            "{}",
            r#"{"players":{"online":2,"#,
            r#"{"players":{"max":20}}"#,
            r#"{"players":{"max":20,"online":-1}}"#,
            r#"{"players":{"max":20,"online":"2"}}"#,
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let length = text.len() as u8;
            thread::spawn(move || {
                let mut stream = accept(&listener, &mut [0; 18]);
                stream.write_all(&[length + 2, 0, length]).unwrap();
                stream.write_all(text.as_bytes()).unwrap();
            });
            assert_eq!(ask(address).unwrap(), None, "{text}");
        }
    }
}
