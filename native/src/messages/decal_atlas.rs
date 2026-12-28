//! Activity-log line of the decal coordinate store (`decals/decal_strip/`)
//! (#237); its other lines are in `messages.rs`.

/// The demo's header names no map, so the store is neither read nor written.
pub const SKIPPED_NO_MAP_NAME: &str = "⚠️ **Decal atlas skipped** — the demo header carries no \
    usable map name, so there is nothing to key a coordinate store on.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skipped_line_keeps_its_wording() {
        assert_eq!(
            SKIPPED_NO_MAP_NAME,
            "⚠️ **Decal atlas skipped** — the demo header carries no usable map name, so there is nothing to key a coordinate store on."
        );
    }
}
