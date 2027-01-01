//! When the player's own view would have no crosshair, so the spectated view
//! of them should have none either (issue #310).
//!
//! ## Live play, not POV-demo playback
//!
//! The reference is what a player sees while playing. A POV demo played back
//! shows the crosshair in four of the states below -- the switch timer, the
//! reload, the bolt cycle and the jump -- because the client's own weapon and
//! jump prediction does not run during playback (measured on about 13,000
//! frames of six POV demos; `docs/goldsrc_crosshair.md` section 2).
//! Live play was chosen after comparing both.
//!
//! ## DoD's rule
//!
//! `CHudDoDCrossHair::Draw` (`client+0x2cd20`) draws the POV crosshair only
//! when `ShouldDrawCrossHair` (`client+0x2d0e0`) says so. That function was
//! read out of the binary and matched against `whamemer/dod13-client`'s
//! `cl_dll/dod_crosshair.cpp`; the full table is on #310. It hides the
//! crosshair when any of these holds:
//!
//! - a timer, `flBoltHideXHair`, is running. Three things start it: a weapon
//!   deploy (0.5s through `DefaultDeploy`; `TimedDeploy` weapons set their
//!   own, see [`deploy_seconds`]), a reload (the reload's length), and a shot
//!   from a bolt rifle (its fire delay, 1.6s);
//! - the gun is lowered (`g_ihidexhair`): sprinting, going into or out of
//!   prone, crawling, in the air after a jump, on a ladder -- unless deployed
//!   on a machine gun;
//! - the weapon has no crosshair: the US and German knives, the spade, the
//!   mortar; the Springfield, scoped K98 and scoped Enfield, zoomed or not;
//! - the weapon is an MG42, MG34 or .30 cal that is not deployed;
//! - the player is dead.
//!
//! ## What a spectator has for each
//!
//! All of it is replicated player state, or something `anim_fix` already
//! detects for the viewmodel:
//!
//! | POV's test | read here from |
//! | --- | --- |
//! | deploy | the viewmodel settling on a new weapon |
//! | reload | the body sequence reading `*_reload` |
//! | bolt-rifle shot | a shot (body animation or fire sound) while holding one |
//! | sprint | gait `dod_sprint` -- actual motion, where POV tests the keys; held through a turn's gait flicker (`sprint_turn`); in a fall off an edge, only while the body stays `sprint_*` (`snapshot_motion`) |
//! | prone transition | 1.5s from the body entering `get_down` / `get_up` |
//! | crawl | gait `prone_forward` while the origin moves (`dod_crawl` is the crouched walk; `snapshot_motion`) |
//! | jump | body `jump`, from take-off until landing; a crouched take-off from the origin (`snapshot_motion`) |
//! | ladder | `movetype` 5 |
//! | weapon | the third-person model held |
//! | MG deployed | body `sandbag_*` / `bipod_*` |
//! | dead | body `die_*` / `dead*` (also checked when there is no viewmodel) |
//! | no weapon | no viewmodel while in his eyes |
//!
//! ## Left out, deliberately
//!
//! - **A plain fall** (walking off an edge without jumping): POV keeps the
//!   crosshair for that too (it hides only after a jump, `g_iinjump`), so
//!   there is nothing to leave out. Noted because it is easy to get wrong.
//! - **Underwater**: POV hides only when fully submerged, and the body's
//!   `swim` sequence covers swimming on the surface too.
//! - **The scoped FG42 while zoomed**: zoom is not replicated for others.
//! - **A zoomed sniper rifle with `ds_hud_show_scope 0`**: POV shows the
//!   scope there, which a demo only draws with that setting on, so the middle
//!   of the view is empty. Keeping the crosshair would not fill it: the game's
//!   own spectator draw skips the crosshair while the view is zoomed, whatever
//!   this rule says, and the stock HLTV view of a zoomed sniper shows nothing
//!   there either (`docs/goldsrc_crosshair.md` section 2 has the gate and the
//!   in-game check on both builds).
//! - **Switching to or from a grenade**: grenades do not deploy through
//!   `DefaultDeploy`, so switching to one starts no timer. Switching *from*
//!   one to a gun would, by the code, but live play showed no hide either
//!   way (2026-09-28), so neither direction starts it here.
//!
//! The British knife is the US knife's weapon with another model, and the
//! paratrooper knife is the German knife's, so both are in the list by model.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// `flBoltHideXHair` after `DefaultDeploy` (`hl_weapons.cpp`, and the same
/// 0.5 in the binary).
const DEPLOY_SECONDS: f64 = 0.5;

