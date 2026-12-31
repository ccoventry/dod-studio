//! X-ray behind brush entities (#1603): a player who shows through is drawn after
//! every other solid entity, not where the engine's list puts him.
//!
//! The engine draws the solid entities in one pass over its visible list
//! (`R_DrawEntitiesOnList`, PRE `hw+0x44860`, inlined at POST `hw+0x244354`,
//! 7561 `hw+0x43750`), brush entities and players mixed in list order. The
//! silhouette only lands where something already drawn hides the player
//! (`GL_GREATER`), so a crate, door or `func_wall` later in the list was not
//! there yet and hid him without one. Right after that pass, with fog
//! turned off for it, the engine calls the client's `HUD_DrawNormalTriangles`
//! (PRE call at `hw+0x463cc`, POST `hw+0x244590`, 7561 `hw+0x4526c`), before
//! the transparent entities and the view model.
//!
//! So during the solid pass [`defer`] takes each player who will show through off the
//! list and keeps his draw call; [`flush`], at the start of
//! `HUD_DrawNormalTriangles`, makes the same calls with fog as it was in the
//! pass. The silhouette is still drawn just before the player himself, so his own
//! body never hides his other limbs, but now with every solid entity already
//! in the depth buffer. In outline mode (`2`) the outline is drawn only where
//! the player is in view, so a crate or door hides it as a wall does.
//!
//! The renderer reads the player from the engine's `currententity`, which the
//! entity pass sets before each draw. Its address comes from the engine's own
//! `GetCurrentEntity` (studio API slot 6), which is `mov eax, [currententity];
//! ret` on every build (PRE `hw+0x87d60`, POST `hw+0x1f3840`, 7561
//! `hw+0x864e0`): read from its bytes at run time and kept only when it lies
//! in `hw.dll`'s writable data, so no per-build table. When the bytes are
//! anything else (another build, someone else's hook there) nothing is held
//! back and x-ray draws as it did before, behind world walls and earlier
//! entities only. Every held-back draw is checked first: `currententity` and
//! the `entity_state_t` the engine passed must both name the player.
//! Only that data global is written, put back after the flush; no code.
//! `tools/verify_xray_draw_order.py` checks these facts per build
//! (`--build-7561` for the 2017 build).
//!
//! The flush always follows the pass on these builds (one caller, checked by
//! the script). Should it ever not (an engine that draws in another order,
//! another tool replacing `HUD_DrawNormalTriangles` without calling ours),
//! the held-back players would vanish: so the first time a view starts with
//! players still held back, x-ray reports it in the hook log, stops holding
//! anyone back for the rest of the session and says so in `ds_debug_status`.
//! That check runs from `V_CalcRefdef`, so nobody is held back unless both
//! it and `HUD_DrawNormalTriangles` are hooked.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

use crate::engine::{ClEntityS, EngineStudioApiPartial, EntityStateS};

use super::DrawPlayerFn;
use super::gl::{self, Fog};
use crate::plural::plural;

/// GoldSrc's player slots: no pass draws more players than this.
const MAX_HELD: usize = 32;
/// `kRenderNormal`: drawn in the solid pass. Any other mode is drawn later,
/// with the transparent entities, after every solid one.
const RENDER_NORMAL: i32 = 0;
/// `mov eax, [imm32]` (`A1 imm32`) and `ret` (`C3`): `GetCurrentEntity`.
const MOV_EAX_FROM_ADDRESS: u8 = 0xa1;
const RET: u8 = 0xc3;

/// One held-back `StudioDrawPlayer` call: the entity, the `entity_state_t`
/// the engine passed, and the flags.
struct HeldDraw {
    ent: AtomicPtr<ClEntityS>,
    state: AtomicPtr<c_void>,
    flags: AtomicI32,
}

impl HeldDraw {
    const fn new() -> Self {
        Self {
            ent: AtomicPtr::new(std::ptr::null_mut()),
            state: AtomicPtr::new(std::ptr::null_mut()),
            flags: AtomicI32::new(0),
        }
    }
}

