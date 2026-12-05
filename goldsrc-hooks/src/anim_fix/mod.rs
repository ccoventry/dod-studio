//! Drives the first-person viewmodel's animations while spectating a player
//! in-eye, which the engine otherwise leaves largely static.
//!
//! ## Why the animations are missing
//!
//! Structural, not a bug. GoldSrc's weapon event scripts animate the viewmodel
//! only for the **local** player -- the `EV_IsLocal` check in every
//! `events/weapons/*.sc`. Every other player gets the sound and the muzzle
//! flash but no first-person animation, because normally nobody is looking
//! down their sights. Spectating in-eye, and HLTV playback in particular, is
//! exactly the case that assumption does not hold for: the viewmodel on screen
//! belongs to someone who is not the local player, so firing, reloading and
//! drawing never reach it.
//!
//! ## What this drives, and from where
//!
//! - **shoot** -- from the spectated player's own body animation. DoD's player
//!   models name every sequence `<stance>_<weapon>_<action>`, so
//!   `stand_bolt_shoot` or `bipod_mg_shoot` says outright that they are firing,
//!   and that is replicated entity state present in an HLTV demo. The
//!   weapon-fire *sound* is kept as a second trigger (`on_weapon_fired`), which
//!   matters only for automatic fire: a held trigger leaves the body sequence
//!   sitting on the same `_shoot` label, so the individual rounds after the
//!   first have no sequence change to key off.
//! - **grenades** -- copied from what the thrower's own recording shows, as
//!   far as a spectator can see it: `pinpull` when the body enters its
//!   grenade attack, `throw` 0.5s later when the grenade leaves the hand, and
//!   then whichever of three things the player did -- caught it again to
//!   prime it, kept a second grenade, or went to the next weapon. See
//!   `grenade.rs`.
//! - **reload** -- from the spectated player's body animation as well
//!   (`crouch_bar_reload`, `prone_webley_reload`, ...).
//! - **draw** -- when the viewmodel *settles* on a different weapon. Not
//!   simply when it changes: the viewmodel rotates through several of a
//!   player's weapons many times a second, so a bare change test starts a draw
//!   ten times a second and none of them survive long enough to be seen.
//! - **idle** -- on switching to a different spectated player, so the new
//!   viewmodel does not inherit whatever sequence the last one was left on.
//!
//! ## Bipod weapons, additionally
//!
//! MG42, MG34, BAR and Bren keep two parallel sequence families in one model
//! -- "up" (hip-fire) and "down" (deployed), e.g. `upidle`/`downidle` -- and
//! nothing tells a puppeted in-eye viewmodel which to use. Unlike Counter-
//! Strike's silenced/unsilenced M4A1 fix this was modeled on, DoD's deploy
//! state is not hidden in a fire-event side channel: it drives a real,
//! always-replicated `entity_state_t::weaponmodel` swap between two
//! third-person models (`p_mg42bu.mdl` <-> `p_mg42bd.mdl`), so it can be read
//! directly each frame. Every animation above is then looked up within
//! whichever family is current. Confirmed against the `.mdl` files shipped
//! with DoD 1.3.
//!
//! This part matters far less in practice than the plain animations: league
//! configs generally limit the MGs to zero, and deploying the BAR's bipod is
//! rare. It is a refinement on top, not the point.
//!
//! ## Where the rest of the reasoning lives
//!
//! `docs/goldsrc_hltv_animation_fix.md` is the design write-up: the measurement
//! that justifies inferring at all, the per-frame stage order, the two firing
//! triggers and the window between them, the mistakes worth not repeating,
//! and how to check a session. This module's comments explain each decision at
//! its own call site; the document explains the shape.
//!
//! Originally ported from a prototype written against HLAE's own source
//! (`AfxHookGoldSrc/hooks/client/dod/ViewmodelAnimationFix.cpp`), adapted to
//! the engine interfaces this crate captures itself.

mod classify;
mod crosshair_rule;
mod draw_guard;
mod grenade;
mod sequences;
mod snapshot_motion;
mod sprint_turn;
mod trace;

use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicU64, Ordering};

use classify::{
    ATTACK_SEQUENCES, BodyAction, DeployState, DeployableWeapon, MELEE_SEQUENCES,
    classify_body_sequence, deploy_state_from_body_sequence, find_deployable_weapon,
    is_grenade_viewmodel, model_stem, third_person_stem,
};
pub(crate) use crosshair_rule::Hidden as CrosshairHidden;
pub(crate) use sequences::sequence_label;
use sequences::{animation_lookup_any, animation_lookup_sequence};
pub use trace::{LOG_HELD_MODELS, status};
use trace::{
    STAGE_DISABLED, STAGE_NO_ENGFUNCS, STAGE_NO_SPECTATED_PLAYER, STAGE_NO_VIEWMODEL_ENTITY,
    STAGE_NO_VIEWMODEL_MODEL, STAGE_NOT_SPECTATING, STAGE_RUNNING, STAGE_VIEWMODEL_MISMATCH,
    describe_player, note_held_model, note_unmatched_pair, note_viewmodel, stage, stage_with,
};

use crate::engine::{self, ClEntityS, ModelSPartial};

/// The animation part of `ds_spec_match_pov`: 0 is off, 1 is on.
///
/// This used to be a ladder of four ways to treat the hand after a grenade
/// throw (leave it empty, draw at once, never throw, draw after a second),
/// kept side by side because nothing said which was right. A POV demo does:
/// `grenade.rs` now copies what the thrower's own recording plays, so there
/// is one behaviour and the cvar is a switch. Values above 1 are taken as 1,
/// so a config that still says 2 or 4 keeps working.
pub static LEVEL: AtomicI32 = AtomicI32::new(0);

