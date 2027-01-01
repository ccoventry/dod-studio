use super::*;

const Y: i32 = b'y' as i32;

#[test]
fn the_keys_answer_only_while_live() {
    assert_eq!(decide(true, Y, KeyMode::Off, 0), (false, None, 0));
    assert_eq!(
        decide(true, Y, KeyMode::Live, 0),
        (true, Some(Action::Yes), 1)
    );
    assert_eq!(
        decide(true, b'b' as i32, KeyMode::Live, 0),
        (true, Some(Action::Back), 1 << 4)
    );
    // Any other key goes to the game, live or not; ESC included,
    // which vgui2 takes before this hook anyway.
    assert_eq!(decide(true, 27, KeyMode::Live, 0), (false, None, 0));
    assert_eq!(
        decide(true, b'w' as i32, KeyMode::Live, 0),
        (false, None, 0)
    );
}

#[test]
fn e_opens_the_form_while_live_and_in_the_lockout() {
    let e = b'e' as i32;
    let bit = 1 << KEYS_LIST.len();
    assert_eq!(
        decide(true, e, KeyMode::Live, 0),
        (true, Some(Action::Form), bit)
    );
    // #1744: the form answers nothing, so it opens as a clip starts.
    assert_eq!(
        decide(true, e, KeyMode::Lockout, 0),
        (true, Some(Action::Form), bit)
    );
    // E is +use with no review highlight on.
    assert_eq!(decide(true, e, KeyMode::Off, 0), (false, None, 0));
    assert_eq!(decide(true, e, KeyMode::Locked, 0), (true, None, bit));
}

#[test]
fn x_toggles_xray_while_live_and_in_the_lockout() {
    let x = b'x' as i32;
    let bit = 1 << (KEYS_LIST.len() + 1);
    assert_eq!(
        decide(true, x, KeyMode::Live, 0),
        (true, Some(Action::Xray), bit)
    );
    assert_eq!(
        decide(true, x, KeyMode::Lockout, 0),
        (true, Some(Action::Xray), bit)
    );
    assert_eq!(decide(true, x, KeyMode::Off, 0), (false, None, 0));
    assert_eq!(decide(true, x, KeyMode::Locked, 0), (true, None, bit));
    assert_eq!(xray_word(true), "X-ray on");
    assert_eq!(xray_word(false), "X-ray off");
}

#[test]
fn a_taken_press_stays_taken_until_its_release() {
    // Y answered the last highlight and the review ended, but Y is still
    // down: its autorepeat and its release must not reach `messagemode`.
    let (_, _, held) = decide(true, Y, KeyMode::Live, 0);
    assert_eq!(decide(true, Y, KeyMode::Off, held), (true, None, held));
    assert_eq!(decide(false, Y, KeyMode::Off, held), (true, None, 0));
    // The next press, with no review on, is the game's again.
    assert_eq!(decide(true, Y, KeyMode::Off, 0), (false, None, 0));
}

const X: i32 = b'x' as i32;
const NOT_PRESSED: fn() -> bool = || false;

#[test]
fn a_posted_repeat_while_the_key_is_up_is_the_rest_of_the_press() {
    // #1758: X posted every 33 ms with no release, the key up on the
    // keyboard, after forget_released dropped X's held bit.
    assert!(posted_repeat(true, 33, NOT_PRESSED));
}

#[test]
fn the_first_repeat_after_windows_slowest_delay_is_still_the_hold() {
    assert!(posted_repeat(true, 1000, NOT_PRESSED));
}

#[test]
fn a_release_ends_a_posted_hold() {
    assert!(!posted_repeat(false, 33, NOT_PRESSED));
}

#[test]
fn a_down_after_a_pause_is_a_new_press() {
    // A tool that posts X with no release, then X again 2 s later.
    assert!(!posted_repeat(true, POSTED_HOLD_GAP_MS + 1, NOT_PRESSED));
    assert!(posted_repeat(true, POSTED_HOLD_GAP_MS, NOT_PRESSED));
}

