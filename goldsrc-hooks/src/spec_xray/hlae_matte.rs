//! Whether the view being drawn is the entity stream of HLAE's key matte
//! (#1759). The key matte (`mirv_matte_method 1`) hides the world there, so
//! what shows through a see-through silhouette is the matte's black, not the
//! wall, and it comes out dark. Drawn solid it keeps its own colours.
//!
//! The alpha matte (`2`) needs nothing here: HLAE turns the silhouette white
//! itself (`gl.rs`).
//!
//! ## Telling the entity view
//!
//! HLAE has no cvar for it. While it records split streams it draws each
//! frame several times: the engine's own view is the world stream, then at the
//! buffer swap HLAE calls the engine's `R_RenderView` again for the entity
//! stream (`Filming::recordBuffers`, read in HLAE 2.194.0). Only the engine's
//! own view goes through `V_CalcRefdef`, so counting the views since then tells
//! which one this is. Outside a recording there is only ever the first, so the
//! preview stays see-through.
//!
//! The world stream isn't always without players: with a
//! `mirv_matte_entities` list it has those not on the list, over real walls,
//! where they stay see-through.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::engine::{ClEngineFuncsPartial, CvarSPartial};

/// The views drawn since the engine last set one up, this one included.
static VIEWS: AtomicU32 = AtomicU32::new(NEVER_SET_UP);
/// [`VIEWS`] until `V_CalcRefdef`'s hook first ran: without it nothing would
/// ever start the count again.
const NEVER_SET_UP: u32 = u32::MAX;

/// HLAE's settings, `None` without HLAE.
static CVARS: OnceLock<Option<Cvars>> = OnceLock::new();

struct Cvars {
    split_streams: *const CvarSPartial,
    matte_method: *const CvarSPartial,
    separate_hud: *const CvarSPartial,
}

// Safety: the engine keeps a registered cvar_t for good, and only its own
// thread reads through these.
unsafe impl Send for Cvars {}
unsafe impl Sync for Cvars {}

impl Cvars {
    /// The cvars, or `None` when one is missing.
    ///
    /// Safety: on the engine's thread.
    unsafe fn look_up(engfuncs: &ClEngineFuncsPartial) -> Option<Self> {
        let find = |name: &std::ffi::CStr| {
            // Safety: the engine's own lookup; null when there is no such cvar.
            let cvar = unsafe { (engfuncs.pfn_get_cvar_pointer)(name.as_ptr()) };
            (!cvar.is_null()).then_some(cvar.cast_const())
        };
        Some(Self {
            split_streams: find(c"mirv_movie_splitstreams")?,
            matte_method: find(c"mirv_matte_method")?,
            separate_hud: find(c"mirv_movie_separate_hud")?,
        })
    }

    fn settings(&self) -> Settings {
        // Safety: registered cvars, read on the engine's thread.
        unsafe {
            Settings {
                split_streams: (*self.split_streams).value,
                matte_method: (*self.matte_method).value,
                separate_hud: (*self.separate_hud).value,
            }
        }
    }
}

/// HLAE's settings as they are now.
#[derive(Clone, Copy)]
struct Settings {
    split_streams: f32,
    matte_method: f32,
    separate_hud: f32,
}

impl Settings {
    /// Whether a recording has an entity stream with the key matte, as HLAE
    /// reads its cvars (`Filming::Start`): splits `2` and `3` have the stream,
    /// and every method but `2` is the key matte.
    fn key_matte_entity_stream(self) -> bool {
        matches!(self.split_streams as i32, 2 | 3) && self.matte_method != 2.0
    }

    /// Whether the `view`th view of a frame (from 1) is the entity stream's:
    /// every second one (a stereo recording draws the pair twice), after one
    /// more for a separate HUD.
    fn is_entity_view(self, view: u32) -> bool {
        let hud_views = u32::from(self.separate_hud != 0.0);
        view > hud_views && (view - hud_views).is_multiple_of(2)
    }
}

