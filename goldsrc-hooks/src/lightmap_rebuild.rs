//! A `brightness`, `gamma` or `lightgamma` change rebuilds the map's
//! lightmaps on the pre-Anniversary engine, as the 25th Anniversary engine
//! does by itself (#662).
//!
//! ## The gap
//!
//! `V_CheckGamma` (pre-Anniversary `hw.dll+0xc19b0`) runs at the start of every
//! screen update. When one of the gamma cvars changed it rebuilds the gamma
//! tables, then calls a "flush" (`D_FlushCaches`, +0x4703e) that is a lone
//! `ret`. So the table `R_BuildLightMap` reads per luxel follows the cvars, but
//! nothing rebuilds the lightmaps that were made from the old one: the world
//! keeps the lighting it loaded with until the next map, while player models,
//! which are lit every frame, follow the change at once. That mismatch is #662's
//! "models brighter than the world". `lightmap_gamma` (#365) only makes the map
//! load use the current table.
//!
//! The 25th Anniversary `hw.dll` points that flush at `GL_BuildLightmaps`
//! (`D_FlushCaches`, a `jmp` thunk +0x245a70 → +0x246f80), and its
//! `GL_BuildLightmaps` builds a surface's display list only while the surface
//! has none (`fa->polys`, +0x24, is null), so a rebuild redoes the lightmaps
//! alone.
//!
//! ## The fix: the same two changes, on pre-Anniversary
//!
//! 1. `V_CheckGamma`'s call to the flush goes to [`rebuild_lightmaps`]
//!    instead, which calls `GL_BuildLightmaps` while a map's world model is
//!    loaded. At the main menu there is nothing to rebuild (the next map load
//!    builds its lightmaps from the new table anyway), and a model left over
//!    from the previous map may be half-unloaded, which `GL_BuildLightmaps`
//!    would reload from disk through `CL_GetModelByIndex`.
//! 2. `GL_BuildLightmaps`' call to `BuildSurfaceDisplayList` (+0x497b0) goes
//!    to [`build_display_list_once`], which skips a surface that already has
//!    one. The stock function `Hunk_Alloc`s a new polygon and links it in
//!    front of the old one (`poly->next = fa->polys`) every time it runs, so
//!    without this each rebuild would grow the map's hunk use and every
//!    surface's polygon chain. A fresh map's surfaces come out of zeroed hunk
//!    memory, so the map load still builds every display list. This also
//!    fixes the engine's own rebuild when `sv_cheats 0` clamps `lightgamma`
//!    (+0x45626), which chained a second polygon onto every surface.
//!
//! Both are a `call rel32` retargeted through [`hw_call_site`], whose
//! signatures pin the stock `rel32`, so a build whose call goes anywhere else
//! doesn't match. The display-list guard goes in first, and the flush only
//! once the guard is in.
//!
//! With `lightmap_gamma`'s detour also in, a map load that finds the tables
//! stale rebuilds them from `GL_BuildLightmaps`' entry, and their flush then
//! builds the lightmaps once from inside that call before the outer build
//! does it again: one extra build, only at that load, and the guard keeps
//! the display lists single.
//!
//! With `ds_map_fix_dark_first_load` at `0`, the first gamma check after a
//! map's lightmaps were built (before a screen is drawn) is left as the
//! stock engine leaves it: that check is the dark-first-load fault itself,
//! and relighting there would fix it behind that switch's back (#2043
//! review: a demo named at launch came out lit, mean luma 85.0, where stock
//! gives 95.7). A later change relights. `lightmap_gamma` notes the build
//! from its detour and `HUD_Redraw` the drawn screen, so with
//! `GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0` nothing is noted and the relight acts on
//! the first check too.
//!
//! Textures are not rebuilt: a `texgamma` change still needs a map reload, on
//! both builds.
//!
//! Its own switch, [`NAME`], on by default: a gamma change that leaves the
//! map lit at the old gamma until the next map is a fault nobody would
//! choose, and the Anniversary engine already relights (#2042, CLAUDE.md
//! "Stock look by default"). [`install`] only finds both calls (before `lightmap_gamma`'s
//! detour changes the bytes the signature starts with); [`poll`] writes them,
//! guard first, on the engine's thread the first time the cvar is on. The
//! cvar is registered at its saved value (`studio_panel::READ_AT_START`), so
//! with a saved `0` the engine stays stock until the player turns it on.
//! Once in they stay:
//! [`rebuild_lightmaps`] reads the cvar each time the flush runs and does
//! nothing while it is off, as the stock `ret` did, so it can be switched
//! mid-demo and takes effect at the next `brightness`, `gamma` or
//! `lightgamma` change.
//! `GOLDSRC_HOOKS_LIGHTMAP_REBUILD=0` installs neither for the session,
//! whatever the cvar says. The signatures match nothing in the Anniversary
//! `hw.dll`, which logs "not installed". `tools/verify_lightmap_rebuild_offsets.py` checks every fact
//! above against both builds (`--anniversary`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::hw_call_site::{Build, CallSite, call_bytes};
use crate::names::console_name;
use crate::plural::{counted, plural};
use crate::scan;
use crate::setting::Setting;