#[test]
fn a_real_press_after_a_missed_release_counts() {
    // #1320: the release went to the menu; the next press is real, so the
    // key reads down, or pressed since the last look for a quick tap
    // already let go, when its down arrives.
    assert!(!posted_repeat(true, 33, || true));
}

#[test]
fn the_keyboard_is_asked_only_for_a_down_that_could_be_a_repeat() {
    let asked = std::cell::Cell::new(false);
    let ask = || {
        asked.set(true);
        false
    };
    assert!(!posted_repeat(false, 33, ask));
    assert!(!posted_repeat(true, 2000, ask));
    assert!(!asked.get());
}

fn bit_of(key: i32) -> u32 {
    1 << action_for(key).unwrap().0
}

#[test]
fn the_poll_ends_a_hold_that_went_quiet() {
    let since = |_| POSTED_HOLD_GAP_MS + 1;
    assert_eq!(ended_holds(bit_of(X), since, |_| false), bit_of(X));
    assert_eq!(ended_holds(bit_of(X), |_| 33, |_| false), 0);
}

#[test]
fn the_poll_ends_a_hold_whose_key_was_pressed() {
    let pressed = |key: i32| key == Y;
    let unseen = bit_of(X) | bit_of(Y);
    assert_eq!(ended_holds(unseen, |_| 33, pressed), bit_of(Y));
}

#[test]
fn the_poll_looks_only_at_keys_in_the_set() {
    assert_eq!(ended_holds(0, |_| u32::MAX, |_| true), 0);
}

#[test]
fn a_highlight_loading_stops_the_posted_holds_clock() {
    assert_eq!(paused_ms(5000, KeyMode::Locked), 5000);
    assert_eq!(paused_ms(16, KeyMode::Locked), 16);
}

#[test]
fn a_long_frame_counts_only_its_first_250_ms() {
    assert_eq!(paused_ms(4000, KeyMode::Live), 4000 - MAX_FRAME_MS);
    assert_eq!(paused_ms(16, KeyMode::Live), 0);
    assert_eq!(paused_ms(4000, KeyMode::Off), 4000 - MAX_FRAME_MS);
}

#[test]
fn a_posted_hold_seen_starting_ends_with_its_time_and_count() {
    assert_eq!(
        posted_hold_end_line("X", 240, 4.04, true),
        "review_keys: X's posted hold ended after 4.0 s; 240 key-down events taken as one press (#1758)"
    );
}

#[test]
fn a_posted_hold_ended_before_its_start_line_gets_one_line() {
    assert_eq!(
        posted_hold_end_line("Y", 1, 0.0, false),
        "review_keys: Y came with the key up on the keyboard (a tool posting it?); 1 key-down event over 0.0 s taken as one press (#1758)"
    );
}

#[test]
fn key_count_is_the_number_of_keys() {
    assert_eq!(all_keys().count(), KEY_COUNT);
    assert!(KEY_COUNT <= 32, "one bit per key in a u32");
}

/// The tests that drive [`key_event_with`] and [`forget_released_with`]
/// through the module's statics, one at a time.
static STATICS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A clock that moves only when told, a keyboard on which nothing is down
/// unless `pressed` is set, and a log kept in memory.
struct FakeInputs {
    now: std::cell::Cell<u32>,
    pressed: std::cell::Cell<bool>,
    lines: std::cell::RefCell<Vec<String>>,
}

