use super::*;

const BODY: usize = 0x4a30;
const SHELL: usize = 0x1234;

/// Held by the tests that use [`STATE`], one global.
pub(crate) static STATE_TEST_LOCK: Mutex<()> = Mutex::new(());

/// A seek on its way, for a test of what stops one.
pub(crate) fn hold_notes() {
    start(Ok(BODY), 0.0, true);
}

pub(crate) fn holds_notes() -> bool {
    lock_or_recover(&STATE).is_some()
}

/// The engine's two lists over a pool of its own, and the client's part of a
/// frame.
struct Effects {
    pool: Vec<*mut TempEntS>,
    free: *mut TempEntS,
    active: *mut TempEntS,
    /// `client.dll`'s own table of bodies.
    table: [*mut TempEntS; MAX_BODIES],
    now: f32,
    stay: f32,
    scale: f64,
}

impl Effects {
    fn new(size: usize) -> Effects {
        let pool: Vec<*mut TempEntS> = (0..size)
            // Safety: every field is a number or a pointer.
            .map(|_| Box::into_raw(Box::new(unsafe { std::mem::zeroed::<TempEntS>() })))
            .collect();
        let mut free = std::ptr::null_mut();
        for &effect in pool.iter().rev() {
            unsafe { (*effect).next = free };
            free = effect;
        }
        Effects {
            pool,
            free,
            active: std::ptr::null_mut(),
            table: [std::ptr::null_mut(); MAX_BODIES],
            now: 50.0,
            stay: 10.0,
            scale: 1.0,
        }
    }

    /// The engine hands out an effect, as `client.dll` fills in a body.
    fn make(&mut self, callback: usize) -> *mut TempEntS {
        let effect = self.free;
        assert!(!effect.is_null(), "the pool is empty");
        unsafe {
            self.free = (*effect).next;
            (*effect).next = self.active;
            (*effect).flags = 0x80000;
            (*effect).callback = callback as *mut _;
            (*effect).entity.origin.z = 100.0;
            (*effect).entity.curstate.fuser2 = self.now + 1.0;
            (*effect).die = self.now + 1.0 + self.stay + 5.0;
        }
        self.active = effect;
        effect
    }

    /// As `client.dll`'s maker does, its table included.
    fn body(&mut self) -> *mut TempEntS {
        let body = self.make(BODY);
        let mut found_room = false;
        for place in &mut self.table {
            if place.is_null() || *place == body {
                *place = body;
                return body;
            }
            unsafe {
                if (**place).die < self.now {
                    (**place).die = 0.0;
                    *place = body;
                    found_room = true;
                }
            }
        }
        if !found_room {
            unsafe { (*body).die = (*body).entity.curstate.fuser2 + 5.0 };
        }
        body
    }

    /// The loop at `+0x4a05`.
    fn clear_table(&mut self) {
        for place in &mut self.table {
            if !place.is_null() {
                unsafe { (**place).die = 0.0 };
                *place = std::ptr::null_mut();
            }
        }
    }

    /// One frame of `seconds`: ours, then the client's own update.
    fn frame(&mut self, seeking: &mut Seeking, seconds: f32) {
        self.now += seconds;
        let frame = Frame {
            now: self.now,
            scale: self.scale,
            stay: self.stay,
        };
        unsafe { seeking.update(frame, &mut self.free, &mut self.active) };
        // With its clock still, the client only draws its effects.
        if seconds > 0.0 {
            self.client_update(seconds);
        }
    }

    /// What `HUD_TempEntUpdate` and the body callback do.
    fn client_update(&mut self, seconds: f32) {
        let mut link: *mut *mut TempEntS = &mut self.active;
        unsafe {
            while let Some(effect) = (*link).as_mut() {
                if effect.die < self.now {
                    let ended = *link;
                    effect.die = -1.0;
                    *link = effect.next;
                    effect.next = self.free;
                    self.free = ended;
                    continue;
                }
                let sinks_from = effect.entity.curstate.fuser2 + self.stay;
                if effect.callback as usize == BODY && sinks_from <= self.now {
                    effect.entity.origin.z -= seconds * 5.0;
                }
                link = &mut effect.next;
            }
        }
    }

    fn is_active(&self, wanted: *mut TempEntS) -> bool {
        let mut at = self.active;
        while !at.is_null() {
            if at == wanted {
                return true;
            }
            at = unsafe { (*at).next };
        }
        false
    }

