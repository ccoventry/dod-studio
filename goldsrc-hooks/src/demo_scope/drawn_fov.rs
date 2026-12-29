//! When the scope draws in a demo: when the frame is drawn zoomed.
//!
//! `DrawTriApiScope` draws only once "the zoom has settled": the HUD's FOV
//! (`gHUD.m_iFOV`, `client+0x1082e4`, what the quads are sized for) must
//! equal `in_fov` (`client+0x18a85c`), which `CHud::UpdateClientData`
//! (`+0x3a2aa`) copies from the engine's client data at the start of the
//! frame, before `Think` works out this frame's FOV. In a demo neither is
//! reliably the FOV the frame is drawn with:
//!
//! - `2021draft-rd1-harrington-axis` (#933): the HUD has the zoom (20) a
//!   frame before the frame is drawn zoomed; `in_fov` follows the drawn FOV
//!   there, so the test holds the scope back, as it should.
//! - `wsod25_ply2_m1_h2_m00cat` (anzio, 300 fps capture): the frame is
//!   drawn zoomed 3 or 4 frames (one recorded frame) before `in_fov`
//!   catches up, so every scope-in starts with zoomed frames and no scope.
//!   At 60 fps that shows on the scope-ins whose zoom lands between two
//!   captured frames' worth of recorded frames, not on the others.
//!
//! - HLTV, in-eye: the HUD takes the watched player's FOV from the `HLTV`
//!   message, while `in_fov` keeps the spectator's 90, so the two never meet
//!   and the scope would never draw. With the test gone, the first frame of
//!   a scope-in, which has the HUD's zoom and is still drawn at 90, showed a
//!   tiny scope in a black screen (#1738).
//!
//! So in every demo the test's `in_fov` read (`fld [in_fov]` at the
//! function's entry, `+0x46696`, its only reader) is pointed at
//! [`DRAWN_FOV`], which [`measure`] fills just before the scope is drawn:
//! the HUD's FOV when the frame is drawn zoomed, measured from the engine's
//! own projection (`WorldToScreen`), and 0 (no match) when it isn't. The
//! scope then never draws on a frame drawn unzoomed, whichever of the two
//! values runs late. (A zoomed frame can still go without it: once the HUD
//! has left the zoom, the client's own test for a FOV under 90 ends it.)

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};

use crate::engine;
use crate::gun_fov::{widening, widens};
use crate::scan;

/// `DrawTriApiScope`'s entry (`+0x46696`): `fld [in_fov]; push ebx; push
/// ebp; push esi; mov esi, ecx; push edi; mov bl, 1; mov eax, [esi+0x14];
/// mov [esp+0x10], eax; call ftol; mov edi, [gHUD.m_iFOV]; lea ecx,
/// [esp+0x54]`.
const ENTRY_PATTERN: &str = "D9 05 ?? ?? ?? ?? 53 55 56 8B F1 57 B3 01 8B 46 14 \
                             89 44 24 10 E8 ?? ?? ?? ?? 8B 3D ?? ?? ?? ?? 8D 4C 24 54";
/// The `fld [in_fov]` operand: the value the HUD's FOV is compared with.
const IN_FOV_OPERAND_AT: usize = 2;
/// The `mov edi, [gHUD.m_iFOV]` operand.
const HUD_FOV_OPERAND_AT: usize = 28;

/// The FOV the test compares the HUD's with, as f32 bits, read in place.
static DRAWN_FOV: [AtomicU32; 1] = [const { AtomicU32::new(0) }; 1];
/// The read's stock operand (`in_fov`), kept before the first patch.
static STOCK_IN_FOV: [AtomicU32; 1] = [const { AtomicU32::new(0) }; 1];
static ENTRY_ADDRESS: AtomicUsize = AtomicUsize::new(0);
static ENTRY_SCANNED_BASE: AtomicUsize = AtomicUsize::new(0);
/// `gHUD.m_iFOV`'s address, from the entry's own operand.
static HUD_FOV_ADDRESS: AtomicUsize = AtomicUsize::new(0);
/// The last value [`measure`] wrote, for `status_line`.
static LAST: AtomicI32 = AtomicI32::new(-1);

