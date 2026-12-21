// messages/highlights.rs
// Text of a highlight's derived fields (`patch::types::CaptureStreak::
// update_visuals`), which Studio's highlight table and the patched demo's
// director labels show.

/// The weapon a highlight's timeline names when its kill has none. The same
/// word as Studio's `STRINGS.ANALYZER.WEAPON_UNKNOWN` (#2173): both sides
/// are tested on `test-fixtures/streak_visuals.json`.
pub const WEAPON_UNKNOWN: &str = "Unknown";
