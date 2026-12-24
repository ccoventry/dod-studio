//! Fixes the first demo of a session rendering with its lighting far too dark
//! (issue #365, "The First-Load Black Map Bug" in `docs/goldsrc_dod_quirks.md`),
//! which is why a capture batch launched without this DLL plays a primer demo
//! first; with it, a patched batch has no primer (#365).
//!
//! ## The bug
//!
//! A map's lightmaps are built once, at map load, by `GL_BuildLightmaps`
//! (`hw.dll` +0x49bc0), and `R_BuildLightMap` (+0x47390) passes every luxel
//! through `lightgammatable` (+0x24ebc80). That table is made by
//! `BuildGammaTable` (+0xc1770) from the `brightness` and `lightgamma` cvars.
//!
//! - `V_Init` builds it once at startup, while those cvars still hold their
//!   defaults (brightness 0, lightgamma 2.5).
//! - `config.cfg` and `movie.cfg` change the cvars later. The table only
//!   follows in `V_CheckGamma` (+0xc19b0), which runs at the start of every
//!   `SCR_UpdateScreen`, and the stock engine never rebuilds lightmaps when
//!   it does: the call it makes for that (`D_FlushCaches`, +0x4703e) is an
//!   empty `ret`.
//!   `lightmap_rebuild` (#662) points that call at `GL_BuildLightmaps`
//!   while a map is loaded; this detour is still what makes a map load
//!   build from the current table in the first place.
//! - A demo named on the command line loads its map before the first screen
//!   update. So the first map's lightmaps come from the default-cvar table:
//!   with the movie install's brightness 10 (clamped to 2 in multiplayer) and
//!   lightgamma 1.81, far too dark. The first rendered frame corrects the
//!   table, too late for that map; every later map is built right, which is
//!   why the primer demo works.
//!
//! ## The fix
//!
//! A detour on `GL_BuildLightmaps`' entry calls `V_CheckGamma` first, through
//! [`before_build`], while [`NAME`] is on. It is the engine's own check, cdecl
//! with no arguments, and does nothing unless a cvar changed since it last
//! ran, so every map load builds its lightmaps from the cvars as they are. That covers every path to `GL_BuildLightmaps`: a map
//! load (`R_NewMap`), and the `sv_cheats` clamp's rebuild when it forces
//! `lightgamma` up to 1.8, which has the same stale-table problem.
//!
//! Textures are uploaded before the lightmaps, through `texgammatable`, and a
//! first map would still get those at the default `texgamma` (2.0). Nothing
//! here changes that; the movie install doesn't set `texgamma`.
//!
//! Pre-Anniversary `hw.dll` only (1,641,376 bytes), and the 2017 build's
//! (build 7561, 1,622,704 bytes: the same code a little lower, `V_CheckGamma`
//! at +0xbf790 without the 2020 build's cvar clamp, `GL_BuildLightmaps`
//! +0x48a50); elsewhere the signatures don't match and it logs "not
//! installed".
//!
//! Its own switch, [`NAME`], on by default (#1933): the dark first map is a
//! fault, not a look anyone picks. The fix only builds that map from the
//! gamma the player's own config sets, as the engine builds every later map,
//! so it is a function fix under docs/hook_setting_rules.md's "Stock look by default", not one
//! of the opt-in changes to a demo's picture (#1822). The detour
//! is in either way and reads the cvar at each map load, so the cvar must be
//! on before the map loads to reach it (the Settings tab saves it for the
//! next start); a change mid-demo shows from the next map load. At `0`
//! `lightmap_rebuild`'s relight leaves the first gamma check after a build
//! alone too ([`first_check_left_stock`]), so `0` gives the stock first map.
//! `GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0` installs nothing for the session, whatever
//! the cvar says.
//! `tools/verify_lightmap_gamma_offsets.py` checks every fact above against
//! the binary.
//!
//! ## Why the 25th Anniversary build needs no port (#370)
//!
//! The Anniversary `hw.dll` (3,598,176 bytes) has the same setup -- `V_Init`
//! (+0x231770) builds the table once with the constant 2.5, `V_CheckGamma`
//! (+0x231470, and a copy inlined into the palette pass, `V_UpdatePalette`, at
//! +0x232360) runs from the screen update (+0x24d550) and compares the cvars
//! with the values it saw last time -- but its flush is no longer empty: it is a
//! `jmp` thunk (`D_FlushCaches`, +0x245a70) to `GL_BuildLightmaps` itself
//! (+0x246f80, the function the map load calls at +0x2465e7, with
//! `R_BuildLightMap` at +0x247b50 reading `lightgammatable` +0xf6d560). So on
//! that build a gamma change rebuilds every lightmap, and the first screen
//! update puts the first map right before its first frame draws; the texture
//! loader (+0x23c0d0) calls `V_CheckGamma` too, which covers `texgamma` as well.
//! There is nothing to detour. `tools/verify_lightmap_gamma_offsets.py
//! --anniversary` derives all of this from the binary and proves the signatures
//! above match nothing in it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::detour;
use crate::names::console_name;
use crate::plural::{counted, plural};
use crate::scan;
use crate::setting::Setting;

