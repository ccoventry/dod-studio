//! The hook's word that its batch skipped a demo, or could not start (#2025),
//! read off the events pipe and written to the activity log.
//!
//! The hook sends `[dod-studio] BATCH_PROBLEM`, a tab, then one line in
//! plain words (`goldsrc-hooks`' `batch.rs`, `say_skipped` and `start`): `demo 2 of
//! 5 skipped: <why>` when it gives up on a demo (it did not load in three
//! minutes, it stopped, it ended early, its `viewdemo` line could not be
//! made, its file is gone or changed after Studio checked it), or only why
//! when the batch file itself could not be read. The line is kept whole: the reason
//! can hold spaces, colons and a demo's path.

/// What the problem's label starts with.
const LABEL: &str = "BATCH_PROBLEM";

/// One problem, as the hook said it. The listener gets it too
/// (`EngineEvent::BatchProblem`), to say which demo's clips are missing and
/// why (Last Batch, the Capture page's line).
#[derive(Debug, Clone, PartialEq)]
pub struct BatchProblem {
    /// The skipped demo, 1-based as `DEMO_START` counts it; `None` when the
    /// line names no demo (the batch file could not be read).
    pub demo: Option<u32>,
    /// Why, in the hook's words: the text after `skipped: `, or the whole
    /// line when it names no demo.
    pub why: String,
    /// The hook's whole line.
    pub line: String,
}

/// The problem in `label` (the text after the tag), if it is one.
pub(super) fn parse(label: &str) -> Option<BatchProblem> {
    let (head, line) = label.split_once('\t').unwrap_or((label, ""));
    if head.trim() != LABEL {
        return None;
    }
    let line = line.trim().to_string();
    Some(
        match skipped(&line).map(|(n, _, why)| (n, why.to_string())) {
            Some((n, why)) => BatchProblem {
                demo: Some(n),
                why,
                line,
            },
            None => BatchProblem {
                demo: None,
                why: line.clone(),
                line,
            },
        },
    )
}

/// The demo a problem's line says was skipped, of how many, and why.
pub(super) fn skipped(line: &str) -> Option<(u32, u32, &str)> {
    let (place, why) = line.strip_prefix("demo ")?.split_once(" skipped: ")?;
    let (n, of) = place.split_once(" of ")?;
    Some((n.trim().parse().ok()?, of.trim().parse().ok()?, why.trim()))
}

impl BatchProblem {
    /// The activity log's line for it.
    pub(super) fn log_line(&self) -> String {
        crate::messages::batch_problems::hook_said(&self.line)
    }
}

/// Whether `label` says that the hook skipped a demo and goes on.
pub(super) fn is_skipped_demo(label: &str) -> bool {
    parse(label).is_some_and(|p| p.demo.is_some())
}

/// Why the hook refused to start a batch, if `label` says so: the problem
/// names no demo, since none is started. Nothing else follows it, and a batch
/// that already runs in the game goes on (`goldsrc-hooks`' `batch.rs`,
/// `start`).
pub(super) fn refusal(label: &str) -> Option<String> {
    parse(label).filter(|p| p.demo.is_none()).map(|p| p.why)
}

/// A `BATCH_` label from the hook that this Studio does not know: a newer
/// hook DLL's, logged rather than dropped, so what it says still reaches the
/// activity log. `known` are the ones the capture loop reads.
pub(super) fn unknown_batch_label(label: &str, known: &[&str]) -> bool {
    let head = label.split(['\t', ' ']).next().unwrap_or_default().trim();
    head.starts_with("BATCH_") && head != LABEL && !known.contains(&head)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_demo_names_its_number_and_why() {
        let p = parse(
            "BATCH_PROBLEM\tdemo 2 of 5 skipped: the demo did not load in three minutes, so its load was stopped (a demo on a cloud drive loads slowly in the game; copy it to a local disk)",
        )
        .expect("a problem");
        assert_eq!(p.demo, Some(2));
        assert_eq!(
            p.why,
            "the demo did not load in three minutes, so its load was stopped (a demo on a cloud drive loads slowly in the game; copy it to a local disk)"
        );
        assert!(p.line.starts_with("demo 2 of 5 skipped: "));
    }

    /// The hook words the line in `goldsrc-hooks/src/batch.rs`'s
    /// `say_skipped`; a rewording there must break this test rather than Last Batch's reason.
    /// The hook builds only for i686 and cannot call this parser, so the test
    /// reads the hook's source for its format string and feeds a line made
    /// with the same words to `parse`.
    #[test]
    fn the_hooks_skip_line_format_is_the_one_parsed() {
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../goldsrc-hooks/src/batch.rs"),
        )
        .expect("the hook's batch.rs");
        let format = "\"demo {} of {} skipped: {why}\"";
        assert!(
            source.contains(&format!("let line = format!(\n        {format},")),
            "batch.rs's say_skipped no longer builds `{format}`: update parse() and this test together"
        );
        let line = format!(
            "demo {} of {} skipped: {}",
            2, 3, "the demo stopped playing"
        );
        let p = parse(&format!("BATCH_PROBLEM\t{line}")).expect("a problem");
        assert_eq!(p.demo, Some(2));
        assert_eq!(p.why, "the demo stopped playing");
    }

    /// A reason holding a path, spaces and a colon arrives whole.
    #[test]
    fn a_reason_with_a_path_is_kept_whole() {
        let p = parse(
            "BATCH_PROBLEM\tdemo 1 of 1 skipped: C:/Demos/a b/caf\u{e9}: x.dem has a character viewdemo can't open (letters, digits and punctuation without accents only)",
        )
        .unwrap();
        assert_eq!(p.demo, Some(1));
        assert_eq!(
            p.why,
            "C:/Demos/a b/caf\u{e9}: x.dem has a character viewdemo can't open (letters, digits and punctuation without accents only)"
        );
    }

    /// The batch file could not be read: no demo, the whole line is why.
    #[test]
    fn a_problem_with_no_demo_keeps_the_line_as_why() {
        let p = parse("BATCH_PROBLEM\tthe batch has no demos").unwrap();
        assert_eq!(p.demo, None);
        assert_eq!(p.why, "the batch has no demos");
    }

    /// Only a problem that names no demo says the batch never started.
    #[test]
    fn a_refusal_is_a_problem_with_no_demo() {
        assert_eq!(
            refusal("BATCH_PROBLEM\tline 4: the time must be 0 or more").as_deref(),
            Some("line 4: the time must be 0 or more")
        );
        assert_eq!(
            refusal("BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing"),
            None
        );
        assert_eq!(refusal("BATCH_HELD"), None);
    }

    #[test]
    fn other_labels_are_not_problems() {
        assert!(parse("BATCH_HELD").is_none());
        assert!(parse("BATCH_PROBLEMS\tx").is_none());
        assert!(parse("CLIP_SUMMARY\tclip=1").is_none());
    }

    #[test]
    fn only_unknown_batch_labels_are_unknown() {
        let known = ["BATCH_HELD", "BATCH_GOING"];
        assert!(unknown_batch_label("BATCH_SOMETHING_NEW\tx", &known));
        assert!(!unknown_batch_label("BATCH_HELD", &known));
        assert!(!unknown_batch_label("BATCH_PROBLEM\tx", &known));
        assert!(!unknown_batch_label("CUSTOM_CMD1_BEFORE - Tick 4", &known));
    }
}
