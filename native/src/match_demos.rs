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
    Began, Known, KnownDemos, OnDrive, Recorded as Read, ScannedAs, Stores, on_disk,
    searched_on_disk,
};
use crate::player_search::roster::DemoType;
use crate::player_search::roster_cache::{RecordingFile, RosterCache};
use crate::player_search::same_match::Recorded;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_presence::FilePresence;
use std::collections::BTreeMap;
use std::path::Path;

/// One recording of the match.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchDemo {
    /// Its best file that is there: the undamaged one as far as is known, then the longest.
    pub path: String,
    /// Every file of it that Studio knows of, `path` among them, also on a drive that
    /// isn't there now.
    pub files: Vec<String>,
}

/// A file of the other kind that recorded the same half.
struct Found {
    path: String,
    is_there: bool,
    damaged: bool,
    length_secs: f32,
}

/// The demos of the other kind that recorded the same half as the demo at `path`, which is
/// an HLTV demo or a POV one, by path.
pub fn match_demos(stores: &Stores, path: &Path, is_hltv: bool) -> Vec<MatchDemo> {
    let online_only = |path: &Path| CloudCheck::new().is_online_only(path);
    look(stores, path, is_hltv, &online_only)
}

/// [`match_demos`] with the "is this file only in the cloud" check given.
fn look(
    stores: &Stores,
    path: &Path,
    is_hltv: bool,
    online_only: &dyn Fn(&Path) -> bool,
) -> Vec<MatchDemo> {
    let mut presence = FilePresence::new();
    if !presence.drive_answers(path) {
        return Vec::new();
    }
    let Some(stamp) = hl_demo_auditor::stamp(path) else {
        return Vec::new();
    };
    let known = KnownDemos::load(&stores.known);
    let rosters = RosterCache::load(&stores.rosters);
    // Its start, when nothing remembers it: the copies' lookup keeps it (known_demos).
    let began = known.at(path, stamp).map(|k| k.began.clone());
    let roster = rosters.roster_at(path, stamp);
    let began = match began {
        Some(began) => began,
        None if roster.is_none() && !online_only(path) => {
            Read::read(path).and_then(|read| read.began)
        }
        None => None,
    };
    let scan = known.at(path, stamp).and_then(|k| k.scan.as_ref());
    let own = roster
        .and_then(Recorded::of_roster)
        .or_else(|| recorded(began.as_ref()?, scan.map_or(1, |s| s.maps.len())));
    let Some(own) = own else {
        return Vec::new();
    };

    let mut found: BTreeMap<String, Vec<Found>> = BTreeMap::new();
    // By file, so that one both know is there once.
    let searched: BTreeMap<&str, RecordingFile> = rosters
        .recording_files()
        .filter(|file| (file.roster.demo_type == DemoType::Hltv) != is_hltv)
        .map(|file| (file.key, file))
        .collect();
    for file in searched.values() {
        let is_of_it = Recorded::of_roster(file.roster).is_some_and(|other| own.same_time(&other));
        if !is_of_it || stores.is_own(file.key) {
            continue;
        }
        let (path, on_drive) = searched_on_disk(file, &mut presence);
        if matches!(on_drive, OnDrive::Gone) {
            continue;
        }
        let scan = known
            .at(Path::new(&path), file.stamp)
            .and_then(|k| k.scan.as_ref());
        found
            .entry(file.recording.to_string())
            .or_default()
            .push(Found {
                path,
                is_there: matches!(on_drive, OnDrive::There),
                damaged: scan.is_some_and(|s| s.damaged),
                length_secs: file.roster.length_secs.unwrap_or(0.0),
            });
    }
    for (key, entry) in known.files() {
        let Some((recording, scan)) = of_kind(entry, !is_hltv) else {
            continue;
        };
        let is_of_it = entry
            .began
            .as_ref()
            .and_then(|began| recorded(began, scan.maps.len()))
            .is_some_and(|other| own.same_time(&other));
        // As it is now: a file written since its search is another demo.
        let was_searched = searched
            .get(key.as_str())
            .is_some_and(|file| file.stamp == entry.stamp());
        if !is_of_it || stores.is_own(key) || was_searched {
            continue;
        }
        let on_drive = on_disk(Path::new(&entry.path), entry.stamp(), &mut presence);
        if matches!(on_drive, OnDrive::Gone) {
            continue;
        }
        found.entry(recording.to_string()).or_default().push(Found {
            path: entry.path.clone(),
            is_there: matches!(on_drive, OnDrive::There),
            damaged: scan.damaged,
            length_secs: scan.length_secs.unwrap_or(0.0),
        });
    }
    let mut demos: Vec<MatchDemo> = found.into_values().filter_map(best).collect();
    demos.sort_by(|a, b| a.path.cmp(&b.path));
    demos
}

/// What `began` says for the same-match test, of a demo that goes through `loads` map loads.
fn recorded(began: &Began, loads: usize) -> Option<Recorded<'_>> {
    Recorded::of_start(&began.map, &began.server, loads)
}

/// The recording of `entry` and what its scan said, when that is an HLTV demo or not as asked.
fn of_kind(entry: &Known, is_hltv: bool) -> Option<(&str, &ScannedAs)> {
    let scan = entry.scan.as_ref().filter(|s| s.is_hltv == is_hltv)?;
    Some((entry.recording.as_deref()?, scan))
}

/// One recording's files as one demo; `None` when none of them is there.
fn best(mut files: Vec<Found>) -> Option<MatchDemo> {
    files.sort_by(|a, b| {
        (!a.is_there, a.damaged)
            .cmp(&(!b.is_there, b.damaged))
            .then(b.length_secs.total_cmp(&a.length_secs))
            .then_with(|| a.path.cmp(&b.path))
    });
    let path = files.first().filter(|f| f.is_there)?.path.clone();
    Some(MatchDemo {
        path,
        files: files.into_iter().map(|f| f.path).collect(),
    })
}

#[cfg(test)]
#[path = "match_demos_tests.rs"]
mod tests;