/// The switch: 1 refreshes the gamma tables before a map's lightmaps are
/// built.
pub const NAME: &str = console_name!("map_fix_dark_first_load");

/// The cvar, or its default (on) when it could not be registered. On by
/// default: it fixes a fault rather than changing the look (#1933).
pub static SETTING: Setting = Setting::new(NAME, true);

/// `GL_BuildLightmaps`' entry: the prologue the stub reproduces, then the
/// `memset` of the lightmap allocation blocks (0x8000 bytes). Unique.
/// `lightmap_rebuild` finds the function with it too, before the detour.
pub(crate) const BUILD_PATTERN: &str = "55 8B EC 51 53 56 57 68 00 80 00 00 6A 00 68 ?? ?? ?? ?? \
                             E8 ?? ?? ?? ?? A1 ?? ?? ?? ?? 83 C4 0C BF 01 00 00 00 85 C0 89 3D";

/// `push ebp; mov ebp, esp; push ecx; push ebx`: the five bytes the jump
/// overwrites. Not relative, and none reads the flags.
const STOLEN: [u8; 5] = [0x55, 0x8b, 0xec, 0x51, 0x53];

/// One build's `V_CheckGamma`: a signature unique in its `hw.dll`, and where
/// the function starts in it.
struct Check {
    name: &'static str,
    pattern: &'static str,
    entry: usize,
}

/// Pre-Anniversary: its call to the cvar clamp (`FilterLightParams`), then
/// the first two of its four "changed since last time?" compares (gamma,
/// lightgamma). The 2017 build has no clamp, so its function starts with
/// the first compare, found after the padding before it: that `nop` keeps
/// the signature off the same compares inside the 2020 function.
const CHECKS: [Check; 2] = [
    Check {
        name: "pre-Anniversary",
        pattern: "E8 ?? ?? ?? ?? D9 05 ?? ?? ?? ?? D8 1D ?? ?? ?? ?? DF E0 F6 C4 44 7A ?? \
                  D9 05 ?? ?? ?? ?? D8 1D ?? ?? ?? ?? DF E0 F6 C4 44 7A ?? D9 05",
        entry: 0,
    },
    Check {
        name: "pre-Anniversary 2017 (7561)",
        pattern: "90 D9 05 ?? ?? ?? ?? D8 1D ?? ?? ?? ?? DF E0 F6 C4 44 7A ?? \
                  D9 05 ?? ?? ?? ?? D8 1D ?? ?? ?? ?? DF E0 F6 C4 44 7A ?? D9 05",
        entry: 1,
    },
];

/// Whether to install at all -- `GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0` turns it off
/// for the session, whatever [`SETTING`] says.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// `V_CheckGamma`'s address, which [`before_build`] calls.
static CHECK_GAMMA: AtomicUsize = AtomicUsize::new(0);
/// [`before_build`]'s address, which the stub calls through.
static BEFORE_BUILD: AtomicUsize = AtomicUsize::new(0);
/// Where the stub jumps back to: the instruction after the stolen bytes.
static RESUME: AtomicUsize = AtomicUsize::new(0);
/// Lightmap builds that found the tables stale and refreshed them first.
static REFRESHED: AtomicU32 = AtomicU32::new(0);
/// The last count written to the log.
static LOGGED: AtomicU32 = AtomicU32::new(0);

static INSTALLED: AtomicBool = AtomicBool::new(false);
/// See [`detour::Detour`] on why this is never undone.
static DETOUR: Mutex<Option<detour::Detour>> = Mutex::new(None);

