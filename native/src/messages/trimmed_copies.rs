//! Errors and activity-log lines of the trimmed copy cache
//! (`patch/trimmed_copies.rs`).

use crate::patch::entity_trim::{Tier, Trimmed};
use crate::patch::trimmed_copies::Engine;
use crate::utils::plural::{counted, plural};
use std::fmt::Display;
use std::path::Path;
use std::time::Duration;

/// The trimmed copy could not be saved.
pub fn could_not_be_saved(path: impl Display, err: impl Display) -> String {
    format!("it could not be saved to {path}: {err}")
}

/// Why a demo with nothing in it isn't taken as one under the limit.
pub const NO_FRAMES: &str = "it has no frames in it";

/// Why a demo that isn't the file that was checked any more isn't played.
pub const CHANGED_WHILE_CHECKED: &str = "it changed while it was being checked";

/// Why a demo another program may be writing isn't played. Not "is writing":
/// one that only holds it open looks the same.
pub const BEING_WRITTEN: &str = "another program has it open and may be writing to it";

/// A damaged demo the game plays up to its damage. `read_up_to`: "read up to
/// 2:05".
pub fn damaged_demo_plays(
    demo: impl Display,
    read_up_to: impl Display,
    count: u32,
    limit: u32,
) -> String {
    format!(
        "⚠️ **Damaged demo** — `{demo}` is damaged partway ({read_up_to}). The part that can be read has up to {count} entities in one snapshot, \
         within the engine's {limit}, so it plays as it is; what comes after the damage wasn't counted."
    )
}

/// A demo cut off before its end that a batch was started with anyway
/// (#1983), in the words Studio uses for one everywhere: `cut_at` is where, on
/// the playback clock.
pub fn cut_off_demo_plays_to_cut(demo: impl Display, cut_at: impl Display) -> String {
    format!(
        "⚠️ **Damaged demo** — `{demo}`: cut off at {cut_at}. It plays up to there. \
         Repair it if it won't open from the game's console. \
         A clip past the cut has nothing to capture."
    )
}

/// A demo whose end is zeros (a copy that stopped at full size, #2059) plays
/// from a copy without them.
pub fn zeros_left_out(demo: impl Display, copy: impl Display) -> String {
    format!(
        "✂️ **Empty end left out** — `{demo}` stops partway and the rest of the file is empty, as an interrupted copy or download leaves it. \
         The game can take minutes to read that, so it plays `{copy}`, which ends where the recording does. The original is unchanged."
    )
}

/// Why a damaged demo over the limit can't play: the trim needs a whole demo.
pub fn damaged_over(peak: u32, repairable: bool) -> String {
    let way_out = if repairable {
        "Repair it (Damaged · Repair on its row in the Master Demo Queue) and it can be trimmed"
    } else {
        "Repair can't fix this damage"
    };
    format!(
        "it is damaged partway, with up to {peak} entities in one snapshot before the damage, and a damaged demo can't be trimmed. {way_out}"
    )
}

/// A copy was just made, `took` after it started.
pub fn made(
    demo: impl Display,
    engine: &Engine,
    t: &Trimmed,
    path: &Path,
    took: Duration,
) -> String {
    let sprites = t.count_of(Tier::Sprite);
    format!(
        "✂️ **Trimmed copy** — `{demo}` has up to {} entities in one snapshot, and the {} engine closes at more than {}. \
         The game plays a copy with {} left out of every snapshot (up to {} now): \
         {} invisible, {sprites} {} (fog and glows), {} far from where anyone played. \
         Saved as `{}` in {:.1} s; the original is unchanged.",
        t.peak_before,
        engine.name(),
        engine.limit,
        counted(t.dropped.len(), "static entity", "static entities"),
        t.peak_after,
        t.count_of(Tier::Invisible),
        plural(sprites, "sprite", "sprites"),
        counted(t.count_of(Tier::Decoration), "decoration", "decorations"),
        path.display(),
        took.as_secs_f64()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::entity_trim::Dropped;

    #[test]
    fn a_damaged_demos_lines_say_what_was_counted_and_name_repair_only_when_it_helps() {
        let plays = damaged_demo_plays("a.dem", "read up to 2:05", 94, 256);
        assert!(plays.contains("`a.dem` is damaged partway (read up to 2:05)"));
        assert!(plays.contains("The part that can be read has up to 94 entities"));
        assert!(plays.contains("what comes after the damage wasn't counted"));
        assert!(damaged_over(300, true).contains("Damaged · Repair"));
        assert!(damaged_over(300, false).ends_with("Repair can't fix this damage"));
    }

    #[test]
    fn a_cut_off_demos_line_says_it_plays_up_to_the_cut() {
        assert_eq!(
            cut_off_demo_plays_to_cut("a.dem", "6:50"),
            "⚠️ **Damaged demo** — `a.dem`: cut off at 6:50. It plays up to there. \
             Repair it if it won't open from the game's console. \
             A clip past the cut has nothing to capture."
        );
    }

    #[test]
    fn the_made_line_keeps_its_wording() {
        let dropped = |index, tier| Dropped {
            index,
            tier,
            model: "*1".to_string(),
            distance_units: 0.0,
        };
        let trimmed = Trimmed {
            bytes: Vec::new(),
            peak_before: 300,
            peak_after: 250,
            dropped: vec![
                dropped(1, Tier::Invisible),
                dropped(2, Tier::Sprite),
                dropped(3, Tier::Sprite),
                dropped(4, Tier::Decoration),
            ],
        };
        let engine = Engine {
            limit: 256,
            maps_dir: None,
        };
        assert_eq!(
            made(
                "a.dem",
                &engine,
                &trimmed,
                Path::new("a_trimmed.dem"),
                Duration::from_millis(1540)
            ),
            format!(
                "✂️ **Trimmed copy** — `a.dem` has up to 300 entities in one snapshot, and the {} engine closes at more than 256. The game plays a copy with 4 static entities left out of every snapshot (up to 250 now): 1 invisible, 2 sprites (fog and glows), 1 decoration far from where anyone played. Saved as `a_trimmed.dem` in 1.5 s; the original is unchanged.",
                engine.name()
            )
        );
        let one = Trimmed {
            dropped: vec![dropped(2, Tier::Sprite)],
            ..trimmed
        };
        let took = Duration::from_secs(1);
        let line = made("a.dem", &engine, &one, Path::new("b.dem"), took);
        for part in [
            " 1 static entity left out",
            " 0 invisible, 1 sprite (fog and glows), 0 decorations far",
        ] {
            assert!(line.contains(part), "{line}");
        }
    }
}