/// The start of [`ENTRY_PATTERN`] in the loaded `client.dll`.
fn entry_site() -> Result<usize, String> {
    let base = engine::client_module_base().ok_or("client.dll is not loaded yet")?;
    if ENTRY_SCANNED_BASE.load(Ordering::Acquire) == base {
        let cached = ENTRY_ADDRESS.load(Ordering::Acquire);
        if cached != 0 {
            return Ok(cached);
        }
    }
    // Safety: a mapped module, for the session.
    let found = unsafe { scan::find_unique(base, ENTRY_PATTERN) }
        .map_err(|why| format!("could not find the scope's FOV reads -- {why}"))?;
    // Safety: inside the pattern just matched, so mapped code.
    let hud_fov =
        unsafe { std::ptr::read_unaligned((found + HUD_FOV_OPERAND_AT) as *const u32) } as usize;
    HUD_FOV_ADDRESS.store(hud_fov, Ordering::Release);
    ENTRY_ADDRESS.store(found, Ordering::Release);
    ENTRY_SCANNED_BASE.store(base, Ordering::Release);
    Ok(found)
}

/// `gHUD.m_iFOV`'s address (the zoom DoD's scope is drawn for), scanning
/// `client.dll` the first time. Read only: nothing is patched.
pub(crate) fn hud_fov_address() -> Result<usize, String> {
    entry_site()?;
    match HUD_FOV_ADDRESS.load(Ordering::Acquire) {
        0 => Err("the HUD's FOV operand is empty".to_string()),
        at => Ok(at),
    }
}

/// Points the test's `in_fov` read at [`DRAWN_FOV`] (`drawn`, a demo)
/// or back at `in_fov`. Returns whether it wrote.
pub(super) fn point(drawn: bool) -> Result<bool, String> {
    super::point_operands(
        entry_site()?,
        &[IN_FOV_OPERAND_AT],
        &DRAWN_FOV,
        &STOCK_IN_FOV,
        drawn,
        "the scope's zoom-settled FOV read",
    )
}

/// Whether a frame whose projection reaches `drawn_tan` (`tan` of half its
/// horizontal FOV) is drawn zoomed to the HUD's `hud_fov`: nearer, in
/// tangent terms, to the zoom than to an unzoomed 90, both drawn `widening`
/// times wider for the screen (`gun_fov::widening`). An unzoomed frame can be
/// wider still (HLAE's `mirv_fov 105`). `ds_view_gun_fov` asks the same of
/// the gun's frame (#1407).
pub(crate) fn drawn_zoomed(hud_fov: i32, drawn_tan: f32, widening: f32) -> bool {
    if !(1..90).contains(&hud_fov) || !drawn_tan.is_finite() || drawn_tan <= 0.0 {
        return false;
    }
    let hud_tan = (hud_fov as f32 / 2.0).to_radians().tan();
    // The geometric midpoint of hud_tan and tan(45) = 1, widened.
    drawn_tan * drawn_tan < hud_tan * widening * widening
}

/// `tan` of half the drawn frame's horizontal and vertical FOV, from where the
/// engine's projection puts a point 45 degrees to the right of the view and 45
/// degrees above it.
fn drawn_tans() -> Option<(f32, f32)> {
    let engfuncs = engine::engfuncs()?;
    let studio = engine::engine_studio()?;
    let tri = engfuncs.p_tri_api;
    if tri.is_null() {
        return None;
    }
    let (mut origin, mut up, mut right, mut forward) = ([0f32; 3], [0f32; 3], [0f32; 3], [0f32; 3]);
    // Safety: the engine's own accessor, writing three floats into each.
    unsafe {
        (studio.get_view_info)(
            origin.as_mut_ptr(),
            up.as_mut_ptr(),
            right.as_mut_ptr(),
            forward.as_mut_ptr(),
        )
    };
    let point: [f32; 3] =
        std::array::from_fn(|k| origin[k] + forward[k] * 8.0 + right[k] * 8.0 + up[k] * 8.0);
    let mut screen = [0f32; 3];
    // Safety: the engine's TriAPI, three floats in and out, on its thread.
    let behind = unsafe { ((*tri).world_to_screen)(point.as_ptr(), screen.as_mut_ptr()) } != 0;
    // The point is at x = 1 / tan(half FOV) on the screen (-1..1), and y the
    // same of the vertical one.
    (!behind && screen[0] > 0.0 && screen[1] > 0.0).then(|| (1.0 / screen[0], 1.0 / screen[1]))
}

