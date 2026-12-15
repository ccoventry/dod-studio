//! Activity-log lines and errors of the damaged-demo repair (#15):
//! `demo_repair_manager.rs`.

pub fn cannot_read(path: &str, err: std::io::Error) -> String {
    format!("{path}: cannot read the file: {err}")
}

pub fn damaged_scan_started(folder: &str, recursive: bool) -> String {
    let sub = if recursive { " and its subfolders" } else { "" };
    format!("[repair] looking for damaged demos in {folder}{sub}")
}

pub fn damaged_scan_ended(found: usize, took: &str, cancelled: bool) -> String {
    let how = if cancelled { "cancelled" } else { "done" };
    format!("[repair] damaged-demo search {how} in {took}: {found} damaged demo(s) found")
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
        "[repair] checked {checked} demo(s) for a missing directory in {took}: {found} cut off before their end{unread}"
    )
}

/// A demo the check for a missing directory could not read: no answer
/// either way.
pub fn cut_off_check_unreadable(path: &str, err: &str) -> String {
    format!("[repair] {path}: could not read its directory to check it is whole: {err}")
}

pub fn repair_started(path: &str) -> String {
    format!("[repair] started: {path}")
}

pub fn repair_done(
    path: &str,
    written: &str,
    holes: usize,
    seconds_lost: f32,
    took: &str,
) -> String {
    format!(
        "[repair] done in {took}: {path} -> {written}, {holes} gap(s) cut out, {seconds_lost:.0} s of recording lost"
    )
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

    #[test]
    fn a_repair_logs_its_gaps_and_how_long_it_took() {
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", 2, 42.4, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 2 gap(s) cut out, 42 s of recording lost"
        );
    }

    #[test]
    fn the_cut_off_check_says_how_many_it_could_not_read_only_when_some() {
        assert_eq!(
            cut_off_check_ended(3, 1, 0, "5 ms"),
            "[repair] checked 3 demo(s) for a missing directory in 5 ms: 1 cut off before their end"
        );
        assert!(cut_off_check_ended(3, 1, 2, "5 ms").ends_with(", 2 could not be read"));
    }
}