    fn count(&self) -> usize {
        let length = |mut at: *mut TempEntS| {
            let mut n = 0;
            while !at.is_null() {
                n += 1;
                at = unsafe { (*at).next };
            }
            n
        };
        let active = length(self.active);
        assert_eq!(active + length(self.free), self.pool.len(), "one is lost");
        active
    }

    /// One frame through the seek's own state, the clock standing still.
    fn look(&mut self) {
        unsafe { before_update(f64::from(self.now), &mut self.free, &mut self.active) };
    }

    fn land(&mut self, seeking: &mut Seeking) {
        seeking.landed = true;
        self.frame(seeking, 0.0);
    }

    /// Seconds from now until `effect` starts to sink.
    fn sinks_in(&self, effect: *mut TempEntS) -> f32 {
        unsafe { (*effect).entity.curstate.fuser2 + self.stay - self.now }
    }

    fn ends_in(&self, effect: *mut TempEntS) -> f32 {
        unsafe { (*effect).die - self.now }
    }

    fn z(&self, effect: *mut TempEntS) -> f32 {
        unsafe { (*effect).entity.origin.z }
    }
}

impl Drop for Effects {
    fn drop(&mut self) {
        for &effect in &self.pool {
            drop(unsafe { Box::from_raw(effect) });
        }
    }
}

fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 0.01, "got {got}, want {want}");
}

/// The issue's case: two players die 6 s apart, and Back replays both within a
/// few frames.
#[test]
fn bodies_replayed_together_sink_as_far_apart_as_they_came() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 992.0, false);
    seek.step_to(992.5);
    let first = effects.body();
    effects.frame(&mut seek, 0.01);
    for i in 1..=12 {
        seek.step_to(992.5 + f64::from(i) * 0.5);
        effects.frame(&mut seek, 0.01);
    }
    let second = effects.body();
    effects.frame(&mut seek, 0.01);
    seek.step_to(1000.0);
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    // Came at 992.25 and 998.25; a body lies 1 + 10 s.
    near(effects.sinks_in(first), 11.0 - 7.75);
    near(effects.sinks_in(second), 11.0 - 1.75);
    near(effects.ends_in(first), 16.0 - 7.75);
    near(effects.ends_in(second), 16.0 - 1.75);
    near(effects.z(first), 100.0);
}

#[test]
fn a_body_due_to_be_sinking_at_the_landing_is_as_deep_as_it_would_be() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 986.0, false);
    seek.step_to(988.0); // 987, 13 s before the landing: sinking for 2 s
    let body = effects.body();
    effects.frame(&mut seek, 0.01);
    seek.step_to(1000.0);
    effects.frame(&mut seek, 0.01);
    near(effects.z(body), 100.0);
    effects.land(&mut seek);
    near(effects.z(body), 90.0);
    near(effects.ends_in(body), 3.0);
}

#[test]
fn a_body_that_would_have_sunk_is_gone_before_the_landing() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 900.0, false);
    seek.step_to(905.0);
    let old = effects.body();
    effects.frame(&mut seek, 0.01);
    assert!(effects.is_active(old));
    for to in [910.0, 915.0, 920.0] {
        seek.step_to(to);
        effects.frame(&mut seek, 0.01);
    }
    assert!(!effects.is_active(old), "17.5 s old");
    // The game's table of bodies takes a place whose effect has ended.
    assert!(unsafe { (*old).die } < 0.0);
    assert_eq!(effects.count(), 0);
}

/// More deaths than the pool holds, replayed within a second of real time.
#[test]
fn a_whole_demo_of_bodies_never_fills_the_pool() {
    let mut effects = Effects::new(20);
    let mut seek = Seeking::new(BODY, 0.0, false);
    for i in 1..=360 {
        seek.step_to(f64::from(i) * 5.0);
        effects.body();
        effects.body();
        effects.frame(&mut seek, 0.003);
    }
    effects.land(&mut seek);
    // Those of the last four steps: 2.5, 7.5 and 12.5 s old; 17.5 is past 16.
    assert_eq!(effects.count(), 6);
    assert_eq!(seek.noted.len(), 6);
}

#[test]
fn a_rewind_frees_the_later_positions_bodies_and_nothing_else() {
    let mut effects = Effects::new(8);
    let shell = effects.make(SHELL);
    let later = effects.body();
    let another = effects.make(SHELL);
    let mut seek = Seeking::new(BODY, 30.0, true);
    effects.frame(&mut seek, 0.01);
    assert!(!effects.is_active(later));
    assert!(effects.is_active(shell) && effects.is_active(another));
    assert_eq!(effects.count(), 2);
    // One the steps bring stays, in the same place of the pool.
    seek.step_to(35.0);
    let new = effects.body();
    assert_eq!(new, later);
    effects.frame(&mut seek, 0.01);
    assert!(effects.is_active(new));
}