/// The players held back from one solid pass, in the order the engine drew
/// them, and what drawing them later needs. All on the engine's thread;
/// atomics only so it can be a `static`.
struct HeldPass {
    draws: [HeldDraw; MAX_HELD],
    count: AtomicUsize,
    /// The `StudioDrawPlayer` the held calls go back through: `strafe_twitch`'s
    /// wrapper, ours, which the renderer interface's slot holds, so the
    /// model-flicker hold and the silhouette run as they would have. A wrapper
    /// someone put over ours would run around the held call (which draws
    /// nothing) and not at the flush; nothing does that today.
    draw: AtomicUsize,
    /// Whether fog was on during the solid pass.
    fog: AtomicBool,
    /// Set while [`HeldPass::flush`] draws, so those calls draw instead of
    /// being held back again.
    flushing: AtomicBool,
    /// Set once a view started with players still held back: nobody is held
    /// back again.
    gave_up: AtomicBool,
    /// Players drawn after the solid entities so far, for `ds_debug_status`.
    drawn_after_solids: AtomicU32,
}

impl HeldPass {
    const fn new() -> Self {
        Self {
            draws: [const { HeldDraw::new() }; MAX_HELD],
            count: AtomicUsize::new(0),
            draw: AtomicUsize::new(0),
            fog: AtomicBool::new(false),
            flushing: AtomicBool::new(false),
            gave_up: AtomicBool::new(false),
            drawn_after_solids: AtomicU32::new(0),
        }
    }

    /// Whether another player may be held back now.
    fn may_hold(&self, flush_hooked: bool, view_hooked: bool) -> bool {
        may_hold(HoldState {
            flushing: self.flushing.load(Ordering::Relaxed),
            flush_hooked,
            view_hooked,
            gave_up: self.gave_up.load(Ordering::Relaxed),
            held: self.count.load(Ordering::Relaxed),
        })
    }

    /// Keeps one draw call for [`HeldPass::flush`]; `false` when the list is
    /// full (the caller then draws him in place). `fog_now` is asked on the
    /// pass's first hold.
    fn hold(
        &self,
        ent: *mut ClEntityS,
        state: *mut c_void,
        flags: i32,
        draw: DrawPlayerFn,
        fog_now: impl FnOnce() -> Fog,
    ) -> bool {
        let slot = self.count.load(Ordering::Relaxed);
        if slot >= MAX_HELD {
            return false;
        }
        if slot == 0 {
            self.fog.store(fog_now().is_on(), Ordering::Relaxed);
        }
        let held = &self.draws[slot];
        held.ent.store(ent, Ordering::Relaxed);
        held.state.store(state, Ordering::Relaxed);
        held.flags.store(flags, Ordering::Relaxed);
        self.draw.store(draw as usize, Ordering::Relaxed);
        self.count.store(slot + 1, Ordering::Relaxed);
        true
    }

    /// Makes the held calls, in order, each with `currententity` (at
    /// `global`) set to its player, then puts it back. Returns how many.
    ///
    /// Safety: `global` is writable; the held entities and states are the
    /// engine's for this frame; on the engine's thread with its GL context
    /// current (in game).
    unsafe fn flush(&self, global: *mut *mut ClEntityS) -> usize {
        let count = self.count.swap(0, Ordering::Relaxed).min(MAX_HELD);
        let draw = self.draw.load(Ordering::Relaxed);
        if count == 0 || draw == 0 {
            return 0;
        }
        // Safety: `draw` is the `StudioDrawPlayer` wrapper `hold` was given.
        let draw: DrawPlayerFn = unsafe { std::mem::transmute(draw) };
        self.flushing.store(true, Ordering::Relaxed);
        // Safety: as the function's.
        unsafe {
            let saved = global.read_volatile();
            gl::with_pass_fog(Fog::from_on(self.fog.load(Ordering::Relaxed)), || {
                for held in &self.draws[..count] {
                    global.write_volatile(held.ent.load(Ordering::Relaxed));
                    draw(
                        held.flags.load(Ordering::Relaxed),
                        held.state.load(Ordering::Relaxed),
                    );
                }
            });
            global.write_volatile(saved);
        }
        self.flushing.store(false, Ordering::Relaxed);
        self.drawn_after_solids
            .fetch_add(count as u32, Ordering::Relaxed);
        count
    }

    /// Drops what a view left held back (none, while the flush follows every
    /// pass) and, when it left any, gives up holding players back. Returns
    /// how many were dropped.
    fn forget(&self) -> usize {
        let dropped = self.count.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            self.gave_up.store(true, Ordering::Relaxed);
        }
        dropped
    }
}