pub const LEVEL_OFF: i32 = 0;
pub const LEVEL_MAX: i32 = 1;

/// What each value is, for `ds_debug_status` and the startup line.
pub fn level_description(level: i32) -> &'static str {
    match level {
        LEVEL_OFF => "off",
        _ => "on",
    }
}

pub fn level() -> i32 {
    LEVEL.load(Ordering::Relaxed).clamp(LEVEL_OFF, LEVEL_MAX)
}

pub fn enabled() -> bool {
    level() > LEVEL_OFF
}

/// Whether the match-POV fixes may act now: the switch is on and no POV demo
/// is playing.
///
/// A POV demo is the player's own recording, so there is nothing to match,
/// and every fix can only disagree with it (#613). That includes the stretch
/// its recorder spends dead and watching someone in-eye: that is what they saw
/// live, recorded. Live play and HLTV demos are unchanged.
pub fn active() -> bool {
    enabled() && !pov_demo_playing()
}

/// Whether a POV demo is playing now (see [`active`]). Also what
/// `spectator_deathcam` stands down for.
pub fn pov_demo_playing() -> bool {
    engine::engfuncs().is_some_and(playing_pov_demo)
}

/// Look-ahead (#1154): whether the demo file has the spectated player's
/// body leaving `sprint_*` within `snapshot_motion`'s look-ahead of his
/// newest snapshot, while it is `sprint_*` now. False without a timeline.
fn body_leaves_sprint_soon(spectated: &ClEntityS, body: &str) -> bool {
    if !body.starts_with("sprint_") || spectated.model.is_null() {
        return false;
    }
    let newest = spectated.curstate.msg_time;
    let Some(timeline) = crate::lookahead::timeline(f64::from(newest)) else {
        return false;
    };
    timeline
        .body_changes(
            spectated.index,
            newest,
            snapshot_motion::LET_GO_LOOK_AHEAD_SECONDS,
        )
        .iter()
        .any(|&(_, sequence)| {
            sequence_label(spectated.model, usize::from(sequence))
                .is_some_and(|label| !label.starts_with("sprint_"))
        })
}

/// A demo is playing and the engine is not connected as a spectator.
/// `IsSpectateOnly()` is true through an HLTV demo and false for the whole of
/// a POV one: the hook log of the #613 session shows it false from that
/// demo's first frame, and `apply()` has always gated on it.
fn playing_pov_demo(engfuncs: &engine::ClEngineFuncsPartial) -> bool {
    let api = engfuncs.p_demo_api;
    let playing_back = !api.is_null() && unsafe { ((*api).is_playingback)() } != 0;
    is_pov_demo(playing_back, unsafe { (engfuncs.is_spectate_only)() } != 0)
}

fn is_pov_demo(playing_back: bool, spectate_only: bool) -> bool {
    playing_back && !spectate_only
}

/// Whether the viewmodel on screen is the weapon the spectated player is
/// actually holding.
///
/// The viewmodel pointer alone cannot be trusted: live logging shows it
/// alternating between two of a player's weapons (v_98k and v_luger) every few
/// milliseconds, which fires a spurious "draw" on every flip. The spectated
/// player's `curstate.weaponmodel` is replicated entity state and does not
/// flap, so it is the authority on what is held; the viewmodel is only
/// consulted for its sequence list once the two agree.
///
/// Matching is viewmodel-stem inside third-person name rather than the
/// reverse, because the bipod weapons append a deploy suffix on the
/// third-person side only (`v_mg42.mdl` vs `p_mg42bu.mdl` / `p_mg42bd.mdl`).
fn viewmodel_matches_held_weapon(viewmodel_name: &str, spectated: &ClEntityS) -> Option<bool> {
    let verdict = viewmodel_match_inner(viewmodel_name, spectated);

    // The filter is still letting a spurious draw through, alternating between
    // v_bar and v_colt, so log how the decision is actually being reached for
    // the first few. `None` means the held weapon could not be resolved at all,
    // which is currently treated as "allow" and would explain it.
    if LOG_HELD_MODELS.load(Ordering::Relaxed) {
        let held = engine::engine_studio()
            .map(|studio| unsafe { (studio.get_model_by_index)(spectated.curstate.weaponmodel) })
            .filter(|m| !m.is_null())
            .map(|m| unsafe { (*m).name_str() }.into_owned())
            .unwrap_or_else(|| "<unresolved>".into());
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: match check -- viewmodel \"{viewmodel_name}\" vs held \"{held}\" (weaponmodel index {}) -> {}",
                spectated.curstate.weaponmodel,
                match verdict {
                    Some(true) => "match",
                    Some(false) => "MISMATCH, frame skipped",
                    None => "UNRESOLVED, frame allowed through",
                }
            ))
        };
    }

    verdict
}

fn viewmodel_match_inner(viewmodel_name: &str, spectated: &ClEntityS) -> Option<bool> {
    let studio = engine::engine_studio()?;
    let held = unsafe { (studio.get_model_by_index)(spectated.curstate.weaponmodel) };
    if held.is_null() {
        return None;
    }
    let held_name = unsafe { (*held).name_str() }.into_owned();
    let stem = third_person_stem(model_stem(viewmodel_name));
    if stem.is_empty() {
        return None;
    }
    let matched = model_stem(&held_name).contains(stem);
    if !matched {
        note_unmatched_pair(viewmodel_name, &held_name);
    }
    Some(matched)
}

