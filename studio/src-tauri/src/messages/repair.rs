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

pub fn repair_started(path: &str) -> String {
    format!("[repair] started: {path}")
}

/// `ends_at_break`: the recording breaks and never resumes, so the repair
/// ends there. That break is not one of the `holes`, so a repair with none
/// says only that, not "0 gap(s) cut out" (#2138).
pub fn repair_done(
    path: &str,
    written: &str,
    holes: usize,
    seconds_lost: f32,
    ends_at_break: bool,
    took: &str,
) -> String {
    let cut = if holes == 0 {
        String::new()
    } else {
        format!(", {holes} gap(s) cut out, {seconds_lost:.0} s of recording lost")
    };
    let ends = match (ends_at_break, holes) {
        (false, _) => "",
        (true, 0) => ", the recording breaks and never resumes, so the repair ends there",
        (true, _) => "; the recording breaks and never resumes, so the repair ends there",
    };
    format!("[repair] done in {took}: {path} -> {written}{cut}{ends}")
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
            repair_done("a.dem", "a_repaired.dem", 2, 42.4, false, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 2 gap(s) cut out, 42 s of recording lost"
        );
    }

    #[test]
    fn a_repair_that_ends_at_a_break_says_so_in_the_log() {
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", 0, 0.0, true, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, the recording breaks and never resumes, so the repair ends there"
        );
        assert_eq!(
            repair_done("a.dem", "a_repaired.dem", 2, 42.4, true, "3 s"),
            "[repair] done in 3 s: a.dem -> a_repaired.dem, 2 gap(s) cut out, 42 s of recording lost; the recording breaks and never resumes, so the repair ends there"
        );
    }
}
