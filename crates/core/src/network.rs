//! The networks that this computer is in, and the one where a server listens.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// An address for documentation, which no computer has. The way to it is the way to the internet.
const ELSEWHERE: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

/// From where a server accepts players.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Listens {
    /// From every network of this computer.
    #[default]
    Everywhere,
    /// Only through this address of the computer.
    At(IpAddr),
    /// The file has something that the app cannot read, such as a variable.
    Unknown,
}

impl Listens {
    /// Reads the address in a file, which can be empty.
    pub fn of(text: Option<&str>) -> Self {
        let text = text.unwrap_or_default().trim();
        if text.is_empty() {
            return Self::Everywhere;
        }
        if text.eq_ignore_ascii_case("localhost") {
            return Self::At(Ipv4Addr::LOCALHOST.into());
        }
        let plain = text.trim_start_matches('[').trim_end_matches(']');
        match plain.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
            Ok(ip) if ip.is_unspecified() => Self::Everywhere,
            Ok(ip) => Self::At(ip),
            Err(_) => Self::Unknown,
        }
    }

    /// Where this computer itself finds the server.
    pub fn from_here(self) -> IpAddr {
        match self {
            Self::At(ip) => ip,
            Self::Everywhere | Self::Unknown => Ipv4Addr::LOCALHOST.into(),
        }
    }

    pub fn is_only_here(self) -> bool {
        matches!(self, Self::At(ip) if ip.is_loopback())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A cable or Wi-Fi, or a bridge of the system over one of them.
    Home,
    /// Another device, such as a card for mobile internet.
    Device,
    /// A program made it, such as a VPN or Docker.
    Virtual,
}

/// A network adapter that is on.
#[derive(Debug, Clone)]
pub struct Adapter {
    /// As the system shows it.
    pub name: String,
    pub kind: Kind,
    pub is_hamachi: bool,
    /// Each one with the size of the part that its whole network shares, in bits.
    pub addresses: Vec<(Ipv4Addr, u32)>,
    /// The way out of its network.
    pub router: Option<Ipv4Addr>,
}

impl Adapter {
    /// The address that a router in a home gave to this computer, and that router.
    pub fn at_home(&self) -> Option<(Ipv4Addr, Ipv4Addr)> {
        let router = self.router.filter(Ipv4Addr::is_private)?;
        let shares = |ip: Ipv4Addr, size: u32| {
            let mask = u32::MAX.checked_shl(32 - size.min(32)).unwrap_or(0);
            ip != router && ip.to_bits() & mask == router.to_bits() & mask
        };
        let mut addresses = self.addresses.iter();
        let (ip, _) = addresses.find(|(ip, size)| ip.is_private() && shares(*ip, *size))?;
        (self.kind == Kind::Home).then_some((*ip, router))
    }

    pub fn has(&self, address: Ipv4Addr) -> bool {
        self.addresses.iter().any(|(ip, _)| *ip == address)
    }
}

/// The adapters that are on. Without an answer of the system, there are none.
pub fn adapters() -> Vec<Adapter> {
    system::adapters()
}

