//! `ds_view_gun_fov`: the gun (the first-person viewmodel) drawn at its own
//! field of view while the world keeps the view's (#1407). A wide shot
//! (`fov 110`, `mirv_fov 110`) then shows the gun at the size it has at 90
//! instead of stretched and pushed away, and a narrow one keeps it from
//! filling the screen. `0`, the default, leaves the gun on the view's own
//! projection, as the stock game draws it.
//!
//! Neither the game nor HLAE has this: `hw.dll` and DoD's `client.dll` have
//! no viewmodel FOV cvar (`fov`, `default_fov` and the Anniversary's
//! `gl_widescreen_yfov` all change the whole view), and HLAE's `mirv_fov`
//! sets the whole view's FOV too.
//!
//! ## Where
//!
//! `R_RenderView` ends:
//!
//! ```text
//!     call R_RenderScene         ; the world and the entities
//!     mov/cmp [r_refdef.onlyClientDraws], 0
//!     jne  +0x0a
//!     call R_DrawViewModel       ; E8 rel32   <- call draw_view_model
//!     call R_PolyBlend
//!     call S_ExtraUpdate
//! ```
//!
//! | build | the call | `R_DrawViewModel` |
//! | --- | --- | --- |
//! | pre-Anniversary | `hw.dll+0x464dc` | `+0x44aa0` |
//! | 25th Anniversary | `+0x244a48` | `+0x243150` |
//! | pre-Anniversary 2017 (7561) | `+0x4537c` | `+0x43990` |
//!
//! It is the only call to `R_DrawViewModel` in each build, so every gun draw
//! passes it. The call site is retargeted rather than the function's entry
//! because HLAE detours that entry at load (`docs/goldsrc_hw_dll_survey.md`
//! §12.3); calling the stock target still runs HLAE's detour, so its
//! viewmodel features (`mirv_matte_viewmodel`, its streams) keep working.
//!
//! HLAE most likely finds `R_DrawViewModel` through this very call: its
//! pattern for the function lands inside `R_RenderView` (pre-Anniversary
//! `+0x464c9`, 19 bytes before the call), so it reads the call's `rel32`
//! when `hw.dll` loads. That is safe because this module only rewrites the
//! call from `commands::poll` (`HUD_Frame`), long after HLAE's installer
//! has run, even with the value saved from an earlier session. Rewriting it
//! any earlier would have HLAE detour the wrapper instead of the engine's
//! function.
//!
//! ## The projection
//!
//! `R_SetupGL` loads the view's perspective into `GL_PROJECTION` before the
//! world, and `R_DrawViewModel` draws the gun with it unchanged (it only
//! narrows `glDepthRange`). [`draw_view_model`] reads that matrix, rescales
//! its two focal terms (`m[0]`, `m[5]`) to the gun's FOV, keeps everything
//! else (the near and far planes, any off-centre shift, the aspect), runs
//! the real `R_DrawViewModel`, and loads the view's matrix back. Nothing
//! after it sees a difference.
//!
//! The value means what the engine's own `fov` means, so `90` draws the gun
//! exactly as stock at `fov 90` ([`gun_scale`]): the FOV across the view's
//! width, except on the 25th Anniversary build with `gl_widescreen_yfov 1`
//! (its default) and a view wider than 4:3, where it is the FOV of a 4:3
//! view of the same height, widened for the screen (`hw+0x244d90`).
//!
//! ## A sniper scope
//!
//! The only zoom in DoD 1.3 is a sniper rifle's scope (there are no
//! binoculars, and a deployed MG does not zoom). While the scope is zoomed
//! in, the gun draws as stock, zooming with the world ([`follows_view`]).
//! The test is the scope's own (`demo_scope::drawn_zoomed`): the HUD's FOV
//! (`gHUD.m_iFOV`, which `SetFOV` sets to the zoom) below 90 and the frame
//! actually drawn near it, so HLAE's `mirv_fov`, which keeps the world
//! unzoomed, keeps the gun on its set FOV too.
//!
//! Only the gun's own draw gets its projection. What starts at the gun but is
//! drawn with the world (the muzzle flash sprite at the gun's attachment,
//! the shells, the tracers) stays where the view's FOV puts it, so far from
//! the view's FOV the flash sits off the barrel (#1940).
//!
//! The models are fixed-function GL on both builds (the Anniversary's GLSL
//! is the world's surfaces only), so the matrix is what the gun is drawn
//! with.
//!
//! `tools/verify_gun_fov_offsets.py` checks each build's signature against
//! both installs' `hw.dll` (and the 2017 build's, given its DLLs): that the
//! call is the only one to a function that reads `r_drawviewmodel`, behind
//! the `onlyClientDraws` test.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the GL calls are 32-bit only")
)]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::engine;
use crate::hw_call_site::{Build, CALL_LEN, CallSite, call_bytes};
use crate::names::console_name;
use crate::setting::Cvar;