/// Reads bipod state off the third-person model the spectated player is
/// holding.
///
/// Returns `None` for anything that is neither "bu" nor "bd", which is a real
/// and common case rather than an error: there are far more `p_` models than
/// weapons, because they also vary by stance. The MGs alone ship
/// `p_mg42bu` / `p_mg42bd` / `p_mg42pr` / `p_mg42sr`, and the Bren adds
/// `p_brenbr` / `p_brenpr` / `p_brensr` / `p_bren_l`. A player prone with an
/// MG is on one of those stance variants, so the deploy state is simply not
/// readable from the model name at that moment and the animation falls back to
/// whichever family was last known. Worth knowing before reading "deploy state
/// unknown" in a log as a failure.
fn get_spectated_deploy_state(
    weapon: &DeployableWeapon,
    entity: &ClEntityS,
) -> Option<DeployState> {
    let studio = engine::engine_studio()?;
    let weapon_model = unsafe { (studio.get_model_by_index)(entity.curstate.weaponmodel) };
    if weapon_model.is_null() {
        return None;
    }
    let name = unsafe { (*weapon_model).name_str() };
    if name.contains(weapon.deployed_marker) {
        Some(DeployState::Down)
    } else if name.contains(weapon.undeployed_marker) {
        Some(DeployState::Up)
    } else {
        None
    }
}

/// Counts the animations this fix has actually forced, so a session can be
/// judged without trusting scrollback -- reaching "running" says the
/// preconditions held, not that anything was corrected.
static ANIMATIONS_PLAYED: AtomicI32 = AtomicI32::new(0);

/// Reassurance that a long session is still working.
const ANIMATION_SUMMARY_EVERY: i32 = 100;

/// The body to play an animation with: the one the view model already has.
///
/// `pfnWeaponAnim`'s second argument is stored into the view model's
/// `curstate.body` (`cl.viewent + 0x314`; hw.dll pre-Anniversary +0xc990,
/// Anniversary +0x1963e0), and on DoD's view models the body picks the sleeve
/// bodygroup (US / British / Axis), so a fixed 0 dressed every Axis and British
/// player in US sleeves, or none (#1467). The game sets the right body itself
/// on every weapon change while spectating (`V_CalcRefdef` calls
/// `pfnWeaponAnim(0, EV_GetWeaponBody())`, client.dll +0x511f6: Allies get
/// the map's `m_bBritish`, Axis 2); its fire events pass that same body, and
/// the only other writer in hw.dll is `svc_weaponanim`, which carries the
/// server's. Keeping it keeps the sleeves the game chose.
fn sleeve_body(viewmodel_entity: *const ClEntityS) -> i32 {
    if viewmodel_entity.is_null() {
        return 0;
    }
    unsafe { (*viewmodel_entity).curstate.body }
}

fn play_viewmodel_animation(
    sequence: i32,
    reason: &str,
    state: Option<DeployState>,
    viewmodel: *mut ModelSPartial,
) {
    if sequence < 0 {
        // Worth seeing: it means the model had no sequence matching what the
        // deploy state asked for, which is a gap in the up/down mapping rather
        // than a no-op.
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: {reason} -- no matching sequence found, nothing played"
            ))
        };
        return;
    }
    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };

    let played = ANIMATIONS_PLAYED.fetch_add(1, Ordering::Relaxed) + 1;
    if played % ANIMATION_SUMMARY_EVERY == 0 {
        unsafe { crate::debug::report(&format!("anim_fix: {played} animations corrected so far")) };
    }
    let played_label = sequence_label(viewmodel, sequence as usize);
    let played_label = played_label.as_deref().unwrap_or("<unknown>");
    {
        let label = &played_label;
        let family = match state {
            Some(DeployState::Up) => "bipod up",
            Some(DeployState::Down) => "bipod down",
            None => "deploy state unknown",
        };
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: {reason} -- {family}, playing sequence {sequence} (\"{label}\")"
            ))
        };
    }

    let viewmodel_entity = unsafe { (engfuncs.get_view_model)() };
    let body = sleeve_body(viewmodel_entity);
    unsafe { (engfuncs.pfn_weapon_anim)(sequence, body) };
    // A draw is kept on through the game's own reset to idle (#1746);
    // anything else played ends that.
    if draw_guard::is_draw(played_label) && !viewmodel_entity.is_null() {
        draw_guard::note_draw(viewmodel, sequence, engine::client_time(), unsafe {
            (*viewmodel_entity).curstate.animtime
        });
    } else {
        draw_guard::forget();
    }
}

/// Runs after `client.dll`'s own `V_CalcRefdef`, which is where the game puts
/// the gun back to idle on a weapon change: a draw put back here never shows
/// the reset, since the gun is drawn after this. `apply()` looks again at the
/// start of the next frame, for a reset made anywhere else. Nothing to do,
/// and no engine call, unless a draw is being guarded, which only happens in
/// a spectated first-person view.
pub fn after_calc_refdef() {
    if !draw_guard::guarding() {
        return;
    }
    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };
    let viewmodel_entity = unsafe { (engfuncs.get_view_model)() };
    if viewmodel_entity.is_null() {
        return;
    }
    let viewmodel = unsafe { (*viewmodel_entity).model };
    if viewmodel.is_null() {
        return;
    }
    undo_reset_of_draw(viewmodel_entity, viewmodel, engine::client_time());
}