/// The switch: 1 rebuilds the map's lightmaps on a gamma change.
pub const NAME: &str = console_name!("map_relight_on_gamma");

/// The cvar, or its default (on) when it could not be registered.
pub static SETTING: Setting = Setting::new(NAME, true);

/// `V_CheckGamma`'s call to the empty flush, after it stores the cvar values
/// it compares against next time; then `mov eax, 1` and the store before its
/// `ret`. The `rel32` pins the target: +0x4703e (`F9 55 F8 FF`, from
/// +0xc1a40), and on the 2017 build +0x45ece (`AE 66 F8 FF`, from +0xbf81b).
const FLUSH_BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        pattern: "89 15 ?? ?? ?? ?? A3 ?? ?? ?? ?? 89 0D ?? ?? ?? ?? E8 F9 55 F8 FF \
                  B8 01 00 00 00 A3 ?? ?? ?? ?? C3",
        at: 17,
    },
    Build {
        name: "pre-Anniversary 2017 (7561)",
        pattern: "89 15 ?? ?? ?? ?? A3 ?? ?? ?? ?? 89 0D ?? ?? ?? ?? E8 AE 66 F8 FF \
                  B8 01 00 00 00 A3 ?? ?? ?? ?? C3",
        at: 17,
    },
];

/// `GL_BuildLightmaps`' call to `BuildSurfaceDisplayList`, behind the
/// `SURF_DRAWTURB` (0x10) test, then the loop's step to the next 0x5c-byte
/// surface. The `rel32` (`1C FB FF FF`) pins the target, +0x497b0. The 2017
/// build has the same bytes (its call at +0x48b1f goes to +0x48640), so this
/// one signature finds both.
const DISPLAY_LIST_BUILDS: [Build; 1] = [Build {
    name: "pre-Anniversary",
    pattern: "8D 04 17 F6 C1 10 75 09 50 E8 1C FB FF FF 83 C4 04 8B 86 B0 00 00 00 \
              43 83 C7 5C",
    at: 9,
}];

/// `msurface_t.polys`, the display list `BuildSurfaceDisplayList` links its
/// polygon into, in both builds.
const SURFACE_POLYS_AT: usize = 0x24;

static FLUSH: CallSite = CallSite::new("V_CheckGamma's lightmap flush", &FLUSH_BUILDS);
static DISPLAY_LIST: CallSite = CallSite::new(
    "GL_BuildLightmaps' call to BuildSurfaceDisplayList",
    &DISPLAY_LIST_BUILDS,
);

/// Whether to install at all -- `GOLDSRC_HOOKS_LIGHTMAP_REBUILD=0` turns it
/// off for the session, whatever [`SETTING`] says.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// `GL_BuildLightmaps`, which [`rebuild_lightmaps`] calls.
static BUILD_LIGHTMAPS: AtomicUsize = AtomicUsize::new(0);
/// The stock `BuildSurfaceDisplayList`, which [`build_display_list_once`] calls.
static BUILD_DISPLAY_LIST: AtomicUsize = AtomicUsize::new(0);