static PASS: HeldPass = HeldPass::new();
/// Whether `HUD_DrawNormalTriangles` is hooked: without the flush a held-back
/// player would never be drawn.
static FLUSH_HOOKED: AtomicBool = AtomicBool::new(false);
/// Whether `V_CalcRefdef` is hooked: without it [`forget`] never runs, so a
/// missed flush would neither give up nor clear the list.
static VIEW_HOOKED: AtomicBool = AtomicBool::new(false);
/// `currententity`'s address once looked up: `None` when `GetCurrentEntity`
/// isn't the engine's getter.
static CURRENT_ENTITY: OnceLock<Option<usize>> = OnceLock::new();
/// Draws not held back because `currententity` or the state the engine
/// passed named someone else, for `ds_debug_status`.
static MISMATCHED: AtomicU32 = AtomicU32::new(0);

/// Called once `HUD_DrawNormalTriangles` is hooked: the flush is in.
pub fn mark_flush_hooked() {
    FLUSH_HOOKED.store(true, Ordering::Release);
}

/// Called once `V_CalcRefdef` is hooked: [`forget`] runs before each view.
pub fn mark_view_hooked() {
    VIEW_HOOKED.store(true, Ordering::Release);
}

/// What [`may_hold`] reads about a pass.
#[derive(Clone, Copy)]
struct HoldState {
    /// The held draws are being drawn now.
    flushing: bool,
    /// The flush hook is in.
    flush_hooked: bool,
    /// The per-view [`forget`] hook is in.
    view_hooked: bool,
    /// The pass gave up on a missed flush.
    gave_up: bool,
    /// Draws held so far.
    held: usize,
}

/// Whether a pass may hold another player back: not while the held ones are
/// drawn, not without the flush or the per-view [`forget`] that gives up on
/// a missed flush, not once given up, not past the list's end.
fn may_hold(state: HoldState) -> bool {
    !state.flushing
        && state.flush_hooked
        && state.view_hooked
        && !state.gave_up
        && state.held < MAX_HELD
}

/// What to do with the draw of a player who shows through, in the solid pass.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Hold him back for the flush.
    Hold,
    /// Draw him now: a transparent render mode is drawn after the solid
    /// entities anyway.
    Transparent,
    /// Draw him now: `currententity` or the `entity_state_t` names someone
    /// else, so the address is not what it seemed.
    Mismatch,
}

/// The values [`defer`] reads for one draw: the entity being drawn, its
/// render mode and index, what `currententity` holds, and the `number` of
/// the `entity_state_t` the engine passed.
struct DrawRead {
    ent: *mut ClEntityS,
    render_mode: i32,
    index: i32,
    current: *mut ClEntityS,
    state_number: i32,
}

/// The [`Verdict`] for one draw: held back only when he is drawn in the solid
/// pass and both `currententity` and the state the engine passed name him.
fn verdict(read: &DrawRead) -> Verdict {
    if read.render_mode != RENDER_NORMAL {
        Verdict::Transparent
    } else if read.current != read.ent || read.state_number != read.index {
        Verdict::Mismatch
    } else {
        Verdict::Hold
    }
}

/// The global a `mov eax, [imm32]; ret` getter reads, or `None` for any
/// other code.
fn getter_global(code: [u8; 6]) -> Option<usize> {
    if code[0] != MOV_EAX_FROM_ADDRESS || code[5] != RET {
        return None;
    }
    let address = u32::from_le_bytes([code[1], code[2], code[3], code[4]]) as usize;
    (address != 0).then_some(address)
}

/// Whether `address` lies inside the module at `base` of `size` bytes.
fn inside(address: usize, base: usize, size: usize) -> bool {
    address >= base && address - base < size
}

/// Whether `address` may be `currententity`: inside the engine's image
/// (`base`, `size`, when it is loaded) and in writable, non-executable
/// memory (`writable_data`), so the flush never writes over code.
fn acceptable_global(
    address: usize,
    engine: Option<(usize, usize)>,
    writable_data: impl FnOnce(usize) -> bool,
) -> bool {
    engine.is_some_and(|(base, size)| inside(address, base, size)) && writable_data(address)
}

/// `currententity`'s address from `GetCurrentEntity`'s first six bytes
/// (`None`: no getter), kept only when `accepts` it.
fn global_from_getter(code: Option<[u8; 6]>, accepts: impl FnOnce(usize) -> bool) -> Option<usize> {
    code.and_then(getter_global)
        .filter(|&address| accepts(address))
}