/// Puts a draw back when the game has reset the gun to idle under it, at the
/// point it had reached (see `draw_guard`).
fn undo_reset_of_draw(viewmodel_entity: *mut ClEntityS, viewmodel: *mut ModelSPartial, now: f64) {
    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };
    let sequence_now = unsafe { (*viewmodel_entity).curstate.sequence };
    let Some((sequence, animtime)) = draw_guard::reset_to_undo(viewmodel, sequence_now, now) else {
        return;
    };
    unsafe { (engfuncs.pfn_weapon_anim)(sequence, sleeve_body(viewmodel_entity)) };
    // `pfnWeaponAnim` restarts the sequence; its original start time carries
    // it on from where the reset cut it.
    unsafe { (*viewmodel_entity).curstate.animtime = animtime };
    if LOG_HELD_MODELS.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: the game put the gun back to idle during its draw -- draw (sequence {sequence}) put back, {} so far",
                draw_guard::restored()
            ))
        };
    }
}

// What `apply()` last saw, published for `on_weapon_fired`, which runs from
// the sound hook on the same thread but has none of this context.

/// Demo time of the last firing animation played, so the two independent
/// triggers cannot both play one shot.
static LAST_FIRE_PLAYED: AtomicU64 = AtomicU64::new(0);
/// The MG42's ~1200rpm puts 0.05s between rounds, so the window that keeps the
/// body-sequence and sound triggers from doubling up on a single shot has to
/// sit clear of that -- otherwise it would swallow real rounds of automatic
/// fire, which is the one case the sound trigger exists to catch.
const FIRE_DEDUP_SECONDS: f64 = 0.03;

/// Returns whether a firing animation should play now, or whether the other
/// trigger already played one for this same shot.
/// How long after a switch the new gun can't fire: `m_flNextAttack` is 0.5s
/// after `DefaultDeploy` (longer for the `TimedDeploy` weapons). A shot in
/// that window is the previous gun's, fired just before the switch.
const JUST_DREW_SECONDS: f64 = 0.5;

/// Whether the spectated player switched weapons less than
/// [`JUST_DREW_SECONDS`] ago.
fn just_drew(now: f64) -> bool {
    let at = f64::from_bits(LAST_DRAW_TRIGGERED.load(Ordering::Relaxed));
    at != 0.0 && now >= at && now - at < JUST_DREW_SECONDS
}

/// Whether a fire handler may play its fire animation on the first-person
/// gun (`EV_WeaponAnimation`, see `fire_sounds`). Not while spectating a
/// player who has just switched: the round belongs to the gun he put away,
/// and its animation index means nothing on the new one -- a K98's fire
/// played on the Luger he quick-switched to looks like the Luger firing.
pub fn allow_event_weapon_animation(sequence: i32) -> bool {
    if !active() || crate::spectator_target::in_eye_target().is_none() {
        return true;
    }
    if !just_drew(engine::client_time()) {
        return true;
    }
    unsafe {
        crate::debug::report(&format!(
            "anim_fix: a fire handler asked for sequence {sequence} on a gun drawn under {JUST_DREW_SECONDS}s ago -- the round was the previous gun's, not played"
        ))
    };
    false
}

fn claim_fire(now: f64) -> bool {
    let last = f64::from_bits(LAST_FIRE_PLAYED.load(Ordering::Relaxed));
    // `now < last` means the clock went backwards -- a demo restarting -- so
    // let it through rather than blocking until it catches up again.
    if now >= last && now - last < FIRE_DEDUP_SECONDS {
        return false;
    }
    LAST_FIRE_PLAYED.store(now.to_bits(), Ordering::Relaxed);
    true
}

static CURRENT_SPECTATED: AtomicI32 = AtomicI32::new(-1);
static CURRENT_VIEWMODEL: AtomicPtr<ModelSPartial> = AtomicPtr::new(std::ptr::null_mut());

/// The entity index the engine's own `GetViewModel()` currently renders a
/// first-person viewmodel for -- i.e. who the game actually thinks "you" are
/// this frame, independent of `CHudSpectator`'s own bookkeeping. `-1` before
/// the first frame. Read by `spectator_target.rs`'s diagnostic; see its
/// module doc for why the two are tracked side by side.
pub(crate) fn current_viewmodel_entity() -> i32 {
    CURRENT_SPECTATED.load(Ordering::Relaxed)
}
static CURRENT_DEPLOY_STATE: AtomicI32 = AtomicI32::new(-1);

/// Drops what `apply()` last published for `on_weapon_fired`, once there is no
/// spectated view to publish. Left standing, a POV demo watched after an HLTV
/// one played the old viewmodel's "shoot" index on the new gun whenever the
/// player with the old entity number fired: on an STG44, a reload (#613).
fn forget_published_view() {
    CURRENT_SPECTATED.store(-1, Ordering::Relaxed);
    CURRENT_VIEWMODEL.store(std::ptr::null_mut(), Ordering::Relaxed);
    CURRENT_DEPLOY_STATE.store(-1, Ordering::Relaxed);
    draw_guard::forget();
}
/// Last bipod state actually read off a "bu"/"bd" model, carried across the
/// stance variants that do not encode one. Cleared on a player switch, since
/// it says nothing about the next person.
static LAST_KNOWN_DEPLOY_STATE: AtomicI32 = AtomicI32::new(-1);

