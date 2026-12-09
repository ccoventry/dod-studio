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
//! view of the same height, widened for the screen (`hw+0x244d90`). The
//! gun's FOV is fixed: a zoom (binoculars, a scope) narrows the world but
//! not the gun.
//!
//! The models are fixed-function GL on both builds (the Anniversary's GLSL
//! is the world's surfaces only), so the matrix is what the gun is drawn
//! with.
//!
//! `tools/verify_gun_fov_offsets.py` checks each build's signature against
//! both installs' `hw.dll` (and the 2017 build's, given its DLLs): that the
//! call is the only one to a function that reads `r_drawviewmodel`, behind
//! the `onlyClientDraws` test.

#![cfg_attr(not(target_arch = "x86"), allow(dead_code, unused_imports))]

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
    let mut tan_across = (fov.to_radians() / 2.0).tan();
    if widens && aspect > WIDEN_ABOVE {
        tan_across *= aspect / WIDEN_ABOVE;
    }
    let sx = 1.0 / tan_across;
    Some((sx, sx * aspect))
}

/// The horizontal FOV, in degrees, of a projection whose `m[0]` is `sx`.
fn fov_of(sx: f32) -> f32 {
    2.0 * (1.0 / sx).atan().to_degrees()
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
fn widens() -> bool {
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
    }
    if SEEN.load(Ordering::Relaxed) == raw.to_bits() {
        return;
    }
    SEEN.store(raw.to_bits(), Ordering::Relaxed);
    let (fov, clamped) = fov_for(raw);
    if clamped {
        crate::commands::console_print(&format!(
            "{NAME} takes 0 (the view's own) or {MIN_FOV} to {MAX_FOV}; {raw} gives {fov}\n"
        ));
        // The cvar then reads the value in effect; the next frame applies it.
        if let Ok(line) = std::ffi::CString::new(format!("{NAME} {fov}")) {
            engine::client_cmd(&line);
        }
        return;
    }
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
                crate::commands::console_print(&format!("{NAME}: not applied -- {why}\n"));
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
        "{NAME} = {fov} -- gun drawn at {fov}{}, view last {view:.1} across ({} hw.dll)",
        if WIDENS.load(Ordering::Relaxed) {
            " (widened as gl_widescreen_yfov does)"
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

    const GL_MATRIX_MODE: u32 = 0x0ba0;
    const GL_PROJECTION_MATRIX: u32 = 0x0ba7;
    const GL_PROJECTION: u32 = 0x1701;

    type GetIntegervFn = unsafe extern "system" fn(u32, *mut i32);
    type GetFloatvFn = unsafe extern "system" fn(u32, *mut f32);
    type MatrixModeFn = unsafe extern "system" fn(u32);
    type LoadMatrixfFn = unsafe extern "system" fn(*const f32);

    pub(super) struct Gl {
        get_integerv: GetIntegervFn,
        get_floatv: GetFloatvFn,
        matrix_mode: MatrixModeFn,
        load_matrixf: LoadMatrixfFn,
    }

    impl Gl {
        /// Loads `matrix` into `GL_PROJECTION`, leaving the matrix mode as
        /// it was.
        unsafe fn load_projection(&self, matrix: &[f32; 16]) {
            // Safety: the caller's (engine thread, context current).
            unsafe {
                let mut mode: i32 = GL_PROJECTION as i32;
                (self.get_integerv)(GL_MATRIX_MODE, &mut mode);
                (self.matrix_mode)(GL_PROJECTION);
                (self.load_matrixf)(matrix.as_ptr());
                if mode != GL_PROJECTION as i32 {
                    (self.matrix_mode)(mode as u32);
                }
            }
        }

        /// Runs `draw` with the projection's focal terms set for a gun FOV
        /// of `fov`, then puts the view's projection back. Draws on the
        /// view's own when the projection is not a perspective.
        pub(super) unsafe fn with_gun_projection(
            &self,
            fov: f32,
            widens: bool,
            draw: impl FnOnce(),
        ) {
            let mut view = [0f32; 16];
            // Safety: the caller's; 16 floats for the 4x4 matrix.
            unsafe { (self.get_floatv)(GL_PROJECTION_MATRIX, view.as_mut_ptr()) };
            let Some((sx, sy)) = super::gun_scale(fov, (view[0], view[5]), widens) else {
                draw();
                return;
            };
            super::LAST_VIEW_FOV.store(super::fov_of(view[0]).to_bits(), Ordering::Relaxed);
            let mut gun = view;
            gun[0] = sx;
            gun[5] = sy;
            // Safety: the caller's.
            unsafe { self.load_projection(&gun) };
            draw();
            // Safety: the caller's.
            unsafe { self.load_projection(&view) };
        }
    }

    static GL: OnceLock<Gl> = OnceLock::new();

    fn load() -> Result<Gl, String> {
        let proc = crate::opengl::export;
        // Safety: the exported functions' own signatures (stdcall).
        unsafe {
            Ok(Gl {
                get_integerv: std::mem::transmute::<usize, GetIntegervFn>(proc(c"glGetIntegerv")?),
                get_floatv: std::mem::transmute::<usize, GetFloatvFn>(proc(c"glGetFloatv")?),
                matrix_mode: std::mem::transmute::<usize, MatrixModeFn>(proc(c"glMatrixMode")?),
                load_matrixf: std::mem::transmute::<usize, LoadMatrixfFn>(proc(c"glLoadMatrixf")?),
            })
        }
    }

    pub(super) fn get() -> Result<&'static Gl, String> {
        if let Some(gl) = GL.get() {
            return Ok(gl);
        }
        let loaded = load()?;
        let _ = GL.set(loaded);
        GL.get().ok_or_else(|| "GL functions not kept".to_string())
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
