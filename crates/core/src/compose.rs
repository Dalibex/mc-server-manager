use std::collections::HashMap;

use crate::network::Listens;

use yaml_rust2::{
    Yaml, YamlLoader,
    parser::{Event, Parser},
};

/// What a Compose file says about its Minecraft server.
#[derive(Debug, Default, PartialEq)]
pub struct MinecraftService {
    pub service: Option<String>,
    pub container: Option<String>,
    pub kind: Option<String>,
    pub version: Option<String>,
    pub port: Option<u16>,
    pub listens: Listens,
    /// The folder of this computer with the world, as the file writes it.
    pub data: Option<String>,
}

const SERVER_PORT: &str = "25565";
const TOO_COMPLEX: &str = "the file has too many values or levels";
/// A real file has some kilobytes.
pub const LARGEST: u64 = 1 << 20;
const MOST_LEVELS: usize = 64;
/// The memory for all the values, with a copy of one for each alias.
const LARGEST_IN_MEMORY: usize = 16 << 20;

/// Finds the service that uses the `itzg/minecraft-server` image.
/// `Ok(None)` means that the file is valid but has no Minecraft server.
pub fn minecraft_service(text: &str) -> Result<Option<MinecraftService>, String> {
    let documents = load(text)?;
    let Some(services) = documents.first().and_then(|doc| doc["services"].as_hash()) else {
        return Ok(None);
    };
    Ok(services
        .iter()
        .find(|(_, service)| is_server(service))
        .map(|(name, service)| (name, service, published(service)))
        .map(|(name, service, published)| MinecraftService {
            service: name.as_str().map(str::to_owned),
            container: service["container_name"].as_str().map(str::to_owned),
            kind: environment(service, "TYPE"),
            version: environment(service, "VERSION"),
            port: published.map(|(port, _)| port),
            listens: published.map(|(_, listens)| listens).unwrap_or_default(),
            data: data_folder(service),
        }))
}

/// The services of a Compose file that are Minecraft servers. The app shows only the first one.
pub fn names_of_servers(text: &str) -> Result<Vec<String>, String> {
    let documents = load(text)?;
    let services = documents.first().and_then(|doc| doc["services"].as_hash());
    let servers = services
        .into_iter()
        .flatten()
        .filter(|(_, one)| is_server(one));
    Ok(servers
        .filter_map(|(name, _)| name.as_str().map(str::to_owned))
        .collect())
}

/// The documents of a file, if they are not too large.
pub fn load(text: &str) -> Result<Vec<Yaml>, String> {
    check_size(text)?;
    YamlLoader::load_from_str(text).map_err(|error| error.to_string())
}

pub fn is_server(service: &Yaml) -> bool {
    service["image"].as_str().is_some_and(is_server_image)
}

pub fn is_server_image(image: &str) -> bool {
    image.contains("itzg/minecraft-server")
}

/// Windows would connect to the computer that the path names.
pub fn is_remote(path: &str) -> bool {
    let mut start = path.chars().take(2);
    path.len() > 1 && start.all(|letter| matches!(letter, '/' | '\\'))
}

