// messages/scan.rs
// Activity-log lines of the demo scan and the demo cache (`scan_manager.rs`,
// `demo_cache_cmd.rs`) (#237).

use crate::scan_manager::ScanCap;
use native::utils::plural::counted;
use native::whole_files::Reads;
use std::fmt::Display;

/// Scan paths that no longer exist, comma-separated in `paths`.
pub fn skipped_missing_paths(paths: impl Display) -> String {
    format!("[scan] Skipped paths that no longer exist: {paths}")
}

/// Cancel was clicked while the folders were being listed (#843); nothing was
/// parsed or added.
pub const CANCELLED_WHILE_LISTING: &str =
    "[scan] Cancelled while looking for demos: nothing was added";

/// Cancel was clicked while the demos were being checked against the queue
/// ("Checking which demos are new", #1992); nothing was parsed or added.
pub const CANCELLED_WHILE_CHECKING_NEW: &str =
    "[scan] Cancelled while checking which demos are new: nothing was added";
/// Cancel was clicked for scan `asked`, but the running scan is `running`
/// (#1737): it stops nothing that is running.
pub fn cancel_ignored(asked: impl Display, running: impl Display) -> String {
    format!("[scan] Cancel for scan {asked} does not match the running scan {running}")
}

/// Demos read whole because another has their size, start and end (#1584).
pub fn whole_demos_read(reads: &Reads) -> String {
    let which = counted(reads.files, "demo", "demos");
    format!(
        "[scan] Read {which} whole ({} MB in {} ms) to tell copies of one size, start and end apart",
        reads.bytes / 1_000_000,
        reads.time.as_millis()
    )
}

/// Queued demos whose file is another of the same size now (#1972).
pub fn replaced_demos(count: usize) -> String {
    let which = if count == 1 {
        "1 demo in the queue has".to_string()
    } else {
        format!("{count} demos in the queue have")
    };
    format!("[scan] {which} another file of the same size now: read in full, not from the cache")
}

/// The rescan estimate finished (#1619): `(cached, upgradable, to parse)`.
pub fn rescan_estimate_line(
    demos: usize,
    (cached, upgradable, to_parse): (u32, u32, u32),
    ms: u128,
) -> String {
    format!(
        "[scan] Rescan estimate for {}: {cached} cached, {upgradable} upgradable, {to_parse} to parse, in {ms} ms",
        counted(demos, "demo", "demos")
    )
}

/// The rescan estimate stopped because a scan started.
pub fn rescan_estimate_stopped_line(demos: usize, ms: u128) -> String {
    format!(
        "[scan] Rescan estimate for {} stopped after {ms} ms: a scan started",
        counted(demos, "demo", "demos")
    )
}

/// The error an estimate that was stopped hands back; nobody is waiting for it.
pub const RESCAN_ESTIMATE_STOPPED: &str =
    "The rescan time estimate stopped because a scan started.";

/// A demo the scan could not read.
pub fn skipped_demo(file: impl Display, reason: impl Display) -> String {
    format!("[scan] Skipped {file}: {reason}")
}

pub fn cache_demos_started(count: usize) -> String {
    format!("Cache demos: {}", counted(count, "demo", "demos"))
}

/// The cache run's closing line.
pub fn cache_demos_done(
    done: usize,
    total: usize,
    upgraded: usize,
    already: usize,
    failed: usize,
    cancelled: bool,
) -> String {
    format!(
        "Cache demos: {done} of {total} done ({upgraded} upgraded, {already} already cached, {failed} failed){}",
        if cancelled { ", stopped" } else { "" }
    )
}

/// The activity log's line when a folder scan hit its bounds (#531).
pub fn stopped_short(cap: &ScanCap) -> String {
    let mut parts = Vec::new();
    if cap.depth {
        parts.push(format!(
            "folders more than {} levels down were not read",
            cap.max_depth
        ));
    }
    if cap.entries {
        parts.push(format!(
            "the folder walk stopped after {} files and folders",
            cap.max_entries
        ));
    }
    format!(
        "Scan: some demos may be missing: {}. Pick a folder further down to scan the rest.",
        parts.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_lines_keep_their_wording() {
        let reads = Reads {
            files: 2,
            bytes: 161_000_000,
            time: std::time::Duration::from_millis(412),
        };
        assert_eq!(
            whole_demos_read(&reads),
            "[scan] Read 2 demos whole (161 MB in 412 ms) to tell copies of one size, start and end apart"
        );
        assert_eq!(
            replaced_demos(1),
            "[scan] 1 demo in the queue has another file of the same size now: read in full, not from the cache"
        );
        assert_eq!(
            replaced_demos(2),
            "[scan] 2 demos in the queue have another file of the same size now: read in full, not from the cache"
        );
        assert_eq!(
            skipped_missing_paths("a, b"),
            "[scan] Skipped paths that no longer exist: a, b"
        );
        assert_eq!(
            cancel_ignored(1, 2),
            "[scan] Cancel for scan 1 does not match the running scan 2"
        );
        assert_eq!(
            CANCELLED_WHILE_LISTING,
            "[scan] Cancelled while looking for demos: nothing was added"
        );
        assert_eq!(
            CANCELLED_WHILE_CHECKING_NEW,
            "[scan] Cancelled while checking which demos are new: nothing was added"
        );
        assert_eq!(skipped_demo("d.dem", "bad"), "[scan] Skipped d.dem: bad");
        assert_eq!(
            rescan_estimate_line(5, (1, 2, 2), 40),
            "[scan] Rescan estimate for 5 demos: 1 cached, 2 upgradable, 2 to parse, in 40 ms"
        );
        assert_eq!(
            rescan_estimate_stopped_line(5, 9),
            "[scan] Rescan estimate for 5 demos stopped after 9 ms: a scan started"
        );
        assert_eq!(cache_demos_started(3), "Cache demos: 3 demos");
        assert_eq!(
            cache_demos_done(3, 3, 1, 1, 0, true),
            "Cache demos: 3 of 3 done (1 upgraded, 1 already cached, 0 failed), stopped"
        );
        assert!(cache_demos_done(1, 1, 0, 1, 0, false).ends_with("0 failed)"));
    }

    #[test]
    fn the_stopped_short_line_names_each_bound_that_was_hit() {
        let cap = ScanCap {
            depth: true,
            entries: true,
            max_depth: 6,
            max_entries: 200,
        };
        assert_eq!(
            stopped_short(&cap),
            "Scan: some demos may be missing: folders more than 6 levels down were not read; the folder walk stopped after 200 files and folders. Pick a folder further down to scan the rest."
        );
    }
}
