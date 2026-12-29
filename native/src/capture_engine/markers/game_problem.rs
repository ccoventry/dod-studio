//! A problem the hook met while the batch's game ran (#1602), read off the
//! events pipe: a setting that can't work in this game, a spray that couldn't
//! be read, a demo with more entities than the engine holds.
//!
//! The hook (`goldsrc-hooks/src/notice.rs`) sends `[dod-studio]
//! GAME_PROBLEM`, a tab, then the line its console shows, each once per
//! batch. It shows none of them on the game's screen while the batch runs,
//! so none ends up in a clip; this is how someone hears of them.

const LABEL: &str = "GAME_PROBLEM";

/// The problem in `label` (the text after the tag), if it is one.
pub(super) fn parse(label: &str) -> Option<&str> {
    let (head, text) = label.split_once('\t')?;
    let text = text.trim();
    (head.trim() == LABEL && !text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_the_hooks_line_whole() {
        assert_eq!(
            parse("GAME_PROBLEM\tSpray a b.png not used -- it is not a PNG"),
            Some("Spray a b.png not used -- it is not a PNG")
        );
    }

    #[test]
    fn other_labels_are_not_problems() {
        assert_eq!(parse("GAME_PROBLEM"), None);
        assert_eq!(parse("GAME_PROBLEM\t "), None);
        assert_eq!(parse("BATCH_PROBLEM\tdemo 1 of 1 skipped: x"), None);
        assert_eq!(parse("GAME_FROZEN\t20"), None);
    }

    /// The hook builds only for i686 and cannot call this parser, so the
    /// test reads the hook's source for the word and the label's shape.
    #[test]
    fn the_hooks_label_is_the_one_parsed() {
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../goldsrc-hooks/src/notice.rs"),
        )
        .expect("the hook's notice.rs");
        assert!(
            source.contains(&format!("const LABEL: &str = \"{LABEL}\";"))
                && source.contains("format!(\"{LABEL}\\t{text}\")"),
            "notice.rs no longer sends `{LABEL}\\t<text>`: update parse() and this test together"
        );
    }
}
