use super::*;
use std::sync::Mutex;

/// The guard lives in statics; tests that write them take turns.
static STATICS: Mutex<()> = Mutex::new(());

fn statics() -> std::sync::MutexGuard<'static, ()> {
    STATICS.lock().unwrap_or_else(|p| p.into_inner())
}

const GARAND: usize = 0x1000;
const LUGER: usize = 0x2000;

fn draw_at(started: f64) -> Guard {
    Guard {
        model: GARAND,
        sequence: 6,
        started,
        animtime: 19.007,
    }
}

#[test]
fn the_games_reset_to_idle_just_after_a_draw_is_caught() {
    // #1746: drawn at 19.007, the game's reset seen 0.058 s later.
    assert!(was_reset(&draw_at(10.0), GARAND, 0, 10.058));
}

#[test]
fn a_draw_still_playing_is_not_a_reset() {
    assert!(!was_reset(&draw_at(10.0), GARAND, 6, 10.058));
}

#[test]
fn another_sequence_is_left_alone() {
    // The game's own fire handlers play other indices; only 0 is the reset.
    assert!(!was_reset(&draw_at(10.0), GARAND, 3, 10.058));
}

#[test]
fn a_different_gun_is_not_the_guarded_draw() {
    assert!(!was_reset(&draw_at(10.0), LUGER, 0, 10.058));
}

#[test]
fn an_old_draw_is_not_guarded() {
    assert!(!was_reset(&draw_at(10.0), GARAND, 0, 10.0 + GUARD_SECONDS));
    assert!(was_reset(
        &draw_at(10.0),
        GARAND,
        0,
        10.0 + GUARD_SECONDS - 0.01
    ));
}

#[test]
fn a_clock_going_back_is_not_a_reset() {
    // A demo restarted: the draw from before is long gone.
    assert!(!was_reset(&draw_at(10.0), GARAND, 0, 2.0));
}

#[test]
fn a_draw_on_sequence_zero_has_nothing_to_undo() {
    let guard = Guard {
        sequence: 0,
        ..draw_at(10.0)
    };
    assert!(!was_reset(&guard, GARAND, 0, 10.05));
}

#[test]
fn draw_labels() {
    assert!(is_draw("draw"));
    assert!(is_draw("draw_empty"));
    assert!(is_draw("exploding_draw"));
    assert!(is_draw("DRAW"));
    assert!(!is_draw("idle"));
    assert!(!is_draw("shoot1"));
    assert!(!is_draw("reload"));
}

#[test]
fn reset_to_undo_gives_back_the_draw_and_where_it_started() {
    let _turn = statics();
    let model = GARAND as *mut ModelSPartial;
    note_draw(model, 6, 10.0, 19.007);
    let before = restored();
    assert_eq!(reset_to_undo(model, 0, 10.05), Some((6, 19.007)));
    assert_eq!(restored(), before + 1);
    // Put back, the gun is on the draw again: nothing more to do.
    assert_eq!(reset_to_undo(model, 6, 10.07), None);
    // A second reset inside the window is undone too.
    assert_eq!(reset_to_undo(model, 0, 10.1), Some((6, 19.007)));
    forget();
}

#[test]
fn forget_ends_the_guard() {
    let _turn = statics();
    let model = GARAND as *mut ModelSPartial;
    note_draw(model, 6, 10.0, 19.007);
    forget();
    assert_eq!(reset_to_undo(model, 0, 10.05), None);
}

#[test]
fn the_guard_ends_on_its_own_once_the_window_passes() {
    let _turn = statics();
    let model = GARAND as *mut ModelSPartial;
    note_draw(model, 6, 10.0, 19.007);
    assert_eq!(reset_to_undo(model, 6, 10.0 + GUARD_SECONDS), None);
    // Gone for good, even if the clock then reads inside the window again.
    assert_eq!(reset_to_undo(model, 0, 10.1), None);
}
