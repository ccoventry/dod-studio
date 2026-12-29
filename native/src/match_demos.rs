//! The HLTV demos of a POV demo's match that are on this PC, and the other way round
//! (#1584): the Demos page says that one is there when the project has none.
//!
//! They are never copies of each other (`known_demos` finds those). Which demos are of
//! one match is Find by Player's test (`player_search::same_match`), here only for the
//! ones that recorded the same half: from the roster that a search read, or else from
//! what a scan remembered of the demo's start, which goes by the players' user ids alone.
//!
//! Nothing is searched for: only what a scan or Find by Player read is known. A file is
//! looked at on disk before it is said.

use crate::known_demos::{
    Began, DemoStart, KnownDemos, OnDrive, Stores, on_disk, searched_on_disk,
};
use crate::player_search::roster::DemoType;
use crate::player_search::roster_cache::RosterCache;
use crate::player_search::same_match::Recorded;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_presence::FilePresence;
use hl_demo_auditor::Stamp;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// One recording of the match.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchDemo {
    /// Its best file that is there: the undamaged one as far as is known, then the longest.
    /// `None` for one that isn't offered: none is there, or its piece stands for it. The
    /// project can still have it.
    pub path: Option<String>,
    /// Every path it is known by, `path` among them, also of files that are gone: a
    /// project can still have it under one of those.
    pub files: Vec<String>,
}

/// The demo that is open.
#[derive(Clone, Debug)]
pub struct OpenDemo<'a> {
    pub path: &'a Path,
    pub is_hltv: bool,
    /// How many map loads it goes through.
    pub loads: usize,
}

/// A file of the other kind that recorded the same half.
struct Found {
    path: String,
    is_there: bool,
    damaged: bool,
    length_secs: f32,
    /// It only goes on through the half that the open demo begins on.
    begins_before: bool,
}

/// The demos of the other kind that recorded the same half as `open`, by path.
pub fn match_demos(stores: &Stores, open: &OpenDemo) -> Vec<MatchDemo> {
    let known = KnownDemos::load(&stores.known);
    let rosters = RosterCache::load(&stores.rosters);
    let mut presence = FilePresence::new();
    if !presence.drive_answers(open.path) {
        return Vec::new();
    }
    let Some(stamp) = hl_demo_auditor::stamp(open.path) else {
        return Vec::new();
    };
    let online_only = |path: &Path| CloudCheck::new().is_online_only(path);
    let began = began_of(&known, open.path, stamp, &online_only);
    let own = rosters
        .roster_at(open.path, stamp)
        .and_then(Recorded::of_roster)
        .or_else(|| recorded(began.as_ref()?, open.loads));
    let Some(own) = own else {
        return Vec::new();
    };
    let mut search = Search {
        own: &own,
        is_hltv: !open.is_hltv,
        stores,
        presence,
        found: BTreeMap::new(),
    };
    let told = search.searched(&rosters, &known);
    search.scanned(&known, &told);
    demos_of(search.found.into_values().collect(), !open.is_hltv)
}

/// Where the demo at `path` began, from the memory or else its start: the copies' lookup
/// (`known_demos`) is the one that keeps it. One only in the cloud isn't read.
fn began_of(
    known: &KnownDemos,
    path: &Path,
    stamp: Stamp,
    online_only: &dyn Fn(&Path) -> bool,
) -> Option<Began> {
    match known.at(path, stamp) {
        Some(entry) => entry.began.clone(),
        None if online_only(path) => None,
        None => DemoStart::read(path)?.began,
    }
}

/// What `began` says for the same-match test, of a demo that goes through `loads` map loads.
fn recorded(began: &Began, loads: usize) -> Option<Recorded<'_>> {
    Recorded::of_start(&began.map, &began.server, loads)
}

/// One look for the demos of the open one's half.
struct Search<'a> {
    own: &'a Recorded<'a>,
    /// The kind looked for.
    is_hltv: bool,
    stores: &'a Stores,
    presence: FilePresence,
    /// By recording.
    found: BTreeMap<String, Vec<Found>>,
}