/// `hw.dll`'s base and image size, when it is loaded.
fn engine_image() -> Option<(usize, usize)> {
    let base = crate::engine::engine_module_base()?;
    // Safety: `engine_module_base` only returns a base for a mapped module.
    let size = unsafe { crate::pe::image_size(base as *mut u8) }?;
    Some((base, size))
}

/// `currententity`'s address, read once from `GetCurrentEntity`'s code.
fn current_entity_global(studio: &EngineStudioApiPartial) -> Option<*mut *mut ClEntityS> {
    let found = *CURRENT_ENTITY.get_or_init(|| look_up_current_entity(studio));
    found.map(|address| address as *mut *mut ClEntityS)
}

fn look_up_current_entity(studio: &EngineStudioApiPartial) -> Option<usize> {
    let getter = studio.get_current_entity() as *const [u8; 6];
    // Safety: the engine's (or a hook's) function in the studio API; its first
    // six bytes are readable code.
    let code = (!getter.is_null()).then(|| unsafe { getter.read_unaligned() });
    let found = global_from_getter(code, |address| {
        acceptable_global(address, engine_image(), |at| {
            crate::crash::writable_data(at, size_of::<*mut ClEntityS>())
        })
    });
    let note = match found {
        Some(address) => format!(
            "x-ray: currententity at {address:#x}; players who show through draw after the solid entities"
        ),
        None => "x-ray: GetCurrentEntity is not the engine's getter of a global in hw.dll; \
                 players behind brush entities won't show through"
            .to_string(),
    };
    unsafe { crate::debug::report(&note) };
    found
}

/// Whether the player the renderer is about to draw is held back for
/// [`flush`]: `true` when the caller must not draw him now. `draw` is the
/// caller itself, which [`flush`] calls with the same arguments.
///
/// Safety: on the engine's thread, inside the renderer's `StudioDrawPlayer`,
/// with its arguments.
pub unsafe fn defer(draw: DrawPlayerFn, flags: i32, pplayer: *mut c_void) -> bool {
    if pplayer.is_null()
        || !PASS.may_hold(
            FLUSH_HOOKED.load(Ordering::Acquire),
            VIEW_HOOKED.load(Ordering::Acquire),
        )
    {
        return false;
    }
    let Some((ent, studio)) = (unsafe { super::player_with_silhouette(flags) }) else {
        return false;
    };
    let Some(global) = current_entity_global(studio) else {
        return false;
    };
    // Safety: the entity being drawn and the state the engine passed for it,
    // valid for this call; `global` is `currententity`, checked at lookup.
    let read = unsafe {
        DrawRead {
            ent,
            render_mode: (*ent).curstate.rendermode,
            index: (*ent).index,
            current: global.read_volatile(),
            state_number: (*(pplayer as *const EntityStateS)).number,
        }
    };
    match verdict(&read) {
        Verdict::Hold => {}
        Verdict::Transparent => return false,
        Verdict::Mismatch => {
            MISMATCHED.fetch_add(1, Ordering::Relaxed);
            return false;
        }
    }
    // Safety: on the engine's thread, with its GL context current.
    PASS.hold(ent, pplayer, flags, draw, || unsafe { gl::fog_now() })
}

/// Draws the players [`defer`] held back this pass, each with the engine's
/// `currententity` set to him, then puts it back.
///
/// Safety: on the engine's thread, from `HUD_DrawNormalTriangles`, with its
/// GL context current.
pub unsafe fn flush() {
    let Some(&Some(global)) = CURRENT_ENTITY.get() else {
        return;
    };
    // Safety: `currententity`, in hw.dll's writable data (checked at
    // lookup); the held draws are this frame's.
    unsafe { PASS.flush(global as *mut *mut ClEntityS) };
}

/// Drops anything held back from a view whose `HUD_DrawNormalTriangles`
/// never came, and then stops holding players back (see the module's last
/// paragraph). Called as the next view is set up, before its entity pass.
pub fn forget() {
    let dropped = PASS.forget();
    if dropped > 0 {
        let note = format!(
            "x-ray: {dropped} x-rayed {} held back from the solid entities {} never \
             drawn (HUD_DrawNormalTriangles didn't follow the pass); from now on players are \
             drawn in place, and only walls and earlier entities show them",
            plural(dropped, "player", "players"),
            plural(dropped, "was", "were")
        );
        unsafe { crate::debug::report(&note) };
    }
}

