//! What each server used of the computer in the last day.

use std::{
    collections::{HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::json_file;

/// The app keeps each measure for this time, and then only one line for each minute.
const DETAIL_MINUTES: u64 = 10;
const DAY_MINUTES: u64 = 24 * 60;
/// Up to this time, the chart has one point for each minute. A whole day has one for every five.
const HOUR_MINUTES: u64 = 60;

/// The use of one server, by its folder. It is lost without harm, so a damaged file is ignored.
#[derive(Default)]
pub struct History {
    records: HashMap<PathBuf, Record>,
    /// When the app asked Docker for its containers, open or not.
    docker_time: Option<u64>,
}

#[derive(Default)]
struct Record {
    samples: VecDeque<UsagePoint>,
    minutes: VecDeque<Minute>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    /// In seconds since 1970.
    pub time: u64,
    pub memory_mb: Option<u32>,
    /// Thousandths of the whole processor.
    pub cpu_permille: Option<u32>,
}

/// The measures of one minute. Its number counts since 1970.
#[derive(Debug, Clone, Copy)]
struct Minute {
    number: u64,
    memory: Total,
    cpu: Total,
}

#[derive(Debug, Clone, Copy, Default)]
struct Total {
    sum: u64,
    count: u32,
    highest: u32,
}

/// A minute in the file: its number, and the average and the highest of the memory and the
/// processor.
#[derive(Serialize, Deserialize)]
struct Saved(u64, Option<(u32, u32)>, Option<(u32, u32)>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub average: u32,
    pub highest: u32,
}

/// What a chart needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UsageHistory {
    /// The end of the chart, in seconds since 1970.
    pub now: u64,
    /// The seconds between two points. After a much longer time, nobody was measuring.
    pub step: u64,
    pub points: Vec<UsagePoint>,
    pub memory: Option<Summary>,
    pub cpu: Option<Summary>,
}

impl Total {
    fn add(&mut self, value: Option<u32>) {
        if let Some(value) = value {
            self.sum += u64::from(value);
            self.count += 1;
            self.highest = self.highest.max(value);
        }
    }

    fn average(&self) -> Option<u32> {
        let count = u64::from(self.count);
        let average = (self.sum + count / 2).checked_div(count)?;
        u32::try_from(average).ok()
    }

    fn save(&self) -> Option<(u32, u32)> {
        Some((self.average()?, self.highest))
    }

    fn load(saved: Option<(u32, u32)>) -> Self {
        saved.map_or(Self::default(), |(average, highest)| Self {
            sum: average.into(),
            count: 1,
            highest,
        })
    }
}

impl Minute {
    /// In the middle of the minute, but never after now.
    fn point(&self, now: u64) -> UsagePoint {
        UsagePoint {
            time: (self.number * 60 + 30).min(now),
            memory_mb: self.memory.average(),
            cpu_permille: self.cpu.average(),
        }
    }
}

impl Record {
    fn add(&mut self, point: UsagePoint) {
        let now = point.time;
        // Somebody can put the clock back
        self.samples
            .retain(|sample| sample.time < now && sample.time + DETAIL_MINUTES * 60 > now);
        let number = now / 60;
        self.minutes
            .retain(|minute| minute.number <= number && minute.number + DAY_MINUTES > number);
        self.samples.push_back(point);
        if self.minutes.back().is_none_or(|last| last.number != number) {
            self.minutes.push_back(Minute {
                number,
                memory: Total::default(),
                cpu: Total::default(),
            });
        }
        if let Some(minute) = self.minutes.back_mut() {
            minute.memory.add(point.memory_mb);
            minute.cpu.add(point.cpu_permille);
        }
    }

    fn view(&self, now: u64, minutes: u64) -> UsageHistory {
        let first = (now / 60 + 1).saturating_sub(minutes);
        let shown = || self.minutes.iter().filter(|minute| minute.number >= first);
        let (step, points) = if minutes <= DETAIL_MINUTES {
            // After the app opens again, the older part has only one point for each minute
            let start = self.samples.front().map_or(u64::MAX, |sample| sample.time);
            let older = shown().filter(|minute| (minute.number + 1) * 60 <= start);
            let detail = self
                .samples
                .iter()
                .filter(|sample| sample.time >= first * 60);
            let older = older.map(|minute| minute.point(now));
            (60, older.chain(detail.copied()).collect())
        } else if minutes <= HOUR_MINUTES {
            (60, shown().map(|minute| minute.point(now)).collect())
        } else {
            (5 * 60, join(shown(), 5, now))
        };
        UsageHistory {
            now,
            step,
            points,
            memory: summary(shown().map(|minute| minute.memory)),
            cpu: summary(shown().map(|minute| minute.cpu)),
        }
    }
}

/// One point for each group of minutes.
fn join<'a>(minutes: impl Iterator<Item = &'a Minute>, size: u64, now: u64) -> Vec<UsagePoint> {
    let mut groups: Vec<(u64, Total, Total)> = Vec::new();
    for minute in minutes {
        let group = minute.number / size;
        if groups.last().is_none_or(|(last, ..)| *last != group) {
            groups.push((group, Total::default(), Total::default()));
        }
        if let Some((_, memory, cpu)) = groups.last_mut() {
            memory.add(minute.memory.average());
            cpu.add(minute.cpu.average());
        }
    }
    let point = |(group, memory, cpu): (u64, Total, Total)| UsagePoint {
        time: ((group * size) * 60 + size * 30).min(now),
        memory_mb: memory.average(),
        cpu_permille: cpu.average(),
    };
    groups.into_iter().map(point).collect()
}