impl Search<'_> {
    /// Adds what Find by Player read; the files its rosters could tell of, by
    /// `comparable_path` with their stamps, whether they are of the match or not.
    fn searched<'r>(
        &mut self,
        rosters: &'r RosterCache,
        known: &KnownDemos,
    ) -> HashSet<(&'r str, u64, u64)> {
        let mut told = HashSet::new();
        for file in rosters.recording_files() {
            // An older cache's roster has no server until the next search reads it.
            let Some(other) = Recorded::of_roster(file.roster) else {
                continue;
            };
            told.insert((file.key, file.stamp.size, file.stamp.modified_ns));
            let is_hltv = file.roster.demo_type == DemoType::Hltv;
            if !self.is_wanted(file.key, is_hltv, &other) {
                continue;
            }
            let (path, on_drive) = searched_on_disk(&file, &mut self.presence);
            let entry = known.at(Path::new(&path), file.stamp);
            let scan = entry.and_then(|k| k.scan.as_ref());
            let length = file.roster.length_secs;
            self.add(
                file.recording,
                Found {
                    path,
                    is_there: matches!(on_drive, OnDrive::There),
                    damaged: scan.is_some_and(|s| s.damaged),
                    length_secs: length.unwrap_or(0.0),
                    begins_before: other.begins_before(self.own),
                },
            );
        }
        told
    }

    /// Adds what a scan read, but for the files that Find by Player `told` of.
    fn scanned(&mut self, known: &KnownDemos, told: &HashSet<(&str, u64, u64)>) {
        for (key, entry) in known.files() {
            let (Some(recording), Some(began), Some(scan)) =
                (&entry.recording, &entry.began, &entry.scan)
            else {
                continue;
            };
            let stamp = entry.stamp();
            if told.contains(&(key.as_str(), stamp.size, stamp.modified_ns)) {
                continue;
            }
            let other = recorded(began, scan.maps.len());
            let Some(other) = other.filter(|o| self.is_wanted(key, scan.is_hltv, o)) else {
                continue;
            };
            let on_drive = on_disk(Path::new(&entry.path), stamp, &mut self.presence);
            self.add(
                recording,
                Found {
                    path: entry.path.clone(),
                    is_there: matches!(on_drive, OnDrive::There),
                    damaged: scan.damaged,
                    length_secs: scan.length_secs.unwrap_or(0.0),
                    begins_before: other.begins_before(self.own),
                },
            );
        }
    }

    fn is_wanted(&self, key: &str, is_hltv: bool, other: &Recorded) -> bool {
        is_hltv == self.is_hltv && self.own.same_time(other) && !self.stores.is_own(key)
    }

    fn add(&mut self, recording: &str, file: Found) {
        let files = self.found.entry(recording.to_string()).or_default();
        // A file that changed can be known by both, as it was and as it is.
        match files.iter_mut().find(|f| f.path == file.path) {
            Some(same) if file.is_there => *same = file,
            Some(_) => {}
            None => files.push(file),
        }
    }
}

/// The recordings, by path. When HLTV demos are looked for, one of a whole match gives way
/// to one that begins on the open demo's own half: Split Maps' piece of it, most often. POV
/// demos are of different players, so each counts.
fn demos_of(recordings: Vec<Vec<Found>>, of_hltv: bool) -> Vec<MatchDemo> {
    let begins_before = |files: &[Found]| files.iter().any(|f| f.begins_before);
    let has_own_half = recordings
        .iter()
        .any(|files| files.iter().any(|f| f.is_there) && !begins_before(files));
    let mut demos: Vec<MatchDemo> = recordings
        .into_iter()
        .map(|files| {
            let gives_way = of_hltv && has_own_half && begins_before(&files);
            let demo = best(files);
            MatchDemo {
                path: demo.path.filter(|_| !gives_way),
                ..demo
            }
        })
        .collect();
    demos.sort_by(|a, b| a.path.cmp(&b.path));
    demos
}

/// One recording's files as one demo.
fn best(mut files: Vec<Found>) -> MatchDemo {
    files.sort_by(|a, b| {
        (!a.is_there, a.damaged)
            .cmp(&(!b.is_there, b.damaged))
            .then(b.length_secs.total_cmp(&a.length_secs))
            .then_with(|| a.path.cmp(&b.path))
    });
    MatchDemo {
        path: files.first().filter(|f| f.is_there).map(|f| f.path.clone()),
        files: files.into_iter().map(|f| f.path).collect(),
    }
}

#[cfg(test)]
#[path = "match_demos_tests.rs"]
mod tests;