impl FakeInputs {
    fn new() -> Self {
        // Far from 0, so a time never stored reads as long ago.
        FakeInputs {
            now: std::cell::Cell::new(100_000),
            pressed: std::cell::Cell::new(false),
            lines: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn wait(&self, ms: u32) {
        self.now.set(self.now.get().wrapping_add(ms));
    }

    fn logged(&self, part: &str) -> bool {
        self.lines.borrow().iter().any(|l| l.contains(part))
    }
}

impl Inputs for FakeInputs {
    fn now_ms(&self) -> u32 {
        self.now.get()
    }
    fn is_down(&self, _key: i32) -> bool {
        false
    }
    fn pressed(&self, _key: i32) -> bool {
        self.pressed.get()
    }
    fn report(&self, line: &str) {
        self.lines.borrow_mut().push(line.to_string());
    }
}

/// Locks the statics and starts them as the game does, the review in `mode`.
fn fresh_statics(mode: KeyMode) -> std::sync::MutexGuard<'static, ()> {
    let one = STATICS.lock().unwrap_or_else(|e| e.into_inner());
    for word in [
        &HELD, &UNSEEN_UP, &UP_ONCE, &COUNTED, &LOGGED, &PENDING, &LAST_POLL,
    ] {
        word.store(0, Ordering::Relaxed);
    }
    for per_key in [&POSTED_AT, &POSTED_COUNT, &POSTED_SINCE] {
        per_key.iter().for_each(|w| w.store(0, Ordering::Relaxed));
    }
    CHAT_KEY.store(NO_KEY, Ordering::Relaxed);
    MODE.store(mode.code(), Ordering::Relaxed);
    one
}

/// One frame: the poll, then 33 ms pass.
fn frame(inputs: &FakeInputs) {
    forget_released_with(inputs);
    inputs.wait(33);
}

/// A tool's hold of `key`: its first down, the two frames that find the key
/// up on the keyboard and drop its held bit, then a posted repeat and a
/// frame every 33 ms, 120 of them (about 4 s, longer than the gap). Returns
/// the actions the key asked for.
fn posted_hold(inputs: &FakeInputs, key: i32) -> Vec<Action> {
    let mut actions = Vec::new();
    assert!(key_event_with(inputs, true, key));
    actions.extend(take_pending());
    frame(inputs);
    frame(inputs);
    for _ in 0..120 {
        assert!(
            key_event_with(inputs, true, key),
            "a posted repeat is swallowed"
        );
        actions.extend(take_pending());
        frame(inputs);
    }
    actions
}

#[test]
fn a_posted_hold_toggles_xray_once_through_the_key_hook() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    assert_eq!(posted_hold(&inputs, X), vec![Action::Xray]);
}

#[test]
fn the_tools_next_press_after_its_posted_release_toggles_again() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    assert!(
        !key_event_with(&inputs, false, X),
        "the release's bind does nothing"
    );
    assert!(key_event_with(&inputs, true, X));
    assert_eq!(take_pending(), Some(Action::Xray));
}

#[test]
fn a_release_that_reaches_the_game_clears_the_held_bit() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    key_event_with(&inputs, true, X);
    assert_eq!(HELD.load(Ordering::Relaxed), bit_of(X));
    assert!(key_event_with(&inputs, false, X));
    assert_eq!(HELD.load(Ordering::Relaxed), 0);
}

#[test]
fn a_posted_answer_hold_stays_one_press_once_the_review_ends() {
    // The last highlight's answer ends the review; the tool's Y keeps
    // coming and must not open chat.
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, Y);
    MODE.store(KeyMode::Off.code(), Ordering::Relaxed);
    assert!(key_event_with(&inputs, true, Y));
}

#[test]
fn the_poll_ends_a_posted_hold_once_it_goes_quiet() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    // Frames go on with no down: 1.5 s of them leave X in the set, one
    // more ends its hold.
    for _ in 0..POSTED_HOLD_GAP_MS / 33 - 1 {
        frame(&inputs);
    }
    assert_eq!(UNSEEN_UP.load(Ordering::Relaxed), bit_of(X));
    frame(&inputs);
    frame(&inputs);
    assert_eq!(UNSEEN_UP.load(Ordering::Relaxed), 0);
}

#[test]
fn a_posted_hold_across_a_highlight_load_stays_one_press() {
    // Space moved the review to another demo: the frames stop for the load
    // and the tool's downs wait in the window's queue.
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    MODE.store(KeyMode::Locked.code(), Ordering::Relaxed);
    inputs.wait(5000);
    frame(&inputs);
    assert!(key_event_with(&inputs, true, X));
    assert_eq!(take_pending(), None);
}

