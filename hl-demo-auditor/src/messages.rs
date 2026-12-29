//! The text the repair (#15) shows, for the `--repair` command line and for
//! Studio's Demo Auditor, which passes these through. One place per line, per
//! CLAUDE.md's strings rule (#237).

use std::fmt::Display;

use analysis::integrity::clock;
use analysis::repair::{Hole, Refusal, RepairReport};

pub fn cannot_read(path: &str, err: impl Display) -> String {
    format!("{path}: cannot read the file: {err}")
}

pub fn cannot_repair(path: &str, err: impl Display) -> String {
    format!("{path}: cannot be repaired: {err}")
}

pub fn cannot_write(path: &str, err: impl Display) -> String {
    format!("cannot write {path}: {err}")
}

/// The saved repair doesn't hold what was written to it.
pub fn saved_wrong(path: &str) -> String {
    format!(
        "{path} was not kept: it did not read back as it was written, so the drive may be failing"
    )
}

pub fn no_free_name(original: &str) -> String {
    format!("{original}: every name for its repair is taken")
}

pub fn not_damaged(path: &str) -> String {
    format!("{path}: not damaged, nothing written")
}

pub fn repaired(path: &str, out: &str) -> String {
    format!("{path}: repaired, written to {out}")
}

pub fn refused(path: &str) -> String {
    format!("{path}: repaired, but the result failed a check, so nothing was written:")
}

/// One hole, as "0:39 to 1:09 into the recording, 30 s lost".
pub fn hole_line(number: usize, hole: &Hole) -> String {
    format!(
        "  gap {number}: {} to {} into the recording, {:.0} s lost",
        clock(hole.before_secs),
        clock(hole.after_secs),
        hole.lost_secs
    )
}

/// A connection stall a repair put right (#2297).
pub fn stall_line(updates: usize) -> String {
    let updates = match updates {
        1 => "1 update".to_string(),
        n => format!("{n} updates"),
    };
    format!("  the recorder's connection stalled: {updates} put right")
}

/// What was kept and what the checks found, in one line. A repair with
/// nothing cut out is checked against the original, which can hold faults of
/// its own.
pub fn summary_line(report: &RepairReport) -> String {
    let checks = if report.holes.is_empty() && !report.ends_at_last_hole {
        "reads to the end, nothing that was right is wrong now"
    } else {
        "reads to the end, no entity update thrown away, every entity count agrees"
    };
    format!(
        "  kept {:.1}% of the recording's bytes, {:.0} s lost in all; checks: {checks}",
        report.percent_kept(),
        report.seconds_lost()
    )
}

/// The recording breaks and the rest, if the file holds any, could not be
/// read. That break is not one of the report's holes (each has recording on
/// both sides), so with `gaps` listed it comes after the last of them, and
/// with none it is the only one.
pub fn ends_at_break(gaps: usize) -> &'static str {
    if gaps == 0 {
        "  the recording breaks and the rest could not be read, so the repair ends at the break"
    } else {
        "  after the last gap the recording breaks once more and the rest could not be read, so the repair ends at that break"
    }
}

/// Why a repair was not written, in words.
pub fn refusal(reason: &Refusal) -> String {
    match reason {
        Refusal::DoesNotParse { reason } => format!("the repaired demo does not read: {reason}"),
        Refusal::FramesLost { kept, parsed } => {
            format!("only {parsed} of {kept} frames read back")
        }
        Refusal::PacketsDiscarded { count } => {
            format!("the game would throw away {count} entity updates")
        }
        Refusal::CountsDisagree { count } => {
            format!("{count} entity counts disagree with what the game holds")
        }
        Refusal::SeveralRecordings => {
            "its clock starts over partway, as in a demo joined from two recordings, and a repair can't keep both".to_string()
        }
        Refusal::StillStalls { at_secs } => {
            format!(
                "the game would still stop at {}, where the recorder's connection stalled",
                clock(*at_secs)
            )
        }
        Refusal::JoinWithoutSnapshot { join } => {
            format!(
                "gap {} has no entity update after it to rebuild the world from",
                join + 1
            )
        }
    }
}

pub fn repair_totals(demos: usize, repaired: usize, not_damaged: usize, failed: usize) -> String {
    // No `native` dependency here, so the rule of `native::utils::plural`
    // (#2302) is written out: the singular only for exactly one.
    let word = if demos == 1 { "demo" } else { "demos" };
    format!("{demos} {word}: {repaired} repaired, {not_damaged} not damaged, {failed} not repaired")
}

pub fn no_such_path(path: &str) -> String {
    format!("No such file or folder: {path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_says_how_many_updates_it_put_right_and_what_was_checked() {
        assert_eq!(
            stall_line(1),
            "  the recorder's connection stalled: 1 update put right"
        );
        assert!(stall_line(8).ends_with("8 updates put right"));
        let stall = RepairReport {
            stall_updates: 8,
            ..Default::default()
        };
        assert!(summary_line(&stall).ends_with("nothing that was right is wrong now"));
    }

    #[test]
    fn a_hole_reads_as_minutes_and_seconds_with_the_seconds_lost() {
        let hole = Hole {
            before_secs: 39.2,
            after_secs: 68.6,
            lost_secs: 29.4,
            bytes_skipped: 1,
        };
        assert_eq!(
            hole_line(1, &hole),
            "  gap 1: 0:39 to 1:08 into the recording, 29 s lost"
        );
    }

    #[test]
    fn a_repair_that_ends_at_a_break_says_the_rest_could_not_be_read() {
        assert_eq!(
            ends_at_break(0),
            "  the recording breaks and the rest could not be read, so the repair ends at the break"
        );
        assert_eq!(
            ends_at_break(2),
            "  after the last gap the recording breaks once more and the rest could not be read, so the repair ends at that break"
        );
    }

    #[test]
    fn a_repair_with_no_gaps_reads_0_s_lost_in_all() {
        let report = RepairReport {
            ends_at_last_hole: true,
            ..RepairReport::default()
        };
        let line = summary_line(&report);
        assert!(line.contains(", 0 s lost in all;"), "{line}");
        assert!(!line.contains("-0"), "{line}");
    }

    #[test]
    fn the_totals_say_demo_for_one_and_demos_for_more() {
        assert_eq!(
            repair_totals(1, 1, 0, 0),
            "1 demo: 1 repaired, 0 not damaged, 0 not repaired"
        );
        assert_eq!(
            repair_totals(2, 1, 1, 0),
            "2 demos: 1 repaired, 1 not damaged, 0 not repaired"
        );
    }
}