/// A forward seek with a body 6 s old and one already sinking.
#[test]
fn a_forward_seek_ages_the_bodies_already_there() {
    let mut effects = Effects::new(8);
    let sinking = effects.body();
    effects.now += 6.0;
    let lying = effects.body();
    for _ in 0..60 {
        effects.now += 0.1;
        effects.client_update(0.1);
    }
    // 12 s old: sinking for 1 s. The other is 6 s old.
    let depth = 100.0 - effects.z(sinking);
    assert!((4.4..=5.6).contains(&depth), "{depth}");
    let mut seek = Seeking::new(BODY, 1000.0, false);
    effects.frame(&mut seek, 0.0);
    seek.step_to(1002.0);
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    // Sunk by the 2 s it skipped, not by the depth it had once more.
    near(effects.z(sinking), 100.0 - depth - 10.0);
    near(effects.sinks_in(lying), 11.0 - 8.0);
}

#[test]
fn at_another_speed_the_age_is_in_the_clients_seconds() {
    let mut effects = Effects::new(8);
    effects.scale = 0.5;
    let mut seek = Seeking::new(BODY, 997.0, false);
    seek.step_to(999.0);
    let body = effects.body();
    effects.frame(&mut seek, 0.01);
    seek.step_to(1000.0);
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    // 2 demo seconds at half speed are 4 of the client's.
    near(effects.sinks_in(body), 11.0 - 4.0);
}

#[test]
fn a_body_the_game_cleared_stays_gone() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 995.0, false);
    seek.step_to(996.0);
    let body = effects.body();
    effects.frame(&mut seek, 0.01);
    effects.clear_table();
    seek.step_to(997.0);
    effects.frame(&mut seek, 0.01);
    assert!(!effects.is_active(body));
    // Its place used again is a new body's.
    seek.step_to(998.0);
    let new = effects.body();
    assert_eq!(new, body);
    effects.frame(&mut seek, 0.01);
    seek.step_to(1000.0);
    effects.land(&mut seek);
    near(effects.sinks_in(new), 11.0 - 2.5);
}

/// The game gives a body that finds its table of 64 full 6 s at most, and one
/// made while the console holds the HUD's clock still an end in the past.
#[test]
fn a_replayed_body_gets_its_whole_time_whatever_the_game_gave_it() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 999.0, false);
    seek.step_to(1000.0);
    let crowded = effects.body();
    let behind = effects.body();
    unsafe {
        (*crowded).die = effects.now + 6.0;
        (*behind).entity.curstate.fuser2 = effects.now - 39.0;
        (*behind).die = effects.now - 24.0;
    }
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    for body in [crowded, behind] {
        near(effects.sinks_in(body), 11.0 - 0.5);
        near(effects.ends_in(body), 16.0 - 0.5);
    }
}

/// Steps that take a second of real time each age no body.
#[test]
fn slow_steps_do_not_age_a_body() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 999.0, false);
    seek.step_to(999.5);
    let body = effects.body();
    for _ in 0..20 {
        effects.frame(&mut seek, 1.0);
    }
    seek.step_to(1000.0);
    effects.land(&mut seek);
    near(effects.sinks_in(body), 11.0 - 0.75);
}

/// A second forward seek before the first one's bodies were set: both seeks'
/// bodies get their age at the second landing.
#[test]
fn a_seek_that_replaces_another_keeps_its_notes() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 992.0, false);
    seek.step_to(994.0);
    let first = effects.body();
    effects.frame(&mut seek, 0.01);
    // The first one's landing is not handled yet when the second one starts.
    seek.landed = false;
    seek.step_to(1000.0);
    let second = effects.body();
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    near(effects.sinks_in(first), 11.0 - 7.0);
    near(effects.sinks_in(second), 11.0 - 3.0);
}