#[test]
fn a_posted_hold_through_a_load_stays_in_the_set_frame_after_frame() {
    // The frames of a load are Locked, and the tool's downs land between
    // them: the clock's pause must not move a down's time past now, which
    // ended the hold at every frame in game (one log line per down).
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    MODE.store(KeyMode::Locked.code(), Ordering::Relaxed);
    for _ in 0..60 {
        inputs.wait(10);
        assert!(key_event_with(&inputs, true, X));
        inputs.wait(23);
        forget_released_with(&inputs);
        assert_eq!(UNSEEN_UP.load(Ordering::Relaxed), bit_of(X));
    }
    assert_eq!(take_pending(), None);
}

#[test]
fn a_long_frame_does_not_end_a_posted_hold() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    inputs.wait(4000);
    frame(&inputs);
    assert!(key_event_with(&inputs, true, X));
    assert_eq!(take_pending(), None);
}

#[test]
fn a_real_press_ends_a_posted_hold_and_counts() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    inputs.pressed.set(true);
    assert!(key_event_with(&inputs, true, X));
    assert_eq!(take_pending(), Some(Action::Xray));
}

#[test]
fn a_posted_hold_logs_its_start() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    assert!(inputs.logged("X keeps coming with the key up on the keyboard"));
}

#[test]
fn a_posted_hold_logs_its_end_with_its_count_and_time() {
    let _one = fresh_statics(KeyMode::Live);
    let inputs = FakeInputs::new();
    posted_hold(&inputs, X);
    key_event_with(&inputs, false, X);
    frame(&inputs);
    // 120 repeats 33 ms apart: 119 gaps from the first to the last.
    let seconds = 119.0 * 33.0 / 1000.0;
    assert!(inputs.logged(&format!(
        "X's posted hold ended after {seconds:.1} s; 120 key-down events taken as one press"
    )));
}

#[test]
fn a_press_during_the_lockout_is_taken_but_does_nothing() {
    // The second press of a double Y: neither an answer nor chat.
    let (swallow, action, held) = decide(true, Y, KeyMode::Lockout, 0);
    assert!(swallow);
    assert_eq!(action, None);
    // Still down when the lockout ends: its autorepeat doesn't answer,
    // its release is taken, and only a fresh press answers.
    assert_eq!(decide(true, Y, KeyMode::Live, held), (true, None, held));
    assert_eq!(decide(false, Y, KeyMode::Live, held), (true, None, 0));
    assert_eq!(
        decide(true, Y, KeyMode::Live, 0),
        (true, Some(Action::Yes), 1)
    );
    // Any other key is the game's during the lockout too.
    assert_eq!(
        decide(true, b'w' as i32, KeyMode::Lockout, 0),
        (false, None, 0)
    );
}

#[test]
fn only_the_keys_that_answer_or_move_wait_out_the_lockout() {
    // #1744: Y, M, N, R, B, Space and the demo keys (#1601) are taken but
    // do nothing; X, the speed keys, S and E act.
    let mut waits: Vec<i32> = b"ymnrb ".map(i32::from).to_vec();
    waits.extend([KEY_PAGE_DOWN, KEY_PAGE_UP]);
    let acts = [
        (i32::from(b'x'), Action::Xray),
        (KEY_UP_ARROW, Action::Faster),
        (KEY_DOWN_ARROW, Action::Slower),
        (i32::from(b's'), Action::Stop),
        (i32::from(b'e'), Action::Form),
    ];
    for &key in &waits {
        let (swallow, action, held) = decide(true, key, KeyMode::Lockout, 0);
        assert!(swallow && action.is_none() && held != 0, "key {key}");
    }
    for (key, want) in acts {
        let (swallow, action, held) = decide(true, key, KeyMode::Lockout, 0);
        assert!(swallow && held != 0, "key {key}");
        assert_eq!(action, Some(want));
    }
    // While a highlight loads, or the form shows, none acts.
    for (key, _) in acts {
        assert_eq!(decide(true, key, KeyMode::Locked, 0).1, None);
    }
    assert_eq!(acts.len() + waits.len(), all_keys().count());
}

