//! `ds_hud_overview_in_pov`: DoD's overview map draws in POV demos too (#897),
//! the minimap (`_cl_minimap 2`) and the full map (`_cl_minimap 1`), alive and
//! while the recorder is dead and watches a teammate. Off by default: stock
//! playback shows no map there, and every change to a demo's picture is opt-in
//! (#1822).
//!
//! Whether a map shows, and which, is the viewer's `_cl_minimap`. The
//! recorder's own `+map` presses change it as they always did in playback
//! (`pov_map_keys.rs`, which can drop them).
//!
//! It shows on screen, so OBS mode records it. While HLAE records
//! (`hlae_recording.rs`) a POV demo has no map, whatever the setting says:
//! HLAE drops the depth clear the map's view needs, which normally loses the
//! map from an HLTV demo's clips too, but not all of it. On the
//! pre-Anniversary build `mirv_movie_separate_hud 1` recorded an HLTV demo's
//! overview stretched over the whole picture, and the full map left its flag
//! icons over the world (#897).
//!
//! ## Why a POV demo shows no map
//!
//! `client.dll` draws the map in a second render view. Its `V_CalcRefdef`
//! sets `ref_params_s.nextView` to 1 whenever `CHud::OverviewMapMode` (that
//! is `_cl_minimap`, while the renderer is hardware and the FOV is 90) is
//! non-zero, for a living player (`V_CalcNormalRefdef`, `client+0x4f47f`) and
//! a spectator (`client+0x51365`) alike. On the second call it shrinks the
//! viewport to the map's rect and `HUD_DrawTransparentTriangles`
//! (`client+0x4c830`) draws the map in that view. Nothing in `client.dll`
//! asks whether the player is a spectator or HLTV.
//!
//! The gate is in `hw.dll`'s `V_RenderView`. In POV playback, right after the
//! first `ClientDLL_CalcRefdef`, it calls the demo view override (see
//! `pov_live_bob.rs`), which copies the recorded `ref_params_s` over the live
//! one, `nextView` included, and then stores **0** into `nextView`:
//!
//! ```text
//!     pre-Anniversary   hw.dll+0xc20c3   mov [ebp-0x14], esi      ; esi = 0
//!     25th Anniversary  hw.dll+0x231c86  mov dword [ebp-0xc], 0
//! ```
//!
//! (`ref_params_s` sits at `ebp-0xf4` / `ebp-0xec`; `nextView` is its
//! `+0xe0`.) So the loop never makes the map view. HLTV playback skips the
//! override (the engine's spectator flag) and live play records instead, so
//! both keep the client's `nextView` and draw the map.
//!
//! ## The change
//!
//! With the setting on, that store writes the `nextView` the live
//! `V_CalcRefdef` worked out this frame ([`after_calc_refdef`]) instead of 0:
//! the viewer's `_cl_minimap` decides, not the recording. The span becomes a
//! jump to a stub that reproduces it with that value. Installed the first time
//! the setting is on, and it stays: back at 0 the stub stores 0, as the game
//! does. `tools/verify_overview_in_pov_offsets.py` re-derives both builds'
//! spans. The 2017 build (7561) gets the change only if the pre-Anniversary
//! pattern finds its place there too; else the setting refuses, with a line in
//! the console, as on any engine it doesn't know.
//!
//! ## The map view's own call
//!
//! The override copies the recorded `paused`, `intermission` and `spectator`
//! over the live ones too, and `V_CalcRefdef` picks its branch from them: with
//! `paused` or `intermission` set it returns with `nextView` as it was. The
//! recorded view is a frame behind the live client, so on the frame that ends
//! a recorded match pause the main view asks for a map and the map view's own
//! call would then see `paused`, leave `nextView` at 1, and the engine's loop,
//! which runs while `nextView` is set, would never end. Stock never gets
//! there: it cancels the view in a POV demo, and elsewhere both calls see the
//! same struct. So the second call gets the three as the main view had them
//! ([`before_calc_refdef`]), and a map view that still asks for another one
//! is ended ([`after`]).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use crate::engine::{self, RefParamsPartial};
use crate::names::console_name;
use crate::scan;
use crate::setting::Setting;