pub const NAME: &str = console_name!("view_gun_fov");

/// From `R_RenderScene`'s call to `R_PolyBlend`'s; the `onlyClientDraws`
/// read's address is a wildcard, both calls' `rel32` pinned.
const BUILDS: [Build; 3] = [
    Build {
        name: "pre-Anniversary",
        pattern: "E8 7D FE FF FF A1 ?? ?? ?? ?? 85 C0 75 0A E8 BF E5 FF FF E8 1A EB FF FF",
        at: 14,
    },
    Build {
        name: "25th Anniversary",
        pattern: "E8 F1 F6 FF FF 83 3D ?? ?? ?? ?? 00 75 0A E8 03 E7 FF FF E8 4E F4 FF FF",
        at: 14,
    },
    Build {
        name: "pre-Anniversary 2017 (7561)",
        pattern: "E8 7D FE FF FF A1 ?? ?? ?? ?? 85 C0 75 0A E8 0F E6 FF FF E8 6A EB FF FF",
        at: 14,
    },
];

/// The engine's own limits on `fov` (`SCR_CalcRefdef`).
pub(crate) const MIN_FOV: f32 = 10.0;
pub(crate) const MAX_FOV: f32 = 170.0;

/// Where `gl_widescreen_yfov` starts widening the view: wider than 4:3.
const WIDEN_ABOVE: f32 = 4.0 / 3.0;

static SITE: CallSite = CallSite::new("R_RenderView's call to R_DrawViewModel", &BUILDS);

pub static CVAR: Cvar = Cvar::new();
/// The Anniversary's `gl_widescreen_yfov`; never found on pre-Anniversary.
static YFOV: Cvar = Cvar::new();
static YFOV_LOOKED: AtomicBool = AtomicBool::new(false);

/// The gun's FOV as f32 bits, 0 for the view's own: what
/// [`draw_view_model`] reads.
static GUN_FOV: AtomicU32 = AtomicU32::new(0);
/// Whether `gl_widescreen_yfov` widens the view, as last polled.
static WIDENS: AtomicBool = AtomicBool::new(false);
/// The cvar's raw f32 bits the last time it was acted on; NaN until then.
static SEEN: AtomicU32 = AtomicU32::new(0x7fc0_0000);
/// Set the first time the cvar is on, so a session that never asks for it
/// never scans `hw.dll`.
static TOUCHED: AtomicBool = AtomicBool::new(false);
/// Whether the call is ours right now.
static REDIRECTED: AtomicBool = AtomicBool::new(false);
/// Whether a failure has been reported, so it is said once.
static COMPLAINED: AtomicBool = AtomicBool::new(false);
/// The real `R_DrawViewModel` (or HLAE's detour on it), from the stock call.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The view's horizontal FOV the gun was last drawn beside, as f32 bits.
static LAST_VIEW_FOV: AtomicU32 = AtomicU32::new(0);
/// Whether the GL calls could not be had, said once.
static GL_MISSING: AtomicBool = AtomicBool::new(false);
/// `gHUD.m_iFOV`'s address in `client.dll`, 0 until found.
static HUD_FOV_AT: AtomicUsize = AtomicUsize::new(0);
/// Whether it was looked for, so a failed scan is not repeated every frame.
static HUD_FOV_LOOKED: AtomicBool = AtomicBool::new(false);
/// Whether the last gun was drawn as stock under a zoomed scope.
static LAST_ZOOMED: AtomicBool = AtomicBool::new(false);