static PREVIOUS_SPECTATED_ENTITY: AtomicI32 = AtomicI32::new(-1);
static PREVIOUS_SEQUENCE: AtomicI32 = AtomicI32::new(-1);
static PREVIOUS_DEPLOY_STATE: AtomicI32 = AtomicI32::new(-1); // -1 none, 0 up, 1 down
/// Which weapon the viewmodel is *currently* showing, and since when.
///
/// Players switch weapons far faster than a draw animation takes to play --
/// one was measured alternating `p_colt` and `p_garand` six times in 1.5
/// seconds. That is real input, not engine noise: the spectated player's body
/// sequence changes on the *same frame*, `stand_pistol_aim` <->
/// `stand_rifle_aim`, which nothing happening only in the viewmodel could
/// cause. A POV recording of the same behaviour would start a draw each time
/// and cut each one short, so that is what to reproduce.
static SETTLED_VIEWMODEL: AtomicPtr<ModelSPartial> = AtomicPtr::new(std::ptr::null_mut());
/// When the last draw was triggered, so a weapon that changes and changes back
/// immediately does not produce a second one. Levels below `LEVEL_NO_COOLDOWN`
/// consult it; above, nothing does.
static LAST_DRAW_TRIGGERED: AtomicU64 = AtomicU64::new(0);

fn viewmodel_changed_to_a_new_weapon(current: *mut ModelSPartial, now: f64) -> bool {
    let previous = SETTLED_VIEWMODEL.swap(current, Ordering::Relaxed);
    if previous == current {
        return false;
    }
    // Nothing to draw *from* on the first weapon ever seen -- that is the
    // spectator arriving, not a switch.
    if previous.is_null() {
        return false;
    }
    LAST_DRAW_TRIGGERED.store(now.to_bits(), Ordering::Relaxed);
    true
}

/// Take the current viewmodel as the one in hand without treating it as a
/// switch the player made.
///
/// Used when the *spectator* moves to another player. The weapon in view
/// changes because the camera did, not because anybody drew anything, so a
/// draw animation there is simply wrong -- and it is not a rare edge: of the
/// draws in one measured session, 61 followed a spectated-player change rather
/// than a weapon change.
///
/// `apply()` already plays an idle on that frame, but that alone did not stop
/// it: the old settle timer kept running underneath and reported the new
/// weapon as a switch a frame or two later, after the branch that would have
/// suppressed it had been and gone.
fn adopt_viewmodel_without_drawing(current: *mut ModelSPartial) {
    SETTLED_VIEWMODEL.store(current, Ordering::Relaxed);
}

fn deploy_state_to_i32(state: Option<DeployState>) -> i32 {
    match state {
        None => -1,
        Some(DeployState::Up) => 0,
        Some(DeployState::Down) => 1,
    }
}

fn i32_to_deploy_state(v: i32) -> Option<DeployState> {
    match v {
        0 => Some(DeployState::Up),
        1 => Some(DeployState::Down),
        _ => None,
    }
}

/// Registers `apply()` to run every client frame. Safe to call regardless of
/// whether `ENABLED` is set -- `apply()` checks that itself, so this can be
/// installed unconditionally and toggled purely via the env var at any time
/// during the session (there's no per-install teardown needed).
pub fn install() {
    engine::set_per_frame_callback(apply);
}

/// Plays the firing animation from the weapon-fire *sound*, as a second
/// trigger behind the body-sequence one in `apply()`.
///
/// It exists for one case the body sequence cannot cover: a held trigger. The
/// server sets the player's body to `stand_mg_shoot` once and leaves it there
/// for the whole burst, so every round after the first has no sequence change
/// to detect, while the sound fires per round. Anything the body sequence
/// already caught is filtered out by `claim_fire`.
///
/// Called from `fire_sounds`' `EV_PlaySound` hook, on the engine thread, same as
/// `apply()`.
pub fn on_weapon_fired(entity_index: i32) {
    // A POV demo plays its own recorded animations (#613).
    if !active() {
        return;
    }

    // Confirmed live: `ent` is a real, varying player index (3, 5, 8, 10,
    // 12, 13 across one session), so the sound does name the shooter. Still
    // logged, because what it cannot yet show is a session where the spectated
    // player is among them.
    let spectated = CURRENT_SPECTATED.load(Ordering::Relaxed);
    let matched = entity_index == spectated;
    // Gunfire from the rest of the match vastly outnumbers the spectated
    // player's own, so the misses are verbose-only; a hit is always worth a line.
    if matched || LOG_HELD_MODELS.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: weapon-fire sound from entity {entity_index}, currently spectating {spectated} -- {}",
                if matched { "MATCH" } else { "ignored" }
            ))
        };
    }

    // Only the player actually being watched. Playing a viewmodel animation
    // because somebody else fired would be worse than missing the round.
    if entity_index < 0 || entity_index != spectated {
        return;
    }
    let viewmodel = CURRENT_VIEWMODEL.load(Ordering::Relaxed);
    if viewmodel.is_null() {
        return;
    }
    let now = engine::client_time();
    if just_drew(now) {
        // The sound is the previous gun's (a quick switch); the draw plays on.
        return;
    }
    if !claim_fire(now) {
        return;
    }
    // Safety: non-null, and the pointer `apply()` published this frame.
    crosshair_rule::note_shot(now, model_stem(&unsafe { (*viewmodel).name_str() }));

    let state = i32_to_deploy_state(CURRENT_DEPLOY_STATE.load(Ordering::Relaxed));
    let sequence = animation_lookup_any(ATTACK_SEQUENCES, state, viewmodel);
    play_viewmodel_animation(sequence, "spectated player fired (sound)", state, viewmodel);
}

