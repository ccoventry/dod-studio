//! Stops `gl_spriteblend 0` at the session's first sprite load from
//! darkening sprites for the rest of the process (issue #467).
//!
//! ## The bug
//!
//! With `gl_spriteblend 0` already set when the first demo loads or the first
//! server is joined, the crosshair and other sprites draw dark, dotted and
//! pixelated -- and loading another demo does not fix it; only restarting
//! `hl.exe` with the value at 1 does. With 1 at that first load, switching to
//! 0 afterwards draws correctly.
//!
//! ## Why: one upload-time reader, and a texture cache
//!
//! `gl_spriteblend` has four readers in `hw.dll`. Three are draw-time
//! (blend state and texture environment around sprite draws) and read the
//! live value correctly. The fourth is in `GL_Upload32` (pre-Anniversary
//! `hw.dll+0x3e320`, 25th Anniversary `+0x23d260`):
//!
//! ```text
//!     fld   [gl_spriteblend.value]      ; Anniversary: movss/ucomiss/lahf
//!     fcomp [0.0]
//!     fnstsw ax
//!     test  ah, 0x44
//!     jnp   .no_bleed                   ; value == 0: skip   <- patched out
//!     cmp   esi, 1 / 3 / 4              ; the texture types that get it
//!     ...for every texel whose RGBA is all 0, average the RGB of its
//!        opaque 3x3 neighbours into it, alpha left at 0
//! ```
//!
//! That bleed is what lets filtered and blended sprite edges fade out
//! cleanly; without it the invisible texels stay black and every edge pulls
//! black in. `GL_LoadTexture2` (pre-Anniversary `+0x3ec60`) returns the cached
//! texture by name and size without uploading again, so whatever
//! `gl_spriteblend` was at that first upload is baked in until the process
//! exits.
//!
//! ## The fix
//!
//! Two bytes: the `jnp` becomes two `nop`s, so the bleed always runs, as if
//! the value were 1 -- which is the engine's own default. It only changes the
//! RGB of texels whose alpha is 0, which alpha test discards anyway, so a
//! `gl_spriteblend 0` draw differs only at filtered edges, where it loses the
//! black fringe. The draw-time readers are untouched, so the cvar still means
//! what it does at draw time.
//!
//! Found by a byte pattern per build, each unique in its own `hw.dll` and
//! absent from the other. Before writing, the pattern's cvar operand must be
//! the address of `gl_spriteblend`'s value as the engine itself reports it
//! (`pfnGetCvarPointer`), so a match on some other float comparison can't be
//! patched. `goldsrc-hooks/tools/verify_spriteblend_offsets.py` re-derives
//! both sites offline.
//!
//! Its own switch, [`NAME`], on by default: sprites darkened for the rest of
//! the session by one setting at the first load are a fault nobody would
//! choose, not a look (#2042, docs/hook_setting_rules.md "Stock look by default"). The site is found
//! from `install_fixes`, once `client.dll` has initialised and before any map
//! (and so any HUD sprite) loads; [`poll`] then writes the `nop`s while the
//! cvar is on and puts the `jnp` back while it is off. The engine keeps an
//! uploaded sprite for the whole session, so a change reaches only sprites
//! loaded after it: the switch is for setting before the first demo (the
//! Settings tab saves it for the next start). `GOLDSRC_HOOKS_SPRITEBLEND_FIX=0`
//! leaves the code alone for the session, whatever the cvar says.

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::engine;
use crate::names::console_name;
use crate::scan;
use crate::setting::Setting;

/// The switch: 1 bleeds edge colour into every sprite uploaded from then on.
pub const NAME: &str = console_name!("view_fix_dark_sprites");

/// The cvar, or its default (on) when it could not be registered.
pub static SETTING: Setting = Setting::new(NAME, true);

/// Whether to look for the site at all -- `GOLDSRC_HOOKS_SPRITEBLEND_FIX=0`
/// turns it off for the session, whatever [`SETTING`] says.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// The `jnp`'s address, or 0 while not found (or given up on).
static JNP_ADDRESS: AtomicUsize = AtomicUsize::new(0);
/// The `jnp`'s RVA, for the log.
static JNP_RVA: AtomicUsize = AtomicUsize::new(0);
/// The stock two bytes (`7B xx`), little-endian, read when the site was found.
static STOCK: AtomicU32 = AtomicU32::new(0);
/// Whether the `nop`s are in.
static PATCHED: AtomicBool = AtomicBool::new(false);