/// How long drawing this weapon hides the crosshair, by viewmodel stem, or
/// `None` for the grenades, which start no timer. Most weapons deploy through
/// `DefaultDeploy` (0.5s); the ones through `TimedDeploy` set the timer to
/// their own attack time (`dlls/wpn_shared/*.cpp` in dod13-client, with the
/// times from its `WpnInfo` table).
fn deploy_seconds(viewmodel_stem: &str) -> Option<f64> {
    match viewmodel_stem {
        "grenade" | "stick" | "mills" => None,
        "k43" => Some(0.8),
        // CPistol::Deploy: anim_drawtime. The Luger has its own DefaultDeploy.
        "colt" => Some(0.68),
        "webley" => Some(1.0),
        "bazooka" | "panzerschreck" | "piat" => Some(1.0),
        _ => Some(DEPLOY_SECONDS),
    }
}
/// `WpnInfo[WEAPON_KAR].anim_firedelay`, which the K98 and the Enfield both
/// use for the timer after a shot.
const BOLT_CYCLE_SECONDS: f64 = 1.6;
/// `i_ProneCounter`: how long the gun stays lowered from the start of going
/// prone or getting up. The body's `get_down` runs 1.3s and `get_up` 2.0s, so
/// neither sequence's own length is the answer.
const PRONE_TRANSITION_SECONDS: f64 = 1.5;
/// `MOVETYPE_FLY`: on a ladder.
const MOVETYPE_FLY: i32 = 5;

// Demo times as f64 bits, zero for "none".
static DEPLOYED_AT: AtomicU64 = AtomicU64::new(0);
/// How long the last deploy's timer runs, as f64 bits.
static DEPLOY_LENGTH: AtomicU64 = AtomicU64::new(0);
/// Whether the weapon drawn last was a grenade.
static HELD_A_GRENADE: AtomicBool = AtomicBool::new(false);
static BOLT_SHOT_AT: AtomicU64 = AtomicU64::new(0);
static PRONE_TRANSITION_AT: AtomicU64 = AtomicU64::new(0);
/// Which transition the body was in last frame: 0 none, 1 down, 2 up.
static IN_TRANSITION: AtomicU8 = AtomicU8::new(0);

fn since(cell: &AtomicU64, now: f64) -> Option<f64> {
    let at = f64::from_bits(cell.load(Ordering::Relaxed));
    // A clock that went backwards is a new demo; nothing from before counts.
    (at != 0.0 && now >= at).then_some(now - at)
}

/// The spectated player drew a weapon, named by its viewmodel's stem. Starts
/// the timer unless the new weapon or the one before it is a grenade.
pub(super) fn note_deploy(now: f64, viewmodel_stem: &str) {
    let length = deploy_seconds(viewmodel_stem);
    let from_a_grenade = HELD_A_GRENADE.swap(length.is_none(), Ordering::Relaxed);
    let (at, length) = match length {
        Some(length) if !from_a_grenade => (now, length),
        _ => (0.0, 0.0),
    };
    DEPLOYED_AT.store(at.to_bits(), Ordering::Relaxed);
    DEPLOY_LENGTH.store(length.to_bits(), Ordering::Relaxed);
    // A shot belongs to the weapon that fired it.
    BOLT_SHOT_AT.store(0, Ordering::Relaxed);
}

/// The spectated player fired. Only a bolt rifle's shot starts the timer.
/// Takes the *viewmodel's* stem (`98k`, not `k98`): the fire-sound path that
/// also calls this has the viewmodel to hand and not the held model.
pub(super) fn note_shot(now: f64, viewmodel_stem: &str) {
    if cycles_a_bolt(viewmodel_stem) {
        BOLT_SHOT_AT.store(now.to_bits(), Ordering::Relaxed);
    }
}