pub const NAME: &str = console_name!("hud_overview_in_pov");

/// The cvar, or its default (off) when it could not be registered.
pub static SETTING: Setting = Setting::new(NAME, false);

/// One build's store of 0 into `nextView` after the demo view override.
struct Site {
    build: &'static str,
    pattern: &'static str,
    /// Where the stolen span starts in the pattern.
    span_at: usize,
    span_len: usize,
    /// Leading bytes of the span the stub copies as they are (instructions
    /// with no relative operand), before its own `nextView` store.
    keep: usize,
    /// `nextView`'s `ebp` displacement, as the span's store has it.
    frame_disp: u8,
}

#[rustfmt::skip]
const SITES: &[Site] = &[
    Site {
        build: "pre-Anniversary",
        //         mov [imm],ecx      mov [imm],edx      mov [ebp-14],esi lea edx,[ebp-F4]  push call
        pattern: "89 0D ?? ?? ?? ?? 89 15 ?? ?? ?? ?? 89 75 EC 8D 95 0C FF FF FF 52 E8",
        // `mov [imm], edx` and the store: the store alone is 3 bytes, and the
        // instruction after it is a branch target.
        span_at: 6,
        span_len: 9,
        keep: 6,
        frame_disp: 0xEC,
    },
    Site {
        build: "25th Anniversary",
        //         movss xmm3,[ebp-E0]        add esp,0C movss xmm1,[ebp-DC]        movss xmm2,[ebp-D8]        cvtps2pd mov dword [ebp-C],0     movss [imm],xmm1
        pattern: "F3 0F 10 9D 20 FF FF FF 83 C4 0C F3 0F 10 8D 24 FF FF FF F3 0F 10 95 28 FF FF FF 0F 5A C3 C7 45 F4 00 00 00 00 F3 0F 11 0D",
        span_at: 30,
        span_len: 7,
        keep: 0,
        frame_disp: 0xF4,
    },
];

/// What the stub stores into `nextView`: the live one while the setting is on,
/// else 0. The stub reads it by address.
static NEXT_VIEW: AtomicI32 = AtomicI32::new(0);
/// The `hw.dll` base the detour went into, 0 before.
static INSTALLED_BASE: AtomicUsize = AtomicUsize::new(0);
static GAVE_UP: AtomicBool = AtomicBool::new(false);

/// The states `V_CalcRefdef` branches on, as the frame's main view had them.
static LIVE_STATE: [AtomicI32; 3] = [const { AtomicI32::new(0) }; 3];

/// Views counted since the detour went in, for `ds_debug_status`.
static FIRST_VIEWS: AtomicUsize = AtomicUsize::new(0);
static SECOND_VIEWS: AtomicUsize = AtomicUsize::new(0);

/// One line for `ds_debug_status`, once the detour is in.
pub fn status_line() -> Option<String> {
    (INSTALLED_BASE.load(Ordering::Relaxed) != 0).then(|| {
        format!(
            "{NAME} = {}: {} main views and {} map views rendered since it went in",
            SETTING.on() as i32,
            FIRST_VIEWS.load(Ordering::Relaxed),
            SECOND_VIEWS.load(Ordering::Relaxed)
        )
    })
}

/// Whether a map the viewer's `_cl_minimap` asks for draws in a POV demo: the
/// setting is on, and this engine wasn't found to have no place for it.
pub fn shows() -> bool {
    SETTING.on() && !GAVE_UP.load(Ordering::Relaxed)
}

/// Called by `engine/client_exports.rs` right before `client.dll`'s
/// `V_CalcRefdef`, with whether the call is for the frame's main view
/// (`spectator_chase_pvs::is_main_view`). Gives a POV demo's map view the
/// states the main view was worked out in; see the module doc.
///
/// # Safety
///
/// `params` is the engine's `ref_params_s` for this view, or null.
pub unsafe fn before_calc_refdef(params: *mut RefParamsPartial, main_view: bool) {
    if params.is_null() || INSTALLED_BASE.load(Ordering::Relaxed) == 0 {
        return;
    }
    // Safety: the caller's.
    before(
        unsafe { &mut *params },
        main_view,
        crate::anim_fix::pov_demo_playing(),
    );
}

