// messages/highlights.rs
// Text of a highlight's derived fields (`patch::types::CaptureStreak::
// update_visuals`), which Studio's highlight table and the patched demo's
// director labels show.

/// The weapon a highlight's timeline names when its kill has none. The word
/// lives in `analysis` so the in-game Highlights tab, which can't reach
/// `native`, shows it too (#2203); it is the same as Studio's
/// `STRINGS.ANALYZER.WEAPON_UNKNOWN` (#2173), and all three are tested on
/// `test-fixtures/streak_visuals.json`.
pub const WEAPON_UNKNOWN: &str = analysis::WEAPON_UNKNOWN;
