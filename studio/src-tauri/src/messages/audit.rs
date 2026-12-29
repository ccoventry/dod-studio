//! Activity-log lines of the Demo Auditor's scans (`audit_manager.rs`) (#237);
//! the deletes' lines are in `audit_delete.rs`.

use native::utils::plural::{counted, plural};

/// The activity log's line when an audit starts: what it walks.
pub fn start_log(folders: &[String], drives: &[String], look_in_zips: bool) -> String {
    let mut what: Vec<String> = Vec::new();
    if !drives.is_empty() {
        what.push(format!("all drives ({})", drives.join(" ")));
    }
    if !folders.is_empty() {
        what.push(counted(folders.len(), "folder", "folders"));
    }
    let zips = if look_in_zips {
        ", looking inside archives (.zip, .7z, .rar)"
    } else {
        ""
    };
    format!("[audit] started: {}{zips}", what.join(" and "))
}

/// The audit couldn't start.
pub fn failed(why: &str) -> String {
    format!("[audit] failed: {why}")
}

/// What one audit did, for its end line in the activity log.
pub struct AuditTimes {
    pub cancelled: bool,
    pub walk_secs: f64,
    pub key_secs: f64,
    /// Asking the drives about the copies found.
    pub ask_secs: f64,
    pub demos: usize,
    pub groups: usize,
    pub copies: usize,
    pub wasted_bytes: u64,
    pub reads: hl_demo_auditor::Reads,
    /// Archives looked inside, the demos in them, and the loose demos they
    /// back up (#929); `None` when the audit didn't look.
    pub zips: Option<(usize, usize, usize)>,
}

/// The activity log's line when an audit ends: how long the folder walk and
/// the key pass took, what it found, and how many files it had to open (the
/// rest were remembered from an earlier scan, #888).
pub fn end_log(t: &AuditTimes) -> String {
    let total = t.walk_secs + t.key_secs + t.ask_secs;
    if t.cancelled {
        return format!(
            "[audit] cancelled after {}",
            native::utils::duration_text::duration_text(total)
        );
    }
    let zips = match t.zips {
        Some((zips, demos, backed_up)) => format!(
            "; looked inside {} holding {}, opened {} and \
             read {} in them in full, the rest remembered; {} \
             backed up in an archive",
            counted(zips, "archive", "archives"),
            counted(demos, "demo", "demos"),
            counted(t.reads.zips, "archive", "archives"),
            counted(t.reads.zip_demos, "demo", "demos"),
            counted(backed_up, "loose demo", "loose demos"),
        ),
        None => String::new(),
    };
    format!(
        "[audit] finished after {} (walk {}, keys {}): {} checked, \
         {} with copies, {}, {:.2} GB; opened {}, {}, {}, \
         the rest remembered{zips}",
        native::utils::duration_text::duration_text(total),
        native::utils::duration_text::duration_text(t.walk_secs),
        native::utils::duration_text::duration_text(t.key_secs),
        counted(t.demos, "demo", "demos"),
        counted(t.groups, "group", "groups"),
        counted(t.copies, "copy", "copies"),
        t.wasted_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        counted(t.reads.heads, "start", "starts"),
        counted(t.reads.tails, "end", "ends"),
        counted(t.reads.fulls, "whole file", "whole files"),
    )
}

/// The most zips or zipped demos the activity log names as skipped in one
/// audit; the rest are counted.
const SKIPPED_LINES: usize = 20;

/// The activity log's lines for zips, or demos in them, the audit left out
/// because they couldn't be read (corrupt, encrypted).
pub fn skipped_logs(skipped: &[String]) -> Vec<String> {
    let mut lines: Vec<String> = skipped
        .iter()
        .take(SKIPPED_LINES)
        .map(|s| format!("[audit] skipped {s}"))
        .collect();
    if skipped.len() > SKIPPED_LINES {
        lines.push(format!(
            "[audit] skipped {} more {} that couldn't be read",
            skipped.len() - SKIPPED_LINES,
            plural(
                skipped.len() - SKIPPED_LINES,
                "archive or archived demo",
                "archives or archived demos"
            )
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audit_log_lines_say_what_ran_how_long_and_what_was_read() {
        assert_eq!(failed("no such folder"), "[audit] failed: no such folder");
        assert_eq!(
            start_log(&[], &["C:/".into(), "D:/".into()], false),
            "[audit] started: all drives (C:/ D:/)"
        );
        assert_eq!(
            start_log(&["E:/demos".into()], &[], false),
            "[audit] started: 1 folder"
        );
        assert_eq!(
            start_log(&["E:/demos".into()], &[], true),
            "[audit] started: 1 folder, looking inside archives (.zip, .7z, .rar)"
        );
        let mut times = AuditTimes {
            cancelled: false,
            walk_secs: 5.0,
            key_secs: 1.55,
            ask_secs: 0.04,
            demos: 3217,
            groups: 1007,
            copies: 1909,
            wasted_bytes: 129 * 1024 * 1024 * 1024,
            reads: hl_demo_auditor::Reads {
                heads: 2930,
                tails: 2919,
                fulls: 0,
                zips: 3,
                zip_demos: 2,
            },
            zips: None,
        };
        assert_eq!(
            end_log(&times),
            "[audit] finished after 6.6 s (walk 5.0 s, keys 1.6 s): 3217 demos checked, \
             1007 groups with copies, 1909 copies, 129.00 GB; opened 2930 starts, 2919 ends, \
             0 whole files, the rest remembered"
        );
        times.zips = Some((40, 120, 7));
        assert!(
            end_log(&times).ends_with(
                "the rest remembered; looked inside 40 archives holding 120 demos, opened 3 \
                 archives and read 2 demos in them in full, the rest remembered; 7 loose \
                 demos backed up in an archive"
            ),
            "{}",
            end_log(&times)
        );
        times.cancelled = true;
        assert_eq!(end_log(&times), "[audit] cancelled after 6.6 s");
    }

    #[test]
    fn skipped_zips_are_named_up_to_a_limit() {
        let few = skipped_logs(&["Z:\\a.zip: invalid Zip archive".to_string()]);
        assert_eq!(few, ["[audit] skipped Z:\\a.zip: invalid Zip archive"]);
        let many: Vec<String> = (0..25).map(|i| format!("Z:\\{i}.zip: bad")).collect();
        let lines = skipped_logs(&many);
        assert_eq!(lines.len(), SKIPPED_LINES + 1);
        assert_eq!(
            lines.last().unwrap(),
            "[audit] skipped 5 more archives or archived demos that couldn't be read"
        );
    }
}