#[test]
fn a_key_waiting_for_the_poll_is_kept_in_the_lockout_and_dropped_when_locked_or_off() {
    assert!(!drops_pending(KeyMode::Live));
    assert!(!drops_pending(KeyMode::Lockout));
    assert!(drops_pending(KeyMode::Locked));
    assert!(drops_pending(KeyMode::Off));
}

#[test]
fn x_pressed_in_the_lockout_toggles_xray_once_while_held() {
    let x = i32::from(b'x');
    // One toggle, then autorepeat does nothing, in the lockout and once
    // the keys come on.
    let (_, action, held) = decide(true, x, KeyMode::Lockout, 0);
    assert_eq!(action, Some(Action::Xray));
    assert_eq!(decide(true, x, KeyMode::Lockout, held), (true, None, held));
    assert_eq!(decide(true, x, KeyMode::Live, held), (true, None, held));
}

#[test]
fn x_held_from_the_last_highlight_does_not_toggle_again_in_the_lockout() {
    let x = i32::from(b'x');
    let (_, action, held) = decide(true, x, KeyMode::Live, 0);
    assert_eq!(action, Some(Action::Xray));
    assert_eq!(decide(true, x, KeyMode::Lockout, held), (true, None, held));
}

#[test]
fn x_held_since_the_load_does_nothing_until_pressed_again() {
    let x = i32::from(b'x');
    // A greyed key does nothing, and its repeats don't either once the
    // highlight plays.
    let (_, action, held) = decide(true, x, KeyMode::Locked, 0);
    assert_eq!(action, None);
    assert_eq!(decide(true, x, KeyMode::Lockout, held), (true, None, held));
    assert_eq!(decide(true, x, KeyMode::Live, held), (true, None, held));
    // Its release ends the press; the next one toggles.
    let (_, _, held) = decide(false, x, KeyMode::Lockout, held);
    assert_eq!(held, 0);
    assert_eq!(decide(true, x, KeyMode::Lockout, 0).1, Some(Action::Xray));
}

#[test]
fn up_and_down_change_the_speed_while_live_and_in_the_lockout() {
    let bit = 1 << (KEYS_LIST.len() + 2);
    assert_eq!(
        decide(true, KEY_UP_ARROW, KeyMode::Live, 0),
        (true, Some(Action::Faster), bit)
    );
    assert_eq!(
        decide(true, KEY_DOWN_ARROW, KeyMode::Live, 0),
        (true, Some(Action::Slower), bit << 1)
    );
    // The arrows are +forward and +back with no review highlight on.
    assert_eq!(
        decide(true, KEY_UP_ARROW, KeyMode::Off, 0),
        (false, None, 0)
    );
    assert_eq!(
        decide(true, KEY_DOWN_ARROW, KeyMode::Lockout, 0),
        (true, Some(Action::Slower), bit << 1)
    );
    assert_eq!(
        decide(true, KEY_DOWN_ARROW, KeyMode::Locked, 0),
        (true, None, bit << 1)
    );
}

#[test]
fn page_down_and_up_move_by_demo_while_live() {
    let bit = 1 << (KEYS_LIST.len() + 2 + SPEED_KEYS.len());
    assert_eq!(
        decide(true, KEY_PAGE_DOWN, KeyMode::Live, 0),
        (true, Some(Action::NextDemo), bit)
    );
    assert_eq!(
        decide(true, KEY_PAGE_UP, KeyMode::Live, 0),
        (true, Some(Action::PreviousDemo), bit << 1)
    );
    // Their binds with no review highlight on.
    assert_eq!(
        decide(true, KEY_PAGE_DOWN, KeyMode::Off, 0),
        (false, None, 0)
    );
}

#[test]
fn the_demo_keys_are_greyed_in_a_review_of_one_demo() {
    let mut panel = Panel {
        keys: true,
        mode: KeyMode::Live,
        ..Panel::default()
    };
    assert!(!panel.key_live(Action::NextDemo));
    assert!(!panel.key_live(Action::PreviousDemo));
    panel.several_demos = true;
    assert!(panel.key_live(Action::NextDemo));
    assert!(panel.key_live(Action::PreviousDemo));
}