/// The +10 button: the bodies there from before must not pass for ones its
/// first step brought.
#[test]
fn a_forward_seek_is_ready_to_step_once_it_has_noted_the_bodies_there() {
    let _alone = lock_or_recover(&STATE_TEST_LOCK);
    let mut effects = Effects::new(8);
    effects.stay = 0.0; // what `before_update` reads with no engine
    let old = effects.body();
    effects.now += 2.0;
    let young = effects.body();
    effects.now += 1.0;
    start(Ok(BODY), 1000.0, false);
    assert!(!ready_to_step(), "a step now would claim both bodies");
    effects.look();
    assert!(ready_to_step());
    step_to(1003.0);
    effects.look();
    land();
    effects.look();
    assert!(!ON.load(Ordering::Relaxed), "it is over");
    assert!(lock_or_recover(&STATE).is_none());
    // 6 s old, which is all a body gets at a `cl_corpsestay` of 0, and 4 s.
    assert!(!effects.is_active(old));
    near(effects.sinks_in(young), -3.0);
    near(effects.z(young), 85.0);
}

/// Back, then a seek that lands at once before the first one has.
#[test]
fn a_jump_that_cuts_a_seek_short_ages_the_bodies_it_held() {
    let _alone = lock_or_recover(&STATE_TEST_LOCK);
    let mut effects = Effects::new(8);
    effects.stay = 0.0;
    start(Ok(BODY), 995.0, true);
    effects.look();
    step_to(996.0);
    let body = effects.body();
    effects.look();
    jump(998.0);
    effects.look();
    assert!(lock_or_recover(&STATE).is_none());
    near(effects.ends_in(body), 6.0 - 2.5);
    // With no seek on its way a jump starts nothing.
    jump(1000.0);
    assert!(lock_or_recover(&STATE).is_none());
}

/// A seek that replaces another keeps its notes; the end of one drops them.
#[test]
fn a_seek_replaced_carries_on_and_one_stopped_does_not() {
    let _alone = lock_or_recover(&STATE_TEST_LOCK);
    assert!(!carry_on());
    start(Ok(BODY), 995.0, true);
    step_to(996.0);
    land();
    assert!(carry_on());
    {
        let state = lock_or_recover(&STATE);
        let seeking = state.as_ref().expect("on its way");
        assert_eq!((seeking.reached, seeking.landed), (996.0, false));
        assert!(seeking.clear, "the rewind's bodies still go");
    }
    cancel();
    assert!(!carry_on());
    start(Err("not the known client.dll".into()), 0.0, true);
    assert!(!ON.load(Ordering::Relaxed));
    assert!(ready_to_step(), "the seek goes on without");
}

#[test]
fn a_long_stay_and_another_speed_count_for_the_bodies_already_there() {
    let mut effects = Effects::new(8);
    effects.stay = 30.0;
    effects.scale = 2.0;
    let body = effects.body();
    effects.now += 6.0;
    let mut seek = Seeking::new(BODY, 1000.0, false);
    effects.frame(&mut seek, 0.0);
    seek.step_to(1040.0);
    effects.frame(&mut seek, 0.0);
    effects.land(&mut seek);
    // 40 demo seconds at double speed are 20 of the client's.
    near(effects.sinks_in(body), 31.0 - 26.0);
    near(effects.ends_in(body), 36.0 - 26.0);
    near(effects.z(body), 100.0);
}

#[test]
fn a_body_never_sinks_further_than_the_game_takes_it() {
    near(body_clock::sunk(10.9, 10.0), 0.0);
    near(body_clock::sunk(13.0, 10.0), 10.0);
    near(body_clock::sunk(99.0, 10.0), 25.0);
}

/// A place whose effect ended keeps the callback until it is filled in anew.
#[test]
fn an_effect_that_does_not_run_the_callback_is_no_body() {
    let mut effects = Effects::new(8);
    let shell = effects.make(BODY);
    unsafe { (*shell).flags = 0 };
    let mut seek = Seeking::new(BODY, 30.0, true);
    effects.frame(&mut seek, 0.0);
    assert!(effects.is_active(shell));
    assert!(seek.noted.is_empty());
}

/// In a paused demo the client's clock stands still and it frees nothing.
#[test]
fn a_cleared_body_goes_with_the_clock_standing_still() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 990.0, true);
    effects.frame(&mut seek, 0.0);
    seek.step_to(991.0);
    let old = effects.body();
    effects.frame(&mut seek, 0.0);
    effects.clear_table();
    let new = effects.body();
    seek.step_to(992.0);
    effects.land(&mut seek);
    assert!(!effects.is_active(old));
    assert!(effects.is_active(new));
}

