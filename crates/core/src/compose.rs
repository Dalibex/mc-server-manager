use yaml_rust2::{Yaml, YamlLoader};

/// What a Compose file says about its Minecraft server.
#[derive(Debug, Default, PartialEq)]
pub struct MinecraftService {
    pub service: Option<String>,
    pub container: Option<String>,
    pub kind: Option<String>,
    pub version: Option<String>,
    pub port: Option<u16>,
}

const SERVER_PORT: &str = "25565";

/// Finds the service that uses the `itzg/minecraft-server` image.
/// `Ok(None)` means that the file is valid but has no Minecraft server.
pub fn minecraft_service(text: &str) -> Result<Option<MinecraftService>, String> {
    let documents = YamlLoader::load_from_str(text).map_err(|error| error.to_string())?;
    let Some(services) = documents.first().and_then(|doc| doc["services"].as_hash()) else {
        return Ok(None);
    };
    Ok(services
        .iter()
        .find(|(_, service)| {
            service["image"]
                .as_str()
                .is_some_and(|image| image.contains("itzg/minecraft-server"))
        })
        .map(|(name, service)| MinecraftService {
            service: name.as_str().map(str::to_owned),
            container: service["container_name"].as_str().map(str::to_owned),
            kind: environment(service, "TYPE"),
            version: environment(service, "VERSION"),
            port: host_port(service),
        }))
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
        Yaml::String(text) | Yaml::Real(text) => Some(text.clone()),
        Yaml::Integer(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Reads the short form of `ports`: `"host:container"` or `"ip:host:container"`.
fn host_port(service: &Yaml) -> Option<u16> {
    service["ports"].as_vec()?.iter().find_map(|port| {
        let text = port.as_str()?.trim_end_matches("/tcp");
        let (host, container) = text.rsplit_once(':')?;
        if container != SERVER_PORT {
            return None;
        }
        host.rsplit(':').next()?.parse().ok()
    })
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
        assert_eq!(service.version.as_deref(), Some("1.20"));
        assert_eq!(service.port, Some(25570));
    }

    #[test]
    fn reads_a_list_environment_and_a_port_with_address() {
        let text = "services:\n  mc:\n    image: itzg/minecraft-server\n    ports: ['8100:8100', '127.0.0.1:25566:25565/tcp']\n    environment: [TYPE=PAPER, EULA=TRUE]\n";
        let service = minecraft_service(text).unwrap().unwrap();
        assert_eq!(service.kind.as_deref(), Some("PAPER"));
        assert_eq!(service.port, Some(25566));
    }

    #[test]
    fn tells_other_projects_from_broken_files() {
        let other = "services:\n  db:\n    image: postgres\n";
        assert_eq!(minecraft_service(other), Ok(None));
        assert_eq!(minecraft_service(""), Ok(None));
        assert!(minecraft_service("services: [unclosed").is_err());
    }
}
