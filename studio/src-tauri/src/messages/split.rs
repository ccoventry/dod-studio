//! Activity-log lines of the Split tab (`demo_split_manager.rs`, #1999).

use std::fmt::Display;

use native::demo_split::Written;
use native::utils::duration_text::duration_text;
use native::utils::plural::{counted, plural};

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
        "[split] scan {how} {}: {found} multi-map {} found",
        duration_text(secs),
        plural(found, "demo", "demos")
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
    format!("{} ticked", counted(n, "map", "maps"))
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
        "[split] {demo} {how} {}: {} written, {bytes} bytes",
        duration_text(secs),
        counted(pieces, "piece", "pieces")
    )
}

/// The one line a split's result leaves: its end, or its failure.
pub fn end_line(demo: &str, result: &Result<(Vec<Written>, bool), String>, secs: f64) -> String {
    match result {
        Ok((written, cancelled)) => split_ended(
            demo,
            written.len(),
            written.iter().map(|w| w.size_bytes).sum(),
            secs,
            *cancelled,
        ),
        Err(e) => split_failed(demo, e),
    }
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
        assert!(done.ends_with("3 multi-map demos found"), "{done}");
        assert!(scan_ended(0, 1.0, true).contains("cancelled after"));
        assert_eq!(scan_failed("nope"), "[split] scan failed: nope");
    }

    #[test]
    fn the_split_lines_say_the_demo_the_pieces_and_the_error() {
        assert_eq!(
            split_started("a.dem", "2 maps ticked"),
            "[split] splitting a.dem (2 maps ticked)"
        );
        let done = split_ended("a.dem", 2, 1024, 3.0, false);
        assert!(done.starts_with("[split] a.dem done in "), "{done}");
        assert!(done.ends_with("2 pieces written, 1024 bytes"), "{done}");
        assert!(split_ended("a.dem", 1, 1, 1.0, true).contains("cancelled after"));
        assert_eq!(split_failed("a.dem", "boom"), "[split] a.dem failed: boom");
        assert_eq!(ticked_maps(2), "2 maps ticked");
        assert_eq!(maps_of_at_least(60.0), "every map of 60 s or more");
    }

    fn piece(bytes: u64) -> Written {
        Written {
            index: 0,
            path: "p".into(),
            map: "m".into(),
            seconds: 1.0,
            size_bytes: bytes,
        }
    }

    #[test]
    fn the_end_line_covers_done_cancelled_and_failed() {
        let done = end_line("a.dem", &Ok((vec![piece(10), piece(5)], false)), 1.0);
        assert!(
            done.contains("done in") && done.ends_with("2 pieces written, 15 bytes"),
            "{done}"
        );
        let cut = end_line("a.dem", &Ok((vec![piece(10)], true)), 1.0);
        assert!(cut.contains("cancelled after"), "{cut}");
        assert_eq!(
            end_line("a.dem", &Err("boom".into()), 1.0),
            "[split] a.dem failed: boom"
        );
    }
}