/// Keeps the main view's states, and puts them back for a POV demo's map view.
fn before(params: &mut RefParamsPartial, main_view: bool, pov_demo: bool) {
    if main_view {
        let state = [params.intermission, params.paused, params.spectator];
        for (slot, value) in LIVE_STATE.iter().zip(state) {
            slot.store(value, Ordering::Relaxed);
        }
    } else if pov_demo {
        let [intermission, paused, spectator] =
            std::array::from_fn(|i| LIVE_STATE[i].load(Ordering::Relaxed));
        params.intermission = intermission;
        params.paused = paused;
        params.spectator = spectator;
    }
}

/// Called right after `client.dll`'s `V_CalcRefdef`, with what
/// [`before_calc_refdef`] was told. Keeps the map view the main view asked
/// for, which the stub reads after the demo view override.
///
/// # Safety
///
/// `params` is the engine's `ref_params_s` for this view, or null.
pub unsafe fn after_calc_refdef(params: *mut RefParamsPartial, main_view: bool) {
    if params.is_null() || INSTALLED_BASE.load(Ordering::Relaxed) == 0 {
        return;
    }
    let playback = Playback {
        pov_demo: crate::anim_fix::pov_demo_playing(),
        on: SETTING.on(),
        hlae_records: crate::hlae_recording::on(),
    };
    // Safety: the caller's.
    let held_back = after(unsafe { &mut *params }, main_view, playback);
    if held_back {
        crate::pov_map_keys::map_held_back_from_recording();
    }
}

/// What [`after`] decides by.
#[derive(Clone, Copy)]
struct Playback {
    pov_demo: bool,
    /// [`SETTING`].
    on: bool,
    hlae_records: bool,
}

/// After the main view's call, keeps what the stub stores into the engine's
/// `nextView`: the map view the client asked for, or the game's own 0 while
/// the setting is off or HLAE records. The map view's own call leaves that
/// alone, and is ended if it still asks for another view in a POV demo: the
/// client never wants a third, and the engine's loop has no other way out.
///
/// True when a map that would show is held back from HLAE's recording.
fn after(params: &mut RefParamsPartial, main_view: bool, playback: Playback) -> bool {
    let Playback {
        pov_demo,
        on,
        hlae_records,
    } = playback;
    if !main_view {
        SECOND_VIEWS.fetch_add(1, Ordering::Relaxed);
        if pov_demo {
            params.next_view = 0;
        }
        return false;
    }
    FIRST_VIEWS.fetch_add(1, Ordering::Relaxed);
    let asked = params.next_view;
    let shown = if on && !hlae_records { asked } else { 0 };
    NEXT_VIEW.store(shown, Ordering::Relaxed);
    pov_demo && on && hlae_records && asked != 0
}

/// The stub: the kept bytes, `nextView = [value]`, then back past the span.
fn stub_code(kept: &[u8], frame_disp: u8, value: usize, back: usize) -> Vec<u8> {
    let mut code = kept.to_vec();
    code.push(0x50); // push eax
    code.push(0xA1); // mov  eax, [value]
    code.extend_from_slice(&(value as u32).to_le_bytes());
    code.extend_from_slice(&[0x89, 0x45, frame_disp]); // mov [ebp+disp8], eax
    code.push(0x58); // pop  eax
    code.push(0x68); // push back; ret
    code.extend_from_slice(&(back as u32).to_le_bytes());
    code.push(0xC3);
    code
}

