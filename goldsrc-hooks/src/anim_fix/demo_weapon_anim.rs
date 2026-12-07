//! The demo player's call that replays a recorded weapon animation, pointed
//! at [`super::recorded_resets`] while `ds_spec_match_pov` is on (#1746).
//!
//! A demo's frame of type 7 (`WeaponAnimation`: a sequence and a body) is
//! replayed by `hw.dll` with a direct `call` to the engine's
//! `pfnWeaponAnim`, past the function table the client and this crate use,
//! so no table hook sees it. A spectator client's recording of an HLTV
//! proxy holds one at every weapon switch of the player it watched (its
//! `V_CalcRefdef`'s reset to idle), and replayed it wipes the draw
//! `anim_fix` has just started, or lands in the middle of another player's
//! animation. Two calls replay it, one per way a demo is played:
//! `playdemo`'s demo reader, and the demo player's engine wrapper that
//! `viewdemo` (and Studio's captures) go through. They are the only direct
//! calls to `pfnWeaponAnim` in every mapped build
//! (`tools/verify_demo_weapon_anim_offsets.py` checks that too). Both are
//! redirected to [`demo_weapon_anim`], which asks `recorded_resets` and
//! otherwise calls the engine's function exactly as the stock call did.
//!
//! One `call rel32` per path and build, found and written through
//! [`CallSite`]; the tool checks every entry, the 2017 build 7561's against
//! a tester's DLLs (`--build-7561`).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::recorded_resets::{self, Call, Skip, View};
use crate::hw_call_site::{Build, CALL_LEN, CallSite, call_bytes};

/// `playdemo`'s reader, from the second little-endian read (the body) to the
/// `add esp, 0x30` after the call: `push edx; call [LittleLong]; push eax;
/// push esi; mov [ebp-4], eax; call pfnWeaponAnim`. The call's `rel32` is
/// pinned, so a match proves it goes to `pfnWeaponAnim` (pre-Anniversary
/// +0xc990, 25th Anniversary +0x1963e0, 7561 +0xc8c0).
const READER_BUILDS: [Build; 3] = [
    Build {
        name: "pre-Anniversary",
        pattern: "6A 04 51 E8 ?? ?? ?? ?? 8B 55 FC 52 FF 15 ?? ?? ?? ?? 50 56 89 45 FC \
                  E8 45 CD FF FF 83 C4 30",
        at: 23,
    },
    Build {
        name: "25th Anniversary",
        pattern: "FF B5 B8 FD FE FF FF 15 ?? ?? ?? ?? 50 56 89 85 B8 FD FE FF \
                  E8 0E C3 FF FF 83 C4 30",
        at: 20,
    },
    // The 2020 code at other addresses: only the pinned rel32 differs.
    Build {
        name: "pre-Anniversary 2017 (7561)",
        pattern: "6A 04 51 E8 ?? ?? ?? ?? 8B 55 FC 52 FF 15 ?? ?? ?? ?? 50 56 89 45 FC \
                  E8 05 CF FF FF 83 C4 30",
        at: 23,
    },
];

/// The demo player's engine wrapper, whole: a `thiscall` vtable method
/// `(sequence, body)` that pushes both and calls `pfnWeaponAnim`, popping
/// them after (`add esp, 8`), then `ret 8`. The `rel32` is pinned as above
/// (pre-Anniversary +0xb1580, 25th Anniversary +0x225830, 7561 +0xaf470).
const PLAYER_BUILDS: [Build; 3] = [
    Build {
        name: "pre-Anniversary",
        pattern: "55 8B EC 8B 45 0C 8B 4D 08 50 51 E8 00 B4 F5 FF 83 C4 08 5D C2 08 00",
        at: 11,
    },
    Build {
        name: "25th Anniversary",
        pattern: "55 8B EC FF 75 0C FF 75 08 E8 A2 0B F7 FF 83 C4 08 5D C2 08 00",
        at: 9,
    },
    // The 2020 code at other addresses: only the pinned rel32 differs.
    Build {
        name: "pre-Anniversary 2017 (7561)",
        pattern: "55 8B EC 8B 45 0C 8B 4D 08 50 51 E8 40 D4 F5 FF 83 C4 08 5D C2 08 00",
        at: 11,
    },
];

/// Each call, with a flag set once its scan has failed: that call is not
/// tried again, and costs one load a frame from then on.
static SITES: [(CallSite, AtomicBool); 2] = [
    (
        CallSite::new(
            "playdemo's call to pfnWeaponAnim (frame type 7)",
            &READER_BUILDS,
        ),
        AtomicBool::new(false),
    ),
    (
        CallSite::new(
            "the demo player's call to pfnWeaponAnim (viewdemo)",
            &PLAYER_BUILDS,
        ),
        AtomicBool::new(false),
    ),
];

type WeaponAnimFn = unsafe extern "C" fn(i32, i32);

