use super::*;

/// A player at each `x` in turn, 0.03 s apart from 1.0 s, drawn at `drawn`
/// with the draw time worked out as `at`.
fn drawn_among(xs: &[f32], at: f64, drawn: f32) -> Between {
    let entry = |i: usize| (1.0 + i as f64 * 0.03, [xs[i], 0.0, 0.0]);
    between(xs.len(), entry, at, [drawn, 0.0, 0.0]).unwrap()
}

#[test]
fn the_drawn_origin_says_where_whatever_the_clock_says() {
    for off_the_clock in [-0.05, 0.0, 0.05] {
        let found = drawn_among(&[0.0, 2.0, 4.0, 6.0], 1.045 + off_the_clock, 3.0);
        assert_eq!(found.older, 1, "{off_the_clock}");
        assert!(
            (found.along - 0.5).abs() < 1e-6,
            "{off_the_clock}: {found:?}"
        );
    }
}

#[test]
fn past_the_newest_entry_it_carries_on_a_fifth_of_the_last_step_then_stops() {
    let on = drawn_among(&[0.0, 10.0, 20.0], 1.064, 21.5);
    assert_eq!(on.older, 1);
    assert!((on.along - 1.15).abs() < 1e-6 && on.misses < 1e-6, "{on:?}");
    let further = drawn_among(&[0.0, 10.0, 20.0], 1.08, 23.0);
    assert!((further.along - PAST_NEWEST).abs() < 1e-6, "{further:?}");
    assert!((further.misses - 1.0).abs() < 1e-6, "{further:?}");
    // Between two entries it never does: the next pair begins there.
    let inside = drawn_among(&[0.0, 10.0, 10.0], 1.03, 11.5);
    assert!(inside.along <= 1.0 || inside.older == 1, "{inside:?}");
}

#[test]
fn a_player_standing_still_is_placed_by_the_clock() {
    let found = drawn_among(&[5.0, 5.0, 5.0], 1.045, 5.0);
    assert_eq!(found.older, 1);
    assert!((found.along - 0.5).abs() < 1e-6, "{found:?}");
}

#[test]
fn a_place_passed_twice_is_told_apart_by_the_clock() {
    // There and back: 5 is on the way out and on the way back.
    let out = drawn_among(&[0.0, 10.0, 0.0], 1.01, 5.0);
    let back = drawn_among(&[0.0, 10.0, 0.0], 1.05, 5.0);
    assert_eq!((out.older, back.older), (0, 1));
}

#[test]
fn one_entry_is_not_a_pair() {
    assert!(between(1, |_| (1.0, [0.0; 3]), 1.0, [0.0; 3]).is_none());
}

/// At 100 updates a second the history's clock steps back, so two entries can
/// have one time (`dodstudio_benchmark_anzio.dem`, at 128.49 s).
#[test]
fn the_snapshots_hidden_are_told_by_more_than_their_time() {
    let at = |time: f32, z: f32| Entry {
        time,
        origin: [0.0, 0.0, z],
    };
    let entries = [
        at(1.47, 100.0),
        at(1.46, 100.0),
        at(1.47, 82.0),
        at(1.50, 94.0),
        at(1.51, 94.0),
    ];
    let pushed = entries.map(|entry| Pushed { entry, pitch: 0.0 });
    let history = History::new(pushed.into_iter().rev());
    assert_eq!(history.hidden(entries[0], entries[4]), &pushed[1..4]);
    assert_eq!(history.hidden(entries[1], entries[4]), &pushed[2..4]);
    // One whose animtime did not change has no entry: its time stands for it.
    assert_eq!(history.hidden(entries[1], at(1.51, 95.0)), &pushed[2..4]);
    // Nothing between, or nothing known.
    assert!(history.hidden(entries[3], entries[4]).is_empty());
    assert!(history.hidden(at(0.5, 100.0), entries[4]).is_empty());
}

#[test]
fn a_pair_whose_time_steps_back_is_never_drawn_between() {
    let entries = [(1.00, [0.0]), (1.02, [2.0]), (1.01, [3.0]), (1.03, [4.0])];
    let found = between(4, |i| entries[i], 1.015, [2.5]).unwrap();
    assert_ne!(found.older, 1, "{found:?}");
    assert!(between(2, |i| entries[i + 1], 1.015, [2.5]).is_none());
}
