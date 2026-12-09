//! The file the demo player holds: `IDemoPlayer::GetFileName` (#1400).
//!
//! A review that starts on the demo already in the player seeks in it rather
//! than loading it again, and the name it checks is the player's own, not
//! the hook's note of the last `viewdemo` (`demo_reload`): a `viewdemo` the
//! engine refused (two words, no quotes) or one the note never saw still
//! leaves the old demo playing.
//!
//! `GetFileName` is vftable slot [`SLOT_GET_FILE_NAME`] and returns
//! `this+`[`FIELD_FILE_NAME`], which only a successful `LoadGame` (slot 41)
//! writes. `tools/verify_demo_seek_offsets.py` checks both against the
//! pre-Anniversary and 25th Anniversary `DemoPlayer.dll`s; the 2017 build
//! (7561) was never checked for it, so there the name is unknown and a review
//! loads its demo as before.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the demo player is 32-bit only")
)]

/// `IDemoPlayer::GetFileName`, HL SDK order.
const SLOT_GET_FILE_NAME: usize = 39;
/// Where `GetFileName`'s string lives in the player (`lea eax, [ecx +
/// 0x278]`). Only the verify script reads it: the hook goes through the slot.
#[allow(dead_code, reason = "only the verify script reads it")]
const FIELD_FILE_NAME: usize = 0x278;
/// The `demo_seek::BUILDS` whose `GetFileName` the verify script checked.
const CHECKED_BUILDS: [&str; 2] = ["pre-Anniversary", "25th Anniversary"];

/// Whether `build` (a `demo_seek::BUILDS` name) was checked for the name.
fn checked(build: &str) -> bool {
    CHECKED_BUILDS.contains(&build)
}

/// The name the demo player's demo was loaded by, as `viewdemo` was given
/// it; `Err` says why there is none to trust.
pub(crate) fn name() -> Result<String, String> {
    #[cfg(target_arch = "x86")]
    {
        use std::ffi::{CStr, c_char, c_void};
        let (player, build) = crate::demo_seek::player_and_build()?;
        if !checked(build.name) {
            return Err(format!(
                "the {} demo player was never checked for its file name",
                build.name
            ));
        }
        type NameFn = unsafe extern "thiscall" fn(*mut c_void) -> *const c_char;
        // Safety: slot 39 of a build the verify script checked returns the
        // player's own buffer, a NUL-terminated name.
        let name = unsafe {
            let vftable = *(player as *const *const usize);
            let get: NameFn = std::mem::transmute_copy(&*vftable.add(SLOT_GET_FILE_NAME));
            let text = get(player);
            if text.is_null() {
                return Err("the demo player has no file name".into());
            }
            CStr::from_ptr(text).to_string_lossy().into_owned()
        };
        if name.trim().is_empty() {
            return Err("the demo player has no file name".into());
        }
        Ok(name)
    }
    #[cfg(not(target_arch = "x86"))]
    Err("no demo player in this build".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_builds_checked_for_the_name_trust_it() {
        assert!(checked("pre-Anniversary"));
        assert!(checked("25th Anniversary"));
        assert!(!checked("pre-Anniversary 2017 (7561)"));
        // Every name is a build demo_seek knows.
        for name in CHECKED_BUILDS {
            assert!(
                crate::demo_seek::BUILDS.iter().any(|b| b.name == name),
                "{name}"
            );
        }
    }
}
