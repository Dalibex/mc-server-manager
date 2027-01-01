//! Whether a port of this computer is free.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

use serde::Serialize;

use crate::Server;

/// The usual port of the game, and the last one that it accepts.
const USUAL: u16 = 25565;
const LAST: u16 = 65534;

/// Who has a port, for a new server that wants it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "camelCase")]
pub enum PortUser {
    Nobody,
    /// A server of the list, open or not.
    Server(String),
    Program,
    /// Linux only gives the first ports to the administrator, so a server without Docker cannot have
    /// them.
    System,
}

pub fn port_user(port: u16, servers: &[Server]) -> PortUser {
    if is_of_system(port) {
        return PortUser::System;
    }
    match servers.iter().find(|server| server.port == Some(port)) {
        Some(server) => PortUser::Server(server.name.clone()),
        None if is_in_use(port) => PortUser::Program,
        None => PortUser::Nobody,
    }
}

/// On Windows, the same error means that another program wants the port only for itself.
fn is_of_system(port: u16) -> bool {
    let is_denied = |error: io::Error| error.kind() == io::ErrorKind::PermissionDenied;
    cfg!(unix) && take((Ipv4Addr::LOCALHOST, port).into()).is_err_and(is_denied)
}

/// The first port that a new server can have for itself, from the usual one.
pub fn free_port(servers: &[Server]) -> Option<u16> {
    (USUAL..=LAST).find(|port| port_user(*port, servers) == PortUser::Nobody)
}

/// Whether a program of this computer has a port. It tries to take the port in each way that a
/// server can use, because Windows lets two programs share a port with different addresses. To
/// connect to a free port takes much longer.
pub fn is_in_use(port: u16) -> bool {
    let addresses = [
        IpAddr::from(Ipv4Addr::LOCALHOST),
        Ipv4Addr::UNSPECIFIED.into(),
        Ipv6Addr::UNSPECIFIED.into(),
    ];
    // Another error, such as a computer without IPv6, says nothing about the port. Windows denies the
    // permission when the other program wants the port only for itself.
    let is_taken = |error: io::Error| {
        let taken = [io::ErrorKind::AddrInUse, io::ErrorKind::PermissionDenied];
        taken.contains(&error.kind())
    };
    let mut addresses = addresses.into_iter();
    addresses.any(|address| take((address, port).into()).is_err_and(is_taken))
        || take_both(port).is_err_and(is_taken)
}

/// Takes a port for IPv4 and IPv6 at once, as Java does.
#[cfg(windows)]
fn take_both(port: u16) -> io::Result<windows::Taken> {
    windows::Taken::both(port)
}

/// Here the address `::` is already for both.
#[cfg(not(windows))]
fn take_both(_: u16) -> io::Result<()> {
    Ok(())
}

#[cfg(not(windows))]
fn take(address: SocketAddr) -> io::Result<std::net::TcpListener> {
    std::net::TcpListener::bind(address)
}

/// Takes an address without listening. The listener of `std` listens, and then Windows asks the user
/// whether the app may receive connections from the network, which it never does.
#[cfg(windows)]
fn take(address: SocketAddr) -> io::Result<windows::Taken> {
    windows::Taken::new(address)
}

#[cfg(windows)]
mod windows {
    use std::{
        io, mem,
        net::{Ipv6Addr, SocketAddr},
        sync::OnceLock,
    };

    use windows_sys::Win32::Networking::WinSock::{
        ADDRESS_FAMILY, AF_INET, AF_INET6, INVALID_SOCKET, IPPROTO_IPV6, IPPROTO_TCP, IPV6_V6ONLY,
        SOCK_STREAM, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, SOCKET, WSADATA, WSAGetLastError,
        WSAStartup, bind, closesocket, setsockopt, socket,
    };

    /// An address that nobody else can take until this is dropped.
    pub struct Taken(SOCKET);

    impl Taken {
        pub fn new(address: SocketAddr) -> io::Result<Self> {
            let taken = Self::open(&address)?;
            taken.take(address).map(|()| taken)
        }

        pub fn both(port: u16) -> io::Result<Self> {
            let address = (Ipv6Addr::UNSPECIFIED, port).into();
            let taken = Self::open(&address)?;
            let no = 0_i32.to_ne_bytes();
            // SAFETY: `no` lives longer than the call, with the size that the option has
            let result = unsafe {
                setsockopt(
                    taken.0,
                    IPPROTO_IPV6,
                    IPV6_V6ONLY,
                    no.as_ptr(),
                    no.len() as i32,
                )
            };
            if result != 0 {
                return Err(last_error());
            }
            taken.take(address).map(|()| taken)
        }

        fn open(address: &SocketAddr) -> io::Result<Self> {
            start()?;
            let family = family(address);
            // SAFETY: it only takes numbers, and `Taken` closes the result
            let taken = Self(unsafe { socket(family.into(), SOCK_STREAM, IPPROTO_TCP) });
            if taken.0 == INVALID_SOCKET {
                return Err(last_error());
            }
            Ok(taken)
        }

