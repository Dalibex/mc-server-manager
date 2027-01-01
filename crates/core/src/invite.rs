//! What friends need to join a server: the addresses of this computer, and whether the server
//! answers from outside.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;
use ureq::{Agent, Error, config::IpFamily};

use crate::{
    network::{self, Adapter, Kind, Listens},
    ping,
};

/// Tells each computer the address that its request comes from.
const ADDRESS_SERVICE: &str = "https://one.one.one.one";
/// Asks a server for its status from the internet, as https://mcstatus.io/docs explains.
const STATUS_SERVICE: &str = "https://api.mcstatus.io";
const USER_AGENT: &str = "server-status";
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// The status service waits 5 seconds for a server that does not answer.
const REQUEST_LIMIT: Duration = Duration::from_secs(15);
const MAX_TRACE: u64 = 4 * 1024;
/// A server with many mods lists all of them in its answer.
const MAX_STATUS: u64 = 1024 * 1024;
/// The game goes to this port when an address has none.
const USUAL_PORT: u16 = 25565;

/// The addresses of this computer for one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Invitation {
    /// For the people in the same network. The first one is the way to the internet.
    pub homes: Vec<Home>,
    /// For the people in the same network of Hamachi, if this computer is in one.
    pub hamachi: Option<String>,
    /// The way to the internet leaves by an adapter that a program made.
    pub vpn: bool,
    /// Without it, the app does not know the port, and the addresses do not have it.
    pub port: Option<u16>,
    pub reach: Reach,
    /// The only address where the server accepts players, if there is only one.
    pub only: Option<IpAddr>,
}

/// This computer in a network with a router.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Home {
    /// Its adapter, as the system shows it.
    pub name: String,
    /// For the game, with the port if it needs it.
    pub address: String,
    /// The same without the port, as a router asks for it.
    pub computer: Ipv4Addr,
    pub router: Ipv4Addr,
}

/// Who can reach a server, because of the address where it listens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reach {
    Everyone,
    /// Nobody from another computer.
    OnlyHere,
    /// The people in one network with a router, and the ones outside if the router lets them.
    Home,
    Hamachi,
    /// This computer has a public address, and the server listens only there.
    Outside,
    /// Through an address that the app does not know.
    Other,
    /// The file has something that the app cannot read.
    Unknown,
}

impl Invitation {
    pub(crate) fn read(port: Option<u16>, listens: Listens) -> Self {
        let adapters = network::adapters();
        Self::new(port, listens, &adapters, network::way_out())
    }

    fn new(
        port: Option<u16>,
        listens: Listens,
        adapters: &[Adapter],
        way_out: Option<Ipv4Addr>,
    ) -> Self {
        let is_heard = |ip: Ipv4Addr| match listens {
            Listens::At(only) => only == ip,
            Listens::Everywhere | Listens::Unknown => true,
        };
        let mut homes: Vec<_> = adapters
            .iter()
            .filter_map(|adapter| {
                let (computer, router) = adapter.at_home()?;
                is_heard(computer).then(|| Home {
                    name: adapter.name.clone(),
                    address: join(computer.into(), port),
                    computer,
                    router,
                })
            })
            .collect();
        homes.sort_by_key(|home| Some(home.computer) != way_out);
        // A cable and Wi-Fi to the same router are one network
        let mut routers = Vec::new();
        homes.retain(|home| {
            let is_new = !routers.contains(&home.router);
            routers.push(home.router);
            is_new
        });
        let hamachi = hamachi_address(adapters).filter(|ip| is_heard(*ip));
        let has_public = |ip: IpAddr| {
            let own = |adapter: &Adapter| matches!(ip, IpAddr::V4(ip) if adapter.has(ip));
            is_public(&ip) && adapters.iter().any(|a| a.kind != Kind::Virtual && own(a))
        };
        let reach = match listens {
            Listens::Everywhere => Reach::Everyone,
            Listens::Unknown => Reach::Unknown,
            Listens::At(_) if listens.is_only_here() => Reach::OnlyHere,
            Listens::At(_) if !homes.is_empty() => Reach::Home,
            Listens::At(_) if hamachi.is_some() => Reach::Hamachi,
            Listens::At(ip) if has_public(ip) => Reach::Outside,
            Listens::At(_) => Reach::Other,
        };
        // Some companies give the public address to the computer itself, through a program too
        let hidden = way_out.filter(|ip| !is_public(&IpAddr::from(*ip)));
        let through = hidden.and_then(|ip| adapters.iter().find(|adapter| adapter.has(ip)));
        Self {
            homes,
            hamachi: hamachi.map(|ip| join(ip.into(), port)),
            vpn: through.is_some_and(|adapter| adapter.kind == Kind::Virtual),
            port,
            reach,
            only: match listens {
                Listens::At(ip) => Some(ip),
                Listens::Everywhere | Listens::Unknown => None,
            },
        }
    }
}