type DrawFn = unsafe extern "C" fn();

/// The FOV a cvar value asks for (0 for the view's own) and whether it had
/// to be clamped to get there. Zero, negatives, NaN and infinities are off.
pub(crate) fn fov_for(raw: f32) -> (f32, bool) {
    if raw == 0.0 {
        return (0.0, false);
    }
    if !raw.is_finite() || raw < 0.0 {
        return (0.0, true);
    }
    if raw < MIN_FOV {
        (MIN_FOV, true)
    } else if raw > MAX_FOV {
        (MAX_FOV, true)
    } else {
        (raw, false)
    }
}

/// What one new cvar value does.
#[derive(Debug, PartialEq)]
pub(crate) struct Step {
    /// The FOV in effect after it (0 for the view's own).
    pub fov: f32,
    /// Whether the value had to be clamped to get there (a console line,
    /// and the cvar rewritten to `fov`).
    pub clamped: bool,
    /// Whether `fov` differs from what is in effect, so it is applied now.
    pub apply: bool,
}

/// What the cvar value `raw` does while `current` is in effect. A clamped
/// value is applied at once, not when the rewritten cvar comes round.
pub(crate) fn step_for(raw: f32, current: f32) -> Step {
    let (fov, clamped) = fov_for(raw);
    Step {
        fov,
        clamped,
        apply: fov.to_bits() != current.to_bits(),
    }
}

/// How many times wider the engine draws a FOV on a view of `aspect` (width
/// over height), in tangent terms: 1 unless `widens`
/// (`gl_widescreen_yfov`, [`widens`]) and the view is wider than 4:3.
pub(crate) fn widening(aspect: f32, widens: bool) -> f32 {
    if widens && aspect > WIDEN_ABOVE {
        aspect / WIDEN_ABOVE
    } else {
        1.0
    }
}

/// The gun's projection scales `(m[0], m[5])` for a FOV of `fov` degrees,
/// beside the view's own `(m[0], m[5])`, read as the engine reads `fov`:
/// across the view's width, or, with `widens` (`gl_widescreen_yfov`) and a
/// view wider than 4:3, across a 4:3 view of the same height widened for
/// the screen. `None` for a projection that is not a perspective.
pub(crate) fn gun_scale(fov: f32, view: (f32, f32), widens: bool) -> Option<(f32, f32)> {
    let (vx, vy) = view;
    if !(vx.is_finite() && vy.is_finite() && vx > 0.0 && vy > 0.0) {
        return None;
    }
    // width / height: m[5] = 1 / tan(half the vertical FOV), m[0] the same
    // across.
    let aspect = vy / vx;
    let tan_across = (fov.to_radians() / 2.0).tan() * widening(aspect, widens);
    let sx = 1.0 / tan_across;
    Some((sx, sx * aspect))
}

/// The horizontal FOV, in degrees, of a projection whose `m[0]` is `sx`.
fn fov_of(sx: f32) -> f32 {
    2.0 * (1.0 / sx).atan().to_degrees()
}

/// Whether the gun draws on the view's own projection this frame, as stock:
/// while a sniper scope is zoomed in, read from the HUD's FOV (`hud_fov`)
/// and the view's `(m[0], m[5])`. A HUD zoom the frame is not drawn
/// with (HLAE's `mirv_fov`) leaves the gun on its set FOV.
pub(crate) fn follows_view(hud_fov: i32, view: (f32, f32), widens: bool) -> bool {
    let (sx, sy) = view;
    sx.is_finite()
        && sx > 0.0
        && crate::demo_scope::drawn_zoomed(hud_fov, 1.0 / sx, widening(sy / sx, widens))
}

/// [`follows_view`] for this frame; never while the HUD's FOV is unknown.
fn scope_zoomed(view: (f32, f32), widens: bool) -> bool {
    let at = HUD_FOV_AT.load(Ordering::Relaxed);
    if at == 0 {
        return false;
    }
    // Safety: `gHUD.m_iFOV`, client.dll's own int, read on the engine's
    // thread; client.dll stays loaded for the session.
    let hud_fov = unsafe { std::ptr::read_unaligned(at as *const i32) };
    follows_view(hud_fov, view, widens)
}