/// The engine's `pfnWeaponAnim`, which both stock calls go to.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Set once the switch has been on, so a session that never turns it on
/// never scans `hw.dll`.
static TOUCHED: AtomicBool = AtomicBool::new(false);

/// What the redirected calls run: a recorded weapon animation, replayed.
/// cdecl with the stock call's two arguments, which its caller pops.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
unsafe extern "C" fn demo_weapon_anim(sequence: i32, body: i32) {
    let (view, skip) = recorded_resets::read_view_and_log_why();
    unsafe { replay(sequence, body, view, skip, ORIGINAL.load(Ordering::Acquire)) };
}

/// One replayed animation in `view` with the switch at `skip`: judged and
/// counted by `recorded_resets`, then sent on to `original` or dropped.
///
/// # Safety
/// As [`forward`].
unsafe fn replay(sequence: i32, body: i32, view: View, skip: Skip, original: usize) {
    let call = recorded_resets::take_replayed(sequence, body, view, skip);
    unsafe { forward(call, sequence, body, original) };
}

/// Sends a passed call on to `original` (the engine's function, 0 while
/// unknown) with its own arguments; a dropped one goes nowhere.
///
/// # Safety
/// `original` is 0 or a function with `pfnWeaponAnim`'s signature.
unsafe fn forward(call: Call, sequence: i32, body: i32, original: usize) {
    if call != Call::Pass || original == 0 {
        return;
    }
    // Safety: the caller's promise; in the game, the engine's own function,
    // read out of the stock call.
    let original: WeaponAnimFn = unsafe { std::mem::transmute(original) };
    unsafe { original(sequence, body) };
}

/// Each frame, from the engine thread: the calls go through
/// `recorded_resets` while `on`, straight to the engine otherwise. A 5-byte
/// compare each once found.
pub(super) fn follow(on: bool) {
    if on {
        TOUCHED.store(true, Ordering::Relaxed);
    } else if !TOUCHED.load(Ordering::Relaxed) {
        return;
    }
    for (site, gave_up) in &SITES {
        follow_site(site, gave_up, on);
    }
}

fn follow_site(site: &CallSite, gave_up: &AtomicBool, on: bool) {
    if gave_up.load(Ordering::Relaxed) {
        return;
    }
    let result = site.resolve().and_then(|address| {
        let original = site.original_target();
        if let Some(original) = original {
            ORIGINAL.store(original, Ordering::Release);
        }
        redirect_allowed(on, original)?;
        let ours: [u8; CALL_LEN] = call_bytes(address, demo_weapon_anim as WeaponAnimFn as usize);
        site.put(on, ours)
    });
    match result {
        Ok(true) => unsafe {
            crate::debug::report(&format!(
                "anim_fix: {} {} ({} hw.dll, #1746)",
                site.what(),
                if on {
                    "now goes through DoD Studio's filter of recorded resets (ds_spec_match_pov is on; ds_spec_skip_recorded_gun_resets says whether it drops them)"
                } else {
                    "goes straight to the engine again"
                },
                site.build_name().unwrap_or("unknown")
            ))
        },
        Ok(false) => {}
        Err(why) => {
            gave_up.store(true, Ordering::Relaxed);
            unsafe {
                crate::debug::report(&format!(
                    "anim_fix: the demo's recorded weapon animations can't be filtered -- {why}; a recorded reset can wipe a draw (#1746)"
                ))
            };
        }
    }
}

