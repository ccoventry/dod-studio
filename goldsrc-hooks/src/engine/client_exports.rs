//! client.dll's `cldll_func_t` table: the slots `F` fills that we swap for
//! our own trampolines, and the trampolines themselves, each of which
//! chains to the client's real function.

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

use super::client_cmd::watch_client_commands;
use super::frame::tramp_hud_frame;
use super::sdk::{
    ClEngineFuncsPartial, ClEntityS, EngineStudioApiPartial, RefParamsPartial, TempEntS,
};
use super::{ENGFUNCS, ENGINE_STUDIO};

/// Number of function-pointer slots the secured `F` export writes into the
/// buffer the engine hands it. Confirmed two independent ways: by
/// disassembling DoD 1.3's own `F` (`rep movsd` with `ecx = 0x2b` = 43), and
/// against Xash3D's `cldll_func_src_t`, whose 43 members line up name-for-name
/// with the 43 addresses `F` writes (each of which resolves back to the
/// identically-named export in `client.dll`).
const CLDLL_FUNC_SLOTS: usize = 43;

/// Slot indices within that table -- verified by resolving every address DoD's
/// `F` writes back to its own export name.
const SLOT_INITIALIZE: usize = 0;
/// Checked against both installs' `client.dll` (#660): `F` writes
/// `HUD_Redraw` here and `HUD_Key_Event` at slot 34. `hw.dll` calls the first
/// as `(float time, int intermission)` (pre-Anniversary `+0xbec9`, 25th
/// Anniversary `+0x196f5a`) and the second as `(down, key, binding)` from
/// `ClientDLL_Key_Event` (`+0xb98f`, `+0x1971d4`).
const SLOT_HUD_REDRAW: usize = 3;
/// `V_CalcRefdef`, the slot before `HUD_AddEntity` in `cldll_func_t`
/// (`pfnCalcRefdef` in Xash3D's `cldll_func_src_t`).
const SLOT_CALC_REFDEF: usize = 19;
const SLOT_HUD_ADD_ENTITY: usize = 20;
/// `HUD_DrawNormalTriangles` (`docs/goldsrc_client_dll_internals.md`): the
/// engine's call through it (PRE `hw+0xba90`, POST `hw+0x196d80`, both
/// reading `cldll_func_t` + 0x58) comes right after the solid entities.
const SLOT_DRAW_NORMAL_TRIANGLES: usize = 22;
/// Checked 2026-10-11: `F` stores `HUD_DrawTransparentTriangles`
/// (`+0x4c830`) at its table's slot 23.
const SLOT_DRAW_TRANSPARENT_TRIANGLES: usize = 23;
/// `F` stores `HUD_Shutdown` (`+0x2a570`) at slot 26.
const SLOT_HUD_SHUTDOWN: usize = 26;
/// `F` writes `HUD_ProcessPlayerState` (`+0x30dc0`) here;
/// `tools/verify_forcehltv_camera.py` checks it.
const SLOT_HUD_PROCESS_PLAYER_STATE: usize = 28;
const SLOT_HUD_FRAME: usize = 33;
const SLOT_HUD_KEY_EVENT: usize = 34;
/// `F` writes `HUD_TempEntUpdate` here; `tools/verify_body_offsets.py` checks
/// it.
const SLOT_HUD_TEMP_ENT_UPDATE: usize = 35;
/// Re-checked 2026-09-29 against both installs' `client.dll` (byte-identical):
/// `F` writes `HUD_DirectorMessage` (`+0x2a6a0`) here.
const SLOT_HUD_DIRECTOR_MESSAGE: usize = 38;
const SLOT_GET_STUDIO_MODEL_INTERFACE: usize = 39;

const _: () = assert!(
    SLOT_INITIALIZE < CLDLL_FUNC_SLOTS
        && SLOT_CALC_REFDEF < CLDLL_FUNC_SLOTS
        && SLOT_HUD_ADD_ENTITY < CLDLL_FUNC_SLOTS
        && SLOT_DRAW_NORMAL_TRIANGLES < CLDLL_FUNC_SLOTS
        && SLOT_DRAW_TRANSPARENT_TRIANGLES < CLDLL_FUNC_SLOTS
        && SLOT_HUD_SHUTDOWN < CLDLL_FUNC_SLOTS
        && SLOT_HUD_PROCESS_PLAYER_STATE < CLDLL_FUNC_SLOTS
        && SLOT_HUD_FRAME < CLDLL_FUNC_SLOTS
        && SLOT_HUD_REDRAW < CLDLL_FUNC_SLOTS
        && SLOT_HUD_KEY_EVENT < CLDLL_FUNC_SLOTS
        && SLOT_HUD_TEMP_ENT_UPDATE < CLDLL_FUNC_SLOTS
        && SLOT_HUD_DIRECTOR_MESSAGE < CLDLL_FUNC_SLOTS
        && SLOT_GET_STUDIO_MODEL_INTERFACE < CLDLL_FUNC_SLOTS,
    "a cldll_func_t slot index is outside the table F actually writes"
);

