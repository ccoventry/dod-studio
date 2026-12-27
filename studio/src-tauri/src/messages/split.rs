//! Activity-log lines of the Split tab (`demo_split_manager.rs`, #1999).

use std::fmt::Display;

use native::demo_split::{CutShort, LeftOut, SplitDone};
use native::utils::duration_text::duration_text;

/// A multi-map scan starts.
pub fn scan_started(folder: impl Display, recursive: bool) -> String {
    let deep = if recursive {
        " with its subfolders"
    } else {
        ""
    };
    format!("[split] scanning {folder}{deep} for demos with more than one map")
}

/// A multi-map scan ends.
pub fn scan_ended(found: usize, secs: f64, cancelled: bool) -> String {
    let how = if cancelled {
        "cancelled after"
    } else {
        "done in"
    };
    format!(
        "[split] scan {how} {}: {found} multi-map demo(s) found",
        duration_text(secs)
    )
}

/// A scan could not start.
pub fn scan_failed(err: impl Display) -> String {
    format!("[split] scan failed: {err}")
}

/// A split of one demo starts.
pub fn split_started(demo: impl Display, what: &str) -> String {
    format!("[split] splitting {demo} ({what})")
}

/// What a split was asked for: the ticked maps.
pub fn ticked_maps(n: usize) -> String {
    format!("{n} map(s) ticked")
}

/// What a split was asked for: every map of at least `secs` seconds.
pub fn maps_of_at_least(secs: f32) -> String {
    format!("every map of {secs} s or more")
}

/// A split of one demo ends.
pub fn split_ended(
    demo: impl Display,
    pieces: usize,
    bytes: u64,
    secs: f64,
    cancelled: bool,
) -> String {
    let how = if cancelled {
        "cancelled after"
    } else {
        "done in"
    };
    format!(
        "[split] {demo} {how} {}: {pieces} piece(s) written, {bytes} bytes",
        duration_text(secs)
    )
}

/// The one line a split's result leaves: its end, with the pieces that were
/// already there, the files it cleared away and the maps it left out, or its
/// failure.
pub fn end_line(demo: &str, result: &Result<SplitDone, String>, secs: f64) -> String {
    match result {
        Ok(done) => {
            let ended = split_ended(
                demo,
                done.written.len(),
                done.written.iter().map(|w| w.size_bytes).sum(),
                secs,
                done.cancelled,
            );
            format!(
                "{ended}{}{}{}{}",
                already(&done.already),
                cut_short(&done.cut_short),
                parts_removed(&done.parts_removed),
                left_out(&done.left_out)
            )
        }
        Err(e) => split_failed(demo, e),
    }
}

/// The maps a split left out, with their lengths, for the end of its line;
/// nothing when it wrote every map (#2368).
pub fn left_out(maps: &[LeftOut]) -> String {
    if maps.is_empty() {
        return String::new();
    }
    let word = if maps.len() == 1 { "map" } else { "maps" };
    let list: Vec<String> = maps
        .iter()
        .map(|m| format!("{} ({})", m.map, duration_text(f64::from(m.seconds))))
        .collect();
    format!("; left out {} {word}: {}", maps.len(), list.join(", "))
}

/// The pieces an auto split found already next to the demo and didn't
/// write again, for the end of its line; nothing when there were none
/// (#2368).
pub fn already(pieces: &[native::demo_split::Written]) -> String {
    if pieces.is_empty() {
        return String::new();
    }
    let names: Vec<String> = pieces.iter().map(|p| file_name(&p.path)).collect();
    format!("; {} already split: {}", pieces.len(), names.join(", "))
}

/// The files an auto split found cut short under a piece's name, each with
/// where it went, for the end of its line; nothing when there were none
/// (#2368).
pub fn cut_short(files: &[CutShort]) -> String {
    files
        .iter()
        .map(|f| {
            let name = file_name(&f.path);
            match &f.kept {
                None => format!("; {name} was cut short: sent to the Recycle Bin and written again"),
                Some(why) => format!(
                    "; {name} was cut short and could not go to the Recycle Bin ({why}): its map was written beside it"
                ),
            }
        })
        .collect()
}

/// The unfinished files of an earlier split it removed, for the end of its
/// line; nothing when there were none (#2368).
pub fn parts_removed(paths: &[String]) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let names: Vec<String> = paths.iter().map(|p| file_name(p)).collect();
    format!(
        "; removed what an unfinished split left: {}",
        names.join(", ")
    )
}

/// A path's file name, or the path when it has none.
fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string())
}