#[test]
fn a_key_line_too_wide_for_the_screen_goes_on_two_rows() {
    // Three keys, 10 apart: 100 + 10 + 50 + 10 + 50 = 220 fits in 220.
    assert_eq!(key_rows(&[100, 50, 50], 10, 220), vec![3]);
    // At 200 the last key moves to a row of its own.
    assert_eq!(key_rows(&[100, 50, 50], 10, 200), vec![2, 1]);
    // A key wider than the screen still gets a row; none, no rows.
    assert_eq!(key_rows(&[300, 50], 10, 200), vec![1, 1]);
    assert_eq!(key_rows(&[], 10, 200), Vec::<usize>::new());
    // The gap only counts between keys, not before a row's first.
    assert_eq!(key_rows(&[100, 100, 100], 10, 210), vec![2, 1]);
}

#[test]
fn a_key_mode_survives_its_atomic() {
    for mode in [
        KeyMode::Off,
        KeyMode::Locked,
        KeyMode::Live,
        KeyMode::Lockout,
    ] {
        assert_eq!(KeyMode::from_code(mode.code()), mode);
    }
}

#[test]
fn a_load_greys_every_key() {
    let panel = Panel {
        keys: true,
        mode: KeyMode::Locked,
        can_go_back: true,
        playing: true,
        ..Panel::default()
    };
    for k in all_keys() {
        assert!(!panel.key_live(k.action));
    }
}

#[test]
fn the_lockout_greys_only_the_keys_that_wait() {
    // #1744: X, Up/Down, S and E stay lit while a highlight plays.
    let mut panel = Panel {
        keys: true,
        mode: KeyMode::Lockout,
        can_go_back: true,
        playing: true,
        ..Panel::default()
    };
    for k in all_keys() {
        assert_eq!(panel.key_live(k.action), k.action.acts_in_lockout());
    }
    // At a highlight's end the speed keys are greyed, lockout or not.
    panel.playing = false;
    assert!(!panel.key_live(Action::Faster));
    assert!(panel.key_live(Action::Xray));
}

#[test]
fn a_key_let_go_elsewhere_is_forgotten() {
    // #1320: Space moved the review to another demo, whose load brought
    // the menu up before Space was let go: its release never came.
    let space = b' ' as i32;
    let (_, _, held) = decide(true, space, KeyMode::Live, 0);
    // While it is still down, the bit stays: autorepeat stays taken.
    assert_eq!(released(held, 0, |k| k == space), (0, 0));
    // Up at one poll: kept for a frame, for a release on its way.
    let (drop, up) = released(held, 0, |_| false);
    assert_eq!((drop, up), (0, held));
    // Up at the next poll too: dropped.
    let (drop, up) = released(held, up, |_| false);
    assert_eq!((drop, up), (held, 0));
    let held = held & !drop;
    // So the first press on the next highlight answers.
    assert_eq!(
        decide(true, space, KeyMode::Live, held),
        (true, Some(Action::Next), 1 << 5)
    );
    // Each bit follows its own key.
    let both = (1 << 0) | (1 << 5);
    assert_eq!(up_now(both, |k| k == Y), 1 << 5);
    assert_eq!(released(both, both, |k| k == Y), (1 << 5, 0));
}

#[test]
fn a_release_in_time_clears_its_bit_as_usual() {
    // An ordinary tap: up at one poll, its release arrives before the
    // next, which then has nothing to drop.
    let (_, _, held) = decide(true, Y, KeyMode::Live, 0);
    let (drop, up) = released(held, 0, |_| false);
    assert_eq!(drop, 0);
    let (_, _, held) = decide(false, Y, KeyMode::Live, held);
    assert_eq!(held, 0);
    assert_eq!(released(held, up, |_| false), (0, 0));
    // Down again by the next poll (a new press): nothing is dropped.
    assert_eq!(released(1, 1, |k| k == Y), (0, 0));
}