/// Called as the engine sets up a view (`V_CalcRefdef`).
pub(super) fn view_set_up() {
    VIEWS.store(0, Ordering::Relaxed);
}

/// Called once in each view, before the held-back players are drawn. A player
/// drawn in place before it (x-ray gave up holding them back) counts as in the
/// view before: see-through in the entity stream, as without this.
pub(super) fn view_drawn() {
    let views = VIEWS.load(Ordering::Relaxed);
    if views != NEVER_SET_UP {
        VIEWS.store(views + 1, Ordering::Relaxed);
    }
}

/// Whether the view being drawn is the entity stream of HLAE's key matte.
///
/// The cvars are looked up once: HLAE registers its own as the client starts,
/// long before a demo draws a player.
pub(super) fn in_key_matte_entity_view(engfuncs: &ClEngineFuncsPartial) -> bool {
    // Safety: called from a player's draw, on the engine's thread.
    let cvars = CVARS.get_or_init(|| unsafe { Cvars::look_up(engfuncs) });
    let view = VIEWS.load(Ordering::Relaxed);
    view != NEVER_SET_UP
        && cvars.as_ref().is_some_and(|cvars| {
            let now = cvars.settings();
            now.key_matte_entity_stream() && now.is_entity_view(view)
        })
}

/// For `ds_debug_status`: how silhouettes are laid over the picture.
pub(super) fn status() -> &'static str {
    let settings = CVARS.get().and_then(Option::as_ref).map(Cvars::settings);
    status_words(settings.is_some_and(Settings::key_matte_entity_stream))
}

fn status_words(key_matte: bool) -> &'static str {
    if key_matte {
        "see-through, solid in the entity stream of HLAE's key matte"
    } else {
        "see-through"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(split_streams: f32, matte_method: f32, separate_hud: f32) -> Settings {
        Settings {
            split_streams,
            matte_method,
            separate_hud,
        }
    }

    #[test]
    fn only_a_split_with_an_entity_stream_and_the_key_matte_counts() {
        let counts = |split, method| settings(split, method, 0.0).key_matte_entity_stream();
        assert!(!counts(0.0, 1.0), "HLAE's defaults: one stream");
        assert!(!counts(1.0, 1.0), "the world alone");
        assert!(counts(2.0, 1.0));
        assert!(counts(3.0, 1.0));
        assert!(!counts(4.0, 1.0), "HLAE makes no stream for it");
        assert!(counts(3.0, 0.0), "HLAE takes the key matte for it");
        assert!(!counts(3.0, 2.0), "the alpha matte");
    }

    #[test]
    fn the_entity_view_is_the_second_of_each_pair_after_the_huds() {
        let entity_views = |separate_hud| -> Vec<u32> {
            let now = settings(3.0, 1.0, separate_hud);
            (0..=5).filter(|&view| now.is_entity_view(view)).collect()
        };
        assert_eq!(entity_views(0.0), [2, 4], "world, entity, and in stereo");
        assert_eq!(entity_views(1.0), [3, 5], "the HUD, world, entity");
    }

    #[test]
    fn the_views_count_from_the_engines_own_and_only_once_one_was_set_up() {
        view_drawn();
        assert_eq!(VIEWS.load(Ordering::Relaxed), NEVER_SET_UP);
        for _ in 0..2 {
            view_set_up();
            view_drawn();
            assert_eq!(VIEWS.load(Ordering::Relaxed), 1, "the engine's own");
            view_drawn();
            assert_eq!(VIEWS.load(Ordering::Relaxed), 2, "HLAE's");
        }
        VIEWS.store(NEVER_SET_UP, Ordering::Relaxed);
    }

    #[test]
    fn the_status_says_when_silhouettes_are_solid() {
        assert!(status_words(true).contains("solid"));
        assert!(!status_words(false).contains("solid"));
    }
}