/// For `ds_debug_status`.
pub fn status() -> String {
    let drawn = PASS.drawn_after_solids.load(Ordering::Relaxed);
    let mismatched = MISMATCHED.load(Ordering::Relaxed);
    let summary = match CURRENT_ENTITY.get() {
        Some(None) => "not after brush entities (GetCurrentEntity not recognised)".to_string(),
        _ if !FLUSH_HOOKED.load(Ordering::Acquire) => {
            "not after brush entities (HUD_DrawNormalTriangles not hooked)".to_string()
        }
        _ if !VIEW_HOOKED.load(Ordering::Acquire) => {
            "not after brush entities (V_CalcRefdef not hooked)".to_string()
        }
        _ if PASS.gave_up.load(Ordering::Relaxed) => format!(
            "{drawn} drawn after the solid entities, then GAVE UP (a pass was never flushed)"
        ),
        _ => format!("{drawn} drawn after the solid entities"),
    };
    if mismatched > 0 {
        format!("{summary}, {mismatched} drawn in place (currententity mismatch)")
    } else {
        summary
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn the_global_comes_from_a_mov_eax_ret_getter_only() {
        // PRE hw+0x87d60: mov eax, [0x2bc98fc]; ret.
        assert_eq!(
            getter_global([0xa1, 0xfc, 0x98, 0xbc, 0x02, 0xc3]),
            Some(0x02bc_98fc)
        );
        // A jump someone hooked in, a different instruction, no ret.
        assert_eq!(getter_global([0xe9, 0xfc, 0x98, 0xbc, 0x02, 0xc3]), None);
        assert_eq!(getter_global([0x8b, 0x05, 0x98, 0xbc, 0x02, 0xc3]), None);
        assert_eq!(getter_global([0xa1, 0xfc, 0x98, 0xbc, 0x02, 0x90]), None);
        assert_eq!(getter_global([0xa1, 0, 0, 0, 0, 0xc3]), None, "null");
    }

    #[test]
    fn the_getter_global_is_kept_only_when_accepted() {
        let pre = Some([0xa1, 0xfc, 0x98, 0xbc, 0x02, 0xc3]);
        assert_eq!(global_from_getter(pre, |_| true), Some(0x02bc_98fc));
        assert_eq!(global_from_getter(pre, |_| false), None, "refused");
        assert_eq!(global_from_getter(None, |_| true), None, "no getter");
    }

    #[test]
    fn currententity_must_be_writable_data_inside_the_engine() {
        let engine = Some((0x1000, 0x100));
        assert!(acceptable_global(0x1080, engine, |_| true));
        assert!(
            !acceptable_global(0x1080, engine, |_| false),
            "read-only or code"
        );
        assert!(!acceptable_global(0x2000, engine, |_| true), "outside");
        assert!(!acceptable_global(0x1080, None, |_| true), "no engine");
    }

    #[test]
    fn the_global_must_lie_inside_the_engine_image() {
        assert!(inside(0x1000, 0x1000, 0x10));
        assert!(inside(0x100f, 0x1000, 0x10));
        assert!(!inside(0x1010, 0x1000, 0x10), "one past the end");
        assert!(!inside(0x0fff, 0x1000, 0x10), "before the base");
    }

    #[test]
    fn a_pass_holds_back_only_while_it_safely_can() {
        let ready = HoldState {
            flushing: false,
            flush_hooked: true,
            view_hooked: true,
            gave_up: false,
            held: 0,
        };
        assert!(may_hold(ready));
        assert!(may_hold(HoldState {
            held: MAX_HELD - 1,
            ..ready
        }));
        assert!(
            !may_hold(HoldState {
                flushing: true,
                ..ready
            }),
            "while flushing: draw"
        );
        assert!(
            !may_hold(HoldState {
                view_hooked: false,
                ..ready
            }),
            "no V_CalcRefdef hook: a missed flush would never give up"
        );
        assert!(
            !may_hold(HoldState {
                flush_hooked: false,
                ..ready
            }),
            "no flush hook: never drawn"
        );
        assert!(
            !may_hold(HoldState {
                gave_up: true,
                ..ready
            }),
            "given up"
        );
        assert!(
            !may_hold(HoldState {
                held: MAX_HELD,
                ..ready
            }),
            "the 33rd player"
        );
    }

    #[test]
    fn only_a_solid_player_named_by_both_the_global_and_the_state_is_held() {
        let him: *mut ClEntityS = fake(0x100);
        let read = |render_mode, current, state_number| DrawRead {
            ent: him,
            render_mode,
            index: 5,
            current,
            state_number,
        };
        assert_eq!(verdict(&read(RENDER_NORMAL, him, 5)), Verdict::Hold);
        for mode in [1, 2, 4, 5] {
            assert_eq!(verdict(&read(mode, him, 5)), Verdict::Transparent);
        }
        assert_eq!(
            verdict(&read(RENDER_NORMAL, fake(0x200), 5)),
            Verdict::Mismatch,
            "currententity is someone else"
        );
        assert_eq!(verdict(&read(RENDER_NORMAL, him, 6)), Verdict::Mismatch);
    }

    /// What the recording draw function saw: flags, state, and
    /// `currententity` at the time.
    static SEEN: Mutex<Vec<(i32, usize, usize)>> = Mutex::new(Vec::new());
    /// The test's stand-in for `currententity`.
    static GLOBAL: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn recording_draw(flags: i32, state: *mut c_void) -> i32 {
        let current = unsafe { (GLOBAL.load(Ordering::Relaxed) as *const usize).read() };
        SEEN.lock().unwrap().push((flags, state as usize, current));
        1
    }

    fn fake<T>(address: usize) -> *mut T {
        address as *mut T
    }

    #[test]
    fn a_flush_draws_the_held_players_in_order_as_themselves_then_puts_the_global_back() {
        let pass = HeldPass::new();
        let global = Box::into_raw(Box::new(0xdead_usize));
        GLOBAL.store(global as usize, Ordering::Relaxed);
        let mut fog_asked = 0;
        for (ent, state, flags) in [(0x100, 0x200, 3), (0x110, 0x210, 1), (0x120, 0x220, 3)] {
            assert!(pass.may_hold(true, true));
            assert!(
                pass.hold(fake(ent), fake(state), flags, recording_draw, || {
                    fog_asked += 1;
                    Fog::On
                })
            );
        }
        assert_eq!(fog_asked, 1, "fog is read once, on the pass's first hold");
        assert!(pass.fog.load(Ordering::Relaxed));

        let drawn = unsafe { pass.flush(global as *mut *mut ClEntityS) };
        assert_eq!(drawn, 3);
        assert_eq!(
            *SEEN.lock().unwrap(),
            [(3, 0x200, 0x100), (1, 0x210, 0x110), (3, 0x220, 0x120)],
            "in the engine's order, each with currententity set to him"
        );
        assert_eq!(unsafe { *global }, 0xdead, "currententity put back");
        assert_eq!(pass.count.load(Ordering::Relaxed), 0);
        assert!(!pass.flushing.load(Ordering::Relaxed));
        assert_eq!(pass.drawn_after_solids.load(Ordering::Relaxed), 3);

        SEEN.lock().unwrap().clear();
        assert_eq!(unsafe { pass.flush(global as *mut *mut ClEntityS) }, 0);
        assert!(
            SEEN.lock().unwrap().is_empty(),
            "a second flush draws nobody"
        );
        assert_eq!(pass.forget(), 0, "nothing left behind");
        assert!(!pass.gave_up.load(Ordering::Relaxed));
        drop(unsafe { Box::from_raw(global) });
    }

    #[test]
    fn the_list_holds_32_players_and_draws_the_33rd_in_place() {
        let pass = HeldPass::new();
        for i in 0..MAX_HELD {
            assert!(pass.hold(fake(0x100 + i), fake(0x200), 3, recording_draw, || Fog::Off));
        }
        assert!(!pass.may_hold(true, true));
        assert!(!pass.hold(fake(0x999), fake(0x200), 3, recording_draw, || Fog::Off));
        assert_eq!(pass.count.load(Ordering::Relaxed), MAX_HELD);
    }

    #[test]
    fn players_left_held_back_are_dropped_and_holding_back_stops() {
        let pass = HeldPass::new();
        assert!(pass.hold(fake(0x100), fake(0x200), 3, recording_draw, || Fog::Off));
        assert!(pass.hold(fake(0x110), fake(0x210), 3, recording_draw, || Fog::Off));
        assert_eq!(pass.forget(), 2);
        assert_eq!(pass.count.load(Ordering::Relaxed), 0);
        assert!(pass.gave_up.load(Ordering::Relaxed));
        assert!(
            !pass.may_hold(true, true),
            "players are drawn in place from now on"
        );
    }
}