/// Every minute counts the same, although the app measures more often while somebody looks.
fn summary(minutes: impl Iterator<Item = Total>) -> Option<Summary> {
    let mut all = Total::default();
    let mut highest = 0;
    for minute in minutes {
        all.add(minute.average());
        highest = highest.max(minute.highest);
    }
    Some(Summary {
        average: all.average()?,
        highest,
    })
}

impl History {
    pub fn forget(&mut self, server: &Path) {
        self.records.remove(server);
    }

    pub fn add(&mut self, server: &Path, point: UsagePoint) {
        if let Some(record) = self.records.get_mut(server) {
            record.add(point);
        } else {
            let mut record = Record::default();
            record.add(point);
            self.records.insert(server.to_owned(), record);
        }
    }

    /// Whether it is time to look at Docker again, also if none of its servers is open.
    pub fn is_docker_due(&mut self, now: u64) -> bool {
        let is_due = self.docker_time.is_none_or(|last| now.abs_diff(last) >= 60);
        if is_due {
            self.docker_time = Some(now);
        }
        is_due
    }

    pub fn last_time(&self, server: &Path) -> Option<u64> {
        Some(self.records.get(server)?.samples.back()?.time)
    }

    /// The last minutes of a server, up to one day.
    pub fn view(&self, server: &Path, now: u64, minutes: u64) -> UsageHistory {
        let minutes = minutes.clamp(1, DAY_MINUTES);
        self.records.get(server).map_or_else(
            || Record::default().view(now, minutes),
            |r| r.view(now, minutes),
        )
    }

    pub fn load(file: &Path, now: u64) -> Self {
        let saved: HashMap<PathBuf, Vec<Saved>> = json_file::load(file).unwrap_or_default();
        let number = now / 60;
        let records = saved.into_iter().map(|(server, minutes)| {
            let minutes = minutes
                .into_iter()
                .map(|Saved(number, memory, cpu)| Minute {
                    number,
                    memory: Total::load(memory),
                    cpu: Total::load(cpu),
                });
            let is_recent =
                |minute: &Minute| minute.number <= number && minute.number + DAY_MINUTES > number;
            let record = Record {
                samples: VecDeque::new(),
                minutes: minutes.filter(is_recent).collect(),
            };
            (server, record)
        });
        let records = records.filter(|(_, record)| !record.minutes.is_empty());
        Self {
            records: records.collect(),
            docker_time: None,
        }
    }

