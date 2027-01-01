//! Who plays in a server, and since when.

use std::{
    collections::{BTreeMap, HashSet},
    mem,
};

use serde::Serialize;

use crate::{ping::Players, players::HIDDEN_NAME, status::Status};

/// With the window closed, the app looks once a minute, and one look can fail. After a longer time,
/// a player can have gone and come back, and nobody knows it.
const LONGEST_GAP: u64 = 3 * 60;

/// A player who is in a server now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub name: String,
    /// When the app first saw the player, in seconds since 1970.
    pub since: u64,
    /// The player was already inside, so nobody knows how long before.
    pub is_at_least: bool,
}

/// The players that the app has seen in one server, without a break. All the times are in seconds
/// since 1970.
#[derive(Debug, Default)]
pub struct Visits {
    /// The last time that the app knew everybody who was inside. Whoever comes later is new.
    complete: Option<u64>,
    /// The process of the server, and when the app last saw it.
    process: Option<(u32, u64)>,
    players: BTreeMap<String, Seen>,
}

#[derive(Debug)]
struct Seen {
    since: u64,
    is_at_least: bool,
    /// The last time that the name was there.
    last: u64,
    is_missing: bool,
}

impl Visits {
    /// Takes note of what a check has found. All the containers have the same number of process, so a
    /// container that closes and opens again between two looks seems the same one. `docker ps` does
    /// not say when it started, and to ask for it takes too long for each check. With the window open,
    /// the app looks every two seconds and sees it start.
    pub fn check(
        &mut self,
        status: &Status,
        process: Option<u32>,
        players: Option<&Players>,
        now: u64,
    ) {
        if let Some(process) = process {
            let last = self.process.replace((process, now));
            if let Some((before, time)) = last
                && before != process
            {
                // Everybody has come in since then, but nobody knows when if that was long ago
                self.players.clear();
                self.complete = is_near(time, now).then_some(now);
            }
        }
        match (status, players) {
            (Status::Running, Some(players)) => {
                let online = usize::try_from(players.online).unwrap_or(usize::MAX);
                let names = players.names.iter().map(String::as_str);
                self.look(names, online, now);
            }
            (Status::Stopped(None), _) => {
                // The next one is another start, and the app already knows that nobody is inside
                self.process = None;
                self.players.clear();
                self.complete = Some(now);
            }
            // It is another process, so whoever was inside has left. A server that hangs when the
            // app opens looks the same, and only the ones that were not open have nobody inside.
            (Status::Starting, _) => {
                self.players.clear();
                if self.knows_everybody(now) {
                    self.complete = Some(now);
                }
            }
            // It did not answer, or the app cannot know
            _ => {}
        }
    }

    /// `online` is how many players there are. With more than 12, the game only tells some names,
    /// different ones each time.
    pub fn look<'a>(&mut self, names: impl Iterator<Item = &'a str>, online: usize, now: u64) {
        let names: HashSet<_> = names.filter(|name| *name != HIDDEN_NAME).collect();
        self.players.retain(|_, seen| is_near(seen.last, now));
        let is_at_least = !self.knows_everybody(now);
        if names.len() >= online {
            self.complete = Some(now);
            // One check can miss a name, and the next one tells
            self.players.retain(|name, seen| {
                names.contains(name.as_str()) || !mem::replace(&mut seen.is_missing, true)
            });
        }
        for name in names {
            let seen = self.players.entry(name.to_owned()).or_insert(Seen {
                since: now,
                is_at_least,
                last: now,
                is_missing: false,
            });
            seen.last = now;
            seen.is_missing = false;
        }
    }

    pub fn list(&self) -> Vec<Visit> {
        let players = self.players.iter();
        players
            .map(|(name, seen)| Visit {
                name: name.clone(),
                since: seen.since,
                is_at_least: seen.is_at_least,
            })
            .collect()
    }

    fn knows_everybody(&self, now: u64) -> bool {
        self.complete.is_some_and(|time| is_near(time, now))
    }
}