        fn take(&self, address: SocketAddr) -> io::Result<()> {
            let family = family(&address);
            match address {
                SocketAddr::V4(address) => {
                    let mut raw = SOCKADDR_IN {
                        sin_family: family,
                        sin_port: address.port().to_be(),
                        ..Default::default()
                    };
                    raw.sin_addr.S_un.S_addr = u32::from_ne_bytes(address.ip().octets());
                    self.bind(&raw)
                }
                SocketAddr::V6(address) => {
                    let mut raw = SOCKADDR_IN6 {
                        sin6_family: family,
                        sin6_port: address.port().to_be(),
                        ..Default::default()
                    };
                    raw.sin6_addr.u.Byte = address.ip().octets();
                    self.bind(&raw)
                }
            }
        }

        fn bind<T>(&self, address: &T) -> io::Result<()> {
            let length = i32::try_from(mem::size_of::<T>()).map_err(io::Error::other)?;
            // SAFETY: `address` is one of the two structures of Windows, with its own size
            let result = unsafe { bind(self.0, (&raw const *address).cast::<SOCKADDR>(), length) };
            if result == 0 {
                Ok(())
            } else {
                Err(last_error())
            }
        }
    }

    fn family(address: &SocketAddr) -> ADDRESS_FAMILY {
        if address.is_ipv4() { AF_INET } else { AF_INET6 }
    }

    impl Drop for Taken {
        fn drop(&mut self) {
            if self.0 != INVALID_SOCKET {
                // SAFETY: the socket belongs to this value, and nobody uses it after this
                unsafe { closesocket(self.0) };
            }
        }
    }

    /// Windows needs it once in each program. `std` does the same for its own sockets.
    fn start() -> io::Result<()> {
        static RESULT: OnceLock<i32> = OnceLock::new();
        let code = RESULT.get_or_init(|| {
            let mut data = WSADATA::default();
            // SAFETY: `data` lives longer than the call. The number is the version 2.2.
            unsafe { WSAStartup(0x202, &raw mut data) }
        });
        match code {
            0 => Ok(()),
            code => Err(io::Error::from_raw_os_error(*code)),
        }
    }

    fn last_error() -> io::Error {
        // SAFETY: it only reads the error of this thread
        io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::TcpListener,
        time::{Duration, Instant},
    };

    use super::*;

    /// Whether a port counts as in use while somebody has it, and as free right after that. Another
    /// test can take it in the meantime.
    fn notices(address: IpAddr) -> bool {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let Ok(taken) = take((address, port).into()) else {
            return false;
        };
        let was_in_use = is_in_use(port);
        drop(taken);
        let start = Instant::now();
        let is_free = !is_in_use(port);
        was_in_use && is_free && start.elapsed() < Duration::from_millis(200)
    }

    #[test]
    fn a_new_server_gets_a_port_that_nobody_has() {
        let root = tempfile::tempdir().unwrap();
        let create = |name: &str, port: u16| {
            let folder = root.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            let text = format!("server-port={port}\n");
            std::fs::write(folder.join("server.properties"), text).unwrap();
        };
        // Another program of this computer can have any port, so the test takes the first free one
        let first = free_port(&[]).unwrap();
        create("Closed", first);
        let servers = crate::scan(root.path()).unwrap();
        assert_eq!(
            port_user(first, &servers),
            PortUser::Server("Closed".into())
        );
        let next = free_port(&servers).unwrap();
        assert!(next > first);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let busy = listener.local_addr().unwrap().port();
        assert_eq!(port_user(busy, &servers), PortUser::Program);
    }

    #[test]
    fn linux_keeps_the_low_ports_for_itself() {
        let expected = match TcpListener::bind("127.0.0.1:81") {
            Err(error) if cfg!(unix) && error.kind() == io::ErrorKind::PermissionDenied => {
                PortUser::System
            }
            // The administrator can use them, and so can everybody on Windows
            Ok(_) => PortUser::Nobody,
            Err(_) => PortUser::Program,
        };
        assert_eq!(port_user(81, &[]), expected);
    }

    /// `src/api.ts` repeats these shapes by hand.
    #[test]
    fn the_interface_can_read_who_has_a_port() {
        let shape = |user: PortUser| serde_json::to_value(user).unwrap();
        assert_eq!(
            shape(PortUser::Nobody),
            serde_json::json!({ "kind": "nobody" })
        );
        assert_eq!(
            shape(PortUser::System),
            serde_json::json!({ "kind": "system" })
        );
        assert_eq!(
            shape(PortUser::Server("a".into())),
            serde_json::json!({ "kind": "server", "name": "a" })
        );
    }

    #[test]
    fn notices_a_port_in_use_at_once() {
        for address in ["127.0.0.1", "0.0.0.0", "::"] {
            let address = address.parse().unwrap();
            // A computer can have no IPv6
            if take((address, 0).into()).is_ok() {
                assert!((0..10).any(|_| notices(address)), "{address}");
            }
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(is_in_use(listener.local_addr().unwrap().port()));
    }
}