/// The camera moved to another player: the timers were the last one's.
pub(super) fn forget() {
    DEPLOYED_AT.store(0, Ordering::Relaxed);
    DEPLOY_LENGTH.store(0, Ordering::Relaxed);
    HELD_A_GRENADE.store(false, Ordering::Relaxed);
    BOLT_SHOT_AT.store(0, Ordering::Relaxed);
    PRONE_TRANSITION_AT.store(0, Ordering::Relaxed);
    IN_TRANSITION.store(0, Ordering::Relaxed);
    super::sprint_turn::forget();
    super::snapshot_motion::forget();
}

/// Starts the prone timer on the frame the body enters `get_down` or
/// `get_up`. A player first seen mid-transition starts it then, which can
/// only run long, by less than the transition.
fn note_body(now: f64, body: &str) {
    let transition = match body {
        "get_down" => 1,
        "get_up" => 2,
        _ => 0,
    };
    if IN_TRANSITION.swap(transition, Ordering::Relaxed) != transition && transition != 0 {
        PRONE_TRANSITION_AT.store(now.to_bits(), Ordering::Relaxed);
    }
}

/// The unscoped bolt rifles, by viewmodel stem (`v_98k`, `v_enfield`). The
/// scoped ones never show a crosshair at all.
fn cycles_a_bolt(viewmodel_stem: &str) -> bool {
    matches!(viewmodel_stem, "98k" | "enfield")
}

/// Weapons POV never draws a crosshair for: ids 1, 2, 19 and 32 in the
/// binary (US knife, German knife, spade, mortar), and the three scoped
/// rifles, which GL hides whether zoomed or not. Id 1 is held as `amerk` or,
/// by the British, `fairbairn`; id 2 as `paraknife` (`youthk` is the older
/// model some servers still send).
fn has_no_crosshair(held_stem: &str) -> bool {
    matches!(
        held_stem,
        "amerk"
            | "fairbairn"
            | "paraknife"
            | "youthk"
            | "spade"
            | "mortar"
            | "spring"
            | "spring_l"
            | "k98s"
            | "k98s_l"
            | "enfields"
            | "enfields_l"
    )
}

/// The three machine guns that only have a crosshair while deployed.
fn is_machine_gun(held_stem: &str) -> bool {
    held_stem.starts_with("mg42") || held_stem.starts_with("mg34") || held_stem.starts_with("30cal")
}

/// Deployed on a ledge or on the bipod, read from the body: `sandbag_*` and
/// `bipod_*`, in their aim, shoot and reload forms alike. Also what the red
/// crosshair's gap calls deployed (`IsInMGDeploy`).
pub(super) fn is_deployed(body: &str) -> bool {
    body.starts_with("sandbag_") || body.starts_with("bipod_")
}

/// What the spectated player is doing, as far as the crosshair cares.
pub(super) struct View<'a> {
    /// The body sequence's label, e.g. `stand_bolt_aim`.
    pub body: &'a str,
    /// The gait sequence's label, e.g. `dod_sprint`.
    pub gait: &'a str,
    pub movetype: i32,
    /// The third-person weapon model's stem, e.g. `k98s`.
    pub held_stem: &'a str,
}

/// Why POV would hide the crosshair. A small enum rather than text so the
/// current reason fits in one atomic for `ds_debug_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Hidden {
    Dead = 1,
    NoWeapon,
    NoCrosshairWeapon,
    UndeployedMachineGun,
    JustDrew,
    Reloading,
    CyclingBolt,
    Sprinting,
    ProneTransition,
    Crawling,
    InTheAir,
    OnALadder,
}

impl Hidden {
    const ALL: [Hidden; 12] = [
        Hidden::Dead,
        Hidden::NoWeapon,
        Hidden::NoCrosshairWeapon,
        Hidden::UndeployedMachineGun,
        Hidden::JustDrew,
        Hidden::Reloading,
        Hidden::CyclingBolt,
        Hidden::Sprinting,
        Hidden::ProneTransition,
        Hidden::Crawling,
        Hidden::InTheAir,
        Hidden::OnALadder,
    ];

