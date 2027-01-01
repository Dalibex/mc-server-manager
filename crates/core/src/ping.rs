use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;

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