type InitializeFn = unsafe extern "C" fn(*mut ClEngineFuncsPartial, i32) -> i32;
pub(super) type HudFrameFn = unsafe extern "C" fn(f64);
/// `int HUD_Redraw(float time, int intermission)`.
type HudRedrawFn = unsafe extern "C" fn(f32, i32) -> i32;
/// `int HUD_Key_Event(int down, int keynum, const char *binding)`: 0
/// swallows the key, so the engine runs no bind for it.
type HudKeyEventFn = unsafe extern "C" fn(i32, i32, *const c_char) -> i32;
/// `void V_CalcRefdef(struct ref_params_s *pparams)`.
type CalcRefdefFn = unsafe extern "C" fn(*mut RefParamsPartial);
type GetStudioModelInterfaceFn =
    unsafe extern "C" fn(i32, *mut *mut c_void, *mut EngineStudioApiPartial) -> i32;
/// `int (*pHudAddEntity)(int type, cl_entity_t *ent, const char *modelname)`.
/// `ent` is passed as an opaque pointer; the modules that read it cast it to
/// `ClEntityS`.
type HudAddEntityFn = unsafe extern "C" fn(i32, *mut c_void, *const c_char) -> i32;
/// `void HUD_DrawNormalTriangles(void)` and
/// `void HUD_DrawTransparentTriangles(void)`.
type DrawTrianglesFn = unsafe extern "C" fn();
/// `void HUD_Shutdown(void)`.
type HudShutdownFn = unsafe extern "C" fn();
/// `void (*pfnDirectorMessage)(int iSize, void *pbuf)`: one `svc_director`
/// message, with the opcode and length byte already stripped.
type HudDirectorMessageFn = unsafe extern "C" fn(i32, *mut c_void);
/// `HUD_ProcessPlayerState(entity_state_t *dst, const entity_state_t *src)`.
type HudProcessPlayerStateFn = unsafe extern "C" fn(*mut c_void, *const c_void);
/// `HUD_TempEntUpdate(frametime, client_time, cl_gravity, ppTempEntFree,
/// ppTempEntActive, Callback_AddVisibleEntity, Callback_TempEntPlaySound)`.
type HudTempEntUpdateFn = unsafe extern "C" fn(
    f64,
    f64,
    f64,
    *mut *mut TempEntS,
    *mut *mut TempEntS,
    *mut c_void,
    *mut c_void,
);
/// The secured single-callback export: fills the caller-provided buffer with
/// `CLDLL_FUNC_SLOTS` function pointers. `__cdecl`, one pointer argument --
/// confirmed from `hw.dll`'s call site (`push edx; call eax; add esp, 4`).
type ClientApiFn = unsafe extern "C" fn(*mut *mut c_void);

pub(super) static REAL_F: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_INITIALIZE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_ADD_ENTITY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_DRAW_NORMAL_TRIANGLES: AtomicPtr<c_void> =
    AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_DRAW_TRANSPARENT_TRIANGLES: AtomicPtr<c_void> =
    AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_SHUTDOWN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_CALC_REFDEF: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_FRAME: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_REDRAW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_KEY_EVENT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_DIRECTOR_MESSAGE: AtomicPtr<c_void> =
    AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_PROCESS_PLAYER_STATE: AtomicPtr<c_void> =
    AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_HUD_TEMP_ENT_UPDATE: AtomicPtr<c_void> =
    AtomicPtr::new(std::ptr::null_mut());
pub(super) static REAL_GET_STUDIO_MODEL_INTERFACE: AtomicPtr<c_void> =
    AtomicPtr::new(std::ptr::null_mut());

