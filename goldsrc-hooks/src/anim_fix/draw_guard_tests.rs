use super::*;

const GARAND: usize = 0x1000;
const LUGER: usize = 0x2000;
const DRAW: i32 = 6;
const SLEEVES: i32 = 2;
/// The Garand's draw: longer than the cap, so the cap bounds it.
const GARAND_DRAW_SECONDS: Option<f32> = Some(1.2);
const FRAME: f64 = 1.0 / 60.0;

/// hw.dll's view model as `pfnWeaponAnim` and the render treat it:
/// `pfnWeaponAnim` stores the sequence and restarts it at the next render
/// (`cl.weaponsequence`, start time zeroed), which then writes it into
/// `curstate.sequence`. Each call that reaches it restarts the sequence,
/// which replays its frame-1 select sound.
struct FakeEngine {
    model: usize,
    pending: i32,
    body: i32,
    /// Every sequence `pfnWeaponAnim` was called with, in order.
    calls: Vec<i32>,
}

impl FakeEngine {
    fn holding(model: usize) -> Self {
        Self {
            model,
            pending: 0,
            body: 0,
            calls: Vec::new(),
        }
    }

    /// The sequence the render draws the gun on.
    fn render(&self) -> i32 {
        self.pending
    }
}

impl ViewGun for FakeEngine {
    fn model(&self) -> usize {
        self.model
    }
    fn set_body(&mut self, body: i32) {
        self.body = body;
    }
    fn weapon_anim(&mut self, sequence: i32, body: i32) {
        self.pending = sequence;
        self.body = body;
        self.calls.push(sequence);
    }
}

/// One frame in the engine's order: `apply()` (playing the fix's draw when
/// `plays_draw`), then `V_CalcRefdef` (where the game resets the gun through
/// the hook when `game_resets`), then the render. Returns what was drawn.
fn frame(
    state: &GuardState,
    engine: &mut FakeEngine,
    at: f64,
    plays_draw: bool,
    game_resets: bool,
) -> i32 {
    if plays_draw {
        engine.weapon_anim(DRAW, SLEEVES);
        state.note_played("draw", engine.model, DRAW, at, GARAND_DRAW_SECONDS);
    }
    state.begin_calc_refdef();
    if game_resets && state.pass_game_weapon_anim(0, SLEEVES, at) {
        engine.weapon_anim(0, SLEEVES);
    }
    state.end_calc_refdef(engine);
    engine.render()
}

/// #1746's demo: the draw on frame 0, the game's reset 2 and 4 frames in
/// (0.033 and 0.067 s), then the window's frames to its end.
fn play_the_switch(state: &GuardState, engine: &mut FakeEngine) -> Vec<i32> {
    (0..40)
        .map(|f| {
            let at = 10.0 + f64::from(f) * FRAME;
            frame(state, engine, at, f == 0, f == 2 || f == 4)
        })
        .collect()
}

#[test]
fn the_games_reset_never_shows_the_gun_on_idle_during_its_draw() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    let drawn = play_the_switch(&state, &mut engine);
    assert!(drawn.iter().all(|&s| s == DRAW), "drawn: {drawn:?}");
}

#[test]
fn the_draw_reaches_the_engine_once_so_its_sound_plays_once() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    play_the_switch(&state, &mut engine);
    assert_eq!(engine.calls, vec![DRAW]);
}

#[test]
fn a_dropped_reset_still_gives_the_gun_the_games_sleeves() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    frame(&state, &mut engine, 10.0, true, false);
    engine.body = 0;
    frame(&state, &mut engine, 10.0 + FRAME, false, true);
    assert_eq!(engine.body, SLEEVES);
}

#[test]
fn a_reset_after_the_gun_changed_goes_to_the_engine() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    frame(&state, &mut engine, 10.0, true, false);
    // The player switched again: the game puts the Luger on screen and
    // resets it inside the same call.
    state.begin_calc_refdef();
    engine.model = LUGER;
    assert!(!state.pass_game_weapon_anim(0, SLEEVES, 10.05));
    assert_eq!(state.end_calc_refdef(&mut engine), Some(Held::PassedOn));
    assert_eq!(engine.render(), 0);
    assert_eq!(engine.calls, vec![DRAW, 0]);
}

#[test]
fn a_draw_with_no_reset_counts_nothing() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    for f in 0..40 {
        frame(
            &state,
            &mut engine,
            10.0 + f64::from(f) * FRAME,
            f == 0,
            false,
        );
    }
    assert_eq!(state.dropped(), 0);
}

#[test]
fn each_dropped_reset_counts_once() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    play_the_switch(&state, &mut engine);
    assert_eq!(state.dropped(), 2);
}

#[test]
fn a_dropped_reset_says_which_draw_it_kept() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    frame(&state, &mut engine, 10.0, true, false);
    state.begin_calc_refdef();
    assert!(!state.pass_game_weapon_anim(0, SLEEVES, 10.03));
    assert_eq!(
        state.end_calc_refdef(&mut engine),
        Some(Held::Dropped { sequence: DRAW })
    );
}