/// The FOV the HUD's is compared with for a frame whose projection reaches
/// `drawn`, `tan` of half its FOV across and up, on a screen the engine
/// `widens` for ([`crate::gun_fov::widens`]): the HUD's own when the frame is
/// drawn zoomed, 0 when it isn't. A frame that can't be measured is compared
/// with `in_fov`, as the stock test does, or passes where `in_fov` is no guide
/// (`None`: HLTV, where it stays at the spectator's 90).
fn compared_fov(
    hud_fov: i32,
    drawn: Option<(f32, f32)>,
    widens: bool,
    in_fov: impl FnOnce() -> Option<i32>,
) -> i32 {
    let zoomed =
        |(across, up): (f32, f32)| drawn_zoomed(hud_fov, across, widening(across / up, widens));
    match drawn {
        Some(tans) if zoomed(tans) => hud_fov,
        Some(_) => 0,
        None => in_fov().unwrap_or(hud_fov),
    }
}

/// Fills [`DRAWN_FOV`] for this frame, just before the client draws the
/// scope. Only while the read points at it (a demo, the setting on).
pub(super) fn measure() {
    let at = ENTRY_ADDRESS.load(Ordering::Acquire);
    let hud = HUD_FOV_ADDRESS.load(Ordering::Acquire);
    if at == 0 || hud == 0 {
        return;
    }
    // Safety: inside the scanned entry, mapped code.
    let present = unsafe { std::ptr::read_unaligned((at + IN_FOV_OPERAND_AT) as *const u32) };
    if present != &DRAWN_FOV[0] as *const AtomicU32 as usize as u32 {
        return;
    }
    // Safety: `gHUD.m_iFOV`, the client's own data, read on its thread.
    let hud_fov = unsafe { std::ptr::read_unaligned(hud as *const i32) };
    let fov = compared_fov(hud_fov, drawn_tans(), widens(), || {
        if !crate::anim_fix::pov_demo_playing() {
            return None;
        }
        let stock = STOCK_IN_FOV[0].load(Ordering::Acquire) as usize;
        // Safety: `in_fov`, the client's own float, kept from the stock
        // operand.
        (stock != 0).then(|| unsafe { std::ptr::read_unaligned(stock as *const f32) } as i32)
    });
    DRAWN_FOV[0].store((fov as f32).to_bits(), Ordering::Relaxed);
    LAST.store(fov, Ordering::Relaxed);
}