/// Finds `gHUD.m_iFOV` once, the first time the cvar is on.
fn find_hud_fov() {
    if HUD_FOV_LOOKED.swap(true, Ordering::Relaxed) {
        return;
    }
    match crate::demo_scope::hud_fov_address() {
        Ok(at) => HUD_FOV_AT.store(at, Ordering::Relaxed),
        Err(why) => unsafe {
            crate::debug::report(&format!(
                "gun_fov: a zoomed scope keeps the set gun FOV -- {why}"
            ))
        },
    }
}

/// The gun's FOV while one is set.
fn wanted_fov() -> Option<f32> {
    let fov = f32::from_bits(GUN_FOV.load(Ordering::Relaxed));
    (fov > 0.0).then_some(fov)
}

/// What `R_RenderView` calls instead of `R_DrawViewModel` while the cvar is
/// on: no arguments, nothing returned, like the real one.
unsafe extern "C" fn draw_view_model() {
    let original = ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    // Safety: the address the stock call went to.
    let original = unsafe { std::mem::transmute::<usize, DrawFn>(original) };
    #[cfg(target_arch = "x86")]
    if let Some(fov) = wanted_fov() {
        match gl::get() {
            // Safety: on the engine's thread, its context current, between
            // `R_RenderScene` and `R_PolyBlend`.
            Ok(gl) => {
                unsafe {
                    gl.with_gun_projection(fov, WIDENS.load(Ordering::Relaxed), || original())
                };
                return;
            }
            Err(why) => {
                if !GL_MISSING.swap(true, Ordering::Relaxed) {
                    unsafe {
                        crate::debug::report(&format!("gun_fov: {NAME} not applied -- {why}"))
                    };
                }
            }
        }
    }
    // Safety: R_DrawViewModel, as the engine calls it.
    unsafe { original() };
}

/// Whether `gl_widescreen_yfov` widens the view, looking it up once.
pub(crate) fn widens() -> bool {
    if !YFOV_LOOKED.load(Ordering::Relaxed) {
        let Some(engfuncs) = engine::engfuncs() else {
            return false;
        };
        // Safety: the engine's own cvar lookup, with a NUL-terminated name;
        // `hw.dll` registers its cvars at start-up and keeps them.
        let cvar = unsafe { (engfuncs.pfn_get_cvar_pointer)(c"gl_widescreen_yfov".as_ptr()) };
        if !cvar.is_null() {
            YFOV.set(cvar);
        }
        YFOV_LOOKED.store(true, Ordering::Relaxed);
    }
    YFOV.value().is_some_and(|v| v != 0.0)
}

/// Follows the cvar. Called every frame from `commands::poll`.
pub fn poll() {
    let Some(raw) = CVAR.value() else {
        return;
    };
    if raw != 0.0 {
        WIDENS.store(widens(), Ordering::Relaxed);
        find_hud_fov();
    }
    if SEEN.load(Ordering::Relaxed) == raw.to_bits() {
        return;
    }
    SEEN.store(raw.to_bits(), Ordering::Relaxed);
    let step = step_for(raw, f32::from_bits(GUN_FOV.load(Ordering::Relaxed)));
    if step.clamped {
        crate::commands::console_print(&format!(
            "{NAME} takes 0 (the view's own) or {MIN_FOV} to {MAX_FOV}; {raw} gives {}\n",
            step.fov
        ));
        // The cvar then reads the value in effect, which is applied now:
        // the rewrite only puts the right number in the cvar.
        if let Ok(line) = std::ffi::CString::new(format!("{NAME} {}", step.fov)) {
            engine::client_cmd(&line);
        }
    }
    if !step.apply {
        return;
    }
    let fov = step.fov;
    GUN_FOV.store(fov.to_bits(), Ordering::Relaxed);
    let wanted = fov > 0.0;
    unsafe {
        crate::debug::report(&format!(
            "gun_fov: {NAME} = {}",
            if wanted {
                format!("{fov} (the gun drawn at its own FOV)")
            } else {
                "0 (the gun on the view's FOV, stock)".to_string()
            }
        ))
    };
    if wanted {
        TOUCHED.store(true, Ordering::Relaxed);
    } else if !TOUCHED.load(Ordering::Relaxed) {
        return;
    }
    redirect(wanted);
}