/// What is known about a server from outside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outside {
    pub result: OutsideResult,
    /// The public address, with the port if the game needs it.
    pub address: Option<String>,
    /// That address only works for the people who have IPv6 too.
    pub ipv6: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OutsideResult {
    Answers,
    /// A server answers at that address, but it has another version.
    Another,
    /// A server answers at that address, and the app cannot tell whether it is this one.
    Unsure,
    Silent,
    /// The server does not answer to the server list, so nobody can check it.
    Hidden,
    /// A service failed, which says nothing about the server.
    Unchecked,
    NoInternet,
}

impl Outside {
    pub(crate) fn hidden() -> Self {
        Self::without_address(OutsideResult::Hidden)
    }

    fn without_address(result: OutsideResult) -> Self {
        Self {
            result,
            address: None,
            ipv6: false,
        }
    }
}

/// Asks two services on the internet, which receive the public address of this computer. The app
/// calls it only when the user wants it. `own` is where this computer finds the server.
pub(crate) fn check_from_outside(own: SocketAddr) -> Outside {
    let services = Services {
        address: ADDRESS_SERVICE.to_owned(),
        status: STATUS_SERVICE.to_owned(),
        https_only: true,
    };
    services.check(own)
}

/// Where each service is, so that the tests can use a local one.
struct Services {
    address: String,
    status: String,
    https_only: bool,
}

impl Services {
    fn check(&self, own: SocketAddr) -> Outside {
        let ip = match self.public_address() {
            Ok(Some(ip)) => ip,
            Err(error) if is_unreachable(&error) => {
                return Outside::without_address(OutsideResult::NoInternet);
            }
            Ok(None) | Err(_) => return Outside::without_address(OutsideResult::Unchecked),
        };
        let look = || ping::status(own).map(|status| Identity::of_game(&status));
        let before = look();
        let result = match self.answer_of(SocketAddr::new(ip, own.port())) {
            None => OutsideResult::Unchecked,
            Some(answer) if answer["online"] == Value::Bool(false) => OutsideResult::Silent,
            Some(answer) => {
                let there = Identity::of_service(&answer);
                // A busy server can miss one of the two
                let here: io::Result<_> = before.or_else(|_| look());
                match here.ok().and_then(|here| here.is_same(&there)) {
                    Some(true) => OutsideResult::Answers,
                    Some(false) => OutsideResult::Another,
                    None => OutsideResult::Unsure,
                }
            }
        };
        Outside {
            result,
            address: Some(join(ip, Some(own.port()))),
            ipv6: ip.is_ipv6(),
        }
    }

    /// Over IPv4 if this computer has it, because not all the friends have IPv6.
    fn public_address(&self) -> Result<Option<IpAddr>, Error> {
        let url = format!("{}/cdn-cgi/trace", self.address);
        let ask = |family| self.request(&url, family, MAX_TRACE);
        let trace = match ask(IpFamily::Ipv4Only) {
            Err(error) if is_unreachable(&error) => ask(IpFamily::Ipv6Only),
            answer => answer,
        };
        trace.map(|trace| read_address(&trace))
    }

    /// What the service says about a server. Nothing if it does not say whether it answers. An
    /// address of IPv6 goes in brackets, as its documentation asks.
    fn answer_of(&self, server: SocketAddr) -> Option<Value> {
        // Without the query, the service does not ask for the plugins too
        let url = format!("{}/v2/status/java/{server}?query=false", self.status);
        let answer = self.request(&url, IpFamily::Any, MAX_STATUS).ok()?;
        let answer: Value = serde_json::from_slice(&answer).ok()?;
        answer["online"].is_boolean().then_some(answer)
    }