/// Runs once, on the engine's own thread, immediately after `client.dll`'s
/// real `Initialize` returns -- see `set_on_engine_ready`.
static ON_ENGINE_READY: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Registers the work that must happen once `pEngfuncs` is live.
///
/// This exists so that work runs **on the engine thread, at a deterministic
/// point**, rather than from our worker thread whenever it happens to notice.
/// It matters because that work mutates engine-owned global state --
/// `pfnAddCommand` prepends to the engine's command list, and `fire_sounds`
/// overwrites a function pointer inside the live `event_api_s` -- none of
/// which is thread-safe against an engine that may be running concurrently.
/// Registering right after `Initialize` also matches where DoD's own client
/// registers its 110 console commands (from `HUD_Init`, immediately after).
///
/// Must be called before `install()`, so there is no window in which
/// `Initialize` could fire before the callback is set.
pub fn set_on_engine_ready(callback: fn()) {
    let _ = ON_ENGINE_READY.set(callback);
}

/// Captures `pEnginefuncs` -- the whole reason this crate exists -- then hands
/// straight off to `client.dll`'s real `Initialize` so the game is unaffected.
pub(super) unsafe extern "C" fn tramp_initialize(
    engfuncs: *mut ClEngineFuncsPartial,
    version: i32,
) -> i32 {
    client_starts();
    if !engfuncs.is_null() {
        ENGFUNCS.store(engfuncs, Ordering::Release);
        unsafe {
            crate::debug::report(&format!(
                "Initialize: captured pEngfuncs at {engfuncs:p} (interface version {version})"
            ))
        };
    } else {
        unsafe {
            crate::debug::report(
                "Initialize: engine passed a null pEnginefuncs -- nothing captured",
            )
        };
    }

    let real = REAL_INITIALIZE.load(Ordering::Acquire);
    if real.is_null() {
        // Can't happen (we only ever install the trampoline after storing the
        // real pointer), but returning "wrong interface version" is the
        // engine's own documented failure signal, so fail visibly, not weirdly.
        return 0;
    }
    let real: InitializeFn = unsafe { std::mem::transmute(real) };
    // Before the client copies the table: high-quality overview tiles.
    unsafe { crate::overview_hd::wrap(engfuncs as *mut std::ffi::c_void) };
    let result = if engfuncs.is_null() {
        unsafe { real(engfuncs, version) }
    } else {
        // The client registers its event handlers from inside Initialize;
        // missing_shots notes the weapon ones as they go past.
        unsafe { crate::missing_shots::noting_event_handlers(engfuncs, || real(engfuncs, version)) }
    };

    // Only once the client is genuinely initialised, and only if we actually
    // captured the table -- installing against a null pEngfuncs would crash
    // the game rather than merely fail.
    // gEngfuncs is only populated once the real Initialize has run, so this
    // has to come after it.
    unsafe { watch_client_commands() };
    // The HUD loads its sheets (`SPR_Load`) at the first VidInit, right after
    // this, so the hooks that map handles to paths go in now, not on the
    // first `ds_map_hide_asset add` (#808).
    crate::hud_sprites::install();
    // Before the first map loads, whose .bsp copy the client would leak.
    crate::map_file_leak::install();

    if !engfuncs.is_null()
        && let Some(callback) = ON_ENGINE_READY.get()
    {
        callback();
    }

    result
}

/// Captures `pstudio`, which `anim_fix` needs to read a model's sequence
/// labels.
pub(super) unsafe extern "C" fn tramp_get_studio_model_interface(
    version: i32,
    ppinterface: *mut *mut c_void,
    pstudio: *mut EngineStudioApiPartial,
) -> i32 {
    if !pstudio.is_null() {
        ENGINE_STUDIO.store(pstudio, Ordering::Release);
        unsafe {
            crate::debug::report(&format!(
                "HUD_GetStudioModelInterface: captured pstudio at {pstudio:p} (studio interface version {version})"
            ))
        };
    }

    let real = REAL_GET_STUDIO_MODEL_INTERFACE.load(Ordering::Acquire);
    if real.is_null() {
        return 0;
    }
    let real: GetStudioModelInterfaceFn = unsafe { std::mem::transmute(real) };
    // Before the client copies the engine's studio API: our
    // `StudioDrawPoints` has to be in the copy.
    unsafe { crate::studio_draw::install(pstudio) };
    let result = unsafe { real(version, ppinterface, pstudio) };
    if result != 0 && !ppinterface.is_null() {
        // Safety: the client just filled it with its renderer interface,
        // a static that lives as long as client.dll.
        unsafe { crate::strafe_twitch::install(*ppinterface as *mut *mut c_void) };
    }
    result
}