/// A split of one demo failed.
pub fn split_failed(demo: impl Display, err: impl Display) -> String {
    format!("[split] {demo} failed: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_lines_say_where_how_many_and_how_long() {
        assert_eq!(
            scan_started("E:/demos", true),
            "[split] scanning E:/demos with its subfolders for demos with more than one map"
        );
        assert!(
            scan_started("E:/demos", false).ends_with("E:/demos for demos with more than one map")
        );
        let done = scan_ended(3, 2.0, false);
        assert!(done.starts_with("[split] scan done in "), "{done}");
        assert!(done.ends_with("3 multi-map demo(s) found"), "{done}");
        assert!(scan_ended(0, 1.0, true).contains("cancelled after"));
        assert_eq!(scan_failed("nope"), "[split] scan failed: nope");
    }

    #[test]
    fn the_split_lines_say_the_demo_the_pieces_and_the_error() {
        assert_eq!(
            split_started("a.dem", "2 map(s) ticked"),
            "[split] splitting a.dem (2 map(s) ticked)"
        );
        let done = split_ended("a.dem", 2, 1024, 3.0, false);
        assert!(done.starts_with("[split] a.dem done in "), "{done}");
        assert!(done.ends_with("2 piece(s) written, 1024 bytes"), "{done}");
        assert!(split_ended("a.dem", 1, 1, 1.0, true).contains("cancelled after"));
        assert_eq!(split_failed("a.dem", "boom"), "[split] a.dem failed: boom");
        assert_eq!(ticked_maps(2), "2 map(s) ticked");
        assert_eq!(maps_of_at_least(60.0), "every map of 60 s or more");
    }

    fn piece(bytes: u64) -> native::demo_split::Written {
        native::demo_split::Written {
            index: 0,
            path: "p".into(),
            map: "m".into(),
            seconds: 1.0,
            size_bytes: bytes,
        }
    }

    fn outcome(written: Vec<native::demo_split::Written>, cancelled: bool) -> SplitDone {
        SplitDone {
            written,
            already: vec![],
            cut_short: vec![],
            parts_removed: vec![],
            left_out: vec![],
            cancelled,
        }
    }

    #[test]
    fn the_end_line_covers_done_cancelled_and_failed() {
        let done = end_line("a.dem", &Ok(outcome(vec![piece(10), piece(5)], false)), 1.0);
        assert!(
            done.contains("done in") && done.ends_with("2 piece(s) written, 15 bytes"),
            "{done}"
        );
        let cut = end_line("a.dem", &Ok(outcome(vec![piece(10)], true)), 1.0);
        assert!(cut.contains("cancelled after"), "{cut}");
        assert_eq!(
            end_line("a.dem", &Err("boom".into()), 1.0),
            "[split] a.dem failed: boom"
        );
    }

    #[test]
    fn the_end_line_names_the_maps_left_out() {
        let mut done = outcome(vec![piece(10)], false);
        done.left_out = vec![LeftOut {
            index: 1,
            map: "dod_railroad2_s9a".into(),
            seconds: 7.0,
        }];
        let line = end_line("a.dem", &Ok(done), 1.0);
        assert!(
            line.ends_with(
                "1 piece(s) written, 10 bytes; left out 1 map: dod_railroad2_s9a (7.0 s)"
            ),
            "{line}"
        );
        let two = [
            LeftOut {
                index: 1,
                map: "dod_a".into(),
                seconds: 7.0,
            },
            LeftOut {
                index: 2,
                map: "dod_b".into(),
                seconds: 3.0,
            },
        ];
        assert_eq!(
            left_out(&two),
            "; left out 2 maps: dod_a (7.0 s), dod_b (3.0 s)"
        );
    }

    #[test]
    fn the_end_line_counts_the_pieces_already_there() {
        let mut done = outcome(vec![piece(10)], false);
        let mut there = piece(7);
        there.path = "E:/demos/a_split1_armory.dem".into();
        done.already = vec![there];
        let line = end_line("a.dem", &Ok(done), 1.0);
        assert!(
            line.ends_with("1 piece(s) written, 10 bytes; 1 already split: a_split1_armory.dem"),
            "{line}"
        );
        assert_eq!(already(&[]), "");
    }

    #[test]
    fn the_end_line_names_the_files_it_cleared_away() {
        let mut done = outcome(vec![piece(10)], false);
        let file = |kept: Option<&str>| CutShort {
            index: 0,
            path: "E:/demos/a_split1_armory.dem".into(),
            kept: kept.map(String::from),
        };
        done.cut_short = vec![file(None)];
        done.parts_removed = vec!["E:/demos/a_split1_armory.dem.part".into()];
        let line = end_line("a.dem", &Ok(done), 1.0);
        assert!(
            line.ends_with(
                "10 bytes; a_split1_armory.dem was cut short: sent to the Recycle Bin and written again; \
                 removed what an unfinished split left: a_split1_armory.dem.part"
            ),
            "{line}"
        );
        assert_eq!(
            cut_short(&[file(Some("in use"))]),
            "; a_split1_armory.dem was cut short and could not go to the Recycle Bin (in use): \
             its map was written beside it"
        );
        assert_eq!(cut_short(&[]), "");
        assert_eq!(parts_removed(&[]), "");
    }
}
