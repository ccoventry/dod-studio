//! Activity-log lines and errors of the damaged-demo repair (#15):
//! `demo_repair_manager.rs`.

use native::utils::plural::{counted, plural};

pub fn cannot_read(path: &str, err: std::io::Error) -> String {
    format!("{path}: cannot read the file: {err}")
}

pub fn damaged_scan_started(folder: &str, recursive: bool) -> String {
    let sub = if recursive { " and its subfolders" } else { "" };
    format!("[repair] looking for damaged demos in {folder}{sub}")
}

/// A damaged-demo search could not start.
pub fn damaged_scan_failed(why: &str) -> String {
    format!("[repair] damaged-demo search failed: {why}")
}

/// What a damaged-demo search came to, for its end line.
pub struct ScanCounts {
    pub damaged: usize,
    /// Files with no demo in them.
    pub empty: usize,
    /// Files that don't start as a demo does.
    pub bad_start: usize,
    /// Files that couldn't be read.
    pub unread: usize,
}

pub fn damaged_scan_ended(counts: &ScanCounts, took: &str, cancelled: bool) -> String {
    let how = if cancelled { "cancelled" } else { "done" };
    let mut line = format!(
        "[repair] damaged-demo search {how} in {took}: {} found",
        counted(counts.damaged, "damaged demo", "damaged demos")
    );
    if counts.empty > 0 {
        line.push_str(&format!(
            ", {} with no demo in {}",
            counted(counts.empty, "file", "files"),
            plural(counts.empty, "it", "them")
        ));
    }
    if counts.bad_start > 0 {
        line.push_str(&format!(
            ", {} whose start is not a demo's",
            counted(counts.bad_start, "file", "files")
        ));
    }
    if counts.unread > 0 {
        line.push_str(&format!(", {} not read", counts.unread));
    }
    line
}

/// A demo a damaged-demo search couldn't read, so it says nothing of it.
pub fn damaged_scan_unread(path: impl std::fmt::Display, err: &str) -> String {
    format!("[repair] {path} could not be read, so it was not checked: {err}")
}

/// The check for demos cut off before their end (#1983), once it has read
/// every directory. The paths found are the frontend's to name; the ones it
/// could not read are logged one by one before this.
pub fn cut_off_check_ended(checked: usize, found: usize, unreadable: usize, took: &str) -> String {
    let unread = if unreadable == 0 {
        String::new()
    } else {
        format!(", {unreadable} could not be read")
    };
    format!(
        "[repair] checked whether {} {} cut off before {} end in {took}: {found} cut off{unread}",
        counted(checked, "demo", "demos"),
        plural(checked, "was", "were"),
        plural(checked, "its", "their")
    )
}

/// A demo the check for a cut-off end could not read: no answer
/// either way.
pub fn cut_off_check_unreadable(path: &str, err: &str) -> String {
    format!("[repair] {path}: could not be read to check whether it was cut off: {err}")
}

pub fn repair_started(path: &str) -> String {
    format!("[repair] started: {path}")
}

/// `report.ends_at_last_hole`: the recording breaks and the rest could not be
/// read, so the repair ends there. That break is not one of the `holes`, so a
/// repair with none says only that, not "0 gaps cut out" (#2138).
pub fn repair_done(
    path: &str,
    written: &str,
    report: &analysis::repair::RepairReport,
    took: &str,
) -> String {
    let holes = report.holes.len();
    let stall = match report.stall_updates {
        0 => String::new(),
        1 => ", 1 update of a connection stall put right".to_string(),
        updates => format!(", {updates} updates of a connection stall put right"),
    };
    let cut = if holes == 0 {
        String::new()
    } else {
        let seconds_lost = report.seconds_lost();
        format!(
            ", {} cut out, {seconds_lost:.0} s of recording lost",
            counted(holes, "gap", "gaps")
        )
    };
    let ends = match (report.ends_at_last_hole, holes) {
        (false, _) => "",
        (true, 0) => {
            ", the recording breaks and the rest could not be read, so the repair ends there"
        }
        (true, _) => {
            "; the recording breaks and the rest could not be read, so the repair ends there"
        }
    };
    format!("[repair] done in {took}: {path} -> {written}{stall}{cut}{ends}")
}

pub fn repair_not_damaged(path: &str, took: &str) -> String {
    format!("[repair] {path}: no gap found in {took}, nothing written")
}

pub fn repair_refused(path: &str, reasons: &[String], took: &str) -> String {
    format!(
        "[repair] {path}: the repair failed its checks after {took}, nothing written: {}",
        reasons.join("; ")
    )
}

pub fn repair_failed(path: &str, err: &str, took: &str) -> String {
    format!("[repair] {path}: failed after {took}: {err}")
}

/// A second repair of a demo whose repair is still running.
pub fn already_repairing(path: &str) -> String {
    format!("{path} is already being repaired")
}

pub fn already_repairing_log(path: &str) -> String {
    format!("[repair] {path}: not started, it is already being repaired")
}

pub fn repair_cancelled(path: &str, took: &str) -> String {
    format!("[repair] {path}: cancelled after {took}, nothing written")
}

#[cfg(test)]
mod tests {
    use super::*;
    use analysis::repair::{Hole, RepairReport};

    /// Two gaps that lose 42.4 s between them.
    fn two_holes() -> Vec<Hole> {
        let hole = |lost_secs: f32| Hole {
            before_secs: 10.0,
            after_secs: 10.0 + lost_secs,
            lost_secs,
            bytes_skipped: 0,
        };
        vec![hole(20.0), hole(22.4)]
    }

    #[test]
    fn a_repair_logs_its_gaps_and_how_long_it_took() {
        let report = RepairReport {
            holes: two_holes(),
            ends_at_last_hole: false,
            ..Default::default()
        };
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", &report, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 2 gaps cut out, 42 s of recording lost"
        );
    }

    #[test]
    fn a_connection_stall_put_right_is_logged_with_any_gaps() {
        let report = RepairReport {
            stall_updates: 8,
            ..Default::default()
        };
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", &report, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 8 updates of a connection stall put right"
        );
        let with_gaps = RepairReport {
            stall_updates: 1,
            holes: two_holes(),
            ..Default::default()
        };
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", &with_gaps, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 1 update of a connection stall put right, 2 gaps cut out, 42 s of recording lost"
        );
    }

    #[test]
    fn the_cut_off_check_says_how_many_it_could_not_read_only_when_some() {
        assert_eq!(
            cut_off_check_ended(3, 1, 0, "5 ms"),
            "[repair] checked whether 3 demos were cut off before their end in 5 ms: 1 cut off"
        );
        assert!(cut_off_check_ended(3, 1, 2, "5 ms").ends_with(", 2 could not be read"));
    }

    #[test]
    fn a_repair_that_ends_at_a_break_says_so_in_the_log() {
        let no_gaps = RepairReport {
            holes: Vec::new(),
            ends_at_last_hole: true,
            ..Default::default()
        };
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", &no_gaps, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, the recording breaks and the rest could not be read, so the repair ends there"
        );
        let two_gaps = RepairReport {
            holes: two_holes(),
            ends_at_last_hole: true,
            ..Default::default()
        };
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", &two_gaps, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 2 gaps cut out, 42 s of recording lost; the recording breaks and the rest could not be read, so the repair ends there"
        );
    }
}
