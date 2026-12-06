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
    assert!(posted_repeat(true, KeyMode::Live, 33, NOT_PRESSED));
    assert!(posted_repeat(true, KeyMode::Lockout, 33, NOT_PRESSED));
    assert!(posted_repeat(true, KeyMode::Locked, 33, NOT_PRESSED));
    // Windows' slowest autorepeat delay, the first repeat after the drop.
    assert!(posted_repeat(true, KeyMode::Live, 1000, NOT_PRESSED));
}

#[test]
fn a_release_ends_a_posted_hold() {
    assert!(!posted_repeat(false, KeyMode::Live, 33, NOT_PRESSED));
}

#[test]
fn a_down_after_a_pause_is_a_new_press() {
    // A tool that posts X with no release, then X again 2 s later.
    assert!(!posted_repeat(true, KeyMode::Live, 2000, NOT_PRESSED));
    assert!(!posted_repeat(
        true,
        KeyMode::Live,
        POSTED_HOLD_GAP_MS + 1,
        NOT_PRESSED
    ));
    assert!(posted_repeat(
        true,
        KeyMode::Live,
        POSTED_HOLD_GAP_MS,
        NOT_PRESSED
    ));
}

#[test]
fn a_posted_hold_is_not_swallowed_once_the_review_ends() {
    // Y opens chat and Space jumps again with no review on.
    assert!(!posted_repeat(true, KeyMode::Off, 33, NOT_PRESSED));
}

#[test]
fn a_real_press_after_a_missed_release_counts() {
    // #1320: the release went to the menu; the next press is real, so the
    // key reads down, or pressed since the last look for a quick tap
    // already let go, when its down arrives.
    assert!(!posted_repeat(true, KeyMode::Live, 33, || true));
}

#[test]
fn the_keyboard_is_asked_only_for_a_down_that_could_be_a_repeat() {
    let asked = std::cell::Cell::new(false);
    let ask = || {
        asked.set(true);
        false
    };
    assert!(!posted_repeat(false, KeyMode::Live, 33, ask));
    assert!(!posted_repeat(true, KeyMode::Off, 33, ask));
    assert!(!posted_repeat(true, KeyMode::Live, 2000, ask));
    assert!(!asked.get());
}

#[test]
fn the_poll_ends_holds_that_were_pressed_or_went_quiet() {
    let bit = |key: i32| 1u32 << action_for(key).unwrap().0;
    let unseen = bit(X) | bit(Y) | bit(b'n' as i32);
    let x_index = action_for(X).unwrap().0;
    // X went quiet, Y was pressed on the keyboard, N is still being posted.
    let since = |i: usize| {
        if i == x_index {
            POSTED_HOLD_GAP_MS + 1
        } else {
            33
        }
    };
    let pressed = |key: i32| key == Y;
    assert_eq!(ended_holds(unseen, since, pressed), bit(X) | bit(Y));
    // A key outside the set is never looked at.
    assert_eq!(ended_holds(0, |_| u32::MAX, |_| true), 0);
}

#[test]
fn key_count_is_the_number_of_keys() {
    assert_eq!(all_keys().count(), KEY_COUNT);
    assert!(KEY_COUNT <= 32, "one bit per key in a u32");
}

/// The tests that drive [`key_event`] and [`forget_released`] through the
/// real statics, one at a time.
static STATICS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn reset_statics(mode: KeyMode) {
    HELD.store(0, Ordering::Relaxed);
    UNSEEN_UP.store(0, Ordering::Relaxed);
    UP_ONCE.store(0, Ordering::Relaxed);
    COUNTED.store(0, Ordering::Relaxed);
    LOGGED.store(0, Ordering::Relaxed);
    PENDING.store(0, Ordering::Relaxed);
    MODE.store(mode.code(), Ordering::Relaxed);
}

/// What the key hook and the poll do with a hold a tool posts: X's down,
/// then the two polls that find X up on the keyboard (nobody presses X
/// while the tests run) and drop its held bit, then 120 posted repeats.
fn posted_hold_through_the_drop(key: i32) -> Vec<Action> {
    let mut actions = Vec::new();
    assert!(key_event(1, key));
    actions.extend(take_pending());
    forget_released();
    forget_released();
    assert_eq!(HELD.load(Ordering::Relaxed), 0, "the held bit is dropped");
    for _ in 0..120 {
        assert!(key_event(1, key), "a posted repeat is swallowed");
        actions.extend(take_pending());
        forget_released();
    }
    actions
}

#[test]
fn a_posted_hold_toggles_xray_once_through_the_key_hook() {
    let _one = STATICS.lock().unwrap_or_else(|e| e.into_inner());
    reset_statics(KeyMode::Live);
    assert_eq!(posted_hold_through_the_drop(X), vec![Action::Xray]);
    // The posted release reaches the game (its bind does nothing), and the
    // tool's next press toggles again.
    assert!(!key_event(0, X));
    assert!(key_event(1, X));
    assert_eq!(take_pending(), Some(Action::Xray));
    reset_statics(KeyMode::Off);
}

#[test]
fn a_posted_hold_left_over_goes_to_the_game_once_the_review_ends() {
    let _one = STATICS.lock().unwrap_or_else(|e| e.into_inner());
    reset_statics(KeyMode::Live);
    assert_eq!(posted_hold_through_the_drop(Y), vec![Action::Yes]);
    MODE.store(KeyMode::Off.code(), Ordering::Relaxed);
    assert!(!key_event(1, Y), "Y opens chat again");
    assert_eq!(UNSEEN_UP.load(Ordering::Relaxed), 0);
    reset_statics(KeyMode::Off);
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
    // #1744: Y, M, N, R, B and Space are taken but do nothing; X, the
    // speed keys, S and E act.
    let waits = b"ymnrb ".map(i32::from);
    let acts = [
        (i32::from(b'x'), Action::Xray),
        (KEY_UP_ARROW, Action::Faster),
        (KEY_DOWN_ARROW, Action::Slower),
        (i32::from(b's'), Action::Stop),
        (i32::from(b'e'), Action::Form),
    ];
    for key in waits {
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
    assert_eq!(virtual_key(KEY_UP_ARROW), Some(0x26));
    assert_eq!(virtual_key(KEY_DOWN_ARROW), Some(0x28));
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
fn a_key_with_no_virtual_key_counts_as_down() {
    assert!(key_is_down(27));
}

#[test]
fn every_key_has_a_virtual_key() {
    for k in all_keys() {
        let vk = virtual_key(k.code).unwrap_or_else(|| panic!("{}", k.label));
        // Windows names a letter by its upper-case ASCII code.
        if k.label.len() == 1 {
            assert_eq!(vk, k.label.as_bytes()[0] as i32);
        }
    }
    assert_eq!(virtual_key(b' ' as i32), Some(0x20));
    assert_eq!(virtual_key(27), None);
    assert_eq!(virtual_key(-1), None);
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
