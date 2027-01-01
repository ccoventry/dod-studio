//! Activity-log text for the split-half search (#1646): demos that are one
//! match half split where the recording player crashed and reconnected.

/// One line per search: how many demos it read, what it found and how long
/// it took (counts, not names: Studio logs each set it asks about).
pub fn split_halves_searched(demos: usize, halves: usize, parts: usize, ms: u128) -> String {
    format!(
        "- Demo groups: looked for halves split by a reconnect in {}: \
         found {halves} ({parts} demos) in {ms} ms",
        crate::utils::plural::counted(demos, "demo", "demos")
    )
}
