use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_millis(500);

/// Asks for the status, as the server list of the game does.
/// A server opens its port before it loads the world, but it only answers when players can join.
pub fn answers(address: SocketAddr) -> bool {
    ask(address).unwrap_or(false)
}

pub fn port_is_open(address: SocketAddr) -> bool {
    TcpStream::connect_timeout(&address, LIMIT).is_ok()
}

// https://minecraft.wiki/w/Java_Edition_protocol/Server_List_Ping
fn ask(address: SocketAddr) -> io::Result<bool> {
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
    let deadline = Instant::now() + LIMIT;
    let mut next = || {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        let mut byte = [0];
        stream.set_read_timeout(Some(left))?;
        stream.read_exact(&mut byte)?;
        Ok(byte[0])
    };
    skip_length(&mut next)?;
    let packet = next()?;
    skip_length(&mut next)?;
    Ok(packet == 0 && next()? == b'{')
}

/// A length has up to 5 bytes. All of them except the last one have the first bit on.
fn skip_length(next: &mut impl FnMut() -> io::Result<u8>) -> io::Result<()> {
    for _ in 0..5 {
        if next()? & 0x80 == 0 {
            return Ok(());
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    #[test]
    fn a_program_that_is_not_minecraft_does_not_count_and_does_not_block() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            // The first one repeats what it receives, and the second one never ends
            let (mut echo, _) = listener.accept().unwrap();
            let mut message = [0; 17];
            echo.read_exact(&mut message).unwrap();
            echo.write_all(&message).unwrap();
            let (mut endless, _) = listener.accept().unwrap();
            while endless.write_all(&[0x80]).is_ok() {
                thread::sleep(Duration::from_millis(50));
            }
        });
        assert!(!answers(address));
        let start = Instant::now();
        assert!(!answers(address));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
