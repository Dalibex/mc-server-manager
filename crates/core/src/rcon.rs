use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

use crate::{Server, properties};

const LIMIT: Duration = Duration::from_secs(5);
const LOG_IN: i32 = 3;
const COMMAND: i32 = 2;
/// The game cuts a long answer in pieces of this many letters.
const LONGEST_TEXT: usize = 4096;
/// The game closes the connection if a request, with its numbers, does not fit in its buffer.
const LONGEST_REQUEST: usize = 1460;
/// After a full piece, nothing tells whether another one comes.
const NEXT_PIECE: Duration = Duration::from_secs(1);
/// The interface explains it. The command can have run, so nobody should repeat it blindly.
const NO_ANSWER: &str = "code:noAnswer";

/// Whether the command has not reached the server, because the app could not even log in.
pub fn never_arrived(error: &io::Error) -> bool {
    error.to_string() != NO_ANSWER
}

/// The remote console of a server. It has no `Debug`, so that the password cannot reach a log.
#[derive(Clone)]
pub struct Rcon {
    address: SocketAddr,
    password: String,
}

impl Rcon {
    /// Reads it from a server without Docker, if its owner turned it on.
    pub fn of(server: &Server) -> Option<Self> {
        let text = properties::read(&server.path);
        let password = properties::get(&text, "rcon.password").filter(|text| !text.is_empty())?;
        // As the game does, which accepts `TRUE`
        let is_on = properties::get(&text, "enable-rcon")
            .is_some_and(|value| value.eq_ignore_ascii_case("true"));
        if !is_on {
            return None;
        }
        let port = properties::get(&text, "rcon.port")
            .and_then(|port| port.parse().ok())
            .unwrap_or(25575);
        let ip = properties::get(&text, "server-ip")
            .and_then(|ip| ip.parse().ok())
            .filter(|ip: &IpAddr| !ip.is_unspecified())
            .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        Some(Self {
            address: SocketAddr::new(ip, port),
            password: properties::unescape(password),
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Sends a command without waiting for its result.
    pub fn send(&self, command: &str) -> io::Result<()> {
        self.log_in()
            .and_then(|mut stream| write_packet(&mut stream, COMMAND, command))
    }

    /// Sends a command and returns the answer of the server.
    pub fn run(&self, command: &str, limit: Duration) -> io::Result<String> {
        if !fits(command) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        ask(self.log_in()?, command, limit)
    }

    /// The same, or nothing if the server did not let the app in or the command is too long. The
    /// command has not reached the server in that case, so it can go another way without running
    /// twice.
    pub fn try_run(&self, command: &str, limit: Duration) -> io::Result<Option<String>> {
        if !fits(command) {
            return Ok(None);
        }
        match self.log_in() {
            Ok(stream) => ask(stream, command, limit).map(Some),
            Err(_) => Ok(None),
        }
    }

    fn log_in(&self) -> io::Result<TcpStream> {
        let mut stream = TcpStream::connect_timeout(&self.address, LIMIT)?;
        stream.set_read_timeout(Some(LIMIT))?;
        stream.set_write_timeout(Some(LIMIT))?;
        write_packet(&mut stream, LOG_IN, &self.password)?;
        // The number is -1 when the password is wrong
        if read_packet(&mut stream)?.0 != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(stream)
    }
}

/// Three numbers come before the text, and two zeros after it.
fn fits(command: &str) -> bool {
    command.len() + 14 <= LONGEST_REQUEST
}

fn ask(mut stream: TcpStream, command: &str, limit: Duration) -> io::Result<String> {
    stream.set_read_timeout(Some(limit))?;
    write_packet(&mut stream, COMMAND, command)?;
    let mut answer = Vec::new();
    loop {
        match read_packet(&mut stream) {
            Ok((_, text)) => {
                answer.extend(&text);
                // A long answer arrives in several packets, and the last one is usually not full
                if text.len() < LONGEST_TEXT {
                    break;
                }
                stream.set_read_timeout(Some(NEXT_PIECE))?;
            }
            Err(_) if !answer.is_empty() => break,
            Err(_) => return Err(io::Error::other(NO_ANSWER)),
        }
    }
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

// https://minecraft.wiki/w/RCON
fn write_packet(stream: &mut TcpStream, kind: i32, text: &str) -> io::Result<()> {
    let length = i32::try_from(text.len() + 10).map_err(io::Error::other)?;
    let mut packet = Vec::new();
    for number in [length, 1, kind] {
        packet.extend(number.to_le_bytes());
    }
    packet.extend(text.as_bytes());
    packet.extend([0, 0]);
    stream.write_all(&packet)
}

/// Returns the number of the packet and its text.
fn read_packet(stream: &mut TcpStream) -> io::Result<(i32, Vec<u8>)> {
    let mut number = [0; 4];
    stream.read_exact(&mut number)?;
    let length = usize::try_from(i32::from_le_bytes(number)).unwrap_or(0);
    // Two numbers before the text, and two zeros after it
    // Each letter has four bytes at most
    if !(10..=4 * LONGEST_TEXT + 10).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut packet = vec![0; length];
    stream.read_exact(&mut packet)?;
    number.copy_from_slice(&packet[..4]);
    Ok((i32::from_le_bytes(number), packet[8..length - 2].to_vec()))
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread, time::Instant};

    use super::*;

    /// A game that lets the app in and sends these pieces as the answer of a command.
    fn game(pieces: Vec<String>) -> (Rcon, thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let game = thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            read_packet(&mut stream).unwrap();
            write_packet(&mut stream, COMMAND, "").unwrap();
            let Ok((_, command)) = read_packet(&mut stream) else {
                return Vec::new();
            };
            for piece in pieces {
                write_packet(&mut stream, 0, &piece).unwrap();
            }
            // The connection stays open, as in the game
            let _ = stream.read(&mut [0]);
            command
        });
        let password = "secret".to_owned();
        (Rcon { address, password }, game)
    }

    #[test]
    fn joins_the_pieces_of_a_long_answer() {
        let long = "ñ".repeat(LONGEST_TEXT);
        let (rcon, _game) = game(vec![long.clone(), "end".into()]);
        let answer = rcon.run("help", Duration::from_secs(9)).unwrap();
        assert_eq!(answer, long + "end");

        // Nothing comes after a last piece that is full
        let full = "a".repeat(LONGEST_TEXT);
        let (rcon, _game) = game(vec![full.clone()]);
        let start = Instant::now();
        assert_eq!(rcon.run("help", Duration::from_secs(30)).unwrap(), full);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn does_not_send_what_the_game_cannot_read() {
        let command = format!("say {}", "a".repeat(LONGEST_REQUEST));
        let (rcon, _game) = game(Vec::new());
        assert_eq!(rcon.try_run(&command, LIMIT).unwrap(), None);
        let error = rcon.run(&command, LIMIT).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn says_when_a_command_was_sent_but_nobody_answered() {
        let (rcon, _game) = game(Vec::new());
        let error = rcon
            .try_run("restart", Duration::from_millis(100))
            .unwrap_err();
        assert_eq!(error.to_string(), NO_ANSWER);
    }
}