    /// The reason stored as `code`, or `None` for 0 ("drawn") and anything
    /// that is not a reason.
    pub(crate) fn from_code(code: u8) -> Option<Hidden> {
        Hidden::ALL.into_iter().find(|reason| *reason as u8 == code)
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Hidden::Dead => "dead",
            Hidden::NoWeapon => "no weapon in hand",
            Hidden::NoCrosshairWeapon => "this weapon has no crosshair",
            Hidden::UndeployedMachineGun => "machine gun not deployed",
            Hidden::JustDrew => "just drew the weapon",
            Hidden::Reloading => "reloading",
            Hidden::CyclingBolt => "cycling the bolt",
            Hidden::Sprinting => "sprinting",
            Hidden::ProneTransition => "going prone or getting up",
            Hidden::Crawling => "crawling",
            Hidden::InTheAir => "in the air",
            Hidden::OnALadder => "on a ladder",
        }
    }
}

/// The first reason POV would hide the crosshair now, or `None` if it draws.
/// Call once a frame: it also watches the body for the start of a prone
/// transition.
pub(super) fn hidden_because(view: &View, now: f64) -> Option<Hidden> {
    let View {
        body, held_stem, ..
    } = *view;
    note_body(now, body);
    if body.starts_with("die_") || body.starts_with("dead") {
        return Some(Hidden::Dead);
    }
    if has_no_crosshair(held_stem) {
        return Some(Hidden::NoCrosshairWeapon);
    }
    let deployed = is_deployed(body);
    if is_machine_gun(held_stem) && !deployed {
        return Some(Hidden::UndeployedMachineGun);
    }
    let deploy_length = f64::from_bits(DEPLOY_LENGTH.load(Ordering::Relaxed));
    if since(&DEPLOYED_AT, now).is_some_and(|s| s < deploy_length) {
        return Some(Hidden::JustDrew);
    }
    if body.contains("reload") || body.contains("zoomload") {
        return Some(Hidden::Reloading);
    }
    if since(&BOLT_SHOT_AT, now).is_some_and(|s| s < BOLT_CYCLE_SECONDS) {
        return Some(Hidden::CyclingBolt);
    }
    lowered_because(view, now)
}

/// Whether the player's own gun would be lowered off screen now
/// (`DoDGunGoOnOffScreen`, issue #559): the same states as the crosshair's
/// lowered ones, whatever the weapon. Call after [`hidden_because`] in the
/// same frame, which keeps the prone timer up to date.
#[cfg(test)]
fn gun_lowered(view: &View, now: f64) -> bool {
    lowered_because(view, now).is_some()
}

/// `gun_lowered` with the reason, for `ds_debug_log_gun_lowered`
/// (#704): 0 when the gun is up, else the [`Hidden`] value.
pub(super) fn gun_lowered_code(view: &View, now: f64) -> u8 {
    lowered_because(view, now).map_or(0, |why| why as u8)
}

