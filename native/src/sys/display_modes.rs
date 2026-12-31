//! The picture sizes the primary screen lists, for the warning on a capture
//! size the game doesn't have (Studio's `game_size_check.js`). The game opens
//! a window at `-w`/`-h` only when it knows that size, and at 640x480 when it
//! doesn't, without a word (`docs/goldsrc_dod_quirks.md`). Which sizes it knows
//! is taken to be this list, plus the 640x480 it always has: a warning, never
//! a refusal, since no engine code was read for it. What the game really drew
//! is checked on the take (`hlcr::take_size`).

/// The size every game has, and falls back to.
pub const FALLBACK_SIZE: (u32, u32) = (640, 480);

/// The sizes the game can be asked for on this PC, smallest first, each once.
/// Empty when the screen lists none (no desktop, or not Windows): unknown.
pub fn game_sizes() -> Vec<(u32, u32)> {
    listed(screen_sizes())
}

/// `sizes` with the game's own size, sorted, each once; none stays none.
fn listed(mut sizes: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    if sizes.is_empty() {
        return sizes;
    }
    sizes.push(FALLBACK_SIZE);
    // The game lists nothing smaller.
    sizes.retain(|&(w, h)| w >= FALLBACK_SIZE.0 && h >= FALLBACK_SIZE.1);
    sizes.sort_unstable();
    sizes.dedup();
    sizes
}

#[cfg(not(windows))]
fn screen_sizes() -> Vec<(u32, u32)> {
    Vec::new()
}

/// The primary screen's modes, once per refresh rate and colour depth.
#[cfg(windows)]
fn screen_sizes() -> Vec<(u32, u32)> {
    /// `DEVMODEW` (`wingdi.h`), 220 bytes: only the fields read here are
    /// named, the rest is there for its size.
    #[repr(C)]
    struct DevMode {
        device_name: [u16; 32],
        spec_version: u16,
        driver_version: u16,
        size: u16,
        driver_extra: u16,
        fields: u32,
        position_and_print: [u32; 4],
        color_to_collate: [i16; 5],
        form_name: [u16; 32],
        log_pixels: u16,
        bits_per_pel: u32,
        width: u32,
        height: u32,
        rest: [u32; 10],
    }
    const _: () = assert!(size_of::<DevMode>() == 220);

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplaySettingsW(device: *const u16, mode: u32, out: *mut DevMode) -> i32;
    }

    let mut sizes = Vec::new();
    // SAFETY: DevMode is plain integers, for which all zeroes is a value.
    let mut mode: DevMode = unsafe { std::mem::zeroed() };
    mode.size = size_of::<DevMode>() as u16;
    // A driver lists a few hundred; the bound is for one that never ends.
    for index in 0..10_000 {
        // SAFETY: a null name is the primary screen, and `mode` is a DEVMODEW
        // whose size is filled in, written only for the length of the call.
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), index, &mut mode) } == 0 {
            break;
        }
        sizes.push((mode.width, mode.height));
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_own_size_is_in_and_each_size_is_there_once() {
        let sizes = vec![(1280, 720), (320, 240), (1280, 720), (800, 600)];
        assert_eq!(listed(sizes), [(640, 480), (800, 600), (1280, 720)]);
    }

    #[test]
    fn a_screen_that_lists_nothing_stays_unknown() {
        assert!(listed(Vec::new()).is_empty());
    }

    /// A PC with a desktop lists the size it runs at.
    #[cfg(windows)]
    #[test]
    fn the_size_the_screen_runs_at_is_listed() {
        let (sizes, now) = (game_sizes(), crate::sys::screen::primary_screen_size());
        // A runner with no desktop lists none, or has no size.
        if let (false, Some((w, h))) = (sizes.is_empty(), now) {
            assert!(sizes.contains(&(w as u32, h as u32)), "{w}x{h}: {sizes:?}");
        }
    }
}