/// Puts back the HUD's FOV a POV demo played as HLTV left behind
/// (`hltv_fov`), clears the stance or killer an earlier demo left in an HLTV
/// view (`spectator_stuck_pitch`), sets the in-eye camera's crouch height and a
/// crawling player's held pitch for the frame (`spectator_eye`), runs
/// `client.dll`'s own `V_CalcRefdef`, then puts a chase camera's position where the engine culls an HLTV demo's entities from
/// (`spectator_chase_pvs`), lets the spectated view
/// replace the camera for a dead player (`spectator_deathcam`) or a thrown
/// grenade (`spectator_grenade`), both before the position is recorded, so
/// the recorded view is the drawn one, adjust the
/// viewmodel it just placed (`spectator_gun`) and keep its live bob for a POV
/// demo (`pov_live_bob`). A POV demo's crosshair takes the main view's
/// velocity (`pov_crosshair_gap`).
pub(super) unsafe extern "C" fn tramp_calc_refdef(pparams: *mut RefParamsPartial) {
    let real = REAL_CALC_REFDEF.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    let real: CalcRefdefFn = unsafe { std::mem::transmute(real) };
    let main_view = unsafe { crate::spectator_chase_pvs::is_main_view(pparams) };
    crate::spec_xray::before_calc_refdef();
    if main_view {
        // Before the viewmodel is drawn, which reads the HUD's FOV.
        crate::hltv_fov::settle_hud_fov();
        // Before the view is worked out, which reads it.
        crate::spectator_stuck_pitch::before_calc_refdef();
    }
    // Before: `V_GetInEyePos` reads the height and the pitch inside
    // `V_CalcRefdef`; the pitch is put back right after, before the body
    // it was lent from is drawn.
    unsafe { crate::spectator_eye::before_calc_refdef(pparams) };
    unsafe { real(pparams) };
    crate::spectator_eye::after_calc_refdef();
    if main_view {
        // Safety: non-null (`is_main_view`), the engine's for this call.
        crate::pov_crosshair_gap::note_view(unsafe { &*pparams });
    }
    unsafe { crate::spectator_chase_pvs::after_calc_refdef(pparams, main_view) };
    unsafe { crate::spectator_deathcam::after_calc_refdef(pparams) };
    // Last of those that move the camera: a grenade's view wins.
    unsafe { crate::spectator_grenade::after_calc_refdef(pparams, main_view) };
    if !pparams.is_null() {
        // Safety: the engine's ref_params_s for this view, valid for the call.
        crate::position::record(unsafe { &*pparams });
    }
    unsafe { crate::spectator_gun::after_calc_refdef(pparams) };
    crate::screen_effects::after_calc_refdef();
    crate::pov_live_bob::after_calc_refdef(pparams);
}

/// Draws the players x-ray held back from the solid entities (#1603), then
/// runs `client.dll`'s own `HUD_DrawNormalTriangles`.
pub(super) unsafe extern "C" fn tramp_draw_normal_triangles() {
    // Safety: the engine's thread, right after its solid entities.
    unsafe { crate::spec_xray::before_normal_triangles() };
    let real = REAL_DRAW_NORMAL_TRIANGLES.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    let real: DrawTrianglesFn = unsafe { std::mem::transmute(real) };
    // Safety: the client's own export, called on the engine's thread.
    unsafe { real() };
}

/// Runs `client.dll`'s own `HUD_DrawTransparentTriangles` (where the sniper
/// scope is drawn), after `demo_scope` has read the frame's render view, and
/// with its black fill around the scope (#799).
pub(super) unsafe extern "C" fn tramp_draw_transparent_triangles() {
    let real = REAL_DRAW_TRANSPARENT_TRIANGLES.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    crate::demo_scope::before_transparent_triangles();
    crate::pov_live_bob::before_view_model();
    let real: DrawTrianglesFn = unsafe { std::mem::transmute(real) };
    // Safety: the client's own export, called on the engine's thread.
    crate::demo_scope::with_black_fill(|| unsafe { real() });
}

/// Runs `client.dll`'s own `HUD_Redraw`, then draws the players' name
/// plates (#1130) and the review's panel over the HUD (#660).
pub(super) unsafe extern "C" fn tramp_hud_redraw(time: f32, intermission: i32) -> i32 {
    // This screen update's gamma check has run: the map has met its first.
    crate::lightmap_gamma::screen_drawn();
    let real = REAL_HUD_REDRAW.load(Ordering::Acquire);
    let result = if real.is_null() {
        1
    } else {
        let real: HudRedrawFn = unsafe { std::mem::transmute(real) };
        // Safety: the client's own export, called on the engine's thread.
        unsafe { real(time, intermission) }
    };
    // Safety: on the engine's thread, inside HUD_Redraw. The plates go
    // first, so the review's panel covers them.
    unsafe {
        crate::nameplates::draw(intermission);
        crate::review_keys::draw();
    }
    result
}

