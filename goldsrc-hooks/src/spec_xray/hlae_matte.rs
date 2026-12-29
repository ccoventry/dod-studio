//! Whether HLAE's settings are for key matte streams (#1759). Its key matte
//! (`mirv_matte_method 1`) hides the world in the entity stream, so what
//! shows through a see-through silhouette there is the matte's black, not the
//! wall, and it comes out dark. Drawn solid it keeps its own colours.
//!
//! The alpha matte (`2`) needs nothing here: HLAE turns the silhouette white
//! itself (`gl.rs`), and its world stream is the whole ordinary picture,
//! where silhouettes stay see-through.

use std::sync::OnceLock;

use crate::engine::{ClEngineFuncsPartial, CvarSPartial};

/// The two settings, `None` without HLAE.
static CVARS: OnceLock<Option<Cvars>> = OnceLock::new();

struct Cvars {
    split_streams: *const CvarSPartial,
    matte_method: *const CvarSPartial,
}

// Safety: the engine keeps a registered cvar_t for good, and only its own
// thread reads through these.
unsafe impl Send for Cvars {}
unsafe impl Sync for Cvars {}

/// Whether HLAE is set to split its recording with the key matte. Silhouettes
/// then only ever show in the entity stream: the world stream leaves players
/// out.
///
/// The cvars are looked up once: HLAE registers its own as the client starts,
/// long before a demo draws a player.
pub(super) fn key_matte_streams(engfuncs: &ClEngineFuncsPartial) -> bool {
    let cvars = CVARS.get_or_init(|| {
        // Safety: the engine's own lookup; null when there is no such cvar.
        let find = |name: &std::ffi::CStr| unsafe {
            (engfuncs.pfn_get_cvar_pointer)(name.as_ptr()).cast_const()
        };
        let cvars = Cvars {
            split_streams: find(c"mirv_movie_splitstreams"),
            matte_method: find(c"mirv_matte_method"),
        };
        (!cvars.split_streams.is_null() && !cvars.matte_method.is_null()).then_some(cvars)
    });
    cvars.as_ref().is_some_and(|cvars| {
        // Safety: registered cvars, read on the engine's thread.
        unsafe { is_key_matte((*cvars.split_streams).value, (*cvars.matte_method).value) }
    })
}

/// As HLAE reads its two cvars (`Filming::Start`): any split but `0` has
/// matte streams, and every method but `2` is the key matte.
fn is_key_matte(split_streams: f32, matte_method: f32) -> bool {
    split_streams as i32 != 0 && matte_method != 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_split_streams_with_the_key_matte_count() {
        assert!(!is_key_matte(0.0, 1.0), "HLAE's defaults: one stream");
        assert!(is_key_matte(2.0, 1.0));
        assert!(is_key_matte(3.0, 1.0));
        assert!(is_key_matte(3.0, 0.0), "HLAE takes the key matte for it");
        assert!(!is_key_matte(3.0, 2.0), "the alpha matte");
        assert!(!is_key_matte(0.0, 2.0));
    }
}