/// The loader calls itself for each level, and copies the value of each alias. Without this check, a
/// file of some bytes from a stranger can use all the stack or all the memory.
fn check_size(text: &str) -> Result<(), String> {
    /// What the loader will make of a value: its memory, and how many levels it has.
    #[derive(Clone, Copy)]
    struct Size {
        bytes: usize,
        levels: usize,
    }
    const EMPTY: Size = Size {
        bytes: size_of::<Yaml>(),
        levels: 0,
    };
    let mut parser = Parser::new_from_str(text);
    let mut names: HashMap<usize, Size> = HashMap::new();
    // The lists and maps that have not ended, with the number of their names
    let mut open: Vec<(usize, Size)> = Vec::new();
    let mut total = 0;
    loop {
        let (event, _) = parser.next_token().map_err(|error| error.to_string())?;
        // The number of a value without a name is 0
        let (name, size) = match event {
            Event::StreamEnd => return Ok(()),
            Event::SequenceStart(name, _) | Event::MappingStart(name, _) => {
                open.push((name, Size { levels: 1, ..EMPTY }));
                total += EMPTY.bytes;
                if open.len() > MOST_LEVELS {
                    return Err(TOO_COMPLEX.to_owned());
                }
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => match open.pop() {
                Some(ended) => ended,
                None => continue,
            },
            Event::Scalar(value, _, name, _) => {
                let bytes = EMPTY.bytes + value.len();
                total += bytes;
                (name, Size { bytes, ..EMPTY })
            }
            Event::Alias(name) => {
                let size = names.get(&name).copied().unwrap_or(EMPTY);
                total += size.bytes;
                (0, size)
            }
            _ => continue,
        };
        if name > 0 {
            // The loader keeps a copy for the aliases, also if there are none
            total += size.bytes;
            names.insert(name, size);
        }
        if total > LARGEST_IN_MEMORY || open.len() + size.levels > MOST_LEVELS {
            return Err(TOO_COMPLEX.to_owned());
        }
        if let Some((_, parent)) = open.last_mut() {
            parent.bytes += size.bytes;
            parent.levels = parent.levels.max(size.levels + 1);
        }
    }
}

/// Compose accepts the environment as a map or as a list of `KEY=value`.
fn environment(service: &Yaml, key: &str) -> Option<String> {
    match &service["environment"] {
        Yaml::Hash(map) => map.get(&Yaml::String(key.to_owned())).and_then(scalar),
        Yaml::Array(items) => items.iter().find_map(|item| {
            let (name, value) = item.as_str()?.split_once('=')?;
            (name == key).then(|| value.to_owned())
        }),
        _ => None,
    }
}

fn scalar(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(text) => Some(text.clone()),
        Yaml::Real(text) => Some(as_compose_passes_it(text)),
        Yaml::Integer(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Compose reads a plain value of a map as a number or a switch if it can, and writes it again: 1.20
/// becomes 1.2.
pub fn as_compose_passes_it(text: &str) -> String {
    let plain = text.replace('_', "");
    let (sign, digits) = match plain.strip_prefix(['+', '-']) {
        Some(digits) if plain.starts_with('-') => ("-", digits),
        Some(digits) => ("", digits),
        None => ("", &*plain),
    };
    let radixes = [("0x", 16), ("0b", 2), ("0o", 8), ("0", 8)];
    let mut whole = radixes.iter().filter_map(|(start, radix)| {
        let digits = digits.strip_prefix(start)?;
        i64::from_str_radix(digits, *radix).ok()
    });
    if let Some(number) = whole.next() {
        return format!("{sign}{number}");
    }
    let is_number = digits.starts_with(|first: char| first.is_ascii_digit() || first == '.')
        && digits.contains(|letter: char| letter.is_ascii_digit());
    match plain.parse::<i64>() {
        Ok(number) => number.to_string(),
        Err(_) => match plain.parse::<f64>() {
            Ok(number) if is_number => number.to_string(),
            _ if matches!(Yaml::from_str(text), Yaml::Boolean(_)) => text.to_lowercase(),
            _ => text.to_owned(),
        },
    }
}

/// Reads the folder of this computer that the container sees as `/data`. A volume of Docker has
/// a name and not a path, and then the app cannot reach the world.
fn data_folder(service: &Yaml) -> Option<String> {
    let is_path = |text: &str| {
        let is_local = text.starts_with(['.', '/']) || text.get(1..2) == Some(":");
        is_local && !is_remote(text) && !text.contains('$')
    };
    service["volumes"].as_vec()?.iter().find_map(|volume| {
        let folder = match volume.as_str() {
            Some(text) => [":rw", ":z", ":Z"]
                .iter()
                .find_map(|mode| text.strip_suffix(mode))
                .unwrap_or(text)
                .strip_suffix(":/data")?,
            None if volume["target"].as_str() == Some("/data") => volume["source"].as_str()?,
            None => return None,
        };
        is_path(folder).then(|| folder.to_owned())
    })
}

/// The port of this computer for the server, and the address where Docker opens it. It reads both
/// forms of `ports`. The short one is: `"host:container"` or `"ip:host:container"`.
fn published(service: &Yaml) -> Option<(u16, Listens)> {
    let all = service["ports"].as_vec()?.iter().filter_map(|port| {
        if scalar(&port["target"]).as_deref() == Some(SERVER_PORT) {
            let listens = Listens::of(scalar(&port["host_ip"]).as_deref());
            return Some((scalar(&port["published"])?.parse().ok()?, listens));
        }
        let text = port.as_str()?.trim_end_matches("/tcp");
        let (host, container) = text.rsplit_once(':')?;
        if container != SERVER_PORT {
            return None;
        }
        let (ip, port) = match host.rsplit_once(':') {
            Some((ip, port)) => (Some(ip), port),
            None => (None, host),
        };
        Some((port.parse().ok()?, Listens::of(ip)))
    });
    let all: Vec<_> = all.collect();
    let (port, listens) = *all.first()?;
    // Another port only matters when somebody cannot use this one
    let agrees = |&(other, at): &(u16, Listens)| {
        at == listens || (other != port && listens == Listens::Everywhere)
    };
    let is_clear = all.iter().all(agrees);
    Some((port, if is_clear { listens } else { Listens::Unknown }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_map_environment() {
        let text = r#"
services:
  backups:
    image: itzg/mc-backup
  mc:
    image: itzg/minecraft-server:java25
    container_name: navidad
    ports: ["25570:25565"]
    environment:
      TYPE: "FABRIC"
      VERSION: 1.20
"#;
        let service = minecraft_service(text).unwrap().unwrap();
        assert_eq!(service.container.as_deref(), Some("navidad"));
        assert_eq!(service.kind.as_deref(), Some("FABRIC"));
        // Compose reads a plain 1.20 as a number
        assert_eq!(service.version.as_deref(), Some("1.2"));
        let quoted = text.replace("1.20", "'1.20'");
        let service = minecraft_service(&quoted).unwrap().unwrap();
        assert_eq!(service.version.as_deref(), Some("1.20"));
        assert_eq!(service.port, Some(25570));
    }

    #[test]
    fn reads_a_list_environment_and_a_port_with_address() {
        let text = "services:\n  mc:\n    image: itzg/minecraft-server\n    ports: ['8100:8100', '127.0.0.1:25566:25565/tcp']\n    environment: [TYPE=PAPER, EULA=TRUE]\n";
        let service = minecraft_service(text).unwrap().unwrap();
        assert_eq!(service.kind.as_deref(), Some("PAPER"));
        assert_eq!(service.port, Some(25566));
        assert!(service.listens.is_only_here());
    }

    #[test]
    fn reads_the_address_where_docker_opens_the_port() {
        let at = |ip: &str| Listens::At(ip.parse().unwrap());
        for (port, expected) in [
            ("'25570:25565'", Listens::Everywhere),
            ("'0.0.0.0:25570:25565'", Listens::Everywhere),
            ("'127.0.0.1:25570:25565'", at("127.0.0.1")),
            ("'[::1]:25570:25565'", at("::1")),
            ("'192.168.1.20:25570:25565'", at("192.168.1.20")),
            ("'${IP:-127.0.0.1}:25570:25565'", Listens::Unknown),
            ("{ target: 25565, published: 25570 }", Listens::Everywhere),
            (
                "{ target: 25565, published: 25570, host_ip: 127.0.0.1 }",
                at("127.0.0.1"),
            ),
        ] {
            let text =
                format!("services: {{ mc: {{ image: itzg/minecraft-server, ports: [{port}] }} }}");
            let service = minecraft_service(&text).unwrap().unwrap();
            let found = (service.port, service.listens);
            assert_eq!(found, (Some(25570), expected), "{port}");
        }
    }

    #[test]
    fn reads_every_address_where_docker_opens_the_port() {
        for (ports, expected) in [
            ("'25570:25565', '[::]:25570:25565'", Listens::Everywhere),
            (
                "'127.0.0.1:25570:25565', '192.168.1.20:25570:25565'",
                Listens::Unknown,
            ),
            (
                "'127.0.0.1:25570:25565', { target: 25565, published: 25570, host_ip: 10.0.0.5 }",
                Listens::Unknown,
            ),
            // The other port has nothing to do with this one
            ("'25570:25565', '127.0.0.1:8100:8100'", Listens::Everywhere),
            (
                "'25570:25565', '127.0.0.1:25571:25565'",
                Listens::Everywhere,
            ),
            // Somebody can still join through the other one
            ("'127.0.0.1:25570:25565', '25571:25565'", Listens::Unknown),
        ] {
            let text =
                format!("services: {{ mc: {{ image: itzg/minecraft-server, ports: [{ports}] }} }}");
            let service = minecraft_service(&text).unwrap().unwrap();
            let found = (service.port, service.listens);
            assert_eq!(found, (Some(25570), expected), "{ports}");
        }
    }

    #[test]
    fn tells_other_projects_from_broken_files() {
        let other = "services:\n  db:\n    image: postgres\n";
        assert_eq!(minecraft_service(other), Ok(None));
        assert_eq!(minecraft_service(""), Ok(None));
        assert!(minecraft_service("services: [unclosed").is_err());
    }

    #[test]
    fn finds_the_folder_of_the_world() {
        let folder = |volumes: &str| {
            let text = format!(
                "services: {{ mc: {{ image: itzg/minecraft-server, volumes: {volumes} }} }}"
            );
            minecraft_service(&text).unwrap().unwrap().data
        };
        assert_eq!(
            folder("['./mods:/data/mods', './data:/data']").as_deref(),
            Some("./data")
        );
        assert_eq!(folder("['C:\\mc:/data:rw']").as_deref(), Some("C:\\mc"));
        assert_eq!(
            folder("[{ type: bind, source: /srv/mc, target: /data }]").as_deref(),
            Some("/srv/mc")
        );
        for unreachable in ["['world:/data']", "['${DATA}:/data']", "['./data:/backup']"] {
            assert_eq!(folder(unreachable), None, "{unreachable}");
        }
    }

    #[test]
    fn keeps_the_aliases_of_a_normal_file() {
        let text = "x-common: &common { TYPE: PAPER }\nservices:\n  mc:\n    image: itzg/minecraft-server\n    environment: *common\n";
        let service = minecraft_service(text).unwrap().unwrap();
        assert_eq!(service.kind.as_deref(), Some("PAPER"));
    }

    #[test]
    fn refuses_aliases_that_would_fill_the_memory() {
        let nine = |item: &str| [item; 9].join(",");
        let mut many = format!("a0: &a0 [{}]\n", nine("x"));
        for line in 1..6 {
            let items = nine(&format!("*a{}", line - 1));
            many += &format!("a{line}: &a{line} [{items}]\n");
        }
        assert!(many.len() < 300);
        let long = format!("[&a {}, {}]", "x".repeat(100_000), ["*a"; 1000].join(","));
        // The loader also copies a value that has a name, before anybody uses it
        let named = format!("{}[{}]", "- &a ".repeat(60), ["x"; 20_000].join(","));
        for text in [many, long, named] {
            assert!(minecraft_service(&text).is_err(), "{}", &text[..40]);
        }
    }

    #[test]
    fn refuses_levels_that_would_fill_the_stack() {
        let nested = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
        assert_eq!(minecraft_service(&nested(64)), Ok(None));
        assert!(minecraft_service(&nested(65)).is_err());
        // Each line has few levels, but it is inside the next one
        let mut lines = format!("- &a0 {}\n", nested(40));
        for line in 1..4 {
            let inside = format!("{}*a{} {}", "[".repeat(40), line - 1, "]".repeat(40));
            lines += &format!("- &a{line} {inside}\n");
        }
        assert!(minecraft_service(&lines).is_err());
    }

    #[test]
    fn never_reaches_another_computer() {
        for source in ["//evil/share", r"\\\\evil\\share", r"/\\evil/share"] {
            let text = format!(
                r#"services: {{ mc: {{ image: itzg/minecraft-server, volumes: [{{ source: "{source}", target: /data }}] }} }}"#
            );
            let service = minecraft_service(&text).unwrap().unwrap();
            assert_eq!(service.data, None, "{source}");
        }
        let short =
            "services: { mc: { image: itzg/minecraft-server, volumes: ['//evil/share:/data'] } }";
        assert_eq!(minecraft_service(short).unwrap().unwrap().data, None);
    }

    #[test]
    fn reads_the_long_form_of_a_port() {
        let text = "services: { mc: { image: itzg/minecraft-server, ports: [{ target: 8100, published: 8100 }, { target: 25565, published: '25570' }] } }";
        let service = minecraft_service(text).unwrap().unwrap();
        assert_eq!(service.port, Some(25570));
    }
}
