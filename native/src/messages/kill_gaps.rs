//! Activity-log line of the gaps between kills (`patch/builder/kill_gaps.rs`)
//! (#237).

/// The activity log's line for a patched batch that kept `ramps` gaps it
/// would have fast-forwarded.
pub fn kept_at_real_time(ramps: usize) -> String {
    format!(
        "ℹ️ **Gaps kept at real time** — Fast-forward gaps between kills only works when \
         the game jumps to each clip, and this batch is patched, so {ramps} gap{} {} recorded at real time.",
        if ramps == 1 { "" } else { "s" },
        if ramps == 1 { "is" } else { "are" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kept_gaps_line_counts_them() {
        assert_eq!(
            kept_at_real_time(1),
            "ℹ️ **Gaps kept at real time** — Fast-forward gaps between kills only works when the game jumps to each clip, and this batch is patched, so 1 gap is recorded at real time."
        );
        assert!(kept_at_real_time(3).contains("3 gaps are recorded"));
    }
}