    fn request(&self, url: &str, family: IpFamily, limit: u64) -> Result<Vec<u8>, Error> {
        let agent: Agent = Agent::config_builder()
            .https_only(self.https_only)
            .user_agent(USER_AGENT)
            .max_redirects(0)
            .ip_family(family)
            .timeout_resolve(Some(CONNECT_LIMIT))
            .timeout_connect(Some(CONNECT_LIMIT))
            .timeout_global(Some(REQUEST_LIMIT))
            .build()
            .into();
        let mut response = agent.get(url).call()?;
        match response.status().as_u16() {
            200 => response.body_mut().with_config().limit(limit).read_to_vec(),
            status => Err(Error::StatusCode(status)),
        }
    }
}

/// Whether the request did not arrive. Any other error comes from the service, or from something in
/// the middle that is not the service, and then the safe connection fails with `InvalidData`.
fn is_unreachable(error: &Error) -> bool {
    match error {
        Error::Io(error) => error.kind() != io::ErrorKind::InvalidData,
        Error::Timeout(_) | Error::HostNotFound | Error::ConnectionFailed => true,
        _ => false,
    }
}

/// What tells a server from another one. Nothing in a part means that nobody knows it.
struct Identity {
    version: Option<String>,
    most_players: Option<u64>,
    /// Without colors and spaces, because each program writes them in its own way.
    message: Option<String>,
}

impl Identity {
    /// From the answer of the game itself.
    fn of_game(status: &Value) -> Self {
        Self {
            version: status["version"]["name"].as_str().map(plain),
            most_players: status["players"]["max"].as_u64(),
            message: message(&status["description"]).map(|text| plain(&text)),
        }
    }

    fn of_service(answer: &Value) -> Self {
        Self {
            version: answer["version"]["name_raw"].as_str().map(plain),
            most_players: answer["players"]["max"].as_u64(),
            message: answer["motd"]["clean"].as_str().map(plain),
        }
    }

    /// Nothing if nobody can tell. Two servers often allow the same players, and a plugin can change
    /// the message and the maximum of the same server.
    fn is_same(&self, other: &Self) -> Option<bool> {
        fn compare<T: PartialEq>(one: &Option<T>, other: &Option<T>) -> Option<bool> {
            Some(one.as_ref()? == other.as_ref()?)
        }
        let version = compare(&self.version, &other.version);
        let players = compare(&self.most_players, &other.most_players);
        let message = compare(&self.message, &other.message);
        match version {
            Some(false) => version,
            _ if [players, message].contains(&Some(false)) => None,
            _ => version.or(message),
        }
    }
}

/// The text of a message, which can have parts inside. Nothing if the game of each player writes some
/// of it, such as a translation.
fn message(part: &Value) -> Option<String> {
    match part {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => parts.iter().map(message).collect(),
        Value::Object(fields) => {
            let mut text = match fields.get("text") {
                Some(text) => text.as_str()?.to_owned(),
                None if fields.contains_key("extra") => String::new(),
                None => return None,
            };
            if let Some(extra) = fields.get("extra") {
                text += &message(extra)?;
            }
            Some(text)
        }
        _ => None,
    }
}

/// Takes out the spaces and the colors, which are the sign `§` and one more letter.
fn plain(text: &str) -> String {
    let mut letters = text.chars();
    let mut plain = String::new();
    while let Some(letter) = letters.next() {
        if letter == '§' {
            letters.next();
        } else if !letter.is_whitespace() {
            plain.push(letter);
        }
    }
    plain
}

/// The address in an answer with one `name=value` in each line.
fn read_address(trace: &[u8]) -> Option<IpAddr> {
    let mut lines = str::from_utf8(trace).ok()?.lines();
    let ip = lines.find_map(|line| line.strip_prefix("ip="))?;
    ip.parse().ok().filter(is_public)
}

/// Whether an address can be the one of a home on the internet.
fn is_public(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            // Several homes share one real address behind these, which is what CG-NAT means
            let is_shared = first == 100 && (64..128).contains(&second);
            let is_local = ip.is_private() || ip.is_loopback() || ip.is_link_local();
            // From 224, they are not for one computer
            !is_shared && !is_local && (1..224).contains(&first)
        }
        IpAddr::V6(ip) => ip.segments()[0] & 0xe000 == 0x2000,
    }
}

/// An address as the game wants it. It adds the usual port by itself.
fn join(ip: IpAddr, port: Option<u16>) -> String {
    match port {
        Some(port) if port != USUAL_PORT => SocketAddr::new(ip, port).to_string(),
        _ => ip.to_string(),
    }
}