fn install() -> Result<&'static str, String> {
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
        let span = found + site.span_at;
        // Safety: the scan matched these bytes.
        let kept = unsafe { std::slice::from_raw_parts(span as *const u8, site.keep) }.to_vec();
        let code = stub_code(
            &kept,
            site.frame_disp,
            &NEXT_VIEW as *const AtomicI32 as usize,
            span + site.span_len,
        );
        // Safety: the pattern pins the span to whole instructions, and nothing
        // branches into it (checked by the verify script on both builds).
        let detour = unsafe { crate::detour::install(span, site.span_len, &code) }?;
        unsafe {
            crate::debug::report(&format!(
                "overview_in_pov: nextView store at hw.dll+{:#x} now asks {NAME} (stub at {:#x})",
                span - base,
                detour.stub_address()
            ))
        };
        INSTALLED_BASE.store(base, Ordering::Release);
        return Ok(site.build);
    }
    Err(format!(
        "the nextView store wasn't found ({})",
        errors.join("; ")
    ))
}

/// Installs the detour the first time the setting is on, and says in the
/// console when this engine has no place for it. Every frame.
pub fn poll() {
    if INSTALLED_BASE.load(Ordering::Acquire) != 0
        || GAVE_UP.load(Ordering::Relaxed)
        || !SETTING.on()
    {
        return;
    }
    let line = match install() {
        Ok(build) => format!("overview_in_pov: {NAME} is on ({build} hw.dll)"),
        Err(why) => {
            GAVE_UP.store(true, Ordering::Relaxed);
            crate::commands::console_notice(&format!(
                "{NAME} can't work with this version of the game: POV demos show no overview map\n"
            ));
            format!("overview_in_pov: {NAME} not applied -- {why}")
        }
    };
    unsafe { crate::debug::report(&line) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(site: &Site) -> Vec<&'static str> {
        site.pattern.split_whitespace().collect()
    }

    #[test]
    fn each_span_ends_on_the_next_view_store() {
        for site in SITES {
            let t = tokens(site);
            let store = &t[site.span_at + site.keep..site.span_at + site.span_len];
            let disp = format!("{:02X}", site.frame_disp);
            match store {
                ["89", "75", d] => assert_eq!(*d, disp, "{}", site.build),
                ["C7", "45", d, "00", "00", "00", "00"] => assert_eq!(*d, disp, "{}", site.build),
                other => panic!("{}: {other:?} is not a store of 0", site.build),
            }
            assert!(site.span_len >= 5, "{}: room for a jump", site.build);
            assert!(t.len() > site.span_at + site.span_len, "{}", site.build);
        }
    }

    #[test]
    fn the_kept_bytes_do_not_start_with_a_relative_branch() {
        for site in SITES {
            let t = tokens(site);
            let kept = &t[site.span_at..site.span_at + site.keep];
            assert!(
                !matches!(kept.first(), Some(&"E8") | Some(&"E9") | Some(&"EB")),
                "{}",
                site.build
            );
        }
    }

    /// The tests below share the module's statics.
    static VIEWS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A POV demo on screen with the setting on.
    const SHOWS: Playback = Playback {
        pov_demo: true,
        on: true,
        hlae_records: false,
    };

    fn view(next_view: i32) -> RefParamsPartial {
        // Safety: numbers and raw pointers, for which all zeroes is a value.
        let mut params: RefParamsPartial = unsafe { std::mem::zeroed() };
        params.next_view = next_view;
        params
    }

    /// What the stub stores after a main view that asked for `asked`, and
    /// whether that is a map held back from a recording.
    fn main_view(asked: i32, playback: Playback) -> (i32, bool) {
        let held_back = after(&mut view(asked), true, playback);
        (NEXT_VIEW.load(Ordering::Relaxed), held_back)
    }

    /// #1822: off, the default, a POV demo's playback is the game's own.
    #[test]
    fn off_the_map_view_is_cancelled_as_the_game_does() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        let off = Playback { on: false, ..SHOWS };
        assert_eq!(main_view(1, off), (0, false));
        assert!(!SETTING.fallback.load(Ordering::Relaxed), "off by default");
    }

    #[test]
    fn on_the_viewers_own_map_setting_decides() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        assert_eq!(main_view(1, SHOWS).0, 1, "_cl_minimap asks for a map");
        assert_eq!(main_view(0, SHOWS).0, 0, "_cl_minimap 0, or zoomed in");
    }

    #[test]
    fn the_map_view_is_cancelled_while_hlae_records() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        let records = Playback {
            hlae_records: true,
            ..SHOWS
        };
        assert_eq!(main_view(1, records).0, 0);
    }

    #[test]
    fn a_map_held_back_from_a_recording_is_noted() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        let records = Playback {
            hlae_records: true,
            ..SHOWS
        };
        assert!(main_view(1, records).1);
        assert!(!main_view(0, records).1, "no map up");
        let off = Playback {
            on: false,
            ..records
        };
        assert!(!main_view(1, off).1, "it wouldn't show anyway");
        let hltv = Playback {
            pov_demo: false,
            ..records
        };
        assert!(!main_view(1, hltv).1, "HLAE's own doing");
    }

    #[test]
    fn the_map_views_own_call_leaves_the_kept_value_alone() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        assert_eq!(main_view(1, SHOWS).0, 1);
        assert!(!after(&mut view(0), false, SHOWS));
        assert_eq!(NEXT_VIEW.load(Ordering::Relaxed), 1);
    }

    /// The frame that ends a recorded pause: live unpaused, recorded paused.
    #[test]
    fn a_pov_demos_map_view_gets_the_main_views_state_back() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        let state = |p: &RefParamsPartial| (p.intermission, p.paused, p.spectator);
        for (pov_demo, expected) in [(true, (0, 0, 1)), (false, (1, 1, 0))] {
            let mut params = view(0);
            params.spectator = 1;
            before(&mut params, true, pov_demo);
            // The engine copies the recorded view over it.
            (params.intermission, params.paused, params.spectator) = (1, 1, 0);
            before(&mut params, false, pov_demo);
            assert_eq!(state(&params), expected, "POV demo: {pov_demo}");
        }
    }

    #[test]
    fn a_map_view_left_asking_is_ended_only_in_a_pov_demo() {
        let _views = lock_recover::lock_or_recover(&VIEWS);
        let mut params = view(1);
        after(&mut params, false, SHOWS);
        assert_eq!(params.next_view, 0);
        let hltv = Playback {
            pov_demo: false,
            ..SHOWS
        };
        let mut params = view(1);
        after(&mut params, false, hltv);
        assert_eq!(params.next_view, 1, "the game's own there");
    }

    /// The tests above hand [`before`] and [`after`] what these two ask for.
    /// Told no POV demo plays, the game freezes after a recorded pause; told
    /// HLAE doesn't record, the map gets into its clips (#897).
    #[test]
    fn both_calls_ask_about_the_demo_and_the_second_about_hlae() {
        let source = include_str!("overview_in_pov.rs");
        let body = |name: &str| {
            let (_, rest) = source.split_once(name).expect("the function");
            rest.split("\n}\n").next().expect("its body").to_string()
        };
        let before = body("pub unsafe fn before_calc_refdef(");
        assert!(before.contains("crate::anim_fix::pov_demo_playing()"));
        let after = body("pub unsafe fn after_calc_refdef(");
        for asked in [
            "pov_demo: crate::anim_fix::pov_demo_playing(),",
            "hlae_records: crate::hlae_recording::on(),",
            "crate::pov_map_keys::map_held_back_from_recording();",
        ] {
            assert!(after.contains(asked), "{asked}");
        }
    }

    #[test]
    fn the_stub_stores_the_value_and_jumps_back() {
        let code = stub_code(&[0x89, 0x15, 1, 2, 3, 4], 0xEC, 0x1111_1111, 0x2222_2222);
        assert_eq!(&code[..6], &[0x89, 0x15, 1, 2, 3, 4]);
        assert_eq!(&code[6..12], &[0x50, 0xA1, 0x11, 0x11, 0x11, 0x11]);
        assert_eq!(&code[12..16], &[0x89, 0x45, 0xEC, 0x58]);
        assert_eq!(&code[16..], &[0x68, 0x22, 0x22, 0x22, 0x22, 0xC3]);
    }
}