/// One build's view of the upload-time check.
struct Site {
    build: &'static str,
    pattern: &'static str,
    /// Offset of the 4-byte absolute address of `gl_spriteblend.value`.
    cvar_operand_at: usize,
    /// Offset of the `jnp rel8` (`7B xx`) that skips the bleed.
    jnp_at: usize,
}

#[rustfmt::skip]
const SITES: &[Site] = &[
    Site {
        build: "pre-Anniversary",
        //         fld [value]         mov eax,[..]   fcomp [0.0]          inc  mov [..],eax  fnstsw  test ah,44 jnp   cmp esi,1  je    cmp esi,3  je    cmp esi,4
        pattern: "D9 05 ?? ?? ?? ?? A1 ?? ?? ?? ?? D8 1D ?? ?? ?? ?? 40 A3 ?? ?? ?? ?? DF E0 F6 C4 44 7B ?? 83 FE 01 74 ?? 83 FE 03 74 ?? 83 FE 04",
        cvar_operand_at: 2,
        jnp_at: 28,
    },
    Site {
        build: "25th Anniversary",
        //         movss xmm0,[value]     ucomiss xmm0,[0.0]    lahf test ah,44 jnp   cmp esi,1  je    cmp esi,3  je    cmp esi,4
        pattern: "F3 0F 10 05 ?? ?? ?? ?? 0F 2E 05 ?? ?? ?? ?? 9F F6 C4 44 7B ?? 83 FE 01 74 ?? 83 FE 03 74 ?? 83 FE 04",
        cvar_operand_at: 4,
        jnp_at: 19,
    },
];

const JNP_REL8: u8 = 0x7b;
/// What [`poll`] writes over the `jnp` while the cvar is on.
const NOPS: [u8; 2] = [0x90, 0x90];

/// Finds the upload-time check, so [`poll`] can patch it while the cvar is
/// on. Writes nothing. A second call does nothing.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "sprite_blend: off (GOLDSRC_HOOKS_SPRITEBLEND_FIX=0) -- gl_spriteblend 0 at the first sprite load still darkens sprites for the session (#467)",
            )
        };
        return;
    }
    if JNP_ADDRESS.load(Ordering::Acquire) != 0 {
        return;
    }
    match install_inner() {
        Ok((build, jnp, rva)) => {
            // Safety: inside the matched span, checked to be `7B xx`.
            let stock = unsafe { std::ptr::read_unaligned(jnp as *const [u8; 2]) };
            STOCK.store(u32::from(u16::from_le_bytes(stock)), Ordering::Release);
            JNP_RVA.store(rva, Ordering::Release);
            JNP_ADDRESS.store(jnp, Ordering::Release);
            unsafe {
                crate::debug::report(&format!(
                    "sprite_blend: {build} hw.dll -- found the upload-time gl_spriteblend check (jnp at +{rva:#x}); {NAME} 1 removes it (#467)"
                ))
            };
            // At 1 (its default, or saved), the cvar starts at 1
            // (`studio_panel::READ_AT_START`):
            // write the nops now, before a demo named at launch uploads its
            // first sprite, from this start-up call that writes the other
            // install-time patches, before the engine runs a frame.
            poll();
        }
        Err(why) => unsafe {
            crate::debug::report(&format!("sprite_blend: not installed -- {why}"))
        },
    }
}

/// The two bytes [`poll`] should write over the `jnp`, `None` when `present`
/// already holds them, or an error when `present` is neither the stock bytes
/// nor ours (something else patched it).
fn wanted_bytes(present: [u8; 2], stock: [u8; 2], on: bool) -> Result<Option<[u8; 2]>, String> {
    let want = if on { NOPS } else { stock };
    if present == want {
        return Ok(None);
    }
    if present != NOPS && present != stock {
        return Err(format!(
            "the jnp holds {present:02x?}, neither the stock {stock:02x?} nor our nops -- something else has patched it"
        ));
    }
    Ok(Some(want))
}

