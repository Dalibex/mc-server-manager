//! Whether a port of this computer is free.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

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
