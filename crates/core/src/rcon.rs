use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

use crate::{Server, properties};

const LIMIT: Duration = Duration::from_secs(5);
const LOG_IN: i32 = 3;
const COMMAND: i32 = 2;

/// The remote console of a server. It has no `Debug`, so that the password cannot reach a log.
pub struct Rcon {
    address: SocketAddr,
    password: String,
}

impl Rcon {
    /// Reads it from a server without Docker, if its owner turned it on.
    pub fn of(server: &Server) -> Option<Self> {
        let text = properties::read(&server.path);
        let password = properties::get(&text, "rcon.password").filter(|text| !text.is_empty())?;
        if properties::get(&text, "enable-rcon") != Some("true") {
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
            password: password.to_owned(),
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Sends a command without waiting for its result.
    pub fn send(&self, command: &str) -> io::Result<()> {
        let mut stream = TcpStream::connect_timeout(&self.address, LIMIT)?;
        stream.set_read_timeout(Some(LIMIT))?;
        stream.set_write_timeout(Some(LIMIT))?;
        write_packet(&mut stream, LOG_IN, &self.password)?;
        // The number is -1 when the password is wrong
        if read_packet(&mut stream)? != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        write_packet(&mut stream, COMMAND, command)
    }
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

/// Returns the number of the packet and discards the rest.
fn read_packet(stream: &mut TcpStream) -> io::Result<i32> {
    let mut number = [0; 4];
    stream.read_exact(&mut number)?;
    let length = i32::from_le_bytes(number);
    if !(10..=4096 + 10).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut packet = vec![0; length as usize];
    stream.read_exact(&mut packet)?;
    number.copy_from_slice(&packet[..4]);
    Ok(i32::from_le_bytes(number))
}