#[test]
fn a_release_alone_is_never_taken() {
    // Pressed before the review took the keys, released after.
    assert_eq!(decide(false, Y, KeyMode::Live, 0), (false, None, 0));
}

#[test]
fn each_key_has_its_own_action() {
    let keys: Vec<_> = b"ymnrb s"
        .iter()
        .map(|&k| action_for(k as i32).map(|(_, a)| a))
        .collect();
    assert_eq!(
        keys,
        vec![
            Some(Action::Yes),
            Some(Action::Maybe),
            Some(Action::No),
            Some(Action::Replay),
            Some(Action::Back),
            Some(Action::Next),
            Some(Action::Stop)
        ]
    );
    // Upper case never comes from the engine; Shift is its own key.
    assert_eq!(action_for(b'Y' as i32), None);
    for k in &KEYS_LIST {
        assert_eq!(Action::from_code(k.action.code()), Some(k.action));
    }
    assert_eq!(Action::from_code(0), None);
}

#[test]
fn next_and_stop_are_taken_only_during_a_review_highlight() {
    let space = b' ' as i32;
    let s = b's' as i32;
    // Space is +jump and S +moveback with no review highlight on.
    assert_eq!(decide(true, space, KeyMode::Off, 0), (false, None, 0));
    assert_eq!(decide(true, s, KeyMode::Off, 0), (false, None, 0));
    assert_eq!(
        decide(true, space, KeyMode::Live, 0),
        (true, Some(Action::Next), 1 << 5)
    );
    assert_eq!(
        decide(true, s, KeyMode::Live, 0),
        (true, Some(Action::Stop), 1 << 6)
    );
    // Next held past the move on: its release is taken, not +jump's.
    assert_eq!(decide(false, space, KeyMode::Off, 1 << 5), (true, None, 0));
}

#[test]
fn every_key_and_label_is_its_own() {
    let keys: Vec<&Key> = all_keys().collect();
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            assert_ne!(a.code, b.code, "{} and {}", a.label, b.label);
            assert_ne!(a.label, b.label);
            assert_ne!(a.action, b.action);
        }
        // A letter's name on the box is the letter itself.
        if a.label.len() == 1 {
            assert_eq!(a.label.to_ascii_lowercase().as_bytes()[0] as i32, a.code);
        }
    }
    // The held set has a bit for each key.
    assert!(keys.len() <= 32);
    assert_eq!(Action::from_code(Action::Form.code()), Some(Action::Form));
}

#[test]
fn the_keys_follow_the_review_tabs_buttons() {
    // Review.res lists its buttons in order; the box lists the keys in
    // the same order, each under the button's own word.
    let res = include_str!("../ui/Review.res");
    let mut at = 0;
    for k in &KEYS_LIST {
        let label = format!("\"labelText\"\t\t\"{}\"", k.word);
        let found = res[at..]
            .find(&label)
            .unwrap_or_else(|| panic!("no {} button after the previous key's", k.word));
        at += found + label.len();
    }
    // And no button is left without a key, but the two that start a
    // review from the game (#1142), which have none.
    assert_eq!(
        res.matches("\"Button\"").count(),
        KEYS_LIST.len() + crate::review_ask::START_BUTTONS.len()
    );
}

/// A press or release as the engine hands it over, by the key's place.
fn engine_key(down: bool, place: u8) -> (bool, Option<Action>) {
    let taken = key_event(i32::from(down), i32::from(place), || None);
    (taken, take_pending())
}

#[test]
fn the_engines_key_events_go_by_the_players_keyboard() {
    let _one = fresh_statics(KeyMode::Live);
    let _german = places::tests::german_in_use();
    // The key that says Y sits where an English keyboard has Z.
    assert_eq!(engine_key(true, b'z'), (true, Some(Action::Yes)));
    assert_eq!(engine_key(true, b'z'), (true, None));
    assert_eq!(engine_key(false, b'z'), (true, None));
    // The key that says Z is the game's.
    assert_eq!(engine_key(true, b'y'), (false, None));
    assert_eq!(engine_key(true, b'x'), (true, Some(Action::Xray)));
}