    /// The text of the file, without a person who reads it in mind.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        // JSON has no way to write the name of a folder that is not text
        let records = self
            .records
            .iter()
            .filter(|(server, _)| server.to_str().is_some());
        let saved: HashMap<_, Vec<_>> = records
            .map(|(server, record)| {
                let minutes = record.minutes.iter();
                let save = |one: &Minute| Saved(one.number, one.memory.save(), one.cpu.save());
                (server, minutes.map(save).collect())
            })
            .collect();
        Ok(serde_json::to_vec(&saved)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000;

    fn point(time: u64, memory_mb: u32, cpu_permille: Option<u32>) -> UsagePoint {
        UsagePoint {
            time,
            memory_mb: Some(memory_mb),
            cpu_permille,
        }
    }

    #[test]
    fn keeps_the_detail_for_ten_minutes_and_the_minutes_for_a_day() {
        let server = Path::new("mc");
        let mut history = History::default();
        for second in (0..=25 * 3600).step_by(30) {
            history.add(server, point(START + second, 100, Some(10)));
        }
        let now = START + 25 * 3600;
        let count = |minutes| history.view(server, now, minutes).points.len();
        assert_eq!(count(10), 19);
        assert_eq!(count(60), 60);
        // The first group and the last one are not complete
        assert_eq!(count(24 * 60), 24 * 60 / 5 + 1);
        assert_eq!(history.records[server].minutes.len(), 24 * 60);
        assert_eq!(history.last_time(server), Some(now));
        assert_eq!(history.view(Path::new("other"), now, 60).points, []);
    }

    #[test]
    fn every_minute_counts_the_same() {
        let server = Path::new("mc");
        let mut history = History::default();
        // Ten measures while somebody looks, and one a minute later
        for second in 0..10 {
            history.add(server, point(START + second, 1000, Some(200)));
        }
        history.add(server, point(START + 60, 3000, None));
        let view = history.view(server, START + 61, 10);
        let memory = Summary {
            average: 2000,
            highest: 3000,
        };
        let cpu = Summary {
            average: 200,
            highest: 200,
        };
        assert_eq!((view.memory, view.cpu), (Some(memory), Some(cpu)));
        assert_eq!(view.points.len(), 11);
    }

    #[test]
    fn goes_on_after_the_app_opens_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/usage.json");
        let server = Path::new("mc ñ");
        assert_eq!(History::load(&file, START).records.len(), 0);

        let mut history = History::default();
        history.add(server, point(START - 25 * 3600, 5, None));
        json_file::replace(&file, history.to_bytes().unwrap()).unwrap();
        assert!(History::load(&file, START).records.is_empty());

        history.add(server, point(START, 100, Some(10)));
        history.add(server, point(START + 1, 201, Some(30)));
        json_file::replace(&file, history.to_bytes().unwrap()).unwrap();
        let mut history = History::load(&file, START + 120);
        history.add(server, point(START + 125, 400, None));
        let view = history.view(server, START + 130, 10);
        assert_eq!(
            view.points,
            [
                point(START + 30, 151, Some(20)),
                point(START + 125, 400, None)
            ]
        );
        assert_eq!(view.memory.unwrap().highest, 400);
        assert_eq!(view.cpu.unwrap().highest, 30);

        std::fs::write(&file, "{").unwrap();
        assert!(History::load(&file, START).records.is_empty());
    }

    #[test]
    fn survives_a_clock_that_goes_back() {
        let server = Path::new("mc");
        let mut history = History::default();
        history.add(server, point(START + 9000, 1, None));
        history.add(server, point(START, 2, None));
        let view = history.view(server, START, 10);
        assert_eq!(view.points, [point(START, 2, None)]);
        assert_eq!(view.memory.unwrap().highest, 2);
    }
}