/// For `status_line`.
pub(super) fn describe_last() -> String {
    match LAST.load(Ordering::Relaxed) {
        -1 => "zoom read from the game".to_string(),
        0 => "last frame drawn unzoomed".to_string(),
        fov => format!("last frame drawn zoomed to {fov}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tan_of(fov: f32) -> f32 {
        (fov / 2.0).to_radians().tan()
    }

    /// How much wider than 4:3 the screens are: 4:3, 16:9, 21:9 and 32:9.
    const SCREENS: [f32; 4] = [1.0, 4.0 / 3.0, 1.75, 8.0 / 3.0];

    #[test]
    fn the_operands_follow_their_opcodes() {
        let t: Vec<&str> = ENTRY_PATTERN.split_whitespace().collect();
        assert_eq!(&t[IN_FOV_OPERAND_AT - 2..IN_FOV_OPERAND_AT], &["D9", "05"]);
        assert_eq!(
            &t[HUD_FOV_OPERAND_AT - 2..HUD_FOV_OPERAND_AT],
            &["8B", "3D"]
        );
        for at in [IN_FOV_OPERAND_AT, HUD_FOV_OPERAND_AT] {
            assert!(t[at..at + 4].iter().all(|b| *b == "??"), "operand at {at}");
        }
        assert_ne!(t[0], "??", "find_unique refuses a leading wildcard");
    }

    #[test]
    fn a_zoomed_frame_draws_the_scope() {
        // As wide as the FOV says, or widened (`gl_widescreen_yfov 1`).
        for hud in [20, 25, 40, 55] {
            for wide in SCREENS {
                let drawn = tan_of(hud as f32) * wide;
                assert!(drawn_zoomed(hud, drawn, wide), "{hud}, {wide} times wider");
            }
        }
    }

    #[test]
    fn an_unzoomed_frame_holds_it_back() {
        // #933: the HUD has the zoom while the frame is still drawn at 90, or
        // at 105 under mirv_fov, widened or not.
        for hud in [20, 25, 40, 55] {
            for drawn in [tan_of(90.0), tan_of(105.0)] {
                for wide in SCREENS {
                    let zoomed = drawn_zoomed(hud, drawn * wide, wide);
                    assert!(!zoomed, "{hud} on {drawn}, {wide} times wider");
                }
            }
        }
        // DoD's own zoom, at a mirv_fov that isn't widened with the rest.
        assert!(!drawn_zoomed(20, tan_of(105.0), 8.0 / 3.0));
    }

    #[test]
    fn a_wide_screen_is_measured_from_the_frame() {
        // 32:9 with `gl_widescreen_yfov 1`: a zoom to 20 keeps the height a
        // 4:3 view has at 20.
        let (across, up) = (tan_of(20.0) * 8.0 / 3.0, tan_of(20.0) * 0.75);
        assert_eq!(compared_fov(20, Some((across, up)), true, || None), 20);
        // With it off the FOV is across the width.
        let (across, up) = (tan_of(20.0), tan_of(20.0) * 9.0 / 32.0);
        assert_eq!(compared_fov(20, Some((across, up)), false, || None), 20);
    }

    #[test]
    fn a_scope_in_waits_for_the_first_zoomed_frame() {
        // #1738: the watched player's zoom reaches the HUD while the frame
        // is still drawn at 90. No `in_fov` here, as in an HLTV demo.
        let drawn = [90.0, 90.0, 20.0, 20.0, 90.0];
        let hud = [90, 20, 20, 20, 90];
        let shown: Vec<bool> = std::iter::zip(hud, drawn)
            .map(|(hud, fov)| {
                // The client's own two tests: a zoom on the HUD, and a match.
                (1..90).contains(&hud)
                    && compared_fov(hud, Some((tan_of(fov), tan_of(fov))), false, || None) == hud
            })
            .collect();
        assert_eq!(shown, [false, false, true, true, false]);
    }

    #[test]
    fn a_frame_that_cannot_be_measured_goes_by_the_kind_of_demo() {
        // A POV demo: the stock test's `in_fov`.
        assert_eq!(compared_fov(20, None, false, || Some(90)), 90);
        assert_eq!(compared_fov(20, None, false, || Some(20)), 20);
        // HLTV has none to go by: the scope draws rather than never.
        assert_eq!(compared_fov(20, None, false, || None), 20);
    }

    #[test]
    fn no_zoom_on_the_hud_draws_nothing() {
        for hud in [0, 90, 105, -3] {
            assert!(!drawn_zoomed(hud, tan_of(20.0), 1.0), "{hud}");
        }
        for bad in [0.0, -0.2, f32::NAN, f32::INFINITY] {
            assert!(!drawn_zoomed(20, bad, 1.0), "{bad}");
        }
    }
}
