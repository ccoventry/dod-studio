//! Ties the analyzer cache's serialised shape to [`SCHEMA_VERSION`] (#2160).
//!
//! A cached field that is added, removed or renamed without a bump loads
//! old entries with defaults (many fields are `#[serde(default)]`) or fails
//! them, and two PRs that both bump the version don't conflict in git. So
//! `cached_shape.txt` holds the field paths of the CI fixture's entry and
//! players file, under the version they were written for, and this test
//! fails when either differs.
//!
//! The paths are the fixture's, not the types': a field inside an empty
//! list or a `None` has no path, except in the structs [`sampled`] fills
//! in, an enum shows the variants the fixture holds
//! (`.state.rounds[].Completed.end_time`), a list's items share `[]`, and
//! a map keyed by data (a weapon, a player) shows `{}` for its keys. Only
//! leaves are listed; the fields that hold them are implied.
//!
//! It catches a change to a field's path only. A change to what a cached
//! field holds (#1091, #1541, #1555, #1591: a kill moved between streaks, a
//! time worked out another way) needs the bump too, and no test catches it.

use std::collections::BTreeSet;

use super::{EntryRef, FileInfo, PlayersEntry, SCHEMA_VERSION, players_in};
use crate::demo_info::DemoDamage;
use crate::pause_replay::PauseReplay;

/// The snapshot, beside this file.
const SNAPSHOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cache/cached_shape.txt");

/// Set to `1` to rewrite [`SNAPSHOT`] from the current shape and version.
const UPDATE_VAR: &str = "UPDATE_CACHED_SHAPE";

/// The cached fields that hold a map keyed by data (a weapon, a team):
/// their keys always show as `{}`, however many the fixture holds, so a
/// player with one weapon doesn't read as an enum's variant (#2160 review).
const DATA_MAPS: [&str; 3] = ["weapon_breakdown", "weapon_stats", "current_scores"];

