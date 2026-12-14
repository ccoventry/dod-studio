use super::*;
use std::cell::Cell;

/// Runs [`settle_with`] over scripted looks (`None`: the drive isn't there),
/// every take renderable, until the looks run out. How many looks it took.
fn settle_over(looks: &[Option<u64>]) -> (Option<u64>, usize) {
    let at = Cell::new(0);
    let settled = settle_with(
        || {
            let look = looks[at.get()];
            at.set(at.get() + 1);
            look
        },
        || true,
        || at.get() < looks.len(),
        || {},
    );
    (settled, at.get())
}

/// Three looks with the same size settle a take.
#[test]
fn a_take_that_stops_changing_settles() {
    assert_eq!(
        settle_over(&[Some(5), Some(9), Some(9), Some(9)]),
        (Some(9), 4)
    );
    assert_eq!(settle_over(&[Some(9), Some(9), Some(12)]), (None, 3));
}

/// #2014: a drive gone for a moment after the clip stopped holds the take
/// up, not loses it: once it is back and the take stops changing, it
/// settles.
#[test]
fn a_take_whose_drive_comes_back_still_settles() {
    assert_eq!(
        settle_over(&[Some(9), None, None, Some(9), Some(9), Some(9)]),
        (Some(9), 6)
    );
}

/// #2014: a drive gone between two equal looks starts the count over: what
/// it held before says nothing once it is back.
#[test]
fn a_gone_look_starts_the_count_over() {
    assert_eq!(
        settle_over(&[Some(9), Some(9), None, Some(9), Some(9)]),
        (None, 5)
    );
}

/// A drive that never comes back settles nothing; the limit or the cancel
/// ends the wait.
#[test]
fn a_take_on_a_drive_that_stays_gone_never_settles() {
    assert_eq!(settle_over(&[None, None, None]), (None, 3));
}