/// The stub, hand-assembled. At entry nothing is in a register a cdecl
/// callee must keep, so [`before_build`] may clobber eax/ecx/edx freely.
///
/// ```asm
///         call dword ptr [BEFORE_BUILD]
///         push ebp; mov ebp, esp; push ecx; push ebx
///         jmp  dword ptr [RESUME]
/// ```
fn stub(before_build: usize, resume: usize) -> Vec<u8> {
    let mut code = vec![0xff, 0x15]; // call dword ptr [abs32]
    code.extend_from_slice(&(before_build as u32).to_le_bytes());
    code.extend_from_slice(&STOLEN);
    code.extend_from_slice(&[0xff, 0x25]); // jmp dword ptr [abs32]
    code.extend_from_slice(&(resume as u32).to_le_bytes());
    code
}

type CheckGammaFn = unsafe extern "C" fn() -> i32;

/// Runs at `GL_BuildLightmaps`' entry, on the engine's thread: while [`NAME`]
/// is on, has the engine's own `V_CheckGamma` bring the gamma tables up to
/// date first, and counts the builds that found them stale. Either way,
/// notes that lightmaps were built and no screen has been drawn since
/// ([`first_check_left_stock`]).
unsafe extern "C" fn before_build() {
    let check = CHECK_GAMMA.load(Ordering::Acquire);
    // Safety: `V_CheckGamma`, found by its unique signature; cdecl with no
    // arguments, returning 1 when it rebuilt the tables.
    if SETTING.on()
        && check != 0
        && unsafe { std::mem::transmute::<usize, CheckGammaFn>(check)() } != 0
    {
        REFRESHED.fetch_add(1, Ordering::Relaxed);
    }
    BUILT_UNDRAWN.store(true, Ordering::Relaxed);
}

/// Lightmaps were built and no screen has been drawn since: the next
/// `V_CheckGamma` is the first the map's lighting meets. A change it finds
/// is the stale-table fault this fixes (the cvars changed before the build,
/// or before its first frame), not a gamma change the player made in the
/// map. Engine thread.
static BUILT_UNDRAWN: AtomicBool = AtomicBool::new(false);

/// A screen was drawn (`HUD_Redraw`, inside the screen update, after its
/// `V_CheckGamma`): the map has met its first gamma check. Engine thread,
/// every frame: one atomic store.
pub fn screen_drawn() {
    BUILT_UNDRAWN.store(false, Ordering::Relaxed);
}

/// Whether `lightmap_rebuild`'s relight must leave the gamma check it runs
/// from as the stock engine does: with [`NAME`] off, the first check after a
/// build is the dark-first-load fault itself, and `ds_map_fix_dark_first_load
/// 0` keeps it (#2043 review: the relight otherwise fixed it anyway). A
/// later change in the map is the player's, and relights.
pub(crate) fn first_check_left_stock() -> bool {
    leaves_stock(SETTING.on(), BUILT_UNDRAWN.load(Ordering::Relaxed))
}

/// [`first_check_left_stock`]'s rule.
fn leaves_stock(fix_on: bool, built_undrawn: bool) -> bool {
    !fix_on && built_undrawn
}

/// Patches `GL_BuildLightmaps` in the loaded `hw.dll`. A second call does
/// nothing.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "lightmap_gamma: off (GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0) -- the first demo of a session can be too dark (#365)",
            )
        };
        return;
    }
    if INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let result = crate::engine::engine_module_base()
        .ok_or_else(|| "hw.dll is not loaded yet".to_string())
        .and_then(install_at);
    match result {
        Ok((detour, build, check)) => {
            if let Ok(mut slot) = DETOUR.lock() {
                *slot = Some(detour);
            }
            INSTALLED.store(true, Ordering::Release);
            unsafe {
                crate::debug::report(&format!(
                    "lightmap_gamma: GL_BuildLightmaps (+{build:#x}) refreshes the gamma tables (V_CheckGamma +{check:#x}) first (#365)"
                ))
            };
        }
        Err(why) => unsafe {
            crate::debug::report(&format!("lightmap_gamma: not installed -- {why}"))
        },
    }
}

fn install_at(base: usize) -> Result<(detour::Detour, usize, usize), String> {
    // Safety: `base` is a module handle the loader gave us.
    let build = unsafe { scan::find_unique(base, BUILD_PATTERN) }
        .map_err(|e| format!("GL_BuildLightmaps: {e}"))?;
    let check = find_check(base)?;
    // Safety: the match is inside the code section and longer than STOLEN.
    let present = unsafe { std::slice::from_raw_parts(build as *const u8, STOLEN.len()) };
    if present != STOLEN {
        return Err(format!(
            "expected {STOLEN:02x?} at +{:#x}, found {present:02x?}",
            build - base
        ));
    }
    CHECK_GAMMA.store(check, Ordering::Release);
    BEFORE_BUILD.store(
        before_build as unsafe extern "C" fn() as usize,
        Ordering::Release,
    );
    RESUME.store(build + STOLEN.len(), Ordering::Release);
    let code = stub(BEFORE_BUILD.as_ptr() as usize, RESUME.as_ptr() as usize);
    // Safety: the span was checked byte for byte above, and nothing branches
    // into it -- checked by tools/verify_lightmap_gamma_offsets.py.
    let detour = unsafe { detour::install(build, STOLEN.len(), &code) }?;
    Ok((detour, build - base, check - base))
}