/// A key the engine is about to run the bind of, only while keys go to the
/// game (never the console, chat or a window's box). The review's answer
/// keys take theirs here (#660), and a key bound to chat meanwhile;
/// everything else goes to the client as is.
pub(super) unsafe extern "C" fn tramp_hud_key_event(
    down: i32,
    key: i32,
    binding: *const c_char,
) -> i32 {
    // Safety: not null, and the engine's own NUL-terminated copy of the key's
    // bind, which nothing changes before this call returns.
    let bind = || (!binding.is_null()).then(|| unsafe { CStr::from_ptr(binding) });
    if crate::review_keys::key_event(down, key, bind) {
        return 0;
    }
    let real = REAL_HUD_KEY_EVENT.load(Ordering::Acquire);
    if real.is_null() {
        return 1;
    }
    let real: HudKeyEventFn = unsafe { std::mem::transmute(real) };
    // Safety: the client's own export, with the engine's own arguments.
    unsafe { real(down, key, binding) }
}

/// Called once per entity the engine is about to add to the render list.
/// Returning 0 suppresses that one entity; see `hide_asset.rs`'s module doc
/// for the evidence behind that contract and why it isn't patched. A brush
/// entity's model may be swapped first (`map_old_build`).
pub(super) unsafe extern "C" fn tramp_hud_add_entity(
    entity_type: i32,
    ent: *mut c_void,
    mut modelname: *const c_char,
) -> i32 {
    // Type 0 is ET_NORMAL, which every brush entity is: a `*N` piece is
    // swapped for the one it was spawned with when the demo is on an older
    // build of the map, or hidden when today's map has none (#1540).
    // Safety: a non-null name is the engine's NUL-terminated `model_t.name`.
    if entity_type == 0 && !modelname.is_null() && unsafe { *modelname } == b'*' as c_char {
        // Safety: the engine's own `cl_entity_t` for this call.
        match unsafe { crate::map_old_build::before_add_entity(ent as *mut ClEntityS) } {
            crate::map_old_build::Redirect::Keep => {}
            crate::map_old_build::Redirect::Draw(name) => modelname = name,
            crate::map_old_build::Redirect::Hide => return 0,
        }
    }
    if !modelname.is_null() {
        let name = unsafe { std::ffi::CStr::from_ptr(modelname) }.to_string_lossy();
        // Type 2 is ET_TEMPENTITY: the engine's tempent callback adds every
        // temporary effect through here too (#614).
        let drawn_as = if entity_type == 2 {
            crate::hide_asset::DrawnAs::Effect
        } else {
            crate::hide_asset::DrawnAs::Entity
        };
        // Types 0 and 1 are ET_NORMAL and ET_PLAYER. Before the hidden
        // models go, so a grenade is followed when its model is one of them.
        // Safety: the engine's own `cl_entity_t` for this call.
        if matches!(entity_type, 0 | 1) && crate::spectator_grenade::on() {
            unsafe { crate::spectator_grenade::before_add_entity(ent as *const ClEntityS, &name) };
        }
        if crate::hide_asset::should_hide(&name, drawn_as) {
            return 0;
        }
    }

    let real = REAL_HUD_ADD_ENTITY.load(Ordering::Acquire);
    if real.is_null() {
        // Can't tell the entity apart from one that should draw, so the safe
        // side to fail on is the one that changes nothing: let it through.
        return 1;
    }
    let real: HudAddEntityFn = unsafe { std::mem::transmute(real) };
    let mut drawn = unsafe { real(entity_type, ent, modelname) };
    // Safety: as above.
    if drawn == 0 && unsafe { crate::spectator_grenade::draws_anyway(ent as *const ClEntityS) } {
        drawn = 1;
    }
    if drawn != 0 {
        // Safety: the engine's own `cl_entity_t` for this call. The client's
        // answer counts: it drops the player an HLTV camera watches in-eye.
        unsafe { crate::nameplates::note_added(ent as *const ClEntityS) };
    }
    // Safety: as above; lets a player x-ray shows through walls past the engine's PVS
    // check, which runs next.
    unsafe { crate::spec_xray::after_add_entity(drawn != 0, ent as *const ClEntityS) };
    drawn
}