/// Where a struct the fixture holds only as `None` or in an empty list sits
/// in the entry, and a default-filled one of it: its fields get paths from
/// that, so a field added to it changes the snapshot (#2160 review).
fn sampled() -> [(&'static str, serde_json::Value); 2] {
    [
        (
            ".analysis.demo_info.damage",
            serde_json::to_value(DemoDamage::default()).unwrap(),
        ),
        (
            ".analysis.state.pause_replays[]",
            serde_json::to_value(PauseReplay::default()).unwrap(),
        ),
    ]
}

/// Adds the paths of the [`sampled`] structs to the entry's `paths`, in
/// place of the fixture's empty leaf for them.
fn add_sampled_paths(paths: &mut BTreeSet<String>) {
    for (at, value) in sampled() {
        paths.remove(at.trim_end_matches("[]"));
        leaf_paths(&value, at, paths);
    }
}

/// Whether `key` is a struct's field name (the cache's types use
/// snake_case), not an enum variant or a map's key.
fn is_field_name(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Whether an object with these keys is a map keyed by data: it has a key
/// that is no field name, and either several keys (an enum value has one)
/// or a key that starts with a digit (an id).
fn is_data_map(map: &serde_json::Map<String, serde_json::Value>) -> bool {
    map.keys().any(|k| !is_field_name(k))
        && (map.len() > 1
            || map
                .keys()
                .any(|k| k.starts_with(|c: char| c.is_ascii_digit())))
}

/// Adds the leaf paths under `value`, written from `at`, to `out`.
fn leaf_paths(value: &serde_json::Value, at: &str, out: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(map) if !map.is_empty() => {
            let field = at.rsplit('.').next().unwrap_or_default();
            let data_map = DATA_MAPS.contains(&field) || is_data_map(map);
            for (key, child) in map {
                let step = if data_map { "{}" } else { key.as_str() };
                leaf_paths(child, &format!("{at}.{step}"), out);
            }
        }
        serde_json::Value::Array(items) if !items.is_empty() => {
            for item in items {
                leaf_paths(item, &format!("{at}[]"), out);
            }
        }
        _ => {
            out.insert(at.to_string());
        }
    }
}

/// The snapshot's text for the current shape and [`SCHEMA_VERSION`].
fn current_snapshot() -> String {
    let analysis = crate::tests_fixture::analysis();
    let entry = EntryRef {
        size_bytes: 0,
        modified_unix_secs: 0,
        file_info: &FileInfo::default(),
        analysis,
    };
    let players = PlayersEntry {
        size_bytes: 0,
        modified_unix_secs: 0,
        demo: players_in(analysis),
    };
    let mut text = format!(
        "# The analyzer cache's field paths at this SCHEMA_VERSION: see\n\
         # analysis/src/cache/shape_tests.rs before changing this file.\n\
         schema_version {SCHEMA_VERSION}\n"
    );
    for (file, value) in [
        ("entry", serde_json::to_value(entry).unwrap()),
        ("players", serde_json::to_value(players).unwrap()),
    ] {
        let mut paths = BTreeSet::new();
        leaf_paths(&value, "", &mut paths);
        if file == "entry" {
            add_sampled_paths(&mut paths);
        }
        for path in paths {
            text.push_str(&format!("{file} {path}\n"));
        }
    }
    text
}

/// The cached shape matches the snapshot written for this
/// [`SCHEMA_VERSION`].
///
/// When it fails because a cached field changed: bump `SCHEMA_VERSION` in
/// `analysis/src/cache.rs` (with a step in `cache/migrations.rs` when the
/// new fields can be worked out from an old entry, CLAUDE.md), then run
/// `UPDATE_CACHED_SHAPE=1 cargo test -p analysis cached_shape` and commit
/// the snapshot with the bump. When it fails only because the version was
/// bumped, run the same command. A snapshot diff with no version change
/// is a missed bump. A change to what the fixture holds (a list that was
/// empty gains items) also shows here: check whether it is a shape change.
#[test]
fn the_cached_shape_matches_the_snapshot_for_this_schema_version() {
    let current = current_snapshot();
    if std::env::var(UPDATE_VAR).as_deref() == Ok("1") {
        std::fs::write(SNAPSHOT, &current).unwrap();
        return;
    }
    let saved = std::fs::read_to_string(SNAPSHOT)
        .unwrap_or_else(|e| panic!("{SNAPSHOT}: {e}"))
        .replace("\r\n", "\n");
    let saved_version = saved
        .lines()
        .find_map(|line| line.strip_prefix("schema_version "))
        .unwrap_or("none");
    assert_eq!(
        saved_version,
        SCHEMA_VERSION.to_string(),
        "SCHEMA_VERSION is {SCHEMA_VERSION} but the snapshot is for {saved_version}: \
         run `{UPDATE_VAR}=1 cargo test -p analysis cached_shape` and commit the snapshot"
    );
    let saved_paths: BTreeSet<&str> = saved.lines().filter(|l| !l.starts_with('#')).collect();
    let current_paths: BTreeSet<&str> = current.lines().filter(|l| !l.starts_with('#')).collect();
    let gone: Vec<&&str> = saved_paths.difference(&current_paths).collect();
    let new: Vec<&&str> = current_paths.difference(&saved_paths).collect();
    assert!(
        gone.is_empty() && new.is_empty(),
        "the analyzer cache's shape changed without a SCHEMA_VERSION bump.\n\
         gone: {gone:#?}\nnew: {new:#?}\n\
         Bump SCHEMA_VERSION, then run `{UPDATE_VAR}=1 cargo test -p analysis cached_shape` \
         (see this test's doc comment)."
    );
}

#[test]
fn a_map_keyed_by_data_shows_braces_and_an_enum_keeps_its_variant() {
    let value = serde_json::json!({
        "weapons": {"Garand": {"kills": 1}, "Kabar": {"kills": 2}},
        "weapon_breakdown": {"M1Carbine": [1, 0]},
        "by_id": {"76561197961831029": 3},
        "round": {"Completed": {"winner": "Allies"}},
        "times": [{"secs": 1}, {"secs": 2, "nanos": 0}],
        "empty": [],
        "none": null,
    });
    let mut paths = BTreeSet::new();
    leaf_paths(&value, "", &mut paths);
    assert_eq!(
        paths.into_iter().collect::<Vec<_>>(),
        [
            ".by_id.{}",
            ".empty",
            ".none",
            ".round.Completed.winner",
            ".times[].nanos",
            ".times[].secs",
            ".weapon_breakdown.{}[]",
            ".weapons.{}.kills",
        ]
    );
}