/// Puts the `nop`s in while [`NAME`] is on and the stock `jnp` back while it
/// is off. Runs every frame from `commands::poll`, on the engine's thread; one
/// load and a compare unless the cvar changed.
pub fn poll() {
    let jnp = JNP_ADDRESS.load(Ordering::Acquire);
    if jnp == 0 {
        return;
    }
    let on = SETTING.on();
    if on == PATCHED.load(Ordering::Relaxed) {
        return;
    }
    let stock = (STOCK.load(Ordering::Acquire) as u16).to_le_bytes();
    // Safety: the address `install` found and checked, inside hw.dll's code.
    let present = unsafe { std::ptr::read_unaligned(jnp as *const [u8; 2]) };
    let result = wanted_bytes(present, stock, on).and_then(|want| match want {
        // Safety: two bytes of the instruction `install` identified.
        Some(bytes) if !unsafe { crate::patch::write_code_bytes(jnp, &bytes) } => {
            Err("could not make it writable".to_string())
        }
        _ => Ok(()),
    });
    let rva = JNP_RVA.load(Ordering::Relaxed);
    match result {
        Ok(()) => {
            PATCHED.store(on, Ordering::Relaxed);
            unsafe {
                crate::debug::report(&if on {
                    format!(
                        "sprite_blend: {NAME} 1 -- sprites uploaded from now on always bleed edge colour (jnp at +{rva:#x} removed, #467)"
                    )
                } else {
                    format!(
                        "sprite_blend: {NAME} 0 -- sprite uploads follow gl_spriteblend again (jnp at +{rva:#x} put back)"
                    )
                })
            };
        }
        Err(why) => {
            // Given up for the session, so the failure is logged once.
            JNP_ADDRESS.store(0, Ordering::Release);
            unsafe {
                crate::debug::report(&format!(
                    "sprite_blend: {NAME} {} not applied, and left alone for the session: +{rva:#x} {why}",
                    u8::from(on)
                ))
            };
        }
    }
}

fn install_inner() -> Result<(&'static str, usize, usize), String> {
    let base = engine::engine_module_base().ok_or("hw.dll is not loaded yet")?;

    let mut errors = Vec::new();
    for site in SITES {
        // Safety: `base` is a module handle the loader gave us.
        let found = match unsafe { scan::find_unique(base, site.pattern) } {
            Ok(found) => found,
            Err(why) => {
                errors.push(format!("{}: {why}", site.build));
                continue;
            }
        };
        // Safety: both offsets are inside the matched span.
        let operand =
            unsafe { ((found + site.cvar_operand_at) as *const u32).read_unaligned() } as usize;
        // Safety: `base` is hw.dll's handle; the check reads only inside it.
        if let Err(why) = unsafe { check_is_spriteblend_value(base, operand) } {
            return Err(format!(
                "the {} pattern matched at +{:#x}, but its operand {operand:#x} {why}",
                site.build,
                found - base
            ));
        }
        let jnp = found + site.jnp_at;
        // Safety: inside the matched span.
        let present = unsafe { *(jnp as *const u8) };
        if present != JNP_REL8 {
            return Err(format!(
                "expected jnp (7b) at +{:#x}, found {present:02x}",
                jnp - base
            ));
        }
        return Ok((site.build, jnp, jnp - base));
    }
    Err(format!("no known build matched ({})", errors.join("; ")))
}