/// Which client is running: even while one is (0 for the session's first),
/// odd from its `HUD_Shutdown` until another one is initialised, which only
/// an engine restart does (#2353).
static CLIENT_LIFE: AtomicU32 = AtomicU32::new(0);

/// The running client's number, or `None` once it has shut down: the game is
/// quitting, or the engine is restarting. From then on the engine frees every
/// cvar the client side registered, ours included, before SDL takes the
/// window down, so a cvar pointer must not be read any more: `ShowWindow`
/// reaching `behind_imports` read a freed `ds_capture_stay_behind` and
/// crashed the game as it quit (#1080), and so did the hang reporter's thread
/// (#2358). `setting::Cvar` checks this on every read.
#[inline]
pub fn client_life() -> Option<u32> {
    let life = CLIENT_LIFE.load(Ordering::Acquire);
    life.is_multiple_of(2).then_some(life)
}

/// Notes that a client is being initialised. Says so when another one has shut
/// down before it.
fn client_starts() {
    if client_life().is_some() {
        return;
    }
    CLIENT_LIFE.fetch_add(1, Ordering::AcqRel);
    unsafe {
        crate::debug::report(
            "Initialize: the engine started the client again; our settings are read again once they are registered",
        )
    };
}

/// Marks the client shut down before `client.dll`'s own `HUD_Shutdown` runs,
/// so nothing reads the cvars registered with it past this point.
pub(super) unsafe extern "C" fn tramp_hud_shutdown() {
    if client_life().is_some() {
        super::loader::note_engine_at_shutdown();
        CLIENT_LIFE.fetch_add(1, Ordering::AcqRel);
        unsafe {
            crate::debug::report("HUD_Shutdown: the game is quitting; our cvars are no longer read")
        };
    }
    let real = REAL_HUD_SHUTDOWN.load(Ordering::Acquire);
    if !real.is_null() {
        let real: HudShutdownFn = unsafe { std::mem::transmute(real) };
        unsafe { real() };
    }
}

/// Called once per `svc_director` message. Drops the ones
/// `hltv_messages::should_drop` asks for and forwards the rest unchanged.
pub(super) unsafe extern "C" fn tramp_hud_director_message(size: i32, buf: *mut c_void) {
    if size > 0 && !buf.is_null() {
        // Safety: the engine's own buffer of `size` bytes, alive for the call.
        let bytes = unsafe { std::slice::from_raw_parts(buf as *const u8, size as usize) };
        if crate::hltv_messages::should_drop(bytes) {
            return;
        }
    }

    let real = REAL_HUD_DIRECTOR_MESSAGE.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    let real: HudDirectorMessageFn = unsafe { std::mem::transmute(real) };
    unsafe { real(size, buf) }
}

/// Runs `client.dll`'s own `HUD_ProcessPlayerState`, keeping the spectator
/// camera of a POV demo played as HLTV from the player in the viewer's slot
/// (`forcehltv_camera`).
pub(super) unsafe extern "C" fn tramp_hud_process_player_state(
    dst: *mut c_void,
    src: *const c_void,
) {
    let real = REAL_HUD_PROCESS_PLAYER_STATE.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    let real: HudProcessPlayerStateFn = unsafe { std::mem::transmute(real) };
    let kept = crate::forcehltv_camera::before();
    // Safety: the client's own export, called on the engine's thread with the
    // engine's arguments.
    unsafe { real(dst, src) };
    if kept.is_some() && !dst.is_null() {
        // Safety: `entity_state_t::number` is its second int.
        let number = unsafe { *(dst as *const i32).add(1) };
        crate::forcehltv_camera::after(kept, number);
    }
}

/// Runs `client.dll`'s own `HUD_TempEntUpdate`, which moves and ends every
/// temporary effect, after a seek has set the clocks of the dead bodies among
/// them (`demo_seek::bodies`, #1601), and after the map models' forgotten
/// carriers have gone (`env_models::forgotten`, #2481).
pub(super) unsafe extern "C" fn tramp_hud_temp_ent_update(
    frametime: f64,
    client_time: f64,
    gravity: f64,
    free: *mut *mut TempEntS,
    active: *mut *mut TempEntS,
    add_visible: *mut c_void,
    play_sound: *mut c_void,
) {
    let real = REAL_HUD_TEMP_ENT_UPDATE.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    if !free.is_null() && !active.is_null() {
        // Safety: the engine's own two list heads, alive for the call.
        unsafe {
            crate::env_models::forgotten::before_update(free, active);
            crate::demo_seek::bodies::before_update(client_time, free, active);
        };
    }
    let real: HudTempEntUpdateFn = unsafe { std::mem::transmute(real) };
    // Safety: the client's own export, with the engine's own arguments.
    unsafe {
        real(
            frametime,
            client_time,
            gravity,
            free,
            active,
            add_visible,
            play_sound,
        )
    };
}