#[test]
fn a_frame_with_nothing_held_settles_nothing() {
    let state = GuardState::new();
    let mut engine = FakeEngine::holding(GARAND);
    state.begin_calc_refdef();
    assert_eq!(state.end_calc_refdef(&mut engine), None);
    assert!(engine.calls.is_empty());
}

#[test]
fn a_call_outside_calc_refdef_goes_to_the_engine() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
    assert!(state.pass_game_weapon_anim(0, SLEEVES, 10.03));
    // Nor after the call has returned.
    state.begin_calc_refdef();
    state.end_calc_refdef(&mut FakeEngine::holding(GARAND));
    assert!(state.pass_game_weapon_anim(0, SLEEVES, 10.03));
}

#[test]
fn only_the_reset_sequence_is_held_back() {
    // The game's fire handlers play other indices.
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
    state.begin_calc_refdef();
    assert!(state.pass_game_weapon_anim(3, SLEEVES, 10.03));
}

#[test]
fn with_no_draw_guarded_the_reset_goes_to_the_engine() {
    let state = GuardState::new();
    state.begin_calc_refdef();
    assert!(state.pass_game_weapon_anim(0, SLEEVES, 10.03));
}

#[test]
fn the_window_runs_out_at_its_end() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
    state.begin_calc_refdef();
    assert!(!state.pass_game_weapon_anim(0, SLEEVES, 10.0 + CAP_SECONDS - 0.01));
    state.end_calc_refdef(&mut FakeEngine::holding(GARAND));
    state.begin_calc_refdef();
    assert!(state.pass_game_weapon_anim(0, SLEEVES, 10.0 + CAP_SECONDS));
    // Gone for good, even if the clock then reads inside the window again.
    assert_eq!(state.live_guard(10.1), None);
}

#[test]
fn a_late_reset_after_a_knifes_draw_is_the_idle_it_should_be() {
    // A knife's draw is over in 0.44 s; a reset at 0.45 s is not held.
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 10.0, Some(0.44));
    state.begin_calc_refdef();
    assert!(state.pass_game_weapon_anim(0, SLEEVES, 10.45));
}

#[test]
fn a_seek_forward_ends_the_guard() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 19.0, GARAND_DRAW_SECONDS);
    assert_eq!(state.live_guard(60.0), None);
    assert_eq!(state.live_guard(19.1), None);
}

#[test]
fn a_seek_back_or_a_restarted_demo_ends_the_guard() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 19.0, GARAND_DRAW_SECONDS);
    assert_eq!(state.live_guard(5.0), None);
    assert_eq!(state.live_guard(19.1), None);
}

#[test]
fn anything_else_the_fix_plays_ends_the_guard() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
    state.note_played("shoot1", GARAND, 3, 10.1, Some(0.3));
    assert_eq!(state.live_guard(10.15), None);
}

#[test]
fn a_draw_on_the_reset_sequence_is_not_guarded() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, 0, 10.0, GARAND_DRAW_SECONDS);
    assert_eq!(state.live_guard(10.05), None);
}

#[test]
fn a_draw_is_guarded_from_its_start_to_the_windows_end() {
    let state = GuardState::new();
    state.note_played("draw_empty", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
    assert_eq!(
        state.live_guard(10.05),
        Some(Guard {
            model: GARAND,
            sequence: DRAW,
            started: 10.0,
            ends: 10.0 + CAP_SECONDS,
        })
    );
}

#[test]
fn losing_the_view_or_the_gun_ends_the_guard() {
    for stop in [Stop::NoView, Stop::NoWeapon] {
        let state = GuardState::new();
        state.note_played("draw", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
        state.note_stop(stop);
        assert_eq!(state.live_guard(10.05), None, "{stop:?}");
    }
}

#[test]
fn a_viewmodel_flicker_keeps_the_guard() {
    let state = GuardState::new();
    state.note_played("draw", GARAND, DRAW, 10.0, GARAND_DRAW_SECONDS);
    state.note_stop(Stop::Flicker);
    assert!(state.live_guard(10.05).is_some());
}

#[test]
fn the_window_is_the_draws_length_up_to_the_cap() {
    assert_eq!(window_seconds(Some(0.44)), f64::from(0.44_f32));
    assert_eq!(window_seconds(Some(1.66)), CAP_SECONDS);
    assert_eq!(window_seconds(None), CAP_SECONDS);
    assert_eq!(window_seconds(Some(0.0)), CAP_SECONDS);
    assert_eq!(window_seconds(Some(f32::NAN)), CAP_SECONDS);
}

#[test]
fn every_weapon_change_animation_counts_as_a_draw() {
    assert!(is_draw("draw"));
    assert!(is_draw("draw_empty"));
    assert!(is_draw("exploding_draw"));
    assert!(is_draw("DRAW"));
}

#[test]
fn other_animations_are_not_draws() {
    assert!(!is_draw("idle"));
    assert!(!is_draw("shoot1"));
    assert!(!is_draw("reload"));
}

#[test]
fn the_hooked_slot_is_pfn_weapon_anim() {
    // `call [gEngfuncs+0x108]` at client.dll +0x511f6 on a 32-bit build.
    assert_eq!(ENGFUNCS_SLOT_WEAPON_ANIM, 66);
}