/// Points the call at [`draw_view_model`] (`wanted`) or back at the stock
/// target. `hw.dll` is loaded long before `client.dll` polls, so a failure
/// is a build this module does not know, or another patch on the call, and
/// is not retried until the value changes.
fn redirect(wanted: bool) {
    let result = SITE.resolve().and_then(|address| {
        if let Some(original) = SITE.original_target() {
            ORIGINAL.store(original, Ordering::Release);
        }
        let ours: [u8; CALL_LEN] = call_bytes(address, draw_view_model as DrawFn as usize);
        SITE.put(wanted, ours)
    });
    match result {
        Ok(wrote) => {
            COMPLAINED.store(false, Ordering::Relaxed);
            REDIRECTED.store(wanted, Ordering::Relaxed);
            if wrote {
                unsafe {
                    crate::debug::report(&format!(
                        "gun_fov: R_DrawViewModel {} ({} hw.dll)",
                        if wanted {
                            "now runs under the gun's projection"
                        } else {
                            "is called straight again"
                        },
                        SITE.build_name().unwrap_or("unknown")
                    ))
                };
            }
        }
        Err(why) => {
            REDIRECTED.store(false, Ordering::Relaxed);
            if wanted && !COMPLAINED.swap(true, Ordering::Relaxed) {
                crate::commands::console_notice(&format!("{NAME} not applied -- {why}\n"));
                unsafe { crate::debug::report(&format!("gun_fov: {NAME} not applied -- {why}")) };
            }
        }
    }
}

/// A `ds_debug_status` line, or `None` while off and never used.
pub fn status_line() -> Option<String> {
    let fov = f32::from_bits(GUN_FOV.load(Ordering::Relaxed));
    if fov == 0.0 && !TOUCHED.load(Ordering::Relaxed) {
        return None;
    }
    if fov == 0.0 {
        return Some(format!("{NAME} = 0 -- the gun on the view's FOV (stock)"));
    }
    if !REDIRECTED.load(Ordering::Relaxed) || GL_MISSING.load(Ordering::Relaxed) {
        return Some(format!("{NAME} = {fov} (NOT applied -- see the log)"));
    }
    let view = f32::from_bits(LAST_VIEW_FOV.load(Ordering::Relaxed));
    Some(format!(
        "{NAME} = {fov} -- gun drawn at {fov}{}, view last {view:.1} across{} ({} hw.dll)",
        if WIDENS.load(Ordering::Relaxed) {
            " (widened as gl_widescreen_yfov does)"
        } else {
            ""
        },
        if LAST_ZOOMED.load(Ordering::Relaxed) {
            ", scope zoomed in: gun drawn as stock"
        } else {
            ""
        },
        SITE.build_name().unwrap_or("unknown")
    ))
}

#[cfg(target_arch = "x86")]
mod gl {
    use std::sync::OnceLock;
    use std::sync::atomic::Ordering;

    use crate::opengl::{GL_PROJECTION, in_matrix_mode, kept};

    const GL_PROJECTION_MATRIX: u32 = 0x0ba7;

    type GetFloatvFn = unsafe extern "system" fn(u32, *mut f32);
    type LoadMatrixfFn = unsafe extern "system" fn(*const f32);

    pub(super) struct Gl {
        get_floatv: GetFloatvFn,
        load_matrixf: LoadMatrixfFn,
    }