/// The address that this computer uses to go to the internet. A connected UDP socket only chooses
/// the way, and sends nothing.
pub fn way_out() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((ELSEWHERE, 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

#[cfg(windows)]
mod system {
    use std::{mem, net::Ipv4Addr, ptr};

    use windows_sys::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS},
        NetworkManagement::{
            IpHelper::{
                GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
                GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetIfEntry2,
                IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS},
    };

    use super::{Adapter, Kind};

    pub fn adapters() -> Vec<Adapter> {
        let flags = GAA_FLAG_INCLUDE_GATEWAYS
            | GAA_FLAG_SKIP_ANYCAST
            | GAA_FLAG_SKIP_MULTICAST
            | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 16 * 1024_u32;
        // The list can grow after Windows says how much it needs
        for _ in 0..3 {
            // Numbers of 64 bits, because the list needs that alignment
            let mut buffer = vec![0_u64; (size as usize).div_ceil(mem::size_of::<u64>())];
            let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            // SAFETY: the buffer has at least `size` bytes, and both live longer than the call
            let code = unsafe {
                GetAdaptersAddresses(AF_INET.into(), flags, ptr::null(), first, &raw mut size)
            };
            match code {
                // SAFETY: Windows has written the list in the buffer, which is still there
                ERROR_SUCCESS => return unsafe { read(first) },
                ERROR_BUFFER_OVERFLOW => {}
                _ => break,
            }
        }
        Vec::new()
    }

    /// # Safety
    ///
    /// `next` is null or the start of a list from `GetAdaptersAddresses`, whose memory lives longer
    /// than the call.
    unsafe fn read(mut next: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Adapter> {
        let mut adapters = Vec::new();
        // SAFETY: each one has the address of the next one, or null at the end
        while let Some(adapter) = unsafe { next.as_ref() } {
            next = adapter.Next;
            if adapter.OperStatus != IfOperStatusUp {
                continue;
            }
            let mut addresses = Vec::new();
            let mut address = adapter.FirstUnicastAddress.cast_const();
            // SAFETY: this list is in the same memory, and ends in the same way
            while let Some(found) = unsafe { address.as_ref() } {
                address = found.Next;
                // SAFETY: the address is in the same memory
                if let Some(ip) = unsafe { ipv4(&found.Address) } {
                    addresses.push((ip, found.OnLinkPrefixLength.into()));
                }
            }
            let mut router = None;
            let mut gateway = adapter.FirstGatewayAddress.cast_const();
            // SAFETY: the same as for the addresses
            while let Some(found) = unsafe { gateway.as_ref() } {
                gateway = found.Next;
                // SAFETY: the same as for the addresses
                router = router.or(unsafe { ipv4(&found.Address) });
            }
            // SAFETY: both are texts of Windows in the same memory, with a zero at the end
            let (name, description) =
                unsafe { (text(adapter.FriendlyName), text(adapter.Description)) };
            adapters.push(Adapter {
                kind: kind(adapter.IfType, is_device(adapter), &description),
                is_hamachi: super::names_hamachi(&name) || super::names_hamachi(&description),
                name,
                addresses,
                router,
            });
        }
        adapters
    }

    /// Hyper-V and the teams of network cards take the address of the real card.
    pub fn kind(if_type: u32, is_device: bool, description: &str) -> Kind {
        const OVER_A_CARD: [&str; 2] = [
            "Hyper-V Virtual Ethernet Adapter",
            "Microsoft Network Adapter Multiplexor",
        ];
        let is_network = matches!(if_type, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211);
        let is_over_a_card = OVER_A_CARD.iter().any(|name| description.starts_with(name));
        match (is_network, is_device) {
            (true, true) => Kind::Home,
            (true, false) if is_over_a_card => Kind::Home,
            (false, true) => Kind::Device,
            _ => Kind::Virtual,
        }
    }

    /// Whether Windows knows that it is a device and not a program.
    fn is_device(adapter: &IP_ADAPTER_ADDRESSES_LH) -> bool {
        /// `HardwareInterface`, the first of the flags.
        const DEVICE: u8 = 1;
        let mut row = MIB_IF_ROW2 {
            InterfaceLuid: adapter.Luid,
            ..Default::default()
        };
        // SAFETY: `row` lives longer than the call, and says which adapter it is
        let code = unsafe { GetIfEntry2(&raw mut row) };
        code == ERROR_SUCCESS && row.InterfaceAndOperStatusFlags._bitfield & DEVICE != 0
    }

    /// # Safety
    ///
    /// `address` comes from Windows, and what it leads to is still in memory.
    unsafe fn ipv4(address: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
        let size = usize::try_from(address.iSockaddrLength).ok()?;
        if address.lpSockaddr.is_null() || size < mem::size_of::<SOCKADDR_IN>() {
            return None;
        }
        // SAFETY: it is not null, and it has the size of this structure
        let raw = unsafe { address.lpSockaddr.cast::<SOCKADDR_IN>().read_unaligned() };
        // SAFETY: each part of this union is the same 4 bytes
        let bytes = unsafe { raw.sin_addr.S_un.S_addr }.to_ne_bytes();
        (raw.sin_family == AF_INET).then(|| bytes.into())
    }

    /// # Safety
    ///
    /// `text` is null, or a text with a zero at the end.
    unsafe fn text(text: *const u16) -> String {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: nothing is read after the zero
        let length = (0..).take_while(|place| unsafe { *text.add(*place) } != 0);
        // SAFETY: those letters have just been read
        let letters = unsafe { std::slice::from_raw_parts(text, length.count()) };
        String::from_utf16_lossy(letters)
    }
}

#[cfg(not(windows))]
mod system {
    use std::{fs, net::IpAddr, path::Path};

    use sysinfo::Networks;

    use super::Adapter;

    pub fn adapters() -> Vec<Adapter> {
        let Ok(networks) = Networks::new_with_refreshed_list() else {
            return Vec::new();
        };
        let routers = super::routers(&fs::read_to_string("/proc/net/route").unwrap_or_default());
        let mut adapters: Vec<_> = networks
            .iter()
            .map(|(name, network)| {
                let name = name.to_string_lossy().into_owned();
                let addresses = network.ip_networks().iter();
                Adapter {
                    kind: super::kind_on_linux(&Path::new("/sys/class/net").join(&name)),
                    // Hamachi gives it a short name here
                    is_hamachi: name == "ham0" || super::names_hamachi(&name),
                    addresses: addresses
                        .filter_map(|network| match network.addr {
                            IpAddr::V4(ip) => Some((ip, network.prefix.into())),
                            IpAddr::V6(_) => None,
                        })
                        .collect(),
                    router: routers
                        .iter()
                        .find(|(of, _)| *of == name)
                        .map(|(_, ip)| *ip),
                    name,
                }
            })
            .collect();
        // The system has them in no order
        adapters.sort_by(|one, other| one.name.cmp(&other.name));
        adapters
    }
}

fn names_hamachi(name: &str) -> bool {
    name.to_lowercase().contains("hamachi")
}

/// Reads the folder that Linux has for each adapter. Only a device has a `device` there. A bridge can
/// be over a real card, or belong to Docker, and then no router is behind it. A VLAN is always over
/// another adapter, and some routers need one.
#[cfg(any(test, not(windows)))]
fn kind_on_linux(folder: &std::path::Path) -> Kind {
    let text = |file: &str| std::fs::read_to_string(folder.join(file)).unwrap_or_default();
    let uevent = text("uevent");
    let is_a = |name: &str| uevent.lines().any(|line| line == format!("DEVTYPE={name}"));
    let is_network = text("type").trim() == "1" && !is_a("wwan");
    let has = |name: &str| folder.join(name).exists();
    match (has("device"), is_network) {
        (true, true) => Kind::Home,
        (true, false) => Kind::Device,
        (false, true) if has("bridge") || has("bonding") || is_a("vlan") => Kind::Home,
        (false, _) => Kind::Virtual,
    }
}

/// The router of each adapter in the table of Linux, first the ones that the system prefers. Its
/// columns are the adapter, the destination, the router, the flags, two counters, the metric and the
/// mask. A VPN can cover the internet with two halves, whose mask is not zero.
#[cfg(any(test, not(windows)))]
fn routers(table: &str) -> Vec<(String, Ipv4Addr)> {
    const NOTHING: &str = "00000000";
    let mut routers: Vec<(u32, String, Ipv4Addr)> = table
        .lines()
        .filter_map(|line| {
            let columns: Vec<_> = line.split_whitespace().collect();
            let [name, NOTHING, router, _, _, _, metric, NOTHING, ..] = columns[..] else {
                return None;
            };
            let router = u32::from_str_radix(router, 16).ok().filter(|ip| *ip != 0)?;
            let router = Ipv4Addr::from(router.to_ne_bytes());
            Some((metric.parse().ok()?, name.to_owned(), router))
        })
        .collect();
    routers.sort();
    routers
        .into_iter()
        .map(|(_, name, router)| (name, router))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use super::*;

    /// An adapter of a home, with a router that has the number 1.
    pub(crate) fn home(name: &str, [a, b, c, d]: [u8; 4]) -> Adapter {
        Adapter {
            name: name.to_owned(),
            kind: Kind::Home,
            is_hamachi: false,
            addresses: vec![([a, b, c, d].into(), 24)],
            router: Some([a, b, c, 1].into()),
        }
    }

    #[test]
    fn reads_where_a_server_listens() {
        let at = |ip: &str| Listens::At(ip.parse().unwrap());
        for (text, expected) in [
            (None, Listens::Everywhere),
            (Some(""), Listens::Everywhere),
            (Some(" 0.0.0.0 "), Listens::Everywhere),
            (Some("[::]"), Listens::Everywhere),
            (Some("192.168.1.20"), at("192.168.1.20")),
            (Some("[2001:db8::1]"), at("2001:db8::1")),
            (Some("127.0.0.1"), at("127.0.0.1")),
            (Some("::ffff:127.0.0.1"), at("127.0.0.1")),
            (Some("Localhost"), at("127.0.0.1")),
            (Some("${IP:-127.0.0.1}"), Listens::Unknown),
            (Some("my-computer"), Listens::Unknown),
        ] {
            assert_eq!(Listens::of(text), expected, "{text:?}");
        }
        assert!(at("127.0.0.1").is_only_here());
        assert!(at("::1").is_only_here());
        assert!(!at("192.168.1.20").is_only_here());
        assert!(!Listens::Unknown.is_only_here());
    }

    #[test]
    fn a_home_has_a_card_a_private_address_and_its_router() {
        let good = home("Ethernet", [192, 168, 1, 20]);
        let expected = Some(([192, 168, 1, 20].into(), [192, 168, 1, 1].into()));
        assert_eq!(good.at_home(), expected);
        // The one that shares the network with the router
        let two = Adapter {
            addresses: vec![([10, 0, 0, 5].into(), 24), good.addresses[0]],
            ..good.clone()
        };
        assert_eq!(two.at_home(), expected);
        for wrong in [
            // A VPN, Docker and WSL
            Adapter {
                kind: Kind::Virtual,
                ..good.clone()
            },
            Adapter {
                kind: Kind::Device,
                ..good.clone()
            },
            // Between two computers, or a bridge of the system without a way out
            Adapter {
                router: None,
                ..good.clone()
            },
            // The router that some programs invent
            Adapter {
                router: Some([25, 255, 255, 254].into()),
                ..good.clone()
            },
            Adapter {
                router: Some([10, 0, 0, 1].into()),
                ..good.clone()
            },
            home("Public", [203, 0, 113, 7]),
        ] {
            assert_eq!(wrong.at_home(), None, "{wrong:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn tells_the_adapters_of_windows_apart() {
        for (if_type, is_device, description, expected) in [
            (
                6,
                true,
                "Realtek Gaming 2.5GbE Family Controller",
                Kind::Home,
            ),
            (71, true, "Intel(R) Wi-Fi 6 AX200 160MHz", Kind::Home),
            (6, false, "Hyper-V Virtual Ethernet Adapter #2", Kind::Home),
            (243, true, "Mobile Broadband Device", Kind::Device),
            (6, false, "TAP-Windows Adapter V9", Kind::Virtual),
            (
                6,
                false,
                "VirtualBox Host-Only Ethernet Adapter",
                Kind::Virtual,
            ),
            (53, false, "Tailscale Tunnel", Kind::Virtual),
        ] {
            let found = system::kind(if_type, is_device, description);
            assert_eq!(found, expected, "{description}");
        }
    }

    #[test]
    fn tells_the_adapters_of_linux_apart() {
        let root = tempfile::tempdir().unwrap();
        for (name, folders, number, device, expected) in [
            ("eth0", &["device"][..], "1\n", "", Kind::Home),
            ("wlan0", &["device"], "1\n", "DEVTYPE=wlan\n", Kind::Home),
            ("wwan0", &["device"], "1\n", "DEVTYPE=wwan\n", Kind::Device),
            ("br0", &["bridge"], "1\n", "DEVTYPE=bridge\n", Kind::Home),
            ("bond0", &["bonding"], "1\n", "DEVTYPE=bond\n", Kind::Home),
            ("eth0.6", &[], "1\n", "DEVTYPE=vlan\n", Kind::Home),
            ("macvlan0", &[], "1\n", "DEVTYPE=macvlan\n", Kind::Virtual),
            ("veth1", &[], "1\n", "", Kind::Virtual),
            ("tun0", &[], "65534\n", "", Kind::Virtual),
            ("wg0", &[], "65534\n", "DEVTYPE=wireguard\n", Kind::Virtual),
        ] {
            let folder = root.path().join(name);
            fs::create_dir(&folder).unwrap();
            for name in folders {
                fs::create_dir(folder.join(name)).unwrap();
            }
            fs::write(folder.join("type"), number).unwrap();
            fs::write(folder.join("uevent"), device).unwrap();
            assert_eq!(kind_on_linux(&folder), expected, "{name}");
        }
    }

    #[test]
    fn a_vpn_in_the_table_of_linux_is_not_a_router() {
        let table = "\
Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
tun0\t00000000\t0100080A\t0003\t0\t0\t0\t00000080\t0\t0\t0
tun0\t00000080\t0100080A\t0003\t0\t0\t0\t00000080\t0\t0\t0
wlan0\t00000000\t0102A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
ppp0\t00000000\t00000000\t0001\t0\t0\t50\t00000000\t0\t0\t0
eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0
eth0\t00000000
";
        assert_eq!(
            routers(table),
            [
                ("eth0".to_owned(), Ipv4Addr::new(192, 168, 1, 1)),
                ("wlan0".to_owned(), Ipv4Addr::new(192, 168, 2, 1))
            ]
        );
    }

    /// Each computer has its own networks, or none, so this only checks that they make sense.
    #[test]
    fn reads_the_adapters_of_this_computer() {
        let adapters = adapters();
        for (ip, router) in adapters.iter().filter_map(Adapter::at_home) {
            assert!(ip.is_private() && router.is_private());
        }
        if let Some(way_out) = way_out() {
            assert!(adapters.iter().any(|adapter| adapter.has(way_out)));
        }
    }
}
