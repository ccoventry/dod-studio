//! Whether a demo that recorded more than one map was already split: the
//! queue row and the Demo Analyzer stop suggesting a split once every map a
//! split would write has its file next to the demo.
//!
//! Checked when it is shown, never stored at scan time: a split can happen
//! after the scan, and the pieces can be deleted again.
//!
//! A file-existence check answers the usual cases on its own: every map has
//! its piece (split), or none has (not split). Only a demo with some pieces
//! and not others is read, for its maps' lengths, since an auto split leaves
//! out a map under `min_seconds` ([`keep_at_least`]).

use std::path::{Path, PathBuf};

use crate::demo_maps_scan::split_files;
use crate::demo_split::{keep_at_least, quick_demo_segments};

/// What [`split_status`] found.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SplitStatus {
    /// Every map a split would write has its file next to the demo.
    pub split: bool,
    /// The pieces found next to the demo, file names only, in map order.
    pub files: Vec<String>,
}

/// Whether the demo at `demo`, which recorded `maps` (one per signon, as the
/// scan lists them), was already split next to it. `min_seconds` is the
/// shortest map an auto split keeps (Studio's `SHORT_MAP_SECONDS`).
///
/// A damaged demo is repaired first and its repair split (#15), so the pieces
/// of any of its repairs (`<name>_repaired.dem`, or `<name>_repaired-2.dem`
/// and on when an older repair was there, named after that) count too: once
/// they are all there, the original needs neither.
///
/// Reads only the folder, unless some maps have a piece and others don't:
/// then the demo's frame headers, for the maps' lengths. Fails only when
/// that read fails.
pub fn split_status(demo: &Path, maps: &[String], min_seconds: f32) -> Result<SplitStatus, String> {
    let own = pieces_status(demo, maps, min_seconds)?;
    if own.split {
        return Ok(own);
    }
    // The newest repair first: it is the one a Repair & Split just split.
    for repaired in repaired_copies(demo).iter().rev() {
        let via_repair = pieces_status(repaired, maps, min_seconds)?;
        if via_repair.split {
            return Ok(via_repair);
        }
    }
    Ok(own)
}

/// The repairs written next to `demo`, oldest first: every file named as a
/// repair names it (`hl_demo_auditor::repair::repair_number`:
/// `<stem>_repaired.dem`, `<stem>_repaired-2.dem` and on), whichever older
/// ones were deleted since. A folder that can't be read lists none, as it
/// has no piece either ([`split_files`] reads it the same way).
fn repaired_copies(demo: &Path) -> Vec<PathBuf> {
    let Some(stem) = demo.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return Vec::new();
    };
    let dir = demo
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut repairs: Vec<(usize, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name();
            let n = hl_demo_auditor::repair::repair_number(&stem, name.to_str()?)?;
            Some((n, demo.with_file_name(name)))
        })
        .collect();
    repairs.sort_by_key(|(n, _)| *n);
    repairs.into_iter().map(|(_, path)| path).collect()
}

/// [`split_status`] for the pieces named after `demo` alone.
fn pieces_status(demo: &Path, maps: &[String], min_seconds: f32) -> Result<SplitStatus, String> {
    let found = split_files(demo, maps);
    let files: Vec<String> = found.iter().flatten().cloned().collect();
    let split = if files.is_empty() {
        false
    } else if files.len() == found.len() {
        true
    } else {
        let segments = quick_demo_segments(demo)?;
        // The pieces are named after the maps the demo's own signons give.
        let segment_maps: Vec<String> = segments.iter().map(|s| s.map.clone()).collect();
        every_kept_map_found(
            &split_files(demo, &segment_maps),
            &keep_at_least(&segments, min_seconds),
        )
    };
    Ok(SplitStatus { split, files })
}

