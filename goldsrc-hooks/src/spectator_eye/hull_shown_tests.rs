use super::*;

const FLAT: f32 = 100.0;

/// Kept entries 0.03 s apart from 1.0 s, at `(x, z, small hull)`.
fn history(entries: &[(f32, f32, bool)]) -> HullShown {
    let mut hull = HullShown::new();
    for (i, &(x, z, small)) in entries.iter().enumerate() {
        let entry = Entry {
            time: 1.0 + i as f32 * 0.03,
            origin: [x, 0.0, z],
        };
        hull.push(entry, small);
    }
    hull
}

#[test]
fn part_way_through_a_crouch_shows_that_part_of_the_step() {
    let mut hull = history(&[
        (0.0, FLAT, false),
        (0.0, FLAT - 18.0, true),
        (0.0, FLAT - 18.0, true),
    ]);
    let shown = hull.at(1.01, [0.0, 0.0, FLAT - 6.0]);
    assert!((shown - 6.0).abs() < 1e-3, "{shown}");
}

/// A crouch at the top of a flight of stairs: the drawn height is the same
/// on the last stair and in the step, and the origin across the ground says
/// which, though the clock is a whole snapshot late.
#[test]
fn moving_across_the_ground_tells_a_stair_from_the_step() {
    let mut hull = history(&[
        (0.0, FLAT, false),
        (6.0, FLAT + 18.0, false),
        (12.0, FLAT, true),
        (18.0, FLAT, true),
    ]);
    let on_the_stair = hull.at(1.045, [3.0, 0.0, FLAT + 9.0]);
    assert!(on_the_stair.abs() < 1e-3, "{on_the_stair}");
    let in_the_step = hull.at(1.015, [9.0, 0.0, FLAT + 9.0]);
    assert!((in_the_step - 9.0).abs() < 1e-3, "{in_the_step}");
}

#[test]
fn past_the_newest_entry_the_step_is_shown_whole() {
    let mut hull = history(&[(0.0, FLAT, false), (0.0, FLAT - 18.0, true)]);
    let shown = hull.at(1.04, [0.0, 0.0, FLAT - 21.6]);
    assert!((shown - 18.0).abs() < 1e-3, "{shown}");
    assert!(!hull.in_flight(1.04));
    assert!(hull.in_flight(1.02));
}

/// The engine pushes no entry for a snapshot whose animtime did not change,
/// so the crouch in it is drawn from the entry after.
#[test]
fn a_flip_with_no_entry_of_its_own_is_shown_from_the_next() {
    let mut hull = history(&[(0.0, FLAT, false), (0.0, FLAT, false)]);
    let crouched = |time: f32| Entry {
        time,
        origin: [0.0, 0.0, FLAT - 18.0],
    };
    hull.push(crouched(1.03), true);
    assert_eq!(hull.at(1.03, [0.0, 0.0, FLAT]), 0.0);
    hull.push(crouched(1.06), true);
    let shown = hull.at(1.045, [0.0, 0.0, FLAT - 9.0]);
    assert!((shown - 9.0).abs() < 1e-3, "{shown}");
}

#[test]
fn an_animtime_before_the_last_keeps_the_entries_in_order() {
    let mut hull = history(&[(0.0, FLAT, false), (0.0, FLAT, false)]);
    let entry = Entry {
        time: 1.02,
        origin: [0.0, 0.0, FLAT - 18.0],
    };
    hull.push(entry, true);
    assert_eq!(hull.count, 2);
    let shown = hull.at(1.01, [0.0, 0.0, FLAT - 9.0]);
    assert!((shown - 9.0).abs() < 1e-3, "{shown}");
}

#[test]
fn settling_shows_the_whole_step_wherever_the_origin_is() {
    let mut hull = history(&[(0.0, FLAT, false), (0.0, FLAT - 18.0, true)]);
    hull.settle(false);
    assert_eq!(hull.at(1.015, [0.0, 0.0, FLAT - 9.0]), 0.0);
    assert!(!hull.in_flight(1.0));
}

#[test]
fn a_long_interp_at_a_hundred_updates_a_second_never_overflows() {
    let mut hull = HullShown::new();
    for i in 0..KEPT * 3 {
        let entry = Entry {
            time: 1.0 + i as f32 * 0.01,
            origin: [i as f32, 0.0, FLAT],
        };
        hull.push(entry, false);
        assert_eq!(hull.at(f64::from(entry.time) - 1.5, entry.origin), 0.0);
    }
    assert_eq!(hull.count, KEPT);
}
