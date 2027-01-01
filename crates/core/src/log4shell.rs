//! From 1.7 to 1.18, the game has the Log4Shell hole: with a message in the chat, a player can run
//! programs on the computer of the server. Mojang says how to close it in each version:
//! <https://www.minecraft.net/en-us/article/important-message--security-vulnerability-java-edition>

use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{Loader, Runtime, Server, files, properties, version::numbers};

/// Whether a server has the hole, and who closes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Log4Shell {
    /// It has no hole.
    #[default]
    None,
    /// The app does not know its version. It closes the hole only from 1.17.
    Unknown,
    /// The app closes it each time that it starts the server.
    Closed,
    /// Only a new version of its loader can close it.
    Open,
}

/// How the app closes the hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// With an option for Java, which changes nothing else.
    Option,
    /// With other settings for the log, which replace the ones of the game.
    File(&'static Settings),
}

/// A file of Mojang. Without it, or with a damaged one, the game starts and writes no log.
#[derive(Debug, PartialEq, Eq)]
pub struct Settings {
    name: &'static str,
    text: &'static str,
}

/// It hides the messages that use the hole.
const UNTIL_1_11: Settings = Settings {
    name: "log4j2_17-111.xml",
    text: include_str!("log4shell/log4j2_17-111.xml"),
};
/// It writes them as they are.
const UNTIL_1_16: Settings = Settings {
    name: "log4j2_112-116.xml",
    text: include_str!("log4shell/log4j2_112-116.xml"),
};

impl Fix {
    /// The one that a version needs, if it has the hole.
    pub fn of(version: &str) -> Option<Self> {
        // Such as `21w40a`. The ones that say their version are newer than 1.17.
        if let Some((year, _)) = version.split_once('w')
            && let Ok(year) = year.parse::<u32>()
        {
            return (year < 22).then_some(Self::Option);
        }
        // `1.18-rc1` is older than `1.18.1`, and its last number says something else
        let (release, test) = version.split_once('-').unwrap_or((version, ""));
        let release = numbers(release);
        let is_before = |other: &[u64]| release[..] < *other;
        let is_fixed = !is_before(&[1, 18, 1]) && (test.is_empty() || release != [1, 18, 1]);
        if is_before(&[1, 7]) || is_fixed {
            None
        } else if is_before(&[1, 12]) {
            Some(Self::File(&UNTIL_1_11))
        } else if is_before(&[1, 17]) {
            Some(Self::File(&UNTIL_1_16))
        } else {
            Some(Self::Option)
        }
    }

    /// What the app does for a server when it starts it. The settings of a loader say more than the
    /// ones of the game, so the app does not replace them. The option does no harm in any version, so a
    /// server with an unknown one also gets it.
    pub fn for_server(server: &Server) -> Option<Self> {
        if server.runtime == Runtime::Docker {
            return None;
        }
        let Some(version) = server.minecraft_version.as_deref() else {
            return Some(Self::Option);
        };
        Self::of(version).filter(|fix| *fix == Self::Option || server.loader == Loader::Vanilla)
    }

    /// The argument for Java. The last value of an option wins, so it goes after the ones of the
    /// user.
    pub fn argument(self) -> String {
        match self {
            Self::Option => "-Dlog4j2.formatMsgNoLookups=true".into(),
            Self::File(settings) => format!("-Dlog4j.configurationFile={}", settings.name),
        }
    }

    /// Leaves in the folder of the server what the argument needs. Somebody can have changed the
    /// file since the last time.
    pub fn prepare(self, folder: &Path) -> io::Result<()> {
        let Self::File(settings) = self else {
            return Ok(());
        };
        let file = folder.join(settings.name);
        let is_there =
            files::read(&file, files::LARGEST).is_ok_and(|bytes| bytes == settings.text.as_bytes());
        if is_there {
            return Ok(());
        }
        files::replace(&file, settings.text)
    }
}

/// Whether the folder has the world of an earlier start, and nothing of a game from 1.18 on, which makes
/// the folder `versions`. After an update there are several inside, and the app does not know which one
/// it is.
fn has_run_an_old_game(folder: &Path) -> bool {
    let has_world =
        properties::world_folder(folder).is_ok_and(|world| world.join("level.dat").is_file());
    has_world && !folder.join("versions").is_dir()
}

impl Log4Shell {
    /// Another program starts the Java of a server with Docker, so the app says nothing about it.
    pub fn of(server: &Server) -> Self {
        if server.runtime == Runtime::Docker {
            return Self::None;
        }
        let Some(version) = server.minecraft_version.as_deref() else {
            // NeoForge is newer
            let is_old = server.loader != Loader::NeoForge && has_run_an_old_game(&server.path);
            return if is_old { Self::Unknown } else { Self::None };
        };
        if Fix::of(version).is_none() {
            Self::None
        } else if Fix::for_server(server).is_some() {
            Self::Closed
        } else {
            Self::Open
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use sha1::{Digest, Sha1};

    use super::*;
    use crate::download::hex;

    #[test]
    fn has_the_files_of_mojang() {
        // The end of the link of each one
        for (settings, sha1) in [
            (UNTIL_1_11, "4bb89a97a66f350bc9f73b3ca8509632682aea2e"),
            (UNTIL_1_16, "02937d122c86ce73319ef9975b58896fc1b491d1"),
        ] {
            assert_eq!(hex(&Sha1::digest(settings.text)), sha1, "{}", settings.name);
        }
    }

    #[test]
    fn each_version_has_the_fix_that_mojang_says() {
        let file = |settings| Some(Fix::File(settings));
        for (version, fix) in [
            ("1.6.4", None),
            ("1.7.2", file(&UNTIL_1_11)),
            ("1.11.2", file(&UNTIL_1_11)),
            ("1.12", file(&UNTIL_1_16)),
            ("1.16.5", file(&UNTIL_1_16)),
            ("1.17", Some(Fix::Option)),
            ("1.18", Some(Fix::Option)),
            ("1.18-rc1", Some(Fix::Option)),
            ("21w44a", Some(Fix::Option)),
            ("22w03a", None),
            ("1.18.1-pre1", Some(Fix::Option)),
            ("1.18.1", None),
            ("1.21.11", None),
            ("26.4.1", None),
            ("26.5-snapshot-1", None),
        ] {
            assert_eq!(Fix::of(version), fix, "{version}");
        }
    }

    #[test]
    fn repairs_its_file_and_leaves_a_good_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("log4j2_112-116.xml");
        let fix = Fix::of("1.16.5").unwrap();
        assert_eq!(
            fix.argument(),
            "-Dlog4j.configurationFile=log4j2_112-116.xml"
        );
        for damaged in [None, Some("<Configuration")] {
            if let Some(text) = damaged {
                fs::write(&file, text).unwrap();
            }
            fix.prepare(folder.path()).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), UNTIL_1_16.text);
        }
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        fix.prepare(folder.path()).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);

        // Without the file, the server would start with the hole, or without its log
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(fix.prepare(folder.path()).is_err());
    }
}