/// Checks that `operand` is `gl_spriteblend.value`.
///
/// Not by asking the engine: this installs before the renderer registers its
/// cvars, so `pfnGetCvarPointer("gl_spriteblend")` returns null then (the
/// first live test found the fix never installed for that reason). The cvar
/// is a static `cvar_t` inside hw.dll whose `name` pointer is set at compile
/// time, so the operand is accepted when the struct around it lies inside
/// hw.dll and its `name` reads "gl_spriteblend". The same test
/// `tools/verify_spriteblend_offsets.py` makes offline. Once the cvar is
/// registered, the engine's own answer must agree as well.
///
/// Safety: `base` is hw.dll's module handle.
unsafe fn check_is_spriteblend_value(base: usize, operand: usize) -> Result<(), &'static str> {
    const NAME: &[u8] = b"gl_spriteblend\0";
    let size =
        unsafe { crate::pe::image_size(base as *mut u8) }.ok_or("hw.dll has no PE header")?;
    let inside = |address: usize, len: usize| address >= base && address + len <= base + size;
    let value_at = std::mem::offset_of!(engine::CvarSPartial, value);
    let cvar = operand
        .checked_sub(value_at)
        .ok_or("is not a cvar's value")?;
    if !inside(cvar, std::mem::size_of::<engine::CvarSPartial>()) {
        return Err("is not inside hw.dll");
    }
    // Safety: inside the mapped image, checked above.
    let name = unsafe { (cvar as *const usize).read_unaligned() };
    if !inside(name, NAME.len()) {
        return Err("is not a cvar with a name inside hw.dll");
    }
    // Safety: inside the mapped image, checked above.
    let bytes = unsafe { std::slice::from_raw_parts(name as *const u8, NAME.len()) };
    if bytes != NAME {
        return Err("is not gl_spriteblend's value (the cvar there has another name)");
    }
    if let Some(engfuncs) = engine::engfuncs() {
        let lookup = CString::new("gl_spriteblend").map_err(|_| "bad name")?;
        // Safety: the engine's own lookup, main thread.
        let registered = unsafe { (engfuncs.pfn_get_cvar_pointer)(lookup.as_ptr()) };
        if !registered.is_null() && registered as usize != cvar {
            return Err("names gl_spriteblend, but the engine registered another one");
        }
    }
    Ok(())
}

/// One `ds_debug_status` line, while the fix is in.
pub fn status_line() -> Option<String> {
    PATCHED.load(Ordering::Relaxed)
        .then(|| "sprite uploads: edge colour always bled (gl_spriteblend at load no longer sticks, #467)".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(pattern: &str) -> Vec<&str> {
        pattern.split_whitespace().collect()
    }

    #[test]
    fn each_site_points_at_its_jnp_and_a_wildcarded_operand() {
        for site in SITES {
            let t = tokens(site.pattern);
            assert_eq!(t[site.jnp_at], "7B", "{}: jnp offset", site.build);
            assert_eq!(
                t[site.jnp_at + 1],
                "??",
                "{}: jnp target is wildcarded",
                site.build
            );
            assert!(
                t[site.cvar_operand_at..site.cvar_operand_at + 4]
                    .iter()
                    .all(|b| *b == "??"),
                "{}: the cvar operand is four wildcard bytes",
                site.build
            );
            // The comparison right before the jnp is `test ah, 0x44`: equal
            // or unordered, i.e. "value is 0".
            assert_eq!(t[site.jnp_at - 3..site.jnp_at], ["F6", "C4", "44"]);
        }
    }

    #[test]
    fn the_patterns_differ_so_one_build_cannot_match_the_other() {
        assert_ne!(SITES[0].pattern, SITES[1].pattern);
    }

    const STOCK_JNP: [u8; 2] = [JNP_REL8, 0x2a];

    /// #1822: the cvar decides, both ways, and a write happens only on a
    /// change.
    #[test]
    fn the_cvar_puts_the_nops_in_and_takes_them_out() {
        assert_eq!(wanted_bytes(STOCK_JNP, STOCK_JNP, true), Ok(Some(NOPS)));
        assert_eq!(wanted_bytes(NOPS, STOCK_JNP, false), Ok(Some(STOCK_JNP)));
        assert_eq!(wanted_bytes(NOPS, STOCK_JNP, true), Ok(None));
        assert_eq!(wanted_bytes(STOCK_JNP, STOCK_JNP, false), Ok(None));
    }

    #[test]
    fn bytes_someone_else_wrote_are_left_alone() {
        assert!(wanted_bytes([0xeb, 0x2a], STOCK_JNP, true).is_err());
        assert!(wanted_bytes([0xeb, 0x2a], STOCK_JNP, false).is_err());
    }

    /// A fault fix, on by default (#2042).
    #[test]
    fn on_by_default() {
        assert!(SETTING.fallback.load(Ordering::Relaxed));
    }
}