/// On a German keyboard the key with Z on it, `messagemode` by default, isn't
/// the review's: its bind would open the chat line, which takes every answer
/// key.
#[test]
fn a_key_that_opens_chat_does_nothing_while_the_review_takes_keys() {
    let pressed = |mode: KeyMode, down: i32, bind: &CStr| {
        let _one = fresh_statics(mode);
        let _german = places::tests::german_in_use();
        let taken = key_event(down, i32::from(b'y'), || Some(bind));
        assert_eq!(take_pending(), None);
        taken
    };
    for mode in [KeyMode::Live, KeyMode::Lockout, KeyMode::Locked] {
        assert!(pressed(mode, 1, c"messagemode"), "{mode:?}");
        // Any other bind is the game's, and so is a release.
        assert!(!pressed(mode, 1, c"impulse 100"), "{mode:?}");
        assert!(!pressed(mode, 0, c"messagemode"), "{mode:?}");
    }
    assert!(!pressed(KeyMode::Off, 1, c"messagemode"));
}

/// The engine runs all of a `+` bind again as its key comes up, chat too. The
/// release of a press the game got is the game's: it ends the `+attack`.
#[test]
fn a_chat_keys_release_is_taken_with_its_press() {
    let _one = fresh_statics(KeyMode::Live);
    let _german = places::tests::german_in_use();
    let event = |down: i32| key_event(down, 500, || Some(c"+attack; messagemode"));
    assert_eq!([event(1), event(0), event(0)], [true, true, false]);
    // Down before the review took keys.
    MODE.store(KeyMode::Off.code(), Ordering::Relaxed);
    assert!(!event(1));
    MODE.store(KeyMode::Live.code(), Ordering::Relaxed);
    assert!(!event(0));
    // Its release never came, and the review ended.
    assert!(event(1));
    MODE.store(KeyMode::Off.code(), Ordering::Relaxed);
    assert_eq!([event(1), event(0)], [false, false]);
    // Held as the review ends.
    MODE.store(KeyMode::Live.code(), Ordering::Relaxed);
    assert!(event(1));
    MODE.store(KeyMode::Off.code(), Ordering::Relaxed);
    assert!(event(0));
}

#[test]
fn a_bind_is_read_only_while_the_review_takes_keys() {
    let _one = fresh_statics(KeyMode::Off);
    let _german = places::tests::german_in_use();
    let unread = || -> Option<&CStr> { panic!("read") };
    assert!(!key_event(1, 500, unread));
    MODE.store(KeyMode::Live.code(), Ordering::Relaxed);
    assert!(!key_event(0, 500, unread));
}

#[test]
fn a_bind_opens_chat_by_itself_or_among_other_commands() {
    for bind in [
        c"messagemode",
        c"messagemode2",
        c" MessageMode ",
        c"\"messagemode\"",
        c"stopsound; messagemode2",
    ] {
        assert!(opens_chat(bind), "{bind:?}");
    }
    for bind in [
        c"",
        c";",
        c"say messagemode",
        c"messagemode3",
        c"+jump",
        c"myalias",
    ] {
        assert!(!opens_chat(bind), "{bind:?}");
    }
}

#[test]
fn a_new_layout_is_taken_in_at_the_next_key_but_not_while_one_is_held() {
    let _one = fresh_statics(KeyMode::Live);
    let _english = places::tests::english_in_use();
    assert_eq!(engine_key(true, b'y'), (true, Some(Action::Yes)));
    // Switched mid-press: the repeat and the release are still that press's.
    places::tests::switch_layout();
    assert_eq!(engine_key(true, b'y'), (true, None));
    assert!(!places::tests::layout_taken_in());
    assert_eq!(engine_key(false, b'y'), (true, None));
    // The next key, any key, sees the new one.
    engine_key(true, b'q');
    assert!(places::tests::layout_taken_in());
}