/// Swaps one slot of the `cldll_func_t` table `F` just filled for our own
/// trampoline, stashing the real pointer so the trampoline can chain to it.
///
/// Safety: `table` must point to at least `CLDLL_FUNC_SLOTS` writable
/// pointer-sized slots (guaranteed by `F`'s own contract -- it just wrote
/// exactly that many).
unsafe fn swap_slot(
    table: *mut *mut c_void,
    slot: usize,
    real_store: &AtomicPtr<c_void>,
    trampoline: *mut c_void,
    name: &str,
) {
    let entry = unsafe { table.add(slot) };
    let real = unsafe { *entry };
    if real.is_null() {
        unsafe {
            crate::debug::report(&format!(
                "F: slot {slot} ({name}) is null -- leaving it alone"
            ))
        };
        return;
    }
    real_store.store(real, Ordering::Release);
    unsafe { *entry = trampoline };
    unsafe {
        crate::debug::report(&format!(
            "F: hooked slot {slot} ({name}), real implementation at {real:p}"
        ))
    };
}

/// Our stand-in for `client.dll`'s secured `F` export. Lets the real `F` fill
/// the engine's `cldll_func_t` buffer exactly as it normally would, then
/// replaces the slots we care about before the engine ever reads them.
pub(super) unsafe extern "C" fn hook_f(table: *mut *mut c_void) {
    let real = REAL_F.load(Ordering::Acquire);
    if real.is_null() {
        unsafe {
            crate::debug::report(
                "F: real export pointer missing -- cannot forward, client will fail to initialise",
            )
        };
        return;
    }
    let real: ClientApiFn = unsafe { std::mem::transmute(real) };
    unsafe { real(table) };

    if table.is_null() {
        unsafe { crate::debug::report("F: engine passed a null table -- nothing hooked") };
        return;
    }

    unsafe {
        swap_slot(
            table,
            SLOT_INITIALIZE,
            &REAL_INITIALIZE,
            tramp_initialize as *mut c_void,
            "Initialize",
        );
        swap_slot(
            table,
            SLOT_HUD_FRAME,
            &REAL_HUD_FRAME,
            tramp_hud_frame as *mut c_void,
            "HUD_Frame",
        );
        swap_slot(
            table,
            SLOT_HUD_REDRAW,
            &REAL_HUD_REDRAW,
            tramp_hud_redraw as *mut c_void,
            "HUD_Redraw",
        );
        swap_slot(
            table,
            SLOT_HUD_KEY_EVENT,
            &REAL_HUD_KEY_EVENT,
            tramp_hud_key_event as *mut c_void,
            "HUD_Key_Event",
        );
        swap_slot(
            table,
            SLOT_CALC_REFDEF,
            &REAL_CALC_REFDEF,
            tramp_calc_refdef as *mut c_void,
            "V_CalcRefdef",
        );
        // X-ray gives up on a missed flush from here; without it, nothing is
        // held back.
        if !REAL_CALC_REFDEF.load(Ordering::Acquire).is_null() {
            crate::spec_xray::mark_view_hooked();
        }
        swap_slot(
            table,
            SLOT_HUD_ADD_ENTITY,
            &REAL_HUD_ADD_ENTITY,
            tramp_hud_add_entity as *mut c_void,
            "HUD_AddEntity",
        );
        swap_slot(
            table,
            SLOT_DRAW_NORMAL_TRIANGLES,
            &REAL_DRAW_NORMAL_TRIANGLES,
            tramp_draw_normal_triangles as *mut c_void,
            "HUD_DrawNormalTriangles",
        );
        // A null slot (left alone above) keeps x-ray drawing players in place.
        if !REAL_DRAW_NORMAL_TRIANGLES.load(Ordering::Acquire).is_null() {
            crate::spec_xray::mark_flush_hooked();
        }
        swap_slot(
            table,
            SLOT_DRAW_TRANSPARENT_TRIANGLES,
            &REAL_DRAW_TRANSPARENT_TRIANGLES,
            tramp_draw_transparent_triangles as *mut c_void,
            "HUD_DrawTransparentTriangles",
        );
        swap_slot(
            table,
            SLOT_HUD_SHUTDOWN,
            &REAL_HUD_SHUTDOWN,
            tramp_hud_shutdown as *mut c_void,
            "HUD_Shutdown",
        );
        swap_slot(
            table,
            SLOT_HUD_PROCESS_PLAYER_STATE,
            &REAL_HUD_PROCESS_PLAYER_STATE,
            tramp_hud_process_player_state as *mut c_void,
            "HUD_ProcessPlayerState",
        );
        // A null slot (left alone above) turns the fix off as well.
        crate::forcehltv_camera::check_slot(
            REAL_HUD_PROCESS_PLAYER_STATE.load(Ordering::Acquire) as *const u8
        );
        swap_slot(
            table,
            SLOT_HUD_TEMP_ENT_UPDATE,
            &REAL_HUD_TEMP_ENT_UPDATE,
            tramp_hud_temp_ent_update as *mut c_void,
            "HUD_TempEntUpdate",
        );
        swap_slot(
            table,
            SLOT_HUD_DIRECTOR_MESSAGE,
            &REAL_HUD_DIRECTOR_MESSAGE,
            tramp_hud_director_message as *mut c_void,
            "HUD_DirectorMessage",
        );
        swap_slot(
            table,
            SLOT_GET_STUDIO_MODEL_INTERFACE,
            &REAL_GET_STUDIO_MODEL_INTERFACE,
            tramp_get_studio_model_interface as *mut c_void,
            "HUD_GetStudioModelInterface",
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use crate::engine::CvarSPartial;
    use crate::setting::{Cvar, Setting};

    fn engine_cvar(value: f32) -> *mut CvarSPartial {
        Box::leak(Box::new(CvarSPartial {
            name: std::ptr::null(),
            string: std::ptr::null(),
            flags: 0,
            value,
            next: std::ptr::null_mut(),
        }))
    }

    /// The engine frees the cvars after `HUD_Shutdown` (#1080, #2358). A
    /// client that starts after that registers its own; a pointer kept from
    /// the one before it stays unread.
    fn a_cvar_is_read_only_while_its_client_runs() {
        let (kept, registered_again) = (Cvar::new(), Cvar::new());
        let setting = Setting::new("ds_test_setting", true);
        for cvar in [&kept, &registered_again, &setting.cvar] {
            cvar.set(engine_cvar(0.0));
            assert_eq!(cvar.value(), Some(0.0));
        }

        // Safety: no real export is stored, so it only marks the shutdown.
        unsafe { super::tramp_hud_shutdown() };
        assert_eq!(super::client_life(), None);
        for cvar in [&kept, &registered_again, &setting.cvar] {
            assert_eq!(cvar.value(), None);
            assert!(cvar.ptr().is_null());
        }
        assert!(setting.on(), "its default, not the user's 0");
        registered_again.set(engine_cvar(1.0));
        assert_eq!(registered_again.value(), None, "no client to own it");

        assert!(super::REAL_INITIALIZE.load(Ordering::Acquire).is_null());
        // Safety: a null engine table and no real export: nothing is read.
        unsafe { super::tramp_initialize(std::ptr::null_mut(), 7) };
        assert_eq!(super::client_life(), Some(2));
        registered_again.set(engine_cvar(2.0));
        assert_eq!(registered_again.value(), Some(2.0));
        assert_eq!(kept.value(), None, "freed with the client before");
    }

    #[test]
    fn a_shutdown_ends_every_cvar_registered_before_it() {
        crate::own_process::in_own_process(
            "engine::client_exports::tests::a_shutdown_ends_every_cvar_registered_before_it",
            a_cvar_is_read_only_while_its_client_runs,
        );
    }

    /// After the client's own code, the view would be worked out from the
    /// leftover for one frame each time the game writes one (#1958).
    #[test]
    fn the_stuck_pitch_fix_runs_before_the_clients_view_code() {
        let source = include_str!("client_exports.rs");
        let body = source
            .split("fn tramp_calc_refdef(")
            .nth(1)
            .and_then(|rest| rest.split("pub(super) unsafe extern").next())
            .expect("tramp_calc_refdef's body");
        let before = body
            .split("unsafe { real(pparams) };")
            .next()
            .expect("split gives one part at least");
        assert!(before.len() < body.len(), "it runs the client's own code");
        let main_view = before
            .split("if main_view {")
            .nth(1)
            .and_then(|rest| rest.split("\n    }").next())
            .expect("a main-view block before the client's own code");
        assert!(main_view.contains("crate::spectator_stuck_pitch::before_calc_refdef();"));
    }
}
