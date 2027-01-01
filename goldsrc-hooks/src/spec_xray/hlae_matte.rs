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
//! frame several times: the engine's own view is the world stream (or, with a
//! separate HUD, the one the HUD is taken from, and the world comes next), then
//! at the buffer swap HLAE calls the engine's `R_RenderView` again for the
//! entity stream (`Filming::recordBuffers`, read in HLAE 2.194.0). Only the
//! engine's own view goes through `V_CalcRefdef`, so counting the views since
//! then tells which one this is. Outside a recording there is only ever the
//! first, so the preview stays see-through.
//!
//! A view is counted where the held-back players are drawn (`defer.rs`), and
//! only those can be solid: a player drawn in place (a transparent render mode,
//! or x-ray gave up holding players back) is always see-through.
//!
//! The world stream isn't always without players: with a
//! `mirv_matte_entities` list it has those not on the list, over real walls,
//! where they stay see-through.

use std::ffi::CStr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::engine::{ClEngineFuncsPartial, CvarSPartial};

/// The views drawn since the engine last set one up, this one included.
static VIEWS: AtomicU32 = AtomicU32::new(NEVER_SET_UP);
/// [`VIEWS`] until `V_CalcRefdef`'s hook first ran: without it nothing would
/// ever start the count again.
const NEVER_SET_UP: u32 = u32::MAX;
/// Whether the held-back players of the view [`VIEWS`] counted last are being
/// drawn.
static DRAWING_HELD: AtomicBool = AtomicBool::new(false);

/// HLAE's settings, `None` without HLAE.
static CVARS: OnceLock<Option<Cvars>> = OnceLock::new();

struct Cvars {
    split_streams: *const CvarSPartial,
    matte_method: *const CvarSPartial,
    separate_hud: *const CvarSPartial,
}

// Safety: only the engine's thread reads through these, from a player's draw or
// a console command. Both run only while the client does, and the engine keeps
// its cvars until the client shuts down (#2358); it starts no other client in
// the same game (`restart_guard.rs`).
unsafe impl Send for Cvars {}
unsafe impl Sync for Cvars {}

impl Cvars {
    /// The cvars by `cvar`, the engine's lookup (null when there is no such
    /// one), or `None` when one is missing.
    fn look_up(cvar: impl Fn(&CStr) -> *mut CvarSPartial) -> Option<Self> {
        let find = |name| {
            let found = cvar(name);
            (!found.is_null()).then_some(found.cast_const())
        };
        Some(Self {
            split_streams: find(c"mirv_movie_splitstreams")?,
            matte_method: find(c"mirv_matte_method")?,
            separate_hud: find(c"mirv_movie_separate_hud")?,
        })
    }

    fn settings(&self) -> Settings {
        // Safety: registered cvars, read on the engine's thread while the
        // client runs (see `Send` above).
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

    /// Whether held-back players drawn in the `view`th view are solid.
    fn solid_in(self, view: u32) -> bool {
        view != NEVER_SET_UP && self.key_matte_entity_stream() && self.is_entity_view(view)
    }
}

/// Called as the engine sets up a view (`V_CalcRefdef`).
pub(super) fn view_set_up() {
    VIEWS.store(0, Ordering::Relaxed);
}

/// Counts a view and draws its held-back players with `draw`: called once in
/// each view.
pub(super) fn draw_held_in_view(draw: impl FnOnce()) {
    let views = VIEWS.load(Ordering::Relaxed);
    if views != NEVER_SET_UP {
        VIEWS.store(views + 1, Ordering::Relaxed);
    }
    DRAWING_HELD.store(true, Ordering::Relaxed);
    draw();
    DRAWING_HELD.store(false, Ordering::Relaxed);
}

/// Whether the player being drawn is drawn solid: held back, and in the entity
/// stream of HLAE's key matte.
///
/// The cvars are looked up once: HLAE registers its own as the client starts,
/// long before a demo draws a player.
pub(super) fn draws_solid(engfuncs: &ClEngineFuncsPartial) -> bool {
    let cvars = CVARS.get_or_init(|| {
        // Safety: the engine's own lookup, from a player's draw on its thread.
        Cvars::look_up(|name| unsafe { (engfuncs.pfn_get_cvar_pointer)(name.as_ptr()) })
    });
    solid_now(cvars.as_ref().map(Cvars::settings))
}

/// [`draws_solid`] with HLAE's `settings` (`None` without HLAE).
fn solid_now(settings: Option<Settings>) -> bool {
    DRAWING_HELD.load(Ordering::Relaxed)
        && settings.is_some_and(|now| now.solid_in(VIEWS.load(Ordering::Relaxed)))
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
        assert_eq!(entity_views(2.0), [3, 5], "the HUD without its alpha");
    }

    #[test]
    fn held_players_are_solid_in_hlaes_second_view_of_a_frame_and_nowhere_else() {
        let key = Some(settings(3.0, 1.0, 0.0));
        let held_in_next_view = |settings| {
            let mut solid = false;
            draw_held_in_view(|| solid = solid_now(settings));
            solid
        };
        assert!(
            (1..=3).all(|_| !held_in_next_view(key)),
            "no count before the engine set a view up"
        );
        for _ in 0..2 {
            view_set_up();
            assert!(!held_in_next_view(key), "the engine's own view");
            assert!(!solid_now(key), "drawn in place before the count");
            assert!(held_in_next_view(key), "HLAE's");
            assert!(!solid_now(key), "drawn in place after the held ones");
        }
        for (other, what) in [
            (Some(settings(3.0, 2.0, 0.0)), "the alpha matte"),
            (Some(settings(0.0, 1.0, 0.0)), "one stream"),
            (None, "no HLAE"),
        ] {
            view_set_up();
            assert!(!held_in_next_view(other), "{what}");
            assert!(!held_in_next_view(other), "{what}");
        }
        VIEWS.store(NEVER_SET_UP, Ordering::Relaxed);
    }

    #[test]
    fn each_setting_is_read_from_its_own_cvar() {
        // HLAE's names (`REGISTER_CVAR` in its filming.cpp, `mirv_` in front).
        let names = [
            c"mirv_movie_splitstreams",
            c"mirv_matte_method",
            c"mirv_movie_separate_hud",
        ];
        let mut cvars = [3.0, 1.0, 2.0].map(|value| {
            // Safety: plain data, all zero but the value.
            let mut cvar: CvarSPartial = unsafe { std::mem::zeroed() };
            cvar.value = value;
            cvar
        });
        let base = cvars.as_mut_ptr();
        let known = |count: usize| {
            move |name: &CStr| match names[..count].iter().position(|n| *n == name) {
                // Safety: inside `cvars`.
                Some(at) => unsafe { base.add(at) },
                None => std::ptr::null_mut(),
            }
        };
        let now = Cvars::look_up(known(3)).unwrap().settings();
        assert_eq!(
            (now.split_streams, now.matte_method, now.separate_hud),
            (3.0, 1.0, 2.0)
        );
        assert!(Cvars::look_up(known(2)).is_none(), "one missing");
        assert!(Cvars::look_up(known(0)).is_none(), "no HLAE");
    }

    #[test]
    fn the_status_says_when_silhouettes_are_solid() {
        assert!(status_words(true).contains("solid"));
        assert!(!status_words(false).contains("solid"));
    }
}
