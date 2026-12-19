//! Activity-log lines of the Split tab (`demo_split_manager.rs`, #1999).

use std::fmt::Display;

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
    }
}
