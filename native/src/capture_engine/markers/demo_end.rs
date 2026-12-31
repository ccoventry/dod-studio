//! The game's word that the demo it played stopped, for a patched batch's
//! stall check (`stall.rs`): nothing starts the next demo then, so a clip
//! that was recording isn't waited out.
//!
//! The hook sends `DEMO_DAMAGED`, `DEMO_ENTITY_LIMIT` or `DEMO_FORCED_HLTV` as
//! the engine gives up on a demo (`goldsrc-hooks`' `demo_damage.rs`). The
//! engine's own console line (`obs::log_tail::engine_end_marker`) says so for any end, and also
//! covers a game with no hook DLL. A `disconnect` prints neither.

use crate::messages::batch_problems;
use crate::obs::log_tail::is_engine_end;

/// Why a demo stopped, as far as the game said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::capture_engine) enum DemoEnd {
    Damaged,
    EntityLimit,
    /// A POV demo played as HLTV (`dem_forcehltv 1`, #2297): not called damaged.
    /// Only `viewdemo` does that, and a patched batch plays with `playdemo`, so
    /// this end is of a demo someone started by hand while the batch ran.
    ForcedHltv,
    /// The engine's console line, for an end the hook has no word for.
    Engine(String),
}

/// The end `label` tells of, if it does.
pub(in crate::capture_engine) fn parse(label: &str) -> Option<DemoEnd> {
    match label.split('\t').next().unwrap_or_default().trim() {
        "DEMO_DAMAGED" => Some(DemoEnd::Damaged),
        "DEMO_ENTITY_LIMIT" => Some(DemoEnd::EntityLimit),
        "DEMO_FORCED_HLTV" => Some(DemoEnd::ForcedHltv),
        _ if is_engine_end(label) => Some(DemoEnd::Engine(label.to_string())),
        _ => None,
    }
}

impl DemoEnd {
    /// Whether this says more than `known`. The console log and the hook's
    /// pipe both tell of one end, in either order, and the hook's word names
    /// the cause.
    pub(in crate::capture_engine) fn adds_to(&self, known: Option<&DemoEnd>) -> bool {
        match known {
            None => true,
            Some(DemoEnd::Engine(_)) => !matches!(self, DemoEnd::Engine(_)),
            Some(_) => false,
        }
    }

    /// The reason a batch it stopped fails with.
    pub(in crate::capture_engine) fn reason(&self) -> String {
        match self {
            DemoEnd::Damaged => batch_problems::DEMO_DAMAGED_REASON.to_string(),
            DemoEnd::EntityLimit => batch_problems::DEMO_ENTITY_LIMIT_REASON.to_string(),
            DemoEnd::ForcedHltv => batch_problems::DEMO_FORCED_HLTV_REASON.to_string(),
            DemoEnd::Engine(line) => batch_problems::demo_stopped_reason(line),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hooks_events_and_the_engines_own_lines_tell_of_an_end() {
        assert_eq!(
            parse("DEMO_DAMAGED\t61.50\tmessage_too_big\tdemos/a.dem"),
            Some(DemoEnd::Damaged)
        );
        assert_eq!(
            parse("DEMO_ENTITY_LIMIT\t12.00\tentity_limit"),
            Some(DemoEnd::EntityLimit)
        );
        assert_eq!(
            parse("DEMO_FORCED_HLTV\t336.53\tillegible_message\tC:\\x y\\a.dem"),
            Some(DemoEnd::ForcedHltv)
        );
        assert_eq!(
            parse("Host_EndGame: Bad demo length."),
            Some(DemoEnd::Engine("Host_EndGame: Bad demo length.".into()))
        );
        for other in ["START_RECORD - Tick 900", "KILLFEED_LAYOUT\teven", ""] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn the_hooks_word_stands_over_the_engines_line() {
        let line = DemoEnd::Engine("Host_EndGame: Bad demo length.".into());
        assert!(line.adds_to(None));
        assert!(DemoEnd::Damaged.adds_to(Some(&line)));
        assert!(!line.adds_to(Some(&DemoEnd::Damaged)));
        assert!(!line.adds_to(Some(&line)));
    }
}
