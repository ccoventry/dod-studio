//! The activity log's own notes when a session crosses midnight and goes on in
//! the next day's file (`lib.rs`, `log_markdown`) (#237).

use std::fmt::Display;

/// The last line in the old day's file; `day` names the new one.
pub fn continues_past_midnight(day: impl Display) -> String {
    format!("(session continues past midnight — see activity_{day}.md)")
}

/// The first line in the new day's file; `day` names the old one.
pub fn continued_from(day: impl Display) -> String {
    format!("(continued from activity_{day}.md — same session, crossed midnight)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_midnight_notes_keep_their_wording() {
        assert_eq!(
            continues_past_midnight("2026-01-02"),
            "(session continues past midnight — see activity_2026-01-02.md)"
        );
        assert_eq!(
            continued_from("2026-01-01"),
            "(continued from activity_2026-01-01.md — same session, crossed midnight)"
        );
    }
}
