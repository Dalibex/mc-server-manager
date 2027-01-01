use std::{
    cmp::Reverse,
    env, fs,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::version::numbers;

/// A Java that is installed on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Java {
    pub program: PathBuf,
    pub version: String,
    pub major: u32,
}

/// Lists the newest update of each installed version, from the oldest version to the newest.
/// `own` is the folder with the ones that the app downloaded.
pub fn installed(own: Option<&Path>) -> Vec<Java> {
    let mut homes = homes();
    homes.extend(own.into_iter().flat_map(folders_in));
    read_all(homes)
}

fn folders_in(parent: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let folders = fs::read_dir(parent).into_iter().flatten().flatten();
    folders.map(|entry| entry.path())
}

/// The version to download for a server. Temurin does not have all of them.
pub fn to_download(needed: Option<u32>) -> u32 {
    match needed {
        Some(16) => 17,
        Some(needed) => needed,
        None => 25,
    }
}

/// The oldest Java that a version of Minecraft accepts.
/// <https://minecraft.wiki/w/Tutorial:Update_Java>
pub fn needed_by(minecraft: &str) -> Option<u32> {
    if let Some((year, week)) = minecraft.split_once('w') {
        // A test version, such as `24w14a`. The app does not know the ones before 2022.
        let when = (
            year.parse::<u32>().ok()?,
            week.get(..2)?.parse::<u32>().ok()?,
        );
        return match when {
            (..22, _) => None,
            (22 | 23, _) | (24, ..14) => Some(17),
            (24 | 25, _) => Some(21),
            _ => Some(25),
        };
    }
    let mut numbers = minecraft
        .split(['.', '-', ' '])
        .map(|number| number.parse::<u32>().ok());
    let major = numbers.next()??;
    let minor = numbers.next().flatten().unwrap_or(0);
    let patch = numbers.next().flatten().unwrap_or(0);
    Some(match (major, minor, patch) {
        (1, ..=16, _) => 8,
        (1, 17, _) => 16,
        (1, 18 | 19, _) | (1, 20, ..=4) => 17,
        (1, _, _) => 21,
        _ => 25,
    })
}

/// The oldest one that is enough, because old mods fail with a newer Java.
pub fn best(installed: &[Java], needed: Option<u32>) -> Option<&Java> {
    match needed {
        Some(needed) => installed.iter().find(|java| java.major >= needed),
        None => installed.last(),
    }
}

fn read_all(homes: Vec<PathBuf>) -> Vec<Java> {
    let mut seen = Vec::new();
    let mut found: Vec<Java> = homes
        .into_iter()
        .filter_map(|home| {
            let real = home.canonicalize().ok()?;
            if seen.contains(&real) {
                return None;
            }
            seen.push(real);
            read(&home)
        })
        .collect();
    found.sort_by_key(|java| Reverse((java.major, numbers(&java.version))));
    found.dedup_by_key(|java| java.major);
    found.reverse();
    found
}

/// Every Java has a `release` file with its version, so the app does not run it to know.
fn read(home: &Path) -> Option<Java> {
    let program = home
        .join("bin")
        .join(format!("java{}", env::consts::EXE_SUFFIX));
    if !program.is_file() {
        return None;
    }
    let release = fs::read_to_string(home.join("release")).ok()?;
    let version = release
        .lines()
        .find_map(|line| line.strip_prefix("JAVA_VERSION="))?
        .trim()
        .trim_matches('"')
        .to_owned();
    let major = match numbers(&version)[..] {
        // Java 8 calls itself 1.8
        [1, major, ..] | [major, ..] => u32::try_from(major).ok()?,
        [] => return None,
    };
    Some(Java {
        program,
        version,
        major,
    })
}

fn homes() -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    let mut parents = Vec::new();
    if cfg!(windows) {
        let programs = [
            env::var_os("ProgramFiles").map(PathBuf::from),
            env::var_os("LOCALAPPDATA").map(|folder| PathBuf::from(folder).join("Programs")),
        ];
        for folder in programs.into_iter().flatten() {
            for vendor in [
                "Java",
                "Eclipse Adoptium",
                "Microsoft",
                "Zulu",
                "Amazon Corretto",
                "BellSoft",
                "Semeru",
            ] {
                parents.push(folder.join(vendor));
            }
        }
    } else {
        parents.extend(["/usr/lib/jvm", "/usr/java", "/opt"].map(PathBuf::from));
        // In the PATH there is a link into the real folder
        let path = env::var_os("PATH").unwrap_or_default();
        homes.extend(env::split_paths(&path).filter_map(|folder| {
            let program = folder.join("java").canonicalize().ok()?;
            Some(program.parent()?.parent()?.to_owned())
        }));
    }
    if let Some(user) = env::home_dir() {
        // From IntelliJ and SDKMAN
        parents.extend([user.join(".jdks"), user.join(".sdkman/candidates/java")]);
    }
    homes.extend(parents.iter().flat_map(|parent| folders_in(parent)));
    homes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(root: &Path, name: &str, version: &str) -> PathBuf {
        let home = root.join(name);
        fs::create_dir_all(home.join("bin")).unwrap();
        let program = format!("bin/java{}", env::consts::EXE_SUFFIX);
        fs::write(home.join(program), "").unwrap();
        let release = format!("IMPLEMENTOR=\"x\"\nJAVA_VERSION=\"{version}\"\n");
        fs::write(home.join("release"), release).unwrap();
        home
    }

    #[test]
    fn picks_the_oldest_java_that_is_enough() {
        let root = tempfile::tempdir().unwrap();
        let mut homes: Vec<_> = [
            ("26", "26"),
            ("old", "1.8.0_392"),
            ("21-new", "21.0.10"),
            ("21-old", "21.0.9"),
        ]
        .map(|(name, version)| install(root.path(), name, version))
        .into();
        homes.push(homes[0].clone());
        homes.push(root.path().join("missing"));
        fs::create_dir(root.path().join("empty")).unwrap();
        homes.push(root.path().join("empty"));

        let installed = read_all(homes);
        let versions: Vec<_> = installed.iter().map(|java| &java.version[..]).collect();
        assert_eq!(versions, ["1.8.0_392", "21.0.10", "26"]);

        let best = |needed| best(&installed, needed).map(|java| &java.version[..]);
        assert_eq!(folders_in(root.path()).count(), 5);
        assert_eq!(best(Some(8)), Some("1.8.0_392"));
        assert_eq!(best(Some(17)), Some("21.0.10"));
        assert_eq!(best(Some(25)), Some("26"));
        assert_eq!(best(Some(27)), None);
        assert_eq!(best(None), Some("26"));
    }

    #[test]
    fn knows_the_java_of_each_minecraft() {
        for (minecraft, java) in [
            ("1.12.2", Some(8)),
            ("1.17", Some(16)),
            ("1.20.1", Some(17)),
            ("1.20.4", Some(17)),
            ("1.20.5", Some(21)),
            ("1.21", Some(21)),
            ("26.3", Some(25)),
            ("26.3-pre1", Some(25)),
            ("22w03a", Some(17)),
            ("22w13oneblockatatime", Some(17)),
            ("24w13a", Some(17)),
            ("24w14a", Some(21)),
            ("25w14craftmine", Some(21)),
            ("26w14a", Some(25)),
            ("26.5-snapshot-1", Some(25)),
            ("20w45a", None),
            ("world", None),
        ] {
            assert_eq!(needed_by(minecraft), java, "{minecraft}");
        }
    }
}