    impl Gl {
        /// Runs `draw` with the projection's focal terms set for a gun FOV
        /// of `fov`, then puts the view's projection back. Draws on the
        /// view's own when the projection is not a perspective or the
        /// matrix-mode calls cannot be had.
        pub(super) unsafe fn with_gun_projection(
            &self,
            fov: f32,
            widens: bool,
            draw: impl FnOnce(),
        ) {
            // Safety: the caller's (engine thread, context current); 16
            // floats for the 4x4 matrix.
            let view = unsafe {
                in_matrix_mode(GL_PROJECTION, || {
                    let mut view = [0f32; 16];
                    (self.get_floatv)(GL_PROJECTION_MATRIX, view.as_mut_ptr());
                    super::LAST_VIEW_FOV.store(super::fov_of(view[0]).to_bits(), Ordering::Relaxed);
                    let zoomed = super::scope_zoomed((view[0], view[5]), widens);
                    super::LAST_ZOOMED.store(zoomed, Ordering::Relaxed);
                    if zoomed {
                        return None;
                    }
                    let (sx, sy) = super::gun_scale(fov, (view[0], view[5]), widens)?;
                    let mut gun = view;
                    gun[0] = sx;
                    gun[5] = sy;
                    (self.load_matrixf)(gun.as_ptr());
                    Some(view)
                })
            };
            draw();
            if let Ok(Some(view)) = view {
                // Ignored: the read above loaded the matrix-mode calls, and
                // they stay kept, so this cannot fail.
                // Safety: the caller's; the matrix read above.
                let _ =
                    unsafe { in_matrix_mode(GL_PROJECTION, || (self.load_matrixf)(view.as_ptr())) };
            }
        }
    }

    static GL: OnceLock<Gl> = OnceLock::new();