/// The gun-lowered states (`g_ihidexhair`), none of which apply on a deployed
/// gun.
fn lowered_because(view: &View, now: f64) -> Option<Hidden> {
    let View {
        body,
        gait,
        movetype,
        ..
    } = *view;
    if !is_deployed(body) {
        // The server keeps the sprint gait through a fall off an edge; the
        // body says when he let go of the key.
        if super::snapshot_motion::let_go_of_sprint() {
            super::sprint_turn::let_go();
        } else if super::sprint_turn::lowered(gait == "dod_sprint", now) {
            return Some(Hidden::Sprinting);
        }
        if since(&PRONE_TRANSITION_AT, now).is_some_and(|s| s < PRONE_TRANSITION_SECONDS) {
            return Some(Hidden::ProneTransition);
        }
        // The server keeps the crawl gait up to 0.6 s after he stops.
        if gait == "prone_forward" && !super::snapshot_motion::still() {
            return Some(Hidden::Crawling);
        }
        if body == "jump" || super::snapshot_motion::in_the_air() {
            return Some(Hidden::InTheAir);
        }
        if movetype == MOVETYPE_FLY {
            return Some(Hidden::OnALadder);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim_fix::tests::lock_statics;

    fn view<'a>(body: &'a str, gait: &'a str, held_stem: &'a str) -> View<'a> {
        View {
            body,
            gait,
            movetype: 3,
            held_stem,
        }
    }

    #[test]
    fn standing_with_a_rifle_shows_the_crosshair() {
        let _statics = lock_statics();
        forget();
        for (body, gait, held) in [
            ("stand_rifle_aim", "dod_idle1", "garand"),
            ("crouch_stg44_aim", "dod_crouch_idle", "stg44"),
            ("stand_rifle_shoot", "dod_walk", "garand"),
            // Lying prone and still keeps it; so does a deployed machine gun.
            ("prone_rifle_aim", "prone_idle", "garand"),
            ("bipod_mg_aim", "prone_idle", "mg42bd"),
            ("sandbag_30cal_shoot", "dod_idle1", "30cal"),
            // Crouched and walking: `dod_crawl` is not the prone crawl.
            ("crouch_rifle_aim", "dod_crawl", "garand"),
            ("stand_gren_aim", "dod_walk", "grenade"),
            ("stand_bazooka_aim", "dod_walk", "bazooka"),
        ] {
            assert_eq!(
                hidden_because(&view(body, gait, held), 10.0),
                None,
                "{body} / {gait} / {held}"
            );
        }
    }

    #[test]
    fn the_lowered_gun_states_hide_it() {
        let _statics = lock_statics();
        forget();
        for (body, gait, why) in [
            ("sprint_bolt_aim", "dod_sprint", Hidden::Sprinting),
            ("prone_rifle_aim", "prone_forward", Hidden::Crawling),
            ("jump", "dod_jog", Hidden::InTheAir),
        ] {
            assert_eq!(
                hidden_because(&view(body, gait, "garand"), 10.0),
                Some(why),
                "{body} / {gait}"
            );
        }
        let ladder = View {
            movetype: MOVETYPE_FLY,
            ..view("stand_rifle_aim", "dod_idle1", "garand")
        };
        assert_eq!(hidden_because(&ladder, 10.0), Some(Hidden::OnALadder));
    }

    #[test]
    fn weapons_without_a_crosshair_never_show_one() {
        let _statics = lock_statics();
        forget();
        for held in [
            "amerk",
            "fairbairn",
            "paraknife",
            "youthk",
            "spade",
            "mortar",
            "spring",
            "k98s",
            "k98s_l",
            "enfields",
        ] {
            assert_eq!(
                hidden_because(&view("stand_bolt_aim", "dod_idle1", held), 10.0),
                Some(Hidden::NoCrosshairWeapon),
                "{held}"
            );
        }
    }

    #[test]
    fn a_machine_gun_has_one_only_while_deployed() {
        let _statics = lock_statics();
        forget();
        for held in ["mg42bu", "mg34pr", "30cal"] {
            assert_eq!(
                hidden_because(&view("stand_mg_aim", "dod_idle1", held), 10.0),
                Some(Hidden::UndeployedMachineGun),
                "{held}"
            );
            assert_eq!(
                hidden_because(&view("sandbag_mg_aim", "dod_idle1", held), 10.0),
                None,
                "{held} deployed"
            );
        }
        // The BAR, FG42 and Bren keep theirs either way.
        assert_eq!(
            hidden_because(&view("stand_bar_aim", "dod_idle1", "barbu"), 10.0),
            None
        );
    }

    #[test]
    fn going_prone_or_getting_up_hides_it_for_a_second_and_a_half() {
        let _statics = lock_statics();
        forget();
        // Measured in a POV demo: hidden 1.53s from the start of each, though
        // `get_down` plays for 1.3s and `get_up` for 2.0s.
        let down = view("get_down", "look_idle", "barbu");
        assert_eq!(hidden_because(&down, 100.0), Some(Hidden::ProneTransition));
        assert_eq!(hidden_because(&down, 101.2), Some(Hidden::ProneTransition));
        // Lying still, the body sequence over, the timer still running.
        let prone = view("prone_rifle_aim", "prone_idle", "barbu");
        assert_eq!(hidden_because(&prone, 101.4), Some(Hidden::ProneTransition));
        assert_eq!(hidden_because(&prone, 101.5), None);

        let up = view("get_up", "look_idle", "barbu");
        assert_eq!(hidden_because(&up, 110.0), Some(Hidden::ProneTransition));
        assert_eq!(hidden_because(&up, 111.4), Some(Hidden::ProneTransition));
        // Still in `get_up`, but the gun is already back.
        assert_eq!(hidden_because(&up, 111.6), None);
        forget();
    }

    #[test]
    fn a_reload_hides_it_for_as_long_as_the_body_reloads() {
        let _statics = lock_statics();
        forget();
        assert_eq!(
            hidden_because(&view("stand_garand_reload", "dod_idle1", "garand"), 10.0),
            Some(Hidden::Reloading)
        );
        assert_eq!(
            hidden_because(&view("stand_rifle_aim", "dod_idle1", "garand"), 10.0),
            None
        );
    }

    #[test]
    fn drawing_a_weapon_hides_it_for_half_a_second_but_not_a_grenade() {
        let _statics = lock_statics();
        forget();
        let rifle = view("stand_rifle_aim", "dod_idle1", "garand");
        note_deploy(20.0, "garand");
        assert_eq!(hidden_because(&rifle, 20.0), Some(Hidden::JustDrew));
        assert_eq!(hidden_because(&rifle, 20.49), Some(Hidden::JustDrew));
        assert_eq!(hidden_because(&rifle, 20.5), None);

        let grenade = view("stand_gren_aim", "dod_idle1", "grenade");
        note_deploy(30.0, "grenade");
        assert_eq!(hidden_because(&grenade, 30.1), None);
        // And back from the grenade to the rifle: no timer either.
        note_deploy(31.0, "garand");
        assert_eq!(hidden_because(&rifle, 31.1), None);
        // The next switch after that is an ordinary one again.
        note_deploy(40.0, "luger");
        assert_eq!(
            hidden_because(&view("stand_pistol_aim", "dod_idle1", "luger"), 40.4),
            Some(Hidden::JustDrew)
        );
        forget();
    }

    #[test]
    fn timed_deploys_hide_it_for_their_own_time() {
        let _statics = lock_statics();
        forget();
        let k43 = view("stand_rifle_aim", "dod_idle1", "k43");
        note_deploy(50.0, "k43");
        assert_eq!(hidden_because(&k43, 50.79), Some(Hidden::JustDrew));
        assert_eq!(hidden_because(&k43, 50.81), None);
        let colt = view("stand_pistol_aim", "dod_idle1", "colt");
        note_deploy(60.0, "colt");
        assert_eq!(hidden_because(&colt, 60.6), Some(Hidden::JustDrew));
        assert_eq!(hidden_because(&colt, 60.7), None);
        forget();
    }

    #[test]
    fn a_bolt_rifle_hides_it_while_the_bolt_cycles() {
        let _statics = lock_statics();
        forget();
        let k98 = view("stand_bolt_aim", "dod_idle1", "k98");
        note_shot(40.0, "98k");
        assert_eq!(hidden_because(&k98, 40.1), Some(Hidden::CyclingBolt));
        assert_eq!(hidden_because(&k98, 41.59), Some(Hidden::CyclingBolt));
        assert_eq!(hidden_because(&k98, 41.6), None);

        // A Garand's shot starts nothing.
        note_shot(50.0, "garand");
        assert_eq!(
            hidden_because(&view("stand_rifle_aim", "dod_idle1", "garand"), 50.1),
            None
        );
        // And a new demo's clock, behind the old one, clears a stale timer.
        note_shot(60.0, "enfield");
        assert_eq!(
            hidden_because(&view("stand_bolt_aim", "dod_idle1", "enfield"), 5.0),
            None
        );
        forget();
    }

    #[test]
    fn the_gun_lowers_in_the_lowered_states_whatever_the_weapon() {
        let _statics = lock_statics();
        forget();
        // A sniper rifle has no crosshair, but the gun still lowers.
        assert!(gun_lowered(
            &view("sprint_bolt_aim", "dod_sprint", "spring"),
            10.0
        ));
        assert!(gun_lowered(&view("jump", "look_idle", "garand"), 10.0));
        assert!(gun_lowered(
            &view("prone_rifle_aim", "prone_forward", "garand"),
            10.0
        ));
        // Reloading and switching hide the crosshair, not the gun.
        assert!(!gun_lowered(
            &view("stand_garand_reload", "dod_idle1", "garand"),
            10.0
        ));
        assert!(!gun_lowered(
            &view("stand_rifle_aim", "dod_idle1", "garand"),
            10.0
        ));
        // A deployed machine gun stays up.
        assert!(!gun_lowered(
            &view("bipod_mg_aim", "prone_forward", "mg42bd"),
            10.0
        ));
    }

    #[test]
    fn the_snapshots_end_a_crawl_and_catch_a_crouched_jump() {
        let _statics = lock_statics();
        forget();
        let crawl = view("prone_rifle_aim", "prone_forward", "garand");
        // Crawling: the origin moves, so the gait's word stands.
        for i in 0..4 {
            super::super::snapshot_motion::note_snapshot(
                10.0 + f64::from(i) * 0.035,
                [f32::from(i as u8) * 1.5, 0.0, 0.0],
                "prone_rifle_aim",
                3,
            );
        }
        assert_eq!(hidden_because(&crawl, 10.11), Some(Hidden::Crawling));
        // Stopped for over 0.1 s: up, though the gait still says crawl.
        for i in 4..8 {
            super::super::snapshot_motion::note_snapshot(
                10.0 + f64::from(i) * 0.035,
                [4.5, 0.0, 0.0],
                "prone_rifle_aim",
                3,
            );
        }
        assert_eq!(hidden_because(&crawl, 10.25), None);

        forget();
        // A crouched take-off the body never shows as `jump`.
        let crouched = view("crouch_bolt_aim", "dod_crawl", "k98");
        for (i, z) in [0.0, 0.0, 0.0, 8.0, 16.0].into_iter().enumerate() {
            super::super::snapshot_motion::note_snapshot(
                20.0 + i as f64 * 0.035,
                [0.0, 0.0, z],
                "crouch_bolt_aim",
                3,
            );
        }
        assert_eq!(hidden_because(&crouched, 20.15), Some(Hidden::InTheAir));
        forget();
    }

    #[test]
    fn a_sprint_let_go_off_an_edge_raises_the_gun_until_he_lands() {
        let _statics = lock_statics();
        forget();
        // Sprinting off an edge at 10.0, the body leaving sprint at 10.2;
        // the gait reads sprint all the way down and after.
        let body = |t: f64| {
            if t < 10.2 {
                "sprint_bolt_aim"
            } else {
                "stand_bolt_aim"
            }
        };
        let mut seen = Vec::new();
        for i in 0..24 {
            let t = 9.86 + f64::from(i) * 0.035;
            let a = (t - 10.0).max(0.0) as f32;
            let z = (-400.0 * a * a).max(-100.0);
            super::super::snapshot_motion::note_snapshot(t, [t as f32 * 270.0, 0.0, z], body(t), 3);
            let down = gun_lowered(&view(body(t), "dod_sprint", "k98"), t);
            seen.push((t, z, down));
        }
        // He reaches the floor on the snapshot at 10.525; the fall ends on
        // the next one, which no longer falls.
        for (t, z, down) in seen {
            let falling_after_let_go = t > 10.2 && t < 10.53;
            assert_eq!(down, !falling_after_let_go, "at {t:.3} (z {z:.1})");
        }
        forget();
    }

    #[test]
    fn every_reason_survives_the_trip_through_its_code() {
        for reason in Hidden::ALL {
            assert_eq!(Hidden::from_code(reason as u8), Some(reason));
            assert!(!reason.text().is_empty());
        }
        assert_eq!(Hidden::from_code(0), None);
        assert_eq!(Hidden::from_code(200), None);
    }

    #[test]
    fn dead_hides_it() {
        let _statics = lock_statics();
        forget();
        assert_eq!(
            hidden_because(&view("die_headshot", "dod_idle1", "garand"), 10.0),
            Some(Hidden::Dead)
        );
    }
}