/// Whether a call may be pointed at the hook: never before the engine's
/// function it calls is known, since [`forward`] would then drop every
/// recorded animation of every demo without a word. Putting the stock call
/// back is always allowed.
fn redirect_allowed(on: bool, original: Option<usize>) -> Result<(), String> {
    match (on, original) {
        (true, None | Some(0)) => Err("the engine's pfnWeaponAnim is not known".to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn each_builds_signature_pins_the_call() {
        crate::hw_call_site::check_builds(&READER_BUILDS);
        crate::hw_call_site::check_builds(&PLAYER_BUILDS);
    }

    /// The calls a test's stand-in for `pfnWeaponAnim` received. Each test
    /// has its own, so tests running side by side can't mix them up.
    static DROP_TEST_CALLS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());
    static PASS_TEST_CALLS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());
    static HOOK_TEST_CALLS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());
    static POV_TEST_CALLS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());
    static FORCED_TEST_CALLS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn pov_test_engine(sequence: i32, body: i32) {
        POV_TEST_CALLS.lock().unwrap().push((sequence, body));
    }
    unsafe extern "C" fn forced_test_engine(sequence: i32, body: i32) {
        FORCED_TEST_CALLS.lock().unwrap().push((sequence, body));
    }

    unsafe extern "C" fn drop_test_engine(sequence: i32, body: i32) {
        DROP_TEST_CALLS.lock().unwrap().push((sequence, body));
    }
    unsafe extern "C" fn pass_test_engine(sequence: i32, body: i32) {
        PASS_TEST_CALLS.lock().unwrap().push((sequence, body));
    }
    unsafe extern "C" fn hook_test_engine(sequence: i32, body: i32) {
        HOOK_TEST_CALLS.lock().unwrap().push((sequence, body));
    }

    #[test]
    fn a_dropped_reset_never_reaches_the_engine() {
        let engine = drop_test_engine as WeaponAnimFn as usize;
        unsafe { forward(Call::Drop, 0, 7, engine) };
        assert!(DROP_TEST_CALLS.lock().unwrap().is_empty());
    }

    #[test]
    fn a_passed_animation_reaches_the_engine_unchanged() {
        let engine = pass_test_engine as WeaponAnimFn as usize;
        unsafe { forward(Call::Pass, 3, 9, engine) };
        assert_eq!(*PASS_TEST_CALLS.lock().unwrap(), vec![(3, 9)]);
    }

    /// The hook end to end, through `recorded_resets` and its switch: with
    /// `ds_spec_match_pov` on and no POV demo (a unit test has no engine,
    /// so no demo), the reset is dropped and a shot goes through.
    #[test]
    fn the_hook_drops_a_reset_and_passes_a_shot_with_match_pov_on() {
        let _statics = super::super::tests::lock_statics();
        let level = super::super::LEVEL.load(Ordering::Relaxed);
        super::super::LEVEL.store(1, Ordering::Relaxed);
        // The switch is off by default (#1822); this test is about it on.
        recorded_resets::SKIP_RECORDED_RESETS
            .fallback
            .store(true, Ordering::Relaxed);
        let original = ORIGINAL.swap(hook_test_engine as WeaponAnimFn as usize, Ordering::AcqRel);
        let dropped_before = recorded_resets::dropped();
        unsafe {
            demo_weapon_anim(0, 2);
            demo_weapon_anim(3, 2);
        }
        let dropped = recorded_resets::dropped() - dropped_before;
        // With match POV off the redirect is undone, but a call still in
        // flight must reach the engine.
        super::super::LEVEL.store(0, Ordering::Relaxed);
        unsafe { demo_weapon_anim(0, 2) };
        ORIGINAL.store(original, Ordering::Release);
        super::super::LEVEL.store(level, Ordering::Relaxed);
        recorded_resets::SKIP_RECORDED_RESETS
            .fallback
            .store(false, Ordering::Relaxed);
        assert_eq!(*HOOK_TEST_CALLS.lock().unwrap(), vec![(3, 2), (0, 2)]);
        assert_eq!(dropped, 1, "the one drop is counted");
    }

    /// A POV demo played as one: the recorder's own reset goes through the
    /// hook to the engine unchanged, with the switch on.
    #[test]
    fn a_pov_demos_reset_reaches_the_engine_through_the_hook() {
        let engine = pov_test_engine as WeaponAnimFn as usize;
        unsafe { replay(0, 2, View::Undriven, Skip::On, engine) };
        assert_eq!(*POV_TEST_CALLS.lock().unwrap(), vec![(0, 2)]);
    }

    /// A POV demo forced to HLTV: the reset passes with the view on its
    /// recorder, and is dropped with it on anyone else.
    #[test]
    fn a_forced_pov_demos_reset_passes_only_on_its_recorder_through_the_hook() {
        use super::super::recorded_resets::Recorder;
        let _statics = super::super::tests::lock_statics();
        let engine = forced_test_engine as WeaponAnimFn as usize;
        unsafe {
            replay(0, 1, View::ForcedPov(Recorder::InEye), Skip::On, engine);
            replay(0, 2, View::ForcedPov(Recorder::Elsewhere), Skip::On, engine);
            replay(5, 4, View::ForcedPov(Recorder::Elsewhere), Skip::On, engine);
        }
        assert_eq!(*FORCED_TEST_CALLS.lock().unwrap(), vec![(0, 1), (5, 4)]);
    }

    /// `follow_site` asks [`redirect_allowed`] and gives up on a no before
    /// it writes the call. Today it cannot say no there (`resolve()` has
    /// read the target), so this holds the order for a later change.
    #[test]
    fn follow_site_asks_before_it_redirects() {
        let source = include_str!("demo_weapon_anim.rs");
        let body = source
            .split("fn follow_site(")
            .nth(1)
            .and_then(|rest| rest.split("\nfn ").next())
            .expect("follow_site's body");
        let asks = body
            .find("redirect_allowed(on, original)?;")
            .expect("follow_site asks redirect_allowed and returns its error");
        let writes = body
            .find("site.put(on")
            .expect("follow_site writes the call");
        assert!(asks < writes);
    }

    #[test]
    fn a_call_is_not_redirected_before_its_target_is_known() {
        assert!(redirect_allowed(true, None).is_err());
        assert!(redirect_allowed(true, Some(0)).is_err());
        assert!(redirect_allowed(true, Some(0x1000_c990)).is_ok());
        // Putting the stock call back needs nothing.
        assert!(redirect_allowed(false, None).is_ok());
    }
}