    pub(super) fn get() -> Result<&'static Gl, String> {
        kept(&GL, || {
            let proc = crate::opengl::export;
            // Safety: the exported functions' own signatures (stdcall).
            unsafe {
                Ok(Gl {
                    get_floatv: std::mem::transmute::<usize, GetFloatvFn>(proc(c"glGetFloatv")?),
                    load_matrixf: std::mem::transmute::<usize, LoadMatrixfFn>(proc(
                        c"glLoadMatrixf",
                    )?),
                })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `R_SetupGL`'s scales for a horizontal FOV `fov` across a `w` x `h`
    /// view, as the engine works them out without widening.
    fn engine_scale(fov: f32, w: f32, h: f32) -> (f32, f32) {
        let sx = 1.0 / (fov.to_radians() / 2.0).tan();
        (sx, sx * w / h)
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4
    }

    #[test]
    fn each_build_pins_the_call_behind_the_only_client_draws_test() {
        crate::hw_call_site::check_builds(&BUILDS);
        for build in &BUILDS {
            let t: Vec<&str> = build.pattern.split_whitespace().collect();
            assert_eq!(t[0], "E8", "{}: call R_RenderScene", build.name);
            // `jne +0x0a` skips this call and R_PolyBlend's, nothing else.
            assert_eq!(&t[build.at - 2..build.at], &["75", "0A"], "{}", build.name);
            assert_eq!(
                t[build.at + CALL_LEN],
                "E8",
                "{}: call R_PolyBlend",
                build.name
            );
            assert_eq!(t.len(), build.at + 2 * CALL_LEN, "{}", build.name);
        }
    }

    #[test]
    fn the_view_s_own_fov_gives_the_view_s_own_projection() {
        for (w, h) in [(1920.0, 1080.0), (1024.0, 768.0), (1280.0, 1024.0)] {
            for fov in [60.0, 90.0, 110.0] {
                let view = engine_scale(fov, w, h);
                let gun = gun_scale(fov, view, false).unwrap();
                assert!(close(gun, view), "{fov} at {w}x{h}: {gun:?} vs {view:?}");
            }
        }
    }

    #[test]
    fn widescreen_yfov_keeps_a_4_3_view_s_height() {
        // gl_widescreen_yfov 1 at 16:9: fov 90 is a 4:3 view's 90 widened,
        // so the vertical scale is a 4:3 view's at 90: 1 / (tan 45 * 3/4).
        let view = engine_scale(106.26, 1920.0, 1080.0);
        let (sx, sy) = gun_scale(90.0, view, true).unwrap();
        assert!((sy - 4.0 / 3.0).abs() < 1e-4, "{sy}");
        assert!(
            (sy / sx - 16.0 / 9.0).abs() < 1e-4,
            "aspect kept: {}",
            sy / sx
        );
        // At 4:3 and narrower nothing widens.
        for (w, h) in [(1024.0, 768.0), (1280.0, 1024.0)] {
            let view = engine_scale(90.0, w, h);
            assert!(close(gun_scale(90.0, view, true).unwrap(), view), "{w}x{h}");
        }
    }

    #[test]
    fn a_wider_gun_fov_draws_the_gun_smaller() {
        let view = engine_scale(90.0, 1920.0, 1080.0);
        let wide = gun_scale(110.0, view, false).unwrap();
        let narrow = gun_scale(70.0, view, false).unwrap();
        assert!(wide.0 < view.0 && wide.1 < view.1);
        assert!(narrow.0 > view.0 && narrow.1 > view.1);
        assert!((fov_of(wide.0) - 110.0).abs() < 1e-3);
    }

    #[test]
    fn a_projection_that_is_not_a_perspective_is_left_alone() {
        for view in [
            (0.0, 1.0),
            (1.0, -1.0),
            (f32::NAN, 1.0),
            (1.0, f32::INFINITY),
        ] {
            assert_eq!(gun_scale(90.0, view, false), None, "{view:?}");
        }
    }

    #[test]
    fn a_clamped_value_is_applied_at_once() {
        // At 90, typing 200 or -1 changes the gun now, not a frame later.
        let high = step_for(200.0, 90.0);
        assert_eq!((high.fov, high.clamped, high.apply), (MAX_FOV, true, true));
        let low = step_for(-1.0, 90.0);
        assert_eq!((low.fov, low.clamped, low.apply), (0.0, true, true));
        // The rewritten cvar then arrives and changes nothing.
        assert!(!step_for(MAX_FOV, MAX_FOV).apply);
        assert!(!step_for(0.0, 0.0).apply);
        // A live change between two set values applies.
        assert!(step_for(110.0, 70.0).apply);
    }

    /// The scales of a square view, which nothing widens.
    fn square(sx: f32) -> (f32, f32) {
        (sx, sx)
    }

    /// `m[0]` for a horizontal FOV of `fov`.
    fn sx_of(fov: f32) -> f32 {
        1.0 / (fov.to_radians() / 2.0).tan()
    }

    #[test]
    fn a_zoomed_scope_draws_the_gun_as_stock() {
        // The scope's 20, drawn at 20, or widened a little for 16:9.
        assert!(follows_view(20, square(sx_of(20.0)), false));
        assert!(follows_view(20, square(sx_of(26.4)), false));
        // A scope of another rifle's zoom.
        assert!(follows_view(45, square(sx_of(45.0)), false));
    }

    #[test]
    fn unzoomed_the_gun_keeps_its_set_fov() {
        // The HUD at 90: no zoom, whatever the view.
        for view in [90.0, 106.26, 110.0, 20.0] {
            assert!(!follows_view(90, square(sx_of(view)), false), "{view}");
        }
        // HLAE's mirv_fov holds the world at 90 while the HUD zooms: the
        // world does not zoom, so neither does the gun.
        assert!(!follows_view(20, square(sx_of(90.0)), false));
        assert!(!follows_view(20, square(sx_of(110.0)), false));
        // The HUD a frame ahead of the drawn zoom.
        assert!(!follows_view(20, square(sx_of(88.0)), false));
    }

    #[test]
    fn a_projection_that_is_not_a_perspective_is_not_a_zoom() {
        for sx in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(!follows_view(20, square(sx), false), "{sx}");
        }
    }

    #[test]
    fn values_clamp_to_the_engine_s_fov_limits() {
        assert_eq!(fov_for(0.0), (0.0, false));
        assert_eq!(fov_for(75.0), (75.0, false));
        assert_eq!(fov_for(MIN_FOV), (MIN_FOV, false));
        assert_eq!(fov_for(MAX_FOV), (MAX_FOV, false));
        assert_eq!(fov_for(5.0), (MIN_FOV, true));
        assert_eq!(fov_for(200.0), (MAX_FOV, true));
        assert_eq!(fov_for(-1.0), (0.0, true));
        assert_eq!(fov_for(f32::NAN), (0.0, true));
        assert_eq!(fov_for(f32::INFINITY), (0.0, true));
    }
}
