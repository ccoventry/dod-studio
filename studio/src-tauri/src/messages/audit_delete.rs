//! Activity-log lines of the Demo Auditor's deletes (`audit_delete.rs`, #2142).

use crate::audit_delete::DeleteOutcome;
use native::utils::plural::counted;

/// Failures the delete's log names one by one; the rest are counted.
const DELETE_FAILURES_LOGGED: usize = 10;

/// The activity log's line for rows an audit left out: paths that lead to a
/// file its group lists already.
pub fn repeated_log(count: usize) -> String {
    format!(
        "[audit] left out {} to a file that is listed already",
        counted(count, "more path", "more paths")
    )
}

/// The activity log's line when a delete starts.
pub fn start_log(count: usize, permanent: bool) -> String {
    let how = if permanent {
        "for good"
    } else {
        "to the Recycle Bin"
    };
    format!("[audit] deleting {} {how}", counted(count, "demo", "demos"))
}

/// The activity log's lines when a delete ends: the counts and time, then each
/// failure with its error (the first few; the rest are counted).
pub fn end_logs(outcome: &DeleteOutcome, secs: f64) -> Vec<String> {
    let differ = outcome.failed.iter().filter(|f| f.not_a_copy).count();
    let perhaps_kept = outcome.failed.iter().filter(|f| f.may_be_kept).count();
    let mut lines = vec![format!(
        "[audit] delete done in {}: {} deleted, {differ} refused as not a copy, \
         {perhaps_kept} as perhaps the kept copy itself, {} failed",
        native::utils::duration_text::duration_text(secs),
        outcome.deleted.len(),
        outcome.failed.len() - differ - perhaps_kept
    )];
    for f in outcome.failed.iter().take(DELETE_FAILURES_LOGGED) {
        lines.push(format!("[audit] not deleted: {}", f.error));
    }
    let more = outcome.failed.len().saturating_sub(DELETE_FAILURES_LOGGED);
    if more > 0 {
        lines.push(format!("[audit] and {more} more not deleted"));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit_delete::DeleteFailure;

    #[test]
    fn the_delete_log_lines_say_how_many_how_and_what_failed() {
        assert_eq!(
            start_log(3, false),
            "[audit] deleting 3 demos to the Recycle Bin"
        );
        assert_eq!(start_log(1, true), "[audit] deleting 1 demo for good");
        let failure = |n: usize, not_a_copy: bool| DeleteFailure {
            path: format!("p{n}"),
            error: format!("e{n}"),
            not_a_copy,
            may_be_kept: n == 1,
        };
        let outcome = DeleteOutcome {
            deleted: vec!["a".into(), "b".into()],
            failed: (0..13).map(|n| failure(n, n == 0)).collect(),
        };
        let lines = end_logs(&outcome, 2.0);
        assert!(lines[0].starts_with("[audit] delete done in "), "{lines:?}");
        assert!(
            lines[0].ends_with(
                "2 deleted, 1 refused as not a copy, \
                 1 as perhaps the kept copy itself, 11 failed"
            ),
            "{lines:?}"
        );
        assert_eq!(lines[1], "[audit] not deleted: e0");
        assert_eq!(lines.len(), 1 + 10 + 1);
        assert_eq!(lines[11], "[audit] and 3 more not deleted");
        assert_eq!(end_logs(&DeleteOutcome::default(), 1.0).len(), 1);
    }
}
