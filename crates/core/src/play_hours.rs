//! How many people played on each server, hour by hour.

use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::json_file;

/// The interface joins the same hour of the last four weeks.
const SHOWN_HOURS: u64 = 4 * 7 * 24;
/// The measured hours of five weeks. The limit is a number and not an age, because with an age, a
/// computer that opens with a wrong date would lose all of them.
const KEPT_HOURS: usize = 35 * 24;
/// The age of the last hour of a server that somebody has deleted, to forget it.
const LONGEST_GONE: u64 = 35 * 24;

/// The players of each server, by its folder and the number of the hour since 1970. It is lost
/// without harm, so a damaged file is ignored.
#[derive(Default)]
pub struct PlayHours(HashMap<PathBuf, BTreeMap<u64, Hour>>);

#[derive(Default)]
struct Hour {
    /// One bit for each minute that the app measured. It looks many times in a minute, and it can
    /// close and open again, but each minute counts once.
    minutes: u64,
    /// The players of those minutes, added up.
    player_minutes: u64,
}

/// An hour in the file: its number, its minutes and their players.
#[derive(Serialize, Deserialize)]
struct Saved(u64, u64, u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayHour {
    /// Its number since 1970. The interface knows the time zone.
    pub hour: u64,
    /// How many of its minutes the app measured. Without any, the hour is not in the list.
    pub minutes: u32,
    /// The players of those minutes, added up.
    pub player_minutes: u64,
}

impl Hour {
    /// Adds the minutes of an earlier time with the app open. Both have the same minute if the app
    /// opened again at once, and it counts only there.
    fn join(&mut self, earlier: &Self) {
        let measured = u64::from(self.minutes.count_ones());
        let repeated = u64::from((self.minutes & earlier.minutes).count_ones());
        let players = self.player_minutes.saturating_mul(measured - repeated);
        // An hour without minutes has no players either
        let players = players.checked_div(measured).unwrap_or_default();
        self.minutes |= earlier.minutes;
        self.player_minutes = players.saturating_add(earlier.player_minutes);
    }
}

/// A wrong date leaves hours in the future, so the farthest ones go first, and not the oldest.
fn drop_the_farthest(hours: &mut BTreeMap<u64, Hour>, now: u64) {
    while hours.len() > KEPT_HOURS {
        let distance = |hour: Option<(&u64, &Hour)>| hour.map(|(hour, _)| hour.abs_diff(now));
        if distance(hours.last_key_value()) > distance(hours.first_key_value()) {
            hours.pop_last();
        } else {
            hours.pop_first();
        }
    }
}

impl PlayHours {
    pub fn forget(&mut self, server: &Path) {
        self.0.remove(server);
    }

    /// Counts the players of this minute, unless it already counts. The time is in seconds since
    /// 1970.
    pub fn add(&mut self, server: &Path, time: u64, players: u32) {
        let minute = time / 60;
        let now = minute / 60;
        let hours = self.0.entry(server.to_owned()).or_default();
        let hour = hours.entry(now).or_default();
        let bit = 1 << (minute % 60);
        if hour.minutes & bit == 0 {
            hour.minutes |= bit;
            hour.player_minutes = hour.player_minutes.saturating_add(players.into());
        }
        drop_the_farthest(hours, now);
    }

    /// Adds the hours of the file to the ones that the app has measured since it opened.
    pub fn join(&mut self, saved: Self, time: u64) {
        for (server, earlier) in saved.0 {
            let hours = self.0.entry(server).or_default();
            for (number, hour) in &earlier {
                hours.entry(*number).or_default().join(hour);
            }
            drop_the_farthest(hours, time / 3600);
        }
    }

    /// The measured hours of the last four weeks, with the oldest one first.
    pub fn view(&self, server: &Path, time: u64) -> Vec<PlayHour> {
        let now = time / 3600;
        let first = (now + 1).saturating_sub(SHOWN_HOURS);
        let hours = self.0.get(server).into_iter();
        hours
            .flat_map(|hours| hours.range(first..=now))
            .map(|(number, hour)| PlayHour {
                hour: *number,
                minutes: hour.minutes.count_ones(),
                player_minutes: hour.player_minutes,
            })
            .collect()
    }

    /// A missing or a damaged file is an empty history. The error means that the file can be good,
    /// but nobody can read it now. A server that was deleted long ago is not there any more.
    pub fn load(file: &Path, time: u64) -> io::Result<Self> {
        let is_damaged = |error: &io::Error| {
            let kinds = [io::ErrorKind::InvalidData, io::ErrorKind::UnexpectedEof];
            kinds.contains(&error.kind())
        };
        let saved: HashMap<PathBuf, Vec<Saved>> = match json_file::load(file) {
            Err(error) if is_damaged(&error) => HashMap::new(),
            saved => saved?,
        };
        let servers = saved.into_iter().map(|(server, hours)| {
            let hours = hours
                .into_iter()
                .map(|Saved(number, minutes, player_minutes)| {
                    let hour = Hour {
                        minutes,
                        player_minutes,
                    };
                    (number, hour)
                });
            (server, hours.collect::<BTreeMap<_, _>>())
        });
        let is_wanted = |(server, hours): &(PathBuf, BTreeMap<u64, Hour>)| {
            let Some((last, _)) = hours.last_key_value() else {
                return false;
            };
            // It looks for few folders, because one in another computer can take long
            (time / 3600).saturating_sub(*last) <= LONGEST_GONE || server.exists()
        };
        Ok(Self(servers.filter(is_wanted).collect()))
    }

    /// The text of the file, without a person who reads it in mind.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        // JSON has no way to write the name of a folder that is not text
        let servers = self
            .0
            .iter()
            .filter(|(server, _)| server.to_str().is_some());
        let saved: HashMap<_, Vec<_>> = servers
            .map(|(server, hours)| {
                let hours = hours.iter();
                let save = |(number, hour): (&u64, &Hour)| {
                    Saved(*number, hour.minutes, hour.player_minutes)
                };
                (server, hours.map(save).collect())
            })
            .collect();
        Ok(serde_json::to_vec(&saved)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of an hour.
    const START: u64 = 500_000 * 3600;
    const HOUR: u64 = 3600;

    fn hours(play: &PlayHours, server: &str, time: u64) -> Vec<(u64, u32, u64)> {
        let hours = play.view(Path::new(server), time).into_iter();
        hours
            .map(|one| (one.hour, one.minutes, one.player_minutes))
            .collect()
    }

    #[test]
    fn counts_each_minute_once() {
        let mut play = PlayHours::default();
        let server = Path::new("mc");
        // The app looks every two seconds, and somebody comes in the middle of the minute
        play.add(server, START, 2);
        play.add(server, START + 2, 3);
        play.add(server, START + 59, 3);
        assert_eq!(hours(&play, "mc", START + 59), [(500_000, 1, 2)]);
        play.add(server, START + 60, 3);
        assert_eq!(hours(&play, "mc", START + 60), [(500_000, 2, 5)]);
        // The clock goes back
        play.add(server, START + 5, 9);
        assert_eq!(hours(&play, "mc", START + 60), [(500_000, 2, 5)]);
        assert_eq!(hours(&play, "other", START), []);
    }

    #[test]
    fn a_time_without_measures_is_not_a_time_without_players() {
        let mut play = PlayHours::default();
        let server = Path::new("mc");
        for minute in 0..30 {
            play.add(server, START + minute * 60, 0);
        }
        // The app was closed for two hours
        play.add(server, START + 3 * HOUR, 1);
        assert_eq!(
            hours(&play, "mc", START + 3 * HOUR),
            [(500_000, 30, 0), (500_003, 1, 1)]
        );
    }

    #[test]
    fn shows_four_weeks_and_keeps_the_last_hours() {
        let mut play = PlayHours::default();
        let server = Path::new("mc");
        for hour in 0..40 * 24 {
            play.add(server, START + hour * HOUR, 1);
        }
        let last = 500_000 + 40 * 24 - 1;
        let shown = hours(&play, "mc", last * HOUR);
        assert_eq!(shown.len(), 28 * 24);
        assert_eq!(shown[0].0, last + 1 - 28 * 24);
        assert_eq!(shown[shown.len() - 1].0, last);
        let kept = &play.0[server];
        assert_eq!(kept.len(), 35 * 24);
        assert_eq!(kept.keys().next(), Some(&(last + 1 - 35 * 24)));
    }

    #[test]
    fn a_wrong_clock_does_not_delete_the_hours() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("play-hours.json");
        let mut play = PlayHours::default();
        let server = Path::new("mc");
        for hour in 0..28 * 24 {
            play.add(server, START + hour * HOUR, 1);
        }
        let now = START + (28 * 24 - 1) * HOUR;
        // The computer opens with the date of 40 days later, or with a very old one
        for wrong in [now + 40 * 24 * HOUR, HOUR] {
            play.add(server, wrong, 1);
            assert_eq!(hours(&play, "mc", now).len(), 28 * 24);
            json_file::replace(&file, play.to_bytes().unwrap()).unwrap();
            play = PlayHours::load(&file, START).unwrap();
            assert_eq!(hours(&play, "mc", now).len(), 28 * 24);
        }
    }

    #[test]
    fn the_hours_of_a_wrong_date_leave_before_the_good_ones() {
        let mut play = PlayHours::default();
        let server = Path::new("mc");
        let add = |play: &mut PlayHours, hours: std::ops::Range<u64>| {
            for hour in hours {
                play.add(server, START + hour * HOUR, 1);
            }
        };
        add(&mut play, 0..35 * 24);
        // Five hours with the date of 40 days later, and then five good ones
        let later = 75 * 24;
        add(&mut play, later..later + 5);
        add(&mut play, 35 * 24..35 * 24 + 5);
        let kept: Vec<_> = play.0[server].keys().map(|hour| hour - 500_000).collect();
        assert_eq!(kept, Vec::from_iter(5..35 * 24 + 5));
    }

    #[test]
    fn forgets_a_server_that_is_gone_for_long() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("play-hours.json");
        let here = folder.path().join("here");
        std::fs::create_dir(&here).unwrap();
        let gone = folder.path().join("gone");
        let mut play = PlayHours::default();
        play.add(&here, START, 1);
        play.add(&gone, START, 1);
        json_file::replace(&file, play.to_bytes().unwrap()).unwrap();
        let count = |time| PlayHours::load(&file, time).unwrap().0.len();
        assert_eq!(count(START + 35 * 24 * HOUR), 2);
        assert_eq!(count(START + (35 * 24 + 1) * HOUR), 1);
        let later = PlayHours::load(&file, START + 100 * 24 * HOUR).unwrap();
        assert!(later.0.contains_key(&here));
    }

    #[test]
    fn joins_the_hours_of_the_file_with_the_new_ones() {
        let server = Path::new("mc");
        let mut old = PlayHours::default();
        for minute in 0..3 {
            old.add(server, START + minute * 60, 4);
        }
        old.add(server, START - HOUR, 1);
        // The app closed and opened in the third minute
        let mut play = PlayHours::default();
        for minute in 2..4 {
            play.add(server, START + minute * 60, 2);
        }
        play.join(old, START);
        assert_eq!(
            hours(&play, "mc", START),
            [(499_999, 1, 1), (500_000, 4, 3 * 4 + 2)]
        );
    }

    #[test]
    fn goes_on_after_the_app_opens_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/play-hours.json");
        let server = Path::new("mc ñ");
        assert!(PlayHours::load(&file, START).unwrap().0.is_empty());

        let mut play = PlayHours::default();
        play.add(server, START, 2);
        json_file::replace(&file, play.to_bytes().unwrap()).unwrap();
        let mut play = PlayHours::load(&file, START).unwrap();
        // The same minute, before and after
        play.add(server, START + 40, 2);
        play.add(server, START + 60, 1);
        assert_eq!(hours(&play, "mc ñ", START + 60), [(500_000, 2, 3)]);

        for damaged in ["{", "[]", r#"{"mc":[[1,2]]}"#] {
            std::fs::write(&file, damaged).unwrap();
            assert!(
                PlayHours::load(&file, START).unwrap().0.is_empty(),
                "{damaged}"
            );
        }
        let strange = format!(r#"{{"mc":[[{0},{0},{0}],[500000,1,{0}]]}}"#, u64::MAX);
        std::fs::write(&file, strange).unwrap();
        let mut play = PlayHours::load(&file, START).unwrap();
        play.add(Path::new("mc"), START + 60, 5);
        assert_eq!(hours(&play, "mc", START), [(500_000, 2, u64::MAX)]);
    }
}