/// Runs once per client frame (see `engine::set_per_frame_callback`).
pub fn apply() {
    // Until a frame gets as far as a spectated player in first person, there
    // is no POV to say the crosshair should be hidden. The one early return
    // that leaves the last answer standing is the viewmodel mismatch below,
    // which is a flicker inside such a view, not the end of one.
    let no_view = || {
        forget_published_view();
        crate::spectator_crosshair::set_pov_hides(None);
        crate::spectator_crosshair_gap::forget();
        crate::spectator_eye::set_prone(false);
        crate::spectator_gun::set_lowered(false);
    };
    // In a player's eyes with no viewmodel to show: he is dead (his weapon
    // goes with him), or holds nothing. POV has no crosshair for either, so
    // this hides it rather than handing the view back to the stock draw.
    let no_weapon = |engfuncs: &engine::ClEngineFuncsPartial| {
        let reason = crate::spectator_target::in_eye_target().map(|target| {
            let player = unsafe { (engfuncs.get_entity_by_index)(target) };
            // The body playing a death animation. Not `solid` (V_GetInEyePos's
            // test): an HLTV demo doesn't send it at a death. Not `health`:
            // it arrives as an unsigned byte, so -30 reads 226.
            let dying = !player.is_null()
                && unsafe { !(*player).model.is_null() }
                && sequence_label(unsafe { (*player).model }, unsafe {
                    (*player).curstate.sequence.max(0) as usize
                })
                .is_some_and(|label| label.starts_with("die") || label.starts_with("dead"));
            if dying {
                crosshair_rule::Hidden::Dead
            } else {
                crosshair_rule::Hidden::NoWeapon
            }
        });
        crate::spectator_crosshair::set_pov_hides(reason);
        crate::spectator_crosshair_gap::forget();
        crate::spectator_eye::set_prone(false);
        crate::spectator_gun::set_lowered(false);
    };
    if !enabled() {
        stage(STAGE_DISABLED);
        no_view();
        return;
    }
    let Some(engfuncs) = engine::engfuncs() else {
        stage(STAGE_NO_ENGFUNCS);
        no_view();
        return;
    };
    if unsafe { (engfuncs.is_spectate_only)() } == 0 {
        stage(STAGE_NOT_SPECTATING);
        no_view();
        return;
    }

    let viewmodel_entity = unsafe { (engfuncs.get_view_model)() };
    if viewmodel_entity.is_null() {
        stage_with(
            STAGE_NO_VIEWMODEL_ENTITY,
            viewmodel_entity,
            std::ptr::null_mut::<u8>(),
            -1,
        );
        no_weapon(engfuncs);
        return;
    }
    let viewmodel_model = unsafe { (*viewmodel_entity).model };
    if viewmodel_model.is_null() {
        stage_with(
            STAGE_NO_VIEWMODEL_MODEL,
            viewmodel_entity,
            viewmodel_model,
            unsafe { (*viewmodel_entity).index },
        );
        no_weapon(engfuncs);
        return;
    }
    let viewmodel_name = unsafe { (*viewmodel_model).name_str() }.into_owned();
    trace::note_viewmodel_sequence(unsafe { &*viewmodel_entity }, viewmodel_model);
    // Only the four bipod weapons have an up/down sequence split; every other
    // weapon still needs draw/reload/shoot driven, so this is no longer a
    // reason to bail out -- it just means there is no deploy state to track.
    let deployable = find_deployable_weapon(&viewmodel_name);
    note_viewmodel(&viewmodel_name, deployable.is_some(), viewmodel_model);

    let viewmodel_index = unsafe { (*viewmodel_entity).index };
    let spectated = unsafe { (engfuncs.get_entity_by_index)(viewmodel_index) };
    if spectated.is_null() || unsafe { (*spectated).player } == 0 {
        stage_with(
            STAGE_NO_SPECTATED_PLAYER,
            viewmodel_entity,
            viewmodel_model,
            viewmodel_index,
        );
        no_weapon(engfuncs);
        return;
    }
    let spectated = unsafe { &*spectated };

    // Before the mismatch filter, so stance changes are still recorded on
    // frames the filter drops.
    note_held_model(spectated);

    // The viewmodel flaps between a player's weapons faster than they could
    // possibly be switching. Acting on a frame where it disagrees with what
    // the player actually holds is what made "draw" fire ~30 times a second,
    // and it also meant the entity index published for the fire trigger was
    // whichever weapon happened to be showing.
    //
    // This has to come before any of the previous-state trackers are touched,
    // or the flap still registers as a change on the next agreeing frame.
    if viewmodel_matches_held_weapon(&viewmodel_name, spectated) == Some(false) {
        stage_with(
            STAGE_VIEWMODEL_MISMATCH,
            viewmodel_entity,
            viewmodel_model,
            viewmodel_index,
        );
        return;
    }

    let previous_entity = PREVIOUS_SPECTATED_ENTITY.swap(viewmodel_index, Ordering::Relaxed);
    let switched_players = previous_entity != viewmodel_index;
    if switched_players {
        // Says nothing about the new player.
        LAST_KNOWN_DEPLOY_STATE.store(-1, Ordering::Relaxed);
        // The single most useful line for reading a session back: which player
        // the camera moved to, and what they are holding according to their own
        // replicated state rather than the viewmodel.
        let held = engine::engine_studio()
            .map(|studio| unsafe { (studio.get_model_by_index)(spectated.curstate.weaponmodel) })
            .filter(|m| !m.is_null())
            .map(|m| unsafe { (*m).name_str() }.into_owned())
            .unwrap_or_else(|| "<unknown>".into());
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: now spectating {} (was {}), holding {held}, viewmodel \"{viewmodel_name}\"",
                describe_player(viewmodel_index),
                describe_player(previous_entity),
            ))
        };
    }

    stage_with(
        STAGE_RUNNING,
        viewmodel_entity,
        viewmodel_model,
        viewmodel_index,
    );

    // The spectated player's own body animation. Replicated, so unlike almost
    // anything else about another player's weapon it survives into an HLTV
    // demo, and its label names both the action and the stance. Everything
    // below is read off it.
    let body_label = if spectated.model.is_null() {
        None
    } else {
        sequence_label(spectated.model, spectated.curstate.sequence.max(0) as usize)
    };

    // Bipod state, preferring the body sequence because it carries the state in
    // every stance. The "bu"/"bd" model name is the fallback: it goes
    // unreadable whenever the player is on a stance variant that carries
    // neither marker (p_mg42pr.mdl, p_mg42sr.mdl), which is most of the time a
    // machine gunner actually matters. Falling back further to the last state
    // actually observed keeps the viewmodel in the right sequence family across
    // any remaining gap, rather than dropping to whichever family a bare lookup
    // happens to find first.
    let observed = deployable.and_then(|weapon| {
        body_label
            .as_deref()
            .and_then(deploy_state_from_body_sequence)
            .or_else(|| get_spectated_deploy_state(weapon, spectated))
    });
    let state = match observed {
        Some(seen) => {
            LAST_KNOWN_DEPLOY_STATE.store(deploy_state_to_i32(Some(seen)), Ordering::Relaxed);
            Some(seen)
        }
        // Only worth remembering for a weapon that has the two families at all.
        None if deployable.is_some() => {
            i32_to_deploy_state(LAST_KNOWN_DEPLOY_STATE.load(Ordering::Relaxed))
        }
        None => None,
    };

    // Published for the fire-event path, which runs from the sound hook rather
    // than from here and so has no view of any of this.
    CURRENT_SPECTATED.store(viewmodel_index, Ordering::Relaxed);
    CURRENT_VIEWMODEL.store(viewmodel_model, Ordering::Relaxed);
    CURRENT_DEPLOY_STATE.store(deploy_state_to_i32(state), Ordering::Relaxed);
    let previous_state = i32_to_deploy_state(PREVIOUS_DEPLOY_STATE.load(Ordering::Relaxed));
    let deploy_state_changed =
        previous_state.is_some() && state.is_some() && previous_state != state;

    let now = engine::client_time();
    if !switched_players {
        undo_reset_of_draw(viewmodel_entity, viewmodel_model, now);
    }
    let viewmodel_changed = viewmodel_changed_to_a_new_weapon(viewmodel_model, now);

    if switched_players {
        // A throw the previous player wound up must not empty this one's hand.
        grenade::forget("spectated player changed");
        // Nor do his draw and bolt timers hide this one's crosshair.
        crosshair_rule::forget();
        // His gun starts up, as the game's own does.
        crate::spectator_gun::reset();
        // Snap the new viewmodel straight to the right family's idle so it
        // doesn't sit on whatever sequence the previously-spectated player
        // left it on -- and adopt it as the weapon in hand, so the change of
        // camera is not mistaken for the new player drawing it.
        adopt_viewmodel_without_drawing(viewmodel_model);
        play_viewmodel_animation(
            animation_lookup_sequence("idle", state, viewmodel_model),
            "spectated player changed",
            state,
            viewmodel_model,
        );
    } else if deploy_state_changed {
        // TODO(R&D, unverified live): play the "uptodown"/"downtoup"-style
        // transition sequence here instead of snapping straight to idle.
        play_viewmodel_animation(
            animation_lookup_sequence("idle", state, viewmodel_model),
            "bipod deploy state changed",
            state,
            viewmodel_model,
        );
    } else {
        // Classify the action from the spectated player's body animation, not
        // the viewmodel's. Only on a *change* of sequence: the label persists
        // for as long as the animation runs, so acting on its mere presence
        // would restart the viewmodel animation every frame.
        let previous_sequence = PREVIOUS_SEQUENCE.load(Ordering::Relaxed);
        if previous_sequence != spectated.curstate.sequence {
            // Under the same switch as the held-model trail, because it answers
            // the same question and reads better next to it: the body label
            // names the stance outright ("prone_bar_reload"), where the `p_`
            // model name only abbreviates it.
            if LOG_HELD_MODELS.load(Ordering::Relaxed) {
                unsafe {
                    crate::debug::report(&format!(
                        "anim_fix: body sequence -> {} (index {})",
                        body_label.as_deref().unwrap_or("<unreadable>"),
                        spectated.curstate.sequence,
                    ))
                };
            }
            match body_label.as_deref().map(classify_body_sequence) {
                Some(BodyAction::Shoot)
                    if just_drew(now) && !is_grenade_viewmodel(&viewmodel_name) =>
                {
                    // Fired and switched in one update: the new gun can't
                    // have fired, and its draw plays below.
                    unsafe {
                        crate::debug::report(
                            "anim_fix: spectated player fired just as they switched -- the previous gun's round, the draw plays instead",
                        )
                    };
                }
                Some(BodyAction::Shoot) => {
                    if claim_fire(now) {
                        // A grenade's firing sequence is the *release*, and
                        // the grenade leaves the hand half a second later --
                        // so pin pull now, throw then. Every other weapon
                        // fires on the spot.
                        if is_grenade_viewmodel(&viewmodel_name) {
                            grenade::wind_up(now, state, viewmodel_model);
                        } else {
                            crosshair_rule::note_shot(now, model_stem(&viewmodel_name));
                            play_viewmodel_animation(
                                animation_lookup_any(ATTACK_SEQUENCES, state, viewmodel_model),
                                "spectated player fired",
                                state,
                                viewmodel_model,
                            );
                        }
                    } else {
                        // A detected shot that plays nothing looks identical in
                        // the log to a shot that was never detected, and the
                        // two have completely different causes. Say which.
                        unsafe {
                            crate::debug::report(
                                "anim_fix: spectated player fired, but the dedup window swallowed it -- the sound trigger should already have played this shot",
                            )
                        };
                    }
                }
                Some(BodyAction::Reload) => {
                    play_viewmodel_animation(
                        animation_lookup_sequence("reload", state, viewmodel_model),
                        "spectated player reloaded",
                        state,
                        viewmodel_model,
                    );
                }
                Some(BodyAction::Melee) => {
                    play_viewmodel_animation(
                        animation_lookup_any(MELEE_SEQUENCES, state, viewmodel_model),
                        "spectated player stabbed or swung his rifle",
                        state,
                        viewmodel_model,
                    );
                }
                _ => {}
            }
        }

        if viewmodel_changed {
            // A real switch draws anyway, so whatever a throw still had
            // coming is dropped -- unless this is a thrown grenade coming
            // back into hand, which is a catch and plays its own animation.
            let caught = grenade::weapon_changed(
                now,
                state,
                viewmodel_model,
                is_grenade_viewmodel(&viewmodel_name),
            );
            // Starts the crosshair's switch timer, unless a grenade is involved.
            crosshair_rule::note_deploy(now, model_stem(&viewmodel_name));
            if !caught {
                play_viewmodel_animation(
                    animation_lookup_sequence("draw", state, viewmodel_model),
                    "weapon changed",
                    state,
                    viewmodel_model,
                );
            }
        }
    }

    // Last, so anything this frame genuinely wanted to play has already had
    // its say: the throw a wind-up booked, and what follows it.
    if is_grenade_viewmodel(&viewmodel_name) {
        grenade::each_frame(now, state, viewmodel_model, &viewmodel_name, spectated);
    }

    // Whether the player's own view would have a crosshair right now.
    let gait_label = if spectated.model.is_null() {
        None
    } else {
        sequence_label(
            spectated.model,
            spectated.curstate.gaitsequence.max(0) as usize,
        )
    };
    let held_name = engine::engine_studio()
        .map(|studio| unsafe { (studio.get_model_by_index)(spectated.curstate.weaponmodel) })
        .filter(|held| !held.is_null())
        .map(|held| unsafe { (*held).name_str() }.into_owned())
        .unwrap_or_default();
    crate::spectator_eye::set_prone(crate::spectator_eye::is_prone(
        spectated.curstate.usehull,
        body_label.as_deref().unwrap_or(""),
        gait_label.as_deref().unwrap_or(""),
    ));
    sprint_turn::note_snapshot(
        f64::from(spectated.curstate.msg_time),
        spectated.curstate.origin.x,
        spectated.curstate.origin.y,
    );
    snapshot_motion::note_body_ahead(body_leaves_sprint_soon(
        spectated,
        body_label.as_deref().unwrap_or(""),
    ));
    snapshot_motion::note_snapshot(
        f64::from(spectated.curstate.msg_time),
        [
            spectated.curstate.origin.x,
            spectated.curstate.origin.y,
            spectated.curstate.origin.z,
        ],
        body_label.as_deref().unwrap_or(""),
        spectated.curstate.movetype,
    );
    let pov_view = crosshair_rule::View {
        body: body_label.as_deref().unwrap_or(""),
        gait: gait_label.as_deref().unwrap_or(""),
        movetype: spectated.curstate.movetype,
        held_stem: model_stem(&held_name),
    };
    crate::spectator_crosshair::set_pov_hides(crosshair_rule::hidden_because(&pov_view, now));
    // The gap POV's red crosshair would have (#308).
    crate::spectator_crosshair_gap::note_watched(&crate::spectator_crosshair_gap::Watched {
        entity: viewmodel_index,
        viewmodel: &viewmodel_name,
        deployed: crosshair_rule::is_deployed(pov_view.body),
        time: f64::from(spectated.curstate.msg_time),
        origin: [
            spectated.curstate.origin.x,
            spectated.curstate.origin.y,
            spectated.curstate.origin.z,
        ],
    });
    // After hidden_because, which keeps the prone timer current.
    let lowered = crosshair_rule::gun_lowered_code(&pov_view, now);
    crate::spectator_gun::set_lowered(lowered != 0);
    crate::gun_log::note_spec_reason(lowered);

    PREVIOUS_DEPLOY_STATE.store(deploy_state_to_i32(state), Ordering::Relaxed);
    PREVIOUS_SEQUENCE.store(spectated.curstate.sequence, Ordering::Relaxed);
}

#[cfg(test)]
pub(crate) mod tests;