/// `cl_corpsestay` 600 and a death every 4 s: more bodies than the game's
/// table holds, and a new round that clears it.
#[test]
fn bodies_past_the_games_table_go_with_the_rest() {
    let mut effects = Effects::new(400);
    effects.stay = 600.0;
    let mut seek = Seeking::new(BODY, 0.0, true);
    for i in 1..=100 {
        seek.step_to(f64::from(i) * 4.0);
        effects.body();
        effects.frame(&mut seek, 0.01);
    }
    assert_eq!(effects.count(), MAX_BODIES, "as many as the game keeps");
    let newest = seek.noted.iter().map(|b| b.came_at).fold(0.0, f64::max);
    assert_eq!(newest, 398.0, "the oldest went");
    effects.clear_table();
    let after = effects.body();
    seek.step_to(404.0);
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    assert_eq!(effects.count(), 1);
    assert!(effects.is_active(after));
}

/// A seek typed at the console: the HUD's clock stands far behind, so the game
/// ends the first body when it makes the second. Neither is lost.
#[test]
fn bodies_made_with_the_console_down_are_not_taken_for_cleared_ones() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 999.0, true);
    effects.frame(&mut seek, 0.01);
    seek.step_to(1000.0);
    let clock = effects.now;
    let first = effects.body();
    unsafe {
        (*first).entity.curstate.fuser2 = clock - 39.0;
        (*first).die = clock - 24.0;
    }
    let second = effects.body();
    assert_eq!(unsafe { (*first).die }, 0.0, "the game ended it");
    effects.frame(&mut seek, 0.01);
    effects.land(&mut seek);
    near(effects.sinks_in(first), 11.0 - 0.5);
    near(effects.sinks_in(second), 11.0 - 0.5);
}

/// The seek gives up waiting for a look that never comes, once and not at
/// every step.
#[test]
fn a_step_taken_without_a_look_ends_the_wait() {
    let _alone = lock_or_recover(&STATE_TEST_LOCK);
    hold_notes();
    assert!(!ready_to_step());
    step_to(5.0);
    assert!(ready_to_step());
    cancel();
}

/// `forward` over a seek on its way starts nothing of its own, and a jump
/// before that seek has looked at a body leaves them all alone.
#[test]
fn a_forward_seek_and_an_early_jump_over_another_seek() {
    let _alone = lock_or_recover(&STATE_TEST_LOCK);
    hold_notes();
    forward(700.0);
    let reached = lock_or_recover(&STATE).as_ref().map(|s| s.reached);
    assert_eq!(reached, Some(0.0), "still the first seek's notes");
    jump(800.0);
    assert!(!holds_notes());
    assert!(!ON.load(Ordering::Relaxed));
}

/// A body made and cleared within one step was never noted.
#[test]
fn a_body_cleared_before_it_was_noted_goes() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 990.0, true);
    effects.frame(&mut seek, 0.0);
    let alone = effects.body();
    effects.clear_table();
    seek.step_to(995.0);
    effects.frame(&mut seek, 0.0);
    assert!(!effects.is_active(alone));

    // The same beside one that was noted, and made with the console down.
    let noted = effects.body();
    effects.frame(&mut seek, 0.0);
    let new = effects.body();
    unsafe { (*new).entity.curstate.fuser2 = effects.now - 39.0 };
    effects.clear_table();
    effects.frame(&mut seek, 0.0);
    assert!(!effects.is_active(noted) && !effects.is_active(new));
}

/// The client's clock steps back a millisecond now and then in an HLTV demo.
#[test]
fn a_body_is_never_younger_than_new() {
    let mut effects = Effects::new(1);
    let body = effects.body();
    assert_eq!(body_clock::age(unsafe { &*body }, effects.now - 0.5), 0.0);
}

#[test]
fn the_short_steps_start_one_body_lifetime_before_the_landing() {
    // `cl_corpsestay` reads 0 with no engine: a body lasts 6 s.
    assert_eq!(short_steps_from(1000.0), 994.0);
    assert_eq!(short_stretch(16.0, 1.0), 16.0);
    assert_eq!(short_stretch(16.0, 0.5), 8.0);
    assert_eq!(short_stretch(606.0, 1.0), MAX_SHORT_SECONDS);
}

#[test]
fn the_landing_line_counts_the_bodies_and_says_how_old_they_are() {
    let mut effects = Effects::new(8);
    let mut seek = Seeking::new(BODY, 990.0, true);
    assert!(
        seek.landing_line(1.0)
            .ends_with("no dead bodies at the landing")
    );
    effects.frame(&mut seek, 0.01);
    seek.step_to(992.0);
    effects.body();
    effects.frame(&mut seek, 0.01);
    seek.step_to(1000.0);
    effects.body();
    effects.land(&mut seek);
    let line = seek.landing_line(1.0);
    assert!(line.ends_with(": 2, 4.00 to 9.00 s old"), "{line}");
}