/// Whether nothing can have changed since a look without the app knowing it.
fn is_near(time: u64, now: u64) -> bool {
    now.saturating_sub(time) <= LONGEST_GAP
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::Reason;

    /// The names, since when, and whether it can be longer.
    fn list(visits: &Visits) -> Vec<(String, u64, bool)> {
        let visits = visits.list().into_iter();
        visits
            .map(|one| (one.name, one.since, one.is_at_least))
            .collect()
    }

    fn seen(name: &str, since: u64) -> (String, u64, bool) {
        (name.to_owned(), since, false)
    }

    fn at_least(name: &str, since: u64) -> (String, u64, bool) {
        (name.to_owned(), since, true)
    }

    fn answers(visits: &mut Visits, names: &[&str], online: u32, now: u64) {
        let players = Players {
            online,
            max: 20,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        };
        visits.check(&Status::Running, Some(1), Some(&players), now);
    }

    #[test]
    fn a_player_who_was_already_inside_has_at_least_that_time() {
        let mut visits = Visits::default();
        answers(&mut visits, &["Ana"], 1, 1000);
        answers(&mut visits, &["Leo", "Ana"], 2, 1002);
        assert_eq!(list(&visits), [at_least("Ana", 1000), seen("Leo", 1002)]);
    }

    #[test]
    fn one_missed_check_does_not_begin_again_and_two_do() {
        let mut visits = Visits::default();
        answers(&mut visits, &[], 0, 1000);
        answers(&mut visits, &["Ana"], 1, 1002);
        answers(&mut visits, &[], 0, 1004);
        answers(&mut visits, &["Ana"], 1, 1006);
        assert_eq!(list(&visits), [seen("Ana", 1002)]);
        // Not in a row
        answers(&mut visits, &[], 0, 1008);
        answers(&mut visits, &["Ana"], 1, 1010);
        assert_eq!(list(&visits), [seen("Ana", 1002)]);

        answers(&mut visits, &[], 0, 1012);
        answers(&mut visits, &[], 0, 1014);
        assert!(list(&visits).is_empty());
        answers(&mut visits, &["Ana"], 1, 1016);
        assert_eq!(list(&visits), [seen("Ana", 1016)]);
    }

    #[test]
    fn a_server_that_does_not_answer_for_a_moment_keeps_its_players() {
        let mut visits = Visits::default();
        answers(&mut visits, &[], 0, 1000);
        answers(&mut visits, &["Ana"], 1, 1060);
        visits.check(&Status::Running, Some(1), None, 1120);
        let silent = Status::Unknown(Reason::NotResponding);
        visits.check(&silent, Some(1), None, 1121);
        answers(&mut visits, &["Ana"], 1, 1182);
        assert_eq!(list(&visits), [seen("Ana", 1060)]);

        // After a long time without a look, such as with the computer asleep, nobody knows
        answers(&mut visits, &["Ana"], 1, 5000);
        assert_eq!(list(&visits), [at_least("Ana", 5000)]);
    }

    #[test]
    fn nobody_is_inside_before_a_server_opens() {
        let mut visits = Visits::default();
        visits.check(&Status::Stopped(None), None, None, 1000);
        // A large modpack needs some minutes
        for now in (1002..1600).step_by(2) {
            visits.check(&Status::Starting, Some(1), None, now);
        }
        answers(&mut visits, &["Ana"], 1, 1600);
        assert_eq!(list(&visits), [seen("Ana", 1600)]);

        // Another start, with the same player
        visits.check(&Status::Starting, Some(2), None, 1602);
        answers(&mut visits, &["Ana"], 1, 1604);
        assert_eq!(list(&visits), [seen("Ana", 1604)]);

        // The same when the app does not know all the names
        for now in [1700, 1800] {
            answers(&mut visits, &["Ana"], 13, now);
        }
        visits.check(&Status::Starting, Some(1), None, 1802);
        answers(&mut visits, &["Ana"], 13, 1804);
        assert_eq!(list(&visits), [at_least("Ana", 1804)]);
    }

    #[test]
    fn a_server_that_was_stopped_for_an_hour_opens_empty() {
        let ana = Players {
            online: 1,
            max: 20,
            names: vec!["Ana".into()],
        };
        let mut visits = Visits::default();
        visits.check(&Status::Stopped(None), None, None, 1000);
        visits.check(&Status::Running, Some(1), Some(&ana), 1060);
        for now in (1120..5000).step_by(60) {
            visits.check(&Status::Stopped(None), None, None, now);
        }
        // It opens between two looks
        visits.check(&Status::Running, Some(2), Some(&ana), 5010);
        assert_eq!(list(&visits), [seen("Ana", 5010)]);
    }

    #[test]
    fn a_server_that_does_not_answer_when_the_app_opens_can_have_players() {
        let mut visits = Visits::default();
        visits.check(&Status::Starting, Some(1), None, 1000);
        answers(&mut visits, &["Ana"], 1, 1002);
        assert_eq!(list(&visits), [at_least("Ana", 1002)]);

        // On Linux, a container can go on while Docker is closed
        let mut visits = Visits::default();
        let closed = Status::Stopped(Some(Reason::DockerStopped));
        visits.check(&closed, None, None, 1000);
        answers(&mut visits, &["Ana"], 1, 1002);
        assert_eq!(list(&visits), [at_least("Ana", 1002)]);
    }

    #[test]
    fn a_name_that_the_server_does_not_tell_can_still_be_inside() {
        let mut visits = Visits::default();
        answers(&mut visits, &["Ana", "Leo"], 2, 1000);
        // More than 12 players, and the game tells other names each time
        for now in (1002..1100).step_by(2) {
            answers(&mut visits, &["Leo"], 13, now);
        }
        answers(&mut visits, &["Ana"], 13, 1100);
        assert_eq!(
            list(&visits),
            [at_least("Ana", 1000), at_least("Leo", 1000)]
        );
        // Without all the names for some minutes, nobody knows when this one came
        answers(&mut visits, &["Bob"], 13, 1250);
        assert_eq!(list(&visits)[1], at_least("Bob", 1250));
        // The answer of the command has all of them
        visits.look(["Bob", "Eva"].into_iter(), 2, 1252);
        visits.look(["Bob", "Eva", "Zoe"].into_iter(), 3, 1282);
        assert_eq!(
            list(&visits),
            [
                at_least("Bob", 1250),
                at_least("Eva", 1252),
                seen("Zoe", 1282)
            ]
        );
    }

    #[test]
    fn a_restart_between_two_looks_begins_again() {
        let ana = Players {
            online: 13,
            max: 20,
            names: vec!["Ana".into()],
        };
        let mut visits = Visits::default();
        visits.check(&Status::Running, Some(1), Some(&ana), 1000);
        // Another process, so she has come in since the last look
        visits.check(&Status::Running, Some(2), Some(&ana), 1060);
        assert_eq!(list(&visits), [seen("Ana", 1060)]);
        visits.check(&Status::Running, Some(2), Some(&ana), 1062);
        assert_eq!(list(&visits), [seen("Ana", 1060)]);
        // It can have opened again long before this look
        visits.check(&Status::Running, Some(3), Some(&ana), 5000);
        assert_eq!(list(&visits), [at_least("Ana", 5000)]);
    }

    #[test]
    fn an_answer_that_does_not_tell_the_players_ends_no_visit() {
        let mut visits = Visits::default();
        answers(&mut visits, &["Ana"], 1, 1000);
        for now in [1002, 1004, 1006, 1008] {
            visits.check(&Status::Running, Some(1), None, now);
        }
        answers(&mut visits, &["Ana"], 1, 1010);
        assert_eq!(list(&visits), [at_least("Ana", 1000)]);
    }

    #[test]
    fn a_player_who_hides_the_name_is_not_a_player_with_that_name() {
        let mut visits = Visits::default();
        answers(&mut visits, &["Anonymous Player", "Ana"], 2, 1000);
        assert_eq!(list(&visits), [at_least("Ana", 1000)]);
        // The hidden one can be the one who shows the name now
        answers(&mut visits, &["Leo", "Ana"], 2, 1002);
        assert_eq!(list(&visits)[1], at_least("Leo", 1002));
    }
}