/// `V_CheckGamma`'s address, by the first of [`CHECKS`] that matches.
fn find_check(base: usize) -> Result<usize, String> {
    let mut misses = Vec::new();
    for check in &CHECKS {
        // Safety: `base` is a module handle the loader gave us.
        match unsafe { scan::find_unique(base, check.pattern) } {
            Ok(found) => return Ok(found + check.entry),
            Err(e) => misses.push(format!("{}: {e}", check.name)),
        }
    }
    Err(format!("V_CheckGamma: {}", misses.join("; ")))
}

/// Logs when a lightmap build found the tables stale, the first time and
/// then every tenfold. Runs every frame from `commands::poll`.
pub fn poll() {
    let now = REFRESHED.load(Ordering::Relaxed);
    let logged = LOGGED.load(Ordering::Relaxed);
    if now == logged || !crate::tempent_fix::worth_logging(logged, now) {
        return;
    }
    LOGGED.store(now, Ordering::Relaxed);
    unsafe {
        crate::debug::report(&format!(
            "lightmap_gamma: the gamma tables were out of date at a map load ({} so far) -- refreshed before building its lightmaps (#365)",
            counted(now, "time", "times")
        ))
    };
}

/// The `ds_debug_status` line, or `None` when it was never installed.
pub fn status_line() -> Option<String> {
    INSTALLED.load(Ordering::Relaxed).then(|| {
        format!(
            "first-load lighting fix ({NAME}): {}, refreshed stale gamma tables before {} lightmap {}",
            if SETTING.on() { "on" } else { "off" },
            REFRESHED.load(Ordering::Relaxed),
            plural(REFRESHED.load(Ordering::Relaxed), "build", "builds")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_assembles_to_what_the_comment_claims() {
        #[rustfmt::skip]
        assert_eq!(
            stub(0x1111_1111, 0x3333_3333),
            vec![
                0xff, 0x15, 0x11, 0x11, 0x11, 0x11,       //  0 call dword [BEFORE_BUILD]
                0x55, 0x8b, 0xec, 0x51, 0x53,             //  6 the stolen bytes
                0xff, 0x25, 0x33, 0x33, 0x33, 0x33,       // 11 jmp dword [RESUME]
            ]
        );
    }

    /// At `0` only the first gamma check after a build is left stock: one
    /// before a screen is drawn. Once one is drawn, or with the fix on, the
    /// relight acts (#2043 review).
    #[test]
    fn only_the_first_check_after_a_build_is_left_stock_and_only_at_0() {
        assert!(leaves_stock(false, true));
        assert!(!leaves_stock(false, false));
        assert!(!leaves_stock(true, true));
        assert!(!leaves_stock(true, false));
        // A build marks it, a drawn screen clears it.
        BUILT_UNDRAWN.store(true, Ordering::Relaxed);
        screen_drawn();
        assert!(!BUILT_UNDRAWN.load(Ordering::Relaxed));
    }

    /// #1933: on by default, a fault fix rather than a look.
    #[test]
    fn on_by_default() {
        assert!(SETTING.fallback.load(Ordering::Relaxed));
    }

    #[test]
    fn the_build_pattern_starts_with_the_stolen_bytes() {
        let head: Vec<u8> = BUILD_PATTERN
            .split_whitespace()
            .take(STOLEN.len())
            .map(|t| u8::from_str_radix(t, 16).expect("no wildcards in the stolen bytes"))
            .collect();
        assert_eq!(head, STOLEN);
    }

    #[test]
    fn each_check_starts_at_the_first_compare_or_the_clamp_call() {
        for check in &CHECKS {
            assert!(
                scan::Pattern::parse(check.pattern).is_ok(),
                "{}",
                check.name
            );
            let tokens: Vec<&str> = check.pattern.split_whitespace().collect();
            // `call FilterLightParams`, or `fld dword ptr [gamma.value]`.
            let first = &tokens[check.entry..check.entry + 2];
            assert!(first[0] == "E8" || first == ["D9", "05"], "{}", check.name);
        }
    }
}