/// Gamma changes that rebuilt the lightmaps, and those that found no map.
static REBUILT: AtomicU32 = AtomicU32::new(0);
static NO_MAP: AtomicU32 = AtomicU32::new(0);
/// First gamma checks after a map load left as the stock engine does, with
/// `ds_map_fix_dark_first_load` at `0`.
static LEFT_STOCK: AtomicU32 = AtomicU32::new(0);
/// The last [`LEFT_STOCK`] count written to the log.
static LOGGED_LEFT: AtomicU32 = AtomicU32::new(0);
/// The last [`REBUILT`] count written to the log.
static LOGGED: AtomicU32 = AtomicU32::new(0);

static INSTALLED: AtomicBool = AtomicBool::new(false);
/// Both calls found by [`install`], ready for [`poll`] to write.
static PREPARED: AtomicBool = AtomicBool::new(false);
/// A write that failed, logged once; [`poll`] does not try again.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

type BuildLightmapsFn = unsafe extern "C" fn();
type BuildDisplayListFn = unsafe extern "C" fn(surface: *mut c_void);

/// Finds both calls in the loaded `hw.dll`; [`poll`] writes them the first
/// time [`NAME`] is on. Runs before `lightmap_gamma::install`, whose detour
/// overwrites the start of `GL_BuildLightmaps` that the signature here begins
/// with. A second call does nothing.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "lightmap_rebuild: off (GOLDSRC_HOOKS_LIGHTMAP_REBUILD=0) -- a gamma change doesn't relight the map on pre-Anniversary (#662)",
            )
        };
        return;
    }
    if PREPARED.load(Ordering::Acquire) {
        return;
    }
    match find_both() {
        Ok(build) => {
            PREPARED.store(true, Ordering::Release);
            unsafe {
                crate::debug::report(&format!(
                    "lightmap_rebuild: found GL_BuildLightmaps (+{build:#x}) and both calls; written the first time {NAME} is 1 (#662)"
                ))
            };
        }
        Err(why) => unsafe {
            crate::debug::report(&format!("lightmap_rebuild: not installed -- {why}"))
        },
    }
}

/// Finds `GL_BuildLightmaps` and both calls. Returns `GL_BuildLightmaps`'
/// offset in `hw.dll`.
fn find_both() -> Result<usize, String> {
    let base = crate::engine::engine_module_base().ok_or("hw.dll is not loaded yet")?;
    // Safety: `base` is the loaded hw.dll.
    let build = unsafe { scan::find_unique(base, crate::lightmap_gamma::BUILD_PATTERN) }
        .map_err(|e| format!("GL_BuildLightmaps: {e}"))?;
    let display_list_at = DISPLAY_LIST.resolve()?;
    let flush_at = FLUSH.resolve()?;
    let stock_display_list = DISPLAY_LIST
        .original_target()
        .ok_or("BuildSurfaceDisplayList's call was not read")?;
    if flush_at == 0 || display_list_at == 0 {
        return Err("a call resolved to address 0".into());
    }
    BUILD_LIGHTMAPS.store(build, Ordering::Release);
    BUILD_DISPLAY_LIST.store(stock_display_list, Ordering::Release);
    Ok(build - base)
}

/// Writes the guard, then the flush, at the calls [`find_both`] found.
fn write_both() -> Result<(), String> {
    let guard = build_display_list_once as BuildDisplayListFn as usize;
    DISPLAY_LIST.put(true, call_bytes(DISPLAY_LIST.resolve()?, guard))?;
    let flush = rebuild_lightmaps as BuildLightmapsFn as usize;
    FLUSH.put(true, call_bytes(FLUSH.resolve()?, flush))?;
    Ok(())
}

/// What [`poll`] knows when it decides whether to write the calls; named
/// fields rather than five bool arguments (`fn_params_excessive_bools`, #1812).
struct WriteState {
    prepared: bool,
    installed: bool,
    gave_up: bool,
    on: bool,
    engine_thread: bool,
}

impl WriteState {
    /// Whether [`poll`] should write the calls now: found, not yet written,
    /// the cvar on and the poll on the engine's thread.
    fn time_to_write(&self) -> bool {
        self.prepared && !self.installed && !self.gave_up && self.on && self.engine_thread
    }
}

