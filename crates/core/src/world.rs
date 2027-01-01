//! What a world says about its own time. The game keeps it in `level.dat`, so it also counts from
//! before the user had the app.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
    time::UNIX_EPOCH,
};

use flate2::read::GzDecoder;
use serde::Serialize;

use crate::properties;

/// The game runs this number of times in a second, unless it is too slow.
pub(crate) const TICKS_IN_A_SECOND: u64 = 20;
/// The file of a modpack has some megabytes, and a damaged one could say anything.
const LARGEST_LEVEL: u64 = 64 << 20;
/// The game does not allow more either.
const DEEPEST: u32 = 512;

/// All the times are in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldTimes {
    /// How long the world has run.
    pub total: u64,
    /// When the game wrote that total, since 1970.
    pub saved: Option<u64>,
    /// When the server wrote its last line, since 1970. A closed one closed then.
    pub last_line: Option<u64>,
}

/// Reads the times of the world of a server, or nothing if it has no world yet. `data` is the
/// folder with `server.properties`.
pub fn world_times(data: &Path) -> io::Result<Option<WorldTimes>> {
    let Ok(world) = properties::world_folder(data) else {
        return Ok(None);
    };
    let level = world.join("level.dat");
    let file = match fs::metadata(&level) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        // A pipe would wait for ever
        Ok(metadata) if !metadata.is_file() => return Ok(None),
        _ => File::open(&level)?,
    };
    let mut bytes = Vec::new();
    GzDecoder::new(file)
        .take(LARGEST_LEVEL)
        .read_to_end(&mut bytes)?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "level.dat is not a world");
    let (ticks, last_played) = Tags(&bytes).times().ok_or_else(invalid)?;
    let seconds = |milliseconds: i64| u64::try_from(milliseconds / 1000).ok();
    Ok(Some(WorldTimes {
        total: u64::try_from(ticks).unwrap_or_default() / TICKS_IN_A_SECOND,
        saved: last_played.and_then(seconds),
        last_line: written(&data.join("logs/latest.log")),
    }))
}

/// When the game last wrote the world of a server, in seconds since 1970. For a world that the app
/// cannot read, it is the date of its file.
pub fn last_save(data: &Path) -> Option<u64> {
    let times = world_times(data).ok().flatten();
    times.and_then(|times| times.saved).or_else(|| {
        let world = properties::world_folder(data).ok()?;
        written(&world.join("level.dat"))
    })
}

/// The date of a file, in seconds since 1970.
fn written(file: &Path) -> Option<u64> {
    let time = fs::metadata(file).ok()?.modified().ok()?;
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

const END: u8 = 0;
const LONG: u8 = 4;
const COMPOUND: u8 = 10;

/// Reads the format of the game, NBT: each tag has a kind, a name and a value. Without an answer,
/// the bytes are not in that format.
struct Tags<'a>(&'a [u8]);

impl<'a> Tags<'a> {
    /// `Time` and `LastPlayed` of the group `Data`. A world without `Time` has never run.
    fn times(mut self) -> Option<(i64, Option<i64>)> {
        if self.byte()? != COMPOUND {
            return None;
        }
        self.text()?;
        while let Some((kind, name)) = self.tag()? {
            if (kind, name) != (COMPOUND, b"Data") {
                self.skip(kind, 0)?;
                continue;
            }
            let (mut ticks, mut last_played) = (0, None);
            while let Some((kind, name)) = self.tag()? {
                match (kind, name) {
                    (LONG, b"Time") => ticks = self.long()?,
                    (LONG, b"LastPlayed") => last_played = Some(self.long()?),
                    _ => self.skip(kind, 0)?,
                }
            }
            return Some((ticks, last_played));
        }
        None
    }

    /// The next tag of a group, or `Some(None)` at its end.
    #[expect(clippy::option_option, reason = "the end of a group is not an error")]
    fn tag(&mut self) -> Option<Option<(u8, &'a [u8])>> {
        match self.byte()? {
            END => Some(None),
            kind => Some(Some((kind, self.text()?))),
        }
    }

    fn skip(&mut self, kind: u8, depth: u32) -> Option<()> {
        if depth > DEEPEST {
            return None;
        }
        let size = match kind {
            1 => 1,
            2 => 2,
            3 | 5 => 4,
            LONG | 6 => 8,
            7 => self.length()?,
            8 => return self.text().map(drop),
            9 => {
                let kind = self.byte()?;
                let length = self.length()?;
                // An empty list can have the kind of nothing
                if length > 0 && kind == END {
                    return None;
                }
                for _ in 0..length {
                    self.skip(kind, depth + 1)?;
                }
                return Some(());
            }
            COMPOUND => {
                while let Some((kind, _)) = self.tag()? {
                    self.skip(kind, depth + 1)?;
                }
                return Some(());
            }
            11 => self.length()?.checked_mul(4)?,
            12 => self.length()?.checked_mul(8)?,
            _ => return None,
        };
        self.take(size).map(drop)
    }

    fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn long(&mut self) -> Option<i64> {
        let bytes = self.take(8)?.try_into().ok()?;
        Some(i64::from_be_bytes(bytes))
    }

    fn length(&mut self) -> Option<usize> {
        let bytes = self.take(4)?.try_into().ok()?;
        usize::try_from(i32::from_be_bytes(bytes)).ok()
    }

    fn text(&mut self) -> Option<&'a [u8]> {
        let bytes = self.take(2)?.try_into().ok()?;
        self.take(usize::from(u16::from_be_bytes(bytes)))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::GzEncoder};

    use super::*;

    fn named(kind: u8, name: &str, value: &[u8]) -> Vec<u8> {
        let length = u16::try_from(name.len()).unwrap().to_be_bytes();
        [&[kind], &length[..], name.as_bytes(), value].concat()
    }

    fn group(tags: &[Vec<u8>]) -> Vec<u8> {
        [tags.concat(), vec![END]].concat()
    }

    /// A world with every kind of tag before the times.
    fn level(ticks: i64) -> Vec<u8> {
        let int = |value: i32| value.to_be_bytes().to_vec();
        let list = [vec![3], int(2), int(1), int(2)].concat();
        let groups = [vec![COMPOUND], int(1), group(&[named(1, "byte", &[1])])].concat();
        let data = group(&[
            named(1, "hardcore", &[0]),
            named(2, "short", &[0, 1]),
            named(3, "version", &int(19133)),
            named(5, "float", &[0; 4]),
            named(6, "double", &[0; 8]),
            named(7, "bytes", &[int(3), vec![1, 2, 3]].concat()),
            named(8, "LevelName", &[0, 5, b'w', b'o', b'r', b'l', b'd']),
            named(9, "list", &list),
            named(9, "groups", &groups),
            named(9, "empty", &[vec![END], int(0)].concat()),
            named(11, "ints", &[int(1), int(7)].concat()),
            named(12, "longs", &[int(1), vec![0; 8]].concat()),
            named(COMPOUND, "Player", &group(&[named(LONG, "Time", &[9; 8])])),
            named(LONG, "Time", &ticks.to_be_bytes()),
            named(LONG, "LastPlayed", &1_798_000_000_123_i64.to_be_bytes()),
        ]);
        let other = named(COMPOUND, "fml", &group(&[named(LONG, "Time", &[1; 8])]));
        named(
            COMPOUND,
            "",
            &group(&[other, named(COMPOUND, "Data", &data)]),
        )
    }

    fn write(data: &Path, bytes: &[u8]) {
        fs::create_dir_all(data.join("my world")).unwrap();
        fs::write(data.join("server.properties"), "level-name=my world").unwrap();
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(bytes).unwrap();
        fs::write(data.join("my world/level.dat"), gzip.finish().unwrap()).unwrap();
    }

    #[test]
    fn reads_how_long_a_world_has_run() {
        let data = tempfile::tempdir().unwrap();
        assert_eq!(world_times(data.path()).unwrap(), None);
        assert_eq!(last_save(data.path()), None);
        write(data.path(), &level(20 * 3600));
        let times = world_times(data.path()).unwrap().unwrap();
        assert_eq!((times.total, times.saved), (3600, Some(1_798_000_000)));
        assert_eq!(last_save(data.path()), Some(1_798_000_000));
        assert_eq!(times.last_line, None);

        fs::create_dir(data.path().join("logs")).unwrap();
        let log = File::create(data.path().join("logs/latest.log")).unwrap();
        let time = UNIX_EPOCH + std::time::Duration::from_secs(1_798_000_009);
        log.set_modified(time).unwrap();
        let times = world_times(data.path()).unwrap().unwrap();
        assert_eq!(times.last_line, Some(1_798_000_009));
    }

    #[test]
    fn a_damaged_world_is_an_error_and_not_a_time() {
        let data = tempfile::tempdir().unwrap();
        let good = level(20);
        for size in 0..good.len() {
            write(data.path(), &good[..size]);
            // The end of the file has only the end of the last groups
            if size < good.len() - 2 {
                assert!(world_times(data.path()).is_err(), "{size} bytes");
            }
        }
        fs::write(data.path().join("my world/level.dat"), "text").unwrap();
        assert!(world_times(data.path()).is_err());
        let file = File::options()
            .append(true)
            .open(data.path().join("my world/level.dat"));
        let time = UNIX_EPOCH + std::time::Duration::from_secs(1_798_000_009);
        file.unwrap().set_modified(time).unwrap();
        assert_eq!(last_save(data.path()), Some(1_798_000_009));
        write(data.path(), &level(-5));
        assert_eq!(world_times(data.path()).unwrap().unwrap().total, 0);
    }

    #[test]
    fn a_group_without_an_end_does_not_fill_the_memory() {
        let deep = named(9, "a", &[]);
        let nested = [9, 0, 0, 0, 1].repeat(2000);
        let bytes = [named(COMPOUND, "", &[]), deep, nested].concat();
        assert_eq!(Tags(&bytes).times(), None);
    }
}
