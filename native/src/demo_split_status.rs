//! Whether a demo that recorded more than one map was already split: the
//! queue row and the Demo Analyzer stop suggesting a split once every map a
//! split would write has its file next to the demo.
//!
//! Checked when it is shown, never stored at scan time: a split can happen
//! after the scan, and the pieces can be deleted again.
//!
//! The pieces answer the usual cases on their own: every map has its whole
//! piece (split), or none has (not split). One cut short doesn't count
//! ([`whole_split_files`]): a split writes it again. Only a demo with some
//! pieces and not others is read, for its maps' lengths, since an auto split
//! leaves out a map under `min_seconds` ([`keep_at_least`]).

use std::path::Path;

use hl_demo_auditor::repair::repairs_beside;

use crate::demo_maps_scan::whole_split_files;
use crate::demo_split::quick_demo_segments;
use crate::demo_split_run::keep_at_least;

/// What [`split_status`] found.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SplitStatus {
    /// Every map a split would write has its whole piece next to the demo.
    pub split: bool,
    /// The whole pieces found next to the demo, file names only, in map
    /// order.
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
/// Reads only the folder and each piece's directory, unless some maps have a
/// whole piece and others don't: then the demo's frame headers, for the maps'
/// lengths. Fails only when that read fails for the demo or a repair and none
/// of the others is split, with the first one's error.
pub fn split_status(demo: &Path, maps: &[String], min_seconds: f32) -> Result<SplitStatus, String> {
    let mut answer = pieces_status(demo, maps, min_seconds);
    if answer.as_ref().is_ok_and(|own| own.split) {
        return answer;
    }
    // The newest repair first: it is the one a Repair & Split just split.
    for repaired in repairs_beside(demo).iter().rev() {
        match pieces_status(repaired, maps, min_seconds) {
            Ok(via_repair) if via_repair.split => return Ok(via_repair),
            // Not known to be unsplit, but an older repair may still be split.
            Err(error) if answer.is_ok() => answer = Err(error),
            _ => {}
        }
    }
    answer
}

/// [`split_status`] for the pieces named after `demo` alone.
fn pieces_status(demo: &Path, maps: &[String], min_seconds: f32) -> Result<SplitStatus, String> {
    let found = whole_split_files(demo, maps);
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
            &whole_split_files(demo, &segment_maps),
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

    /// The least that isn't cut short: a header and a directory of one empty
    /// entry.
    fn whole() -> Vec<u8> {
        use crate::patch::{DEMO_HEADER_SIZE, DIR_ENTRY_SIZE, DIRECTORY_OFFSET_POS};
        let directory = (DEMO_HEADER_SIZE as i32).to_le_bytes();
        let mut bytes = vec![0u8; DEMO_HEADER_SIZE];
        bytes[..6].copy_from_slice(b"HLDEMO");
        bytes[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].copy_from_slice(&directory);
        bytes.extend(1i32.to_le_bytes());
        // The entry: it ends with where its frames start and their length, 0.
        bytes.extend(vec![0u8; DIR_ENTRY_SIZE - 8]);
        bytes.extend(directory);
        bytes.extend(0i32.to_le_bytes());
        bytes
    }

    /// A folder of its own, with `m.dem` (not a real demo: these cases never
    /// read it) and the named pieces next to it, each whole.
    fn folder_with(name: &str, pieces: &[&str]) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("demo_split_status_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("m.dem"), b"x").unwrap();
        for piece in pieces {
            std::fs::write(dir.join(piece), whole()).unwrap();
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

    /// `m.dem` and the newest repair don't read as demos and have one piece
    /// each, so whether they are split can't be told; the older repair is.
    #[test]
    fn a_split_older_repair_counts_when_the_demo_and_a_newer_repair_do_not_read() {
        let dir = folder_with(
            "unreadable_newer",
            &[
                "m_split1_armory.dem",
                "m_repaired.dem",
                "m_repaired_split1_armory.dem",
                "m_repaired_split2_anzio.dem",
                "m_repaired-2_split1_armory.dem",
            ],
        );
        std::fs::write(dir.join("m_repaired-2.dem"), b"x").unwrap();
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert!(status.split);
        assert_eq!(
            status.files,
            [
                "m_repaired_split1_armory.dem",
                "m_repaired_split2_anzio.dem"
            ]
        );
        // With the older repair's pieces gone, nothing says it is split.
        std::fs::remove_file(dir.join("m_repaired_split1_armory.dem")).unwrap();
        std::fs::remove_file(dir.join("m_repaired_split2_anzio.dem")).unwrap();
        assert!(split_status(&dir.join("m.dem"), &maps(), 60.0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An unsplit demo beside a repair that can't be told either way fails
    /// rather than say "not split".
    #[test]
    fn an_unreadable_repair_with_some_pieces_fails_when_none_is_split() {
        let dir = folder_with("unreadable_only", &["m_repaired_split1_armory.dem"]);
        std::fs::write(dir.join("m_repaired.dem"), b"x").unwrap();
        assert!(split_status(&dir.join("m.dem"), &maps(), 60.0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every way a write that stopped partway leaves a piece: empty, inside
    /// its header, without the end of its directory, and at its full size but
    /// all zeros.
    #[test]
    fn a_demo_whose_pieces_are_cut_short_is_not_split() {
        let dir = folder_with("cut", &["m_split1_armory.dem", "m_split2_anzio.dem"]);
        let whole = whole();
        for (case, bytes) in [
            ("empty", Vec::new()),
            ("in the header", whole[..100].to_vec()),
            ("in the directory", whole[..whole.len() - 1].to_vec()),
            ("zeros", vec![0u8; whole.len()]),
        ] {
            for piece in ["m_split1_armory.dem", "m_split2_anzio.dem"] {
                std::fs::write(dir.join(piece), &bytes).unwrap();
            }
            let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
            assert_eq!(
                status,
                SplitStatus {
                    split: false,
                    files: vec![]
                },
                "{case}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A split writes the piece as `name (2).dem` when the Recycle Bin can't
    /// take the cut-short file under its name (#2368).
    #[test]
    fn a_whole_piece_beside_a_cut_short_one_is_split() {
        let dir = folder_with(
            "cut_beside",
            &[
                "m_split1_armory.dem",
                "m_split2_anzio.dem",
                "m_split2_anzio (2).dem",
            ],
        );
        std::fs::write(dir.join("m_split2_anzio.dem"), b"x").unwrap();
        let status = split_status(&dir.join("m.dem"), &maps(), 60.0).unwrap();
        assert!(status.split);
        assert_eq!(
            status.files,
            ["m_split1_armory.dem", "m_split2_anzio (2).dem"]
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