/// Whether each map in `keep` (indexes into `found`) has its piece.
fn every_kept_map_found(found: &[Option<String>], keep: &[usize]) -> bool {
    !keep.is_empty()
        && keep
            .iter()
            .all(|&i| found.get(i).is_some_and(Option::is_some))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own, with `m.dem` (not a real demo: these cases never
    /// read it) and the named pieces next to it.
    fn folder_with(name: &str, pieces: &[&str]) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("demo_split_status_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("m.dem"), b"x").unwrap();
        for piece in pieces {
            std::fs::write(dir.join(piece), b"x").unwrap();
        }
        dir
    }

    fn maps() -> Vec<String> {
        vec!["dod_armory".to_string(), "dod_anzio".to_string()]
    }

    #[test]
    fn a_demo_with_every_piece_next_to_it_is_split() {
        let dir = folder_with("all", &["m_split1_armory.dem", "m_split2_anzio.dem"]);
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert_eq!(
            status,
            SplitStatus {
                split: true,
                files: vec![
                    "m_split1_armory.dem".to_string(),
                    "m_split2_anzio.dem".to_string()
                ],
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_demo_whose_repair_was_split_is_split() {
        let dir = folder_with(
            "repaired",
            &[
                "m_repaired.dem",
                "m_repaired_split1_armory.dem",
                "m_repaired_split2_anzio.dem",
            ],
        );
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert!(status.split);
        assert_eq!(
            status.files,
            [
                "m_repaired_split1_armory.dem",
                "m_repaired_split2_anzio.dem"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Part of #2273: a Repair & Split beside an older repair writes
    // `m_repaired-2.dem` and names its pieces after that.
    #[test]
    fn a_damaged_demo_whose_second_repair_was_split_is_split() {
        let dir = folder_with(
            "repaired2",
            &[
                "m_repaired.dem",
                "m_repaired-2.dem",
                "m_repaired-2_split1_armory.dem",
                "m_repaired-2_split2_anzio.dem",
            ],
        );
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert!(status.split);
        assert_eq!(
            status.files,
            [
                "m_repaired-2_split1_armory.dem",
                "m_repaired-2_split2_anzio.dem"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Part of #2273: deleting the older, unsplit repair after a Repair &
    // Split read the demo as not split again.
    #[test]
    fn a_second_repair_split_after_the_first_was_deleted_is_split() {
        let dir = folder_with(
            "repaired2_alone",
            &[
                "m_repaired-2.dem",
                "m_repaired-2_split1_armory.dem",
                "m_repaired-2_split2_anzio.dem",
            ],
        );
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert!(status.split);
        assert_eq!(
            status.files,
            [
                "m_repaired-2_split1_armory.dem",
                "m_repaired-2_split2_anzio.dem"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_repairs_are_listed_oldest_first_gaps_and_case_included() {
        let dir = folder_with(
            "repairs",
            &[
                "m_repaired.dem",
                "m_repaired-2.dem",
                "m_repaired-4.dem",
                "M_Repaired-3.DEM",
                "m_repaired-x.dem",
                "m_repaired-02.dem",
                "m_repaired-1.dem",
                "other_repaired.dem",
            ],
        );
        let names: Vec<String> = repaired_copies(&dir.join("m.dem"))
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "m_repaired.dem",
                "m_repaired-2.dem",
                "M_Repaired-3.DEM",
                "m_repaired-4.dem"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_demo_with_no_piece_next_to_it_is_not_split() {
        let dir = folder_with("none", &["other_split1_armory.dem"]);
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert_eq!(
            status,
            SplitStatus {
                split: false,
                files: vec![]
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pieces_under_the_name_splits_used_before_count() {
        let dir = folder_with("old", &["m_dod_armory.dem", "m_dod_anzio.dem"]);
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert!(status.split);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn some_pieces_on_an_unreadable_demo_fail_rather_than_guess() {
        let dir = folder_with("some", &["m_split1_armory.dem"]);
        assert!(split_status(&dir.join("m.dem"), &maps(), 60.0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_when_every_map_a_split_keeps_has_its_piece() {
        let found = [Some("a.dem".to_string()), None];
        assert!(
            every_kept_map_found(&found, &[0]),
            "the short second map is left out"
        );
        assert!(
            !every_kept_map_found(&found, &[0, 1]),
            "the long second map has no piece"
        );
        assert!(!every_kept_map_found(&found, &[]));
        assert!(
            !every_kept_map_found(&found, &[5]),
            "an index past the list"
        );
    }
}
