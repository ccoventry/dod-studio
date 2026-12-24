//! Activity-log lines of the Demo Auditor's Consolidate
//! (`consolidate_manager.rs`, #872).

use native::demo_consolidate::{Outcome, Request};

/// Failures the log names one by one; the rest are counted.
const FAILURES_LOGGED: usize = 10;

/// What a run did with its demos, and what an Undo did, for [`end_logs`].
pub const MOVED: &str = "moved";
pub const PUT_BACK: &str = "put back";

pub const UNDO_START_LOG: &str = "[consolidate] undoing the last Consolidate";

/// The line when a run starts: what was asked for.
pub fn start_log(request: &Request) -> String {
    format!(
        "[consolidate] started: {} demo(s) to have in {}, {} copies to recycle",
        request.keep.len(),
        request.destination,
        request.recycle.len()
    )
}

/// The lines when a run or an Undo ends: the counts, the time and the Undo
/// log, then each failure (the first few; the rest are counted).
pub fn end_logs(what: &str, result: &Result<Outcome, String>, secs: f64) -> Vec<String> {
    let time = native::utils::duration_text::duration_text(secs);
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(why) => return vec![format!("[consolidate] refused after {time}: {why}")],
    };
    let ended = if outcome.cancelled {
        "cancelled"
    } else {
        "done"
    };
    let mut line = format!(
        "[consolidate] {ended} after {time}: {what} {} demo(s)",
        outcome.moved.len()
    );
    let originals: usize = outcome.moved.iter().map(|m| m.kept.len()).sum();
    if originals > 0 {
        line.push_str(&format!(" and {originals} kept protocol-47 original(s)"));
    }
    line.push_str(&format!(
        ", {} copies recycled, {} failed",
        outcome.recycled.len(),
        outcome.failed.len() + outcome.recycle_failed.len()
    ));
    if let Some(log) = &outcome.log {
        line.push_str(&format!(", undo log {log}"));
    }
    let mut lines = vec![line];
    let failures = || outcome.failed.iter().chain(&outcome.recycle_failed);
    lines.extend(
        failures()
            .take(FAILURES_LOGGED)
            .map(|f| format!("[consolidate] {}", f.error)),
    );
    let more = failures().count().saturating_sub(FAILURES_LOGGED);
    if more > 0 {
        lines.push(format!("[consolidate] and {more} more failed"));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::demo_consolidate::{Failure, KeptPair, MovedPair};

    #[test]
    fn the_end_lines_count_what_was_done_and_name_the_first_failures() {
        let outcome = Outcome {
            moved: vec![MovedPair {
                from: "a".into(),
                to: "b".into(),
                kept: vec![KeptPair {
                    from: "a_p47".into(),
                    to: "b_p47".into(),
                }],
            }],
            recycled: vec!["c".into()],
            failed: (0..12)
                .map(|n| Failure {
                    path: format!("p{n}"),
                    error: format!("Not moved: p{n}"),
                    not_a_copy: false,
                })
                .collect(),
            log: Some("logs/1.json".into()),
            ..Outcome::default()
        };
        let lines = end_logs(MOVED, &Ok(outcome), 2.0);
        assert!(
            lines[0].ends_with(
                "moved 1 demo(s) and 1 kept protocol-47 original(s), 1 copies recycled, \
                 12 failed, undo log logs/1.json"
            ),
            "{lines:?}"
        );
        assert_eq!(lines[1], "[consolidate] Not moved: p0");
        assert_eq!(lines.len(), 12);
        assert_eq!(lines[11], "[consolidate] and 2 more failed");
        let refused = end_logs(MOVED, &Err("no room".into()), 0.0);
        assert!(refused[0].ends_with(": no room"), "{refused:?}");
    }
}