/// `V_CheckGamma`'s flush: while [`NAME`] is on, rebuilds every lightmap from
/// the new table while a map is loaded; off, does nothing, as the stock flush.
/// Runs on the engine's thread, from the screen update.
unsafe extern "C" fn rebuild_lightmaps() {
    if !relights(
        SETTING.on(),
        crate::lightmap_gamma::first_check_left_stock(),
    ) {
        if SETTING.on() {
            LEFT_STOCK.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    if !world_loaded() {
        NO_MAP.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let build = BUILD_LIGHTMAPS.load(Ordering::Acquire);
    if build == 0 {
        return;
    }
    REBUILT.fetch_add(1, Ordering::Relaxed);
    // Safety: `GL_BuildLightmaps`, found by its unique signature; cdecl with
    // no arguments (its callers push none, checked by the verify script).
    unsafe { std::mem::transmute::<usize, BuildLightmapsFn>(build)() };
}

/// Whether a gamma check's flush relights the map: [`NAME`] on, and not the
/// first check after a build that `ds_map_fix_dark_first_load 0` leaves as
/// the stock engine does (`lightmap_gamma::first_check_left_stock`).
fn relights(on: bool, left_stock: bool) -> bool {
    on && !left_stock
}

/// `BuildSurfaceDisplayList`, for a surface that has no display list yet.
unsafe extern "C" fn build_display_list_once(surface: *mut c_void) {
    // Safety: the engine passes a surface of the model it is walking, which
    // holds `polys` at this offset (checked by the verify script).
    let polys =
        unsafe { std::ptr::read_unaligned((surface as usize + SURFACE_POLYS_AT) as *const usize) };
    if polys != 0 {
        return;
    }
    let stock = BUILD_DISPLAY_LIST.load(Ordering::Acquire);
    // Safety: the stock target of the call this replaced, with its argument.
    unsafe { std::mem::transmute::<usize, BuildDisplayListFn>(stock)(surface) };
}

/// Whether the current map's world model is in place and loaded.
fn world_loaded() -> bool {
    let Some(engfuncs) = crate::engine::engfuncs() else {
        return false;
    };
    // Safety: the engine's own accessor, bounds-checked by the engine.
    let entity = unsafe { (engfuncs.get_entity_by_index)(0) };
    if entity.is_null() {
        return false;
    }
    // Safety: a cl_entity_t the engine owns; `model` is the SDK layout.
    let model = unsafe { (*entity).model } as usize;
    model != 0 && crate::map_light::world::model_loaded(model)
}

/// Writes both calls the first time [`NAME`] is on, then logs the lightmap
/// rebuilds, the first and then every tenfold. Runs every frame from
/// `commands::poll`; writes only on the engine's thread (`HUD_Frame`),
/// between frames.
pub fn poll() {
    let state = WriteState {
        prepared: PREPARED.load(Ordering::Acquire),
        installed: INSTALLED.load(Ordering::Acquire),
        gave_up: GAVE_UP.load(Ordering::Relaxed),
        on: SETTING.on(),
        engine_thread: crate::engine::on_engine_thread(),
    };
    if state.time_to_write() {
        match write_both() {
            Ok(()) => {
                INSTALLED.store(true, Ordering::Release);
                unsafe {
                    crate::debug::report(&format!(
                        "lightmap_rebuild: {NAME} 1 -- a gamma change rebuilds the lightmaps, display lists built once per surface (#662)"
                    ))
                };
            }
            Err(why) => {
                GAVE_UP.store(true, Ordering::Relaxed);
                unsafe {
                    crate::debug::report(&format!("lightmap_rebuild: not installed -- {why}"))
                };
            }
        }
    }
    let left = LEFT_STOCK.load(Ordering::Relaxed);
    if LOGGED_LEFT.swap(left, Ordering::Relaxed) != left {
        unsafe {
            crate::debug::report(&format!(
                "lightmap_rebuild: the first gamma check after a map load left the map as built ({} 0, as the stock engine does; {} so far)",
                crate::lightmap_gamma::NAME,
                counted(left, "time", "times")
            ))
        };
    }
    let now = REBUILT.load(Ordering::Relaxed);
    let logged = LOGGED.load(Ordering::Relaxed);
    if now == logged || !crate::tempent_fix::worth_logging(logged, now) {
        return;
    }
    LOGGED.store(now, Ordering::Relaxed);
    unsafe {
        crate::debug::report(&format!(
            "lightmap_rebuild: a gamma change rebuilt the lightmaps ({} so far) (#662)",
            counted(now, "time", "times")
        ))
    };
}

/// The `ds_debug_status` line, or `None` when the calls were never found.
pub fn status_line() -> Option<String> {
    PREPARED.load(Ordering::Relaxed).then(|| {
        format!(
            "gamma relights the map ({NAME}): {}{}, {}, {} with no map loaded, {} first {} after a map load left stock ({} 0)",
            if SETTING.on() { "on" } else { "off" },
            if INSTALLED.load(Ordering::Relaxed) {
                ""
            } else {
                " (calls not written yet: stock engine)"
            },
            counted(REBUILT.load(Ordering::Relaxed), "rebuild", "rebuilds"),
            counted(NO_MAP.load(Ordering::Relaxed), "change", "changes"),
            LEFT_STOCK.load(Ordering::Relaxed),
            plural(LEFT_STOCK.load(Ordering::Relaxed), "check", "checks"),
            crate::lightmap_gamma::NAME
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fault fix, on by default (#2042).
    #[test]
    fn on_by_default() {
        assert!(SETTING.fallback.load(Ordering::Relaxed));
    }

    /// The engine stays stock until the cvar is first on (#1837 review).
    #[test]
    fn the_calls_go_in_only_once_the_cvar_is_on() {
        let ready = || WriteState {
            prepared: true,
            installed: false,
            gave_up: false,
            on: true,
            engine_thread: true,
        };
        assert!(ready().time_to_write());
        assert!(
            !WriteState {
                on: false,
                ..ready()
            }
            .time_to_write()
        );
        assert!(
            !WriteState {
                installed: true,
                ..ready()
            }
            .time_to_write()
        );
        assert!(
            !WriteState {
                prepared: false,
                ..ready()
            }
            .time_to_write()
        );
        assert!(
            !WriteState {
                gave_up: true,
                ..ready()
            }
            .time_to_write()
        );
        assert!(
            !WriteState {
                engine_thread: false,
                ..ready()
            }
            .time_to_write()
        );
    }

    /// With `ds_map_fix_dark_first_load 0`, the first gamma check after a
    /// map load leaves the map as built, as the stock engine does; a later
    /// change relights it, and with the first-load fix on so does the first
    /// (#2043 review: at `0` the relight lit the first map anyway).
    #[test]
    fn the_first_check_after_a_load_stays_stock_when_the_first_load_fix_is_off() {
        assert!(!relights(true, true), "the first check, first-load fix off");
        assert!(relights(true, false), "a later change");
        assert!(!relights(false, false), "switched off");
        assert!(!relights(false, true));
    }

    #[test]
    fn both_signatures_pin_a_call() {
        for builds in [&FLUSH_BUILDS[..], &DISPLAY_LIST_BUILDS[..]] {
            crate::hw_call_site::check_builds(builds);
        }
    }

    #[test]
    fn the_pinned_calls_go_where_the_comments_say() {
        // At their pre-Anniversary addresses, +0xc1a40 and +0x49c8f, and the
        // 2017 build's flush at +0xbf81b.
        for (build, from, to) in [
            (&FLUSH_BUILDS[0], 0xc1a40, 0x4703e),
            (&DISPLAY_LIST_BUILDS[0], 0x49c8f, 0x497b0),
            (&FLUSH_BUILDS[1], 0xbf81b, 0x45ece),
        ] {
            let bytes: Vec<u8> = build
                .pattern
                .split_whitespace()
                .skip(build.at)
                .take(crate::hw_call_site::CALL_LEN)
                .map(|t| u8::from_str_radix(t, 16).expect("a pinned byte"))
                .collect();
            let bytes: [u8; 5] = bytes.try_into().expect("five bytes");
            assert_eq!(crate::hw_call_site::call_target(from, &bytes), to);
        }
    }
}