/// The address that Hamachi gave to this computer. Its range belongs to somebody else on the
/// internet, so the name of the adapter counts too.
fn hamachi_address(adapters: &[Adapter]) -> Option<Ipv4Addr> {
    let hamachi = adapters.iter().filter(|adapter| adapter.is_hamachi);
    hamachi
        .flat_map(|adapter| &adapter.addresses)
        .map(|(ip, _)| *ip)
        .find(|ip| ip.octets()[0] == 25)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    use serde_json::json;

    use super::*;
    use crate::{network::tests::home, status::tests::Answers};

    const TRACE: &str = "h=one.one.one.one\nip=203.0.113.7\nts=1798749307.000\nwarp=off\n";
    /// From the example of the service, without most of its fields. The game answers the same in
    /// `Answers`.
    const ONLINE: &str = r#"{"online":true,"host":"203.0.113.7","version":{"name_raw":"1.21.4"},"players":{"online":1,"max":5},"motd":{"clean":"Friends"}}"#;
    const OFFLINE: &str =
        r#"{"online":false,"host":"203.0.113.7","eula_blocked":false,"srv_record":null}"#;

    /// A local server in the place of both services. It keeps the paths that it is asked for.
    struct Internet {
        services: Services,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl Internet {
        fn new(trace: (u16, &str), status: (u16, &str)) -> Self {
            Self::on(TcpListener::bind("127.0.0.1:0").unwrap(), trace, status)
        }

        fn on(listener: TcpListener, trace: (u16, &str), status: (u16, &str)) -> Self {
            let services = services(&format!("http://{}", listener.local_addr().unwrap()));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&requests);
            let own = |(code, body): (u16, &str)| (code, body.to_owned());
            let (trace, status) = (own(trace), own(status));
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut request = Vec::new();
                    let mut part = [0; 1024];
                    while !request.ends_with(b"\r\n\r\n") {
                        let length = stream.read(&mut part).unwrap();
                        assert_ne!(length, 0, "half a request");
                        request.extend_from_slice(&part[..length]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    assert!(
                        request
                            .to_lowercase()
                            .contains("user-agent: server-status\r\n"),
                        "{request}"
                    );
                    let path = request.split(' ').nth(1).unwrap().to_owned();
                    let (code, body) = if path == "/cdn-cgi/trace" {
                        &trace
                    } else {
                        &status
                    };
                    seen.lock().unwrap().push(path);
                    let answer = format!(
                        "HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\
                         Location: /elsewhere\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    // The client can hang up before the end of an answer that is too large
                    let _ = stream.write_all(answer.as_bytes());
                }
            });
            Self { services, requests }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    fn services(url: &str) -> Services {
        Services {
            address: url.to_owned(),
            status: url.to_owned(),
            https_only: false,
        }
    }

    /// An address where nobody listens.
    fn nowhere() -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn found(result: OutsideResult, address: &str) -> Outside {
        Outside {
            result,
            address: Some(address.to_owned()),
            ipv6: address.contains('['),
        }
    }

    fn virtual_one(name: &str, address: [u8; 4]) -> Adapter {
        Adapter {
            kind: Kind::Virtual,
            ..home(name, address)
        }
    }

    fn addresses(invitation: &Invitation) -> Vec<&str> {
        let homes = invitation.homes.iter();
        homes.map(|home| home.address.as_str()).collect()
    }

    const EVERYWHERE: Listens = Listens::Everywhere;
    const CABLE: [u8; 4] = [192, 168, 1, 20];
    const WIFI: [u8; 4] = [10, 0, 0, 5];
    const HAMACHI: [u8; 4] = [25, 10, 20, 30];

    fn adapters() -> Vec<Adapter> {
        vec![
            virtual_one("Docker", [172, 17, 0, 5]),
            home("Wi-Fi", WIFI),
            Adapter {
                is_hamachi: true,
                ..virtual_one("Hamachi", HAMACHI)
            },
            home("Ethernet", CABLE),
        ]
    }

    #[test]
    fn an_address_has_its_port_only_when_the_game_needs_it() {
        for (address, port, text) in [
            ("192.168.1.20", Some(25565), "192.168.1.20"),
            ("192.168.1.20", Some(25570), "192.168.1.20:25570"),
            ("192.168.1.20", None, "192.168.1.20"),
            ("2001:db8::1", Some(25565), "2001:db8::1"),
            ("2001:db8::1", Some(25570), "[2001:db8::1]:25570"),
        ] {
            assert_eq!(join(ip(address), port), text);
        }
    }

    #[test]
    fn tells_a_public_address_from_the_others() {
        for public in ["203.0.113.7", "172.32.0.1", "100.63.0.1", "2001:db8::1"] {
            assert!(is_public(&ip(public)), "{public}");
        }
        for other in [
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.1",
            "192.168.1.20",
            "0.0.0.0",
            "127.0.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "100.127.255.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd00::1",
        ] {
            assert!(!is_public(&ip(other)), "{other}");
        }
    }

    #[test]
    fn shows_each_network_with_a_router_first_the_way_to_the_internet() {
        let way_out = Some(CABLE.into());
        let invitation = Invitation::new(Some(25570), EVERYWHERE, &adapters(), way_out);
        assert_eq!(
            addresses(&invitation),
            ["192.168.1.20:25570", "10.0.0.5:25570"]
        );
        let first = &invitation.homes[0];
        assert_eq!(first.name, "Ethernet");
        assert_eq!(first.computer, Ipv4Addr::from(CABLE));
        assert_eq!(first.router, Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(invitation.hamachi.as_deref(), Some("25.10.20.30:25570"));
        assert_eq!((invitation.vpn, invitation.only), (false, None));
        assert_eq!(invitation.reach, Reach::Everyone);

        let invitation = Invitation::new(Some(25565), EVERYWHERE, &adapters(), Some(WIFI.into()));
        assert_eq!(addresses(&invitation), ["10.0.0.5", "192.168.1.20"]);
        // The cable and Wi-Fi of one home
        let mut same = adapters();
        same[1] = home("Wi-Fi", [192, 168, 1, 30]);
        for way_out in [CABLE, [192, 168, 1, 30]] {
            let invitation = Invitation::new(None, EVERYWHERE, &same, Some(way_out.into()));
            assert_eq!(
                addresses(&invitation),
                [Ipv4Addr::from(way_out).to_string()]
            );
        }
        // The server listens only in the other one
        let listens = Listens::At(IpAddr::from([192, 168, 1, 30]));
        let invitation = Invitation::new(None, listens, &same, Some(CABLE.into()));
        assert_eq!(addresses(&invitation), ["192.168.1.30"]);
        // Without internet, the home still works
        let invitation = Invitation::new(None, EVERYWHERE, &adapters(), None);
        assert_eq!(addresses(&invitation), ["10.0.0.5", "192.168.1.20"]);
        assert!(!invitation.vpn);
    }

    #[test]
    fn notices_a_vpn_and_does_not_give_its_address() {
        let vpn = [10, 8, 0, 2];
        let mut adapters = adapters();
        adapters.insert(0, virtual_one("VPN", vpn));
        let invitation = Invitation::new(Some(25565), EVERYWHERE, &adapters, Some(vpn.into()));
        assert!(invitation.vpn);
        assert_eq!(addresses(&invitation), ["10.0.0.5", "192.168.1.20"]);
        // It is on, but it is not the way to the internet
        let way_out = Some(CABLE.into());
        assert!(!Invitation::new(Some(25565), EVERYWHERE, &adapters, way_out).vpn);
        // The card of a mobile network is not a VPN, and neither is what nobody knows
        adapters[0].kind = Kind::Device;
        assert!(!Invitation::new(Some(25565), EVERYWHERE, &adapters, Some(vpn.into())).vpn);
        // The company of the internet can give the public address to the computer itself
        let public = [203, 0, 113, 7];
        adapters.push(virtual_one("PPPoE", public));
        assert!(!Invitation::new(Some(25565), EVERYWHERE, &adapters, Some(public.into())).vpn);
        let nobody = Some([10, 9, 9, 9].into());
        assert!(!Invitation::new(Some(25565), EVERYWHERE, &adapters, nobody).vpn);
    }

    #[test]
    fn a_server_with_one_address_only_has_its_own() {
        let mut adapters = adapters();
        adapters.push(Adapter {
            router: None,
            ..home("Direct", [203, 0, 113, 7])
        });
        let read = |listens| Invitation::new(Some(25565), listens, &adapters, Some(CABLE.into()));
        for (listens, reach, homes, hamachi) in [
            ("127.0.0.1", Reach::OnlyHere, &[][..], None),
            ("::1", Reach::OnlyHere, &[], None),
            ("10.0.0.5", Reach::Home, &["10.0.0.5"], None),
            ("25.10.20.30", Reach::Hamachi, &[], Some("25.10.20.30")),
            ("203.0.113.7", Reach::Outside, &[], None),
            // The one of Docker, one that is not here now, and one of IPv6
            ("172.17.0.5", Reach::Other, &[], None),
            ("203.0.113.8", Reach::Other, &[], None),
            ("192.168.1.99", Reach::Other, &[], None),
            ("2001:db8::1", Reach::Other, &[], None),
        ] {
            let invitation = read(Listens::At(ip(listens)));
            assert_eq!(invitation.reach, reach, "{listens}");
            assert_eq!(addresses(&invitation), homes, "{listens}");
            assert_eq!(invitation.hamachi.as_deref(), hamachi, "{listens}");
            assert_eq!(invitation.only, Some(ip(listens)));
        }
        let invitation = read(Listens::Unknown);
        assert_eq!((invitation.reach, invitation.only), (Reach::Unknown, None));
        assert_eq!(invitation.homes.len(), 2);
    }

    #[test]
    fn hamachi_needs_its_own_adapter_and_its_own_range() {
        let on = |is_hamachi, address| {
            let adapter = Adapter {
                is_hamachi,
                ..virtual_one("one", address)
            };
            hamachi_address(&[adapter])
        };
        assert_eq!(on(true, HAMACHI), Some(HAMACHI.into()));
        assert_eq!(on(false, HAMACHI), None);
        assert_eq!(on(true, CABLE), None);
    }

    #[test]
    fn says_whether_a_server_answers_from_outside() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let own = listener.local_addr().unwrap();
        let port = own.port();
        let _answers = Answers::on(&listener);
        let address = format!("203.0.113.7:{port}");
        for (status, result) in [
            (ONLINE, OutsideResult::Answers),
            (OFFLINE, OutsideResult::Silent),
            // The router can send the port to another computer
            (
                r#"{"online":true,"version":{"name_raw":"1.20.1"},"players":{"max":5}}"#,
                OutsideResult::Another,
            ),
            // A plugin can change the message, and also the maximum of players
            (
                r#"{"online":true,"version":{"name_raw":"1.21.4"},"players":{"max":5},"motd":{"clean":"Hi"}}"#,
                OutsideResult::Unsure,
            ),
            (r#"{"online":true}"#, OutsideResult::Unsure),
        ] {
            let internet = Internet::new((200, TRACE), (200, status));
            assert_eq!(internet.services.check(own), found(result, &address));
            assert_eq!(
                internet.requests(),
                [
                    "/cdn-cgi/trace".to_owned(),
                    format!("/v2/status/java/{address}?query=false")
                ]
            );
        }
    }

    #[test]
    fn is_not_sure_about_a_server_that_does_not_answer_here() {
        let internet = Internet::new((200, TRACE), (200, ONLINE));
        let result = internet.services.check(nowhere()).result;
        assert_eq!(result, OutsideResult::Unsure);
    }

    #[test]
    fn compares_the_server_outside_with_the_one_here() {
        let game = |version: &str, max: u64, description: Value| {
            let status = json!({
                "version": { "name": version, "protocol": 769 },
                "players": { "online": 3, "max": max },
                "description": description,
            });
            Identity::of_game(&status)
        };
        let service = Identity::of_service(&json!({
            "online": true,
            "version": { "name_raw": "Paper 1.21.4", "protocol": 47 },
            "players": { "online": 4, "max": 20 },
            // The colors of the service can be in other places
            "motd": { "raw": "§aMy server§b for", "clean": "My server\nfor friends" },
        }));
        let parts = json!({
            "text": "My ",
            "color": "green",
            "extra": [{ "text": "server", "bold": true }, "\nfor friends"],
        });
        for (here, expected) in [
            (game("Paper 1.21.4", 20, parts.clone()), Some(true)),
            (
                game("Paper 1.21.4", 20, json!("§eMy server for friends")),
                Some(true),
            ),
            // The game of each player writes a translation, so it does not count
            (
                game("Paper 1.21.4", 20, json!({ "translate": "some.key" })),
                Some(true),
            ),
            (game("Paper 1.20.1", 20, parts.clone()), Some(false)),
            (game("Paper 1.20.1", 10, json!("Hi")), Some(false)),
            // The same server can change these two
            (game("Paper 1.21.4", 10, parts), None),
            (game("Paper 1.21.4", 20, json!("Hi")), None),
            // Many servers allow 20 players
            (
                Identity::of_game(&json!({ "players": { "max": 20 } })),
                None,
            ),
            (Identity::of_game(&Value::Null), None),
        ] {
            assert_eq!(here.is_same(&service), expected);
        }
    }

    #[test]
    fn a_service_that_fails_says_nothing_about_the_server() {
        let large = format!(
            r#"{{"online":true,"icon":"{}"}}"#,
            "A".repeat(MAX_STATUS as usize)
        );
        let own = nowhere();
        let unchecked = found(
            OutsideResult::Unchecked,
            &format!("203.0.113.7:{}", own.port()),
        );
        for status in [
            (400, "Invalid address value"),
            (429, ""),
            (500, OFFLINE),
            // Nobody follows it to another address
            (302, ONLINE),
            (200, ""),
            (200, "<html>"),
            (200, r#"{"online":"yes"}"#),
            (200, r#"{"host":"203.0.113.7"}"#),
            (200, &large),
        ] {
            let internet = Internet::new((200, TRACE), status);
            assert_eq!(internet.services.check(own), unchecked, "{}", status.0);
            assert_eq!(internet.requests().len(), 2);
        }

        let internet = Internet::new((200, TRACE), (200, ONLINE));
        let services = Services {
            status: format!("http://{}", nowhere()),
            ..internet.services
        };
        assert_eq!(services.check(own), unchecked);
    }

    #[test]
    fn asks_about_a_server_only_with_a_public_address() {
        let large = format!("{TRACE}{}", "a".repeat(MAX_TRACE as usize));
        for trace in [
            (503, TRACE),
            (302, TRACE),
            (200, ""),
            (200, "<html>"),
            (200, "ip="),
            (200, "ip=203.0.113.7/../stats"),
            (200, "ip=192.168.1.20"),
            (200, "ip=100.64.0.1"),
            (200, &large),
        ] {
            let internet = Internet::new(trace, (200, ONLINE));
            let result = internet.services.check(nowhere());
            let unchecked = Outside::without_address(OutsideResult::Unchecked);
            assert_eq!(result, unchecked, "{}", trace.1);
            assert_eq!(internet.requests(), ["/cdn-cgi/trace"]);
        }
    }

    #[test]
    fn notices_that_there_is_no_internet() {
        let result = services(&format!("http://{}", nowhere())).check(nowhere());
        assert_eq!(result, Outside::without_address(OutsideResult::NoInternet));
    }

    /// The page to enter a public Wi-Fi, or an antivirus, can answer in the place of the service.
    #[test]
    fn a_safe_connection_that_fails_is_not_the_lack_of_internet() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 1024]);
                let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
                // Until the other side hangs up, so that it reads the answer
                let _ = stream.read(&mut [0; 1024]);
            }
        });
        let services = Services {
            https_only: true,
            ..services(&url)
        };
        let result = services.check(nowhere());
        assert_eq!(result, Outside::without_address(OutsideResult::Unchecked));
    }

    #[test]
    fn a_computer_without_ipv4_uses_ipv6_and_says_it() {
        // A computer can have no IPv6 either
        let Ok(listener) = TcpListener::bind("[::1]:0") else {
            return;
        };
        let trace = "ip=2001:db8::7\n";
        let internet = Internet::on(listener, (200, trace), (200, OFFLINE));
        let own = nowhere();
        let address = format!("[2001:db8::7]:{}", own.port());
        let expected = found(OutsideResult::Silent, &address);
        assert!(expected.ipv6);
        assert_eq!(internet.services.check(own), expected);
        assert_eq!(
            internet.requests()[1],
            format!("/v2/status/java/{address}?query=false")
        );
    }

    #[test]
    fn asks_only_over_https() {
        let internet = Internet::new((200, TRACE), (200, ONLINE));
        let services = Services {
            https_only: true,
            ..internet.services
        };
        let result = services.check(nowhere());
        assert_eq!(result, Outside::without_address(OutsideResult::Unchecked));
        assert!(internet.requests.lock().unwrap().is_empty());
        assert!(ADDRESS_SERVICE.starts_with("https://"));
        assert!(STATUS_SERVICE.starts_with("https://"));
    }
}
