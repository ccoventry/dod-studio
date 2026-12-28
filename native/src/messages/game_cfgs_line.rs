//! The activity log's game-configs line (`game_config/cfg_warn.rs`, #237):
//! what the game's own configs set that the pipeline depends on, then the
//! decal ring and the FOV this capture really takes (#2057). Moved out of
//! `messages.rs` by #2213, with the clauses it is built from.

use std::fmt::Display;

/// The game-configs line: what the configs set (`found`), then what this
/// capture takes for the decal ring (`ring`, one of the `game_cfgs_ring_*`
/// clauses, Initial Commands' `r_decals` included) and for the FOV (`fov`,
/// one of the `game_cfgs_fov_*` clauses, Initial Commands' FOV included). A
/// config's readable `r_decals` is the ring because `init_commands::decal_pin`
/// sends that same value again after the demo loads (loading one sets
/// `r_decals` to `mp_decals`), so this line must not call it overridden
/// (#2057).
pub fn decal_flush_game_cfgs_set_values(
    found: impl Display,
    ring: impl Display,
    fov: impl Display,
) -> String {
    format!(
        "⚠️ **The game's own configs set values this pipeline depends on**: {found}. Nothing here \
         changes them — they are yours. `r_decals` decides how many decals the engine keeps, and \
         the decal flush is sized to it; `mirv_fov` decides what counts as on screen. For this \
         capture, {ring}; {fov}."
    )
}

/// The game-configs line's ring clause when a config's readable `r_decals` is
/// the ring: Studio sends it again as `pin` after the demo loads, since
/// loading a demo sets `r_decals` to `mp_decals` (#2057).
pub fn game_cfgs_ring_is_the_configs(pin: impl Display) -> String {
    format!(
        "the config's `r_decals` is the decal ring: loading a demo sets `r_decals` to \
         `mp_decals`, so Studio sends `{pin}` again after the demo loads"
    )
}

/// The ring clause when the configs state no `r_decals` the pipeline reads (a
/// negative or a word, or none at all), so Studio adds `pin` after them (#2057).
pub fn game_cfgs_ring_pinned_by_studio(pin: impl Display) -> String {
    format!(
        "the configs state no `r_decals` the pipeline can read, so Studio adds `{pin}` after them"
    )
}

/// The ring clause when the configs state no `r_decals` the pipeline reads and
/// Studio adds none either, so the flush is sized to `ring` (#2057).
pub fn game_cfgs_ring_is_studios(ring: impl Display) -> String {
    format!(
        "the configs state no `r_decals` the pipeline can read, so the decal flush is sized to a \
         ring of {ring}"
    )
}

/// The ring clause when Initial Commands state an `r_decals` the pipeline
/// reads: Studio sends no `r_decals` of its own, and the flush is sized to
/// theirs, `ring`, whatever the configs state (#2213's review).
pub fn game_cfgs_ring_is_initial_commands(ring: impl Display) -> String {
    format!(
        "Initial Commands state `r_decals`, so Studio sends none of its own and the decal flush \
         is sized to their ring of {ring}"
    )
}

/// The game-configs line's FOV clause when a config's FOV is the one used
/// (Initial Commands state none).
pub const GAME_CFGS_FOV_IS_THE_CONFIGS: &str =
    "the config's FOV is the one the on-screen test uses";

/// The FOV clause when Initial Commands state a FOV the pipeline reads: it
/// outranks the configs' (`capture_fov_resolved`), so the on-screen test uses
/// theirs, `fov`, whatever the configs state (#2213's review).
pub fn game_cfgs_fov_is_initial_commands(fov: impl Display) -> String {
    format!("Initial Commands state the FOV, so the on-screen test uses their {fov}")
}

/// The FOV clause when neither Initial Commands nor the configs state a FOV
/// the pipeline reads (0, a negative or a word), so the on-screen test uses
/// `fov` (#2057).
pub fn game_cfgs_fov_is_studios(fov: impl Display) -> String {
    format!("the configs state no FOV the pipeline can read, so the on-screen test uses {fov}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_cfgs_line_says_a_configs_r_decals_is_the_ring_sent_again_after_the_demo_loads() {
        let line = decal_flush_game_cfgs_set_values(
            "`r_decals 300` in `movie.cfg` line 2",
            game_cfgs_ring_is_the_configs("r_decals 300"),
            GAME_CFGS_FOV_IS_THE_CONFIGS,
        );
        assert!(
            line.contains("`r_decals 300` in `movie.cfg` line 2"),
            "{line}"
        );
        assert!(
            line.contains(
                "the config's `r_decals` is the decal ring: loading a demo sets `r_decals` to \
                 `mp_decals`, so Studio sends `r_decals 300` again after the demo loads"
            ),
            "says why the config's value is the ring (#2057): {line}"
        );
        assert!(
            !line.contains("overrid"),
            "Studio sends the config's own value, overriding nothing of it: {line}"
        );
    }

    #[test]
    fn the_game_cfgs_line_ends_on_its_fov_clause_with_no_hedge() {
        // #2213's review: the FOV clause names Initial Commands' FOV itself,
        // so the line no longer hedges on them.
        let line = decal_flush_game_cfgs_set_values(
            "`mirv_fov 100` in `movie.cfg` line 1",
            game_cfgs_ring_is_studios(4096),
            game_cfgs_fov_is_initial_commands(110),
        );
        assert!(
            line.ends_with(
                "For this capture, the configs state no `r_decals` the pipeline can read, so the \
                 decal flush is sized to a ring of 4096; Initial Commands state the FOV, so the \
                 on-screen test uses their 110."
            ),
            "{line}"
        );
        assert!(!line.contains("unless"), "{line}");
    }
}
