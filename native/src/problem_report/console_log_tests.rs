use super::*;
use crate::test_support::Scratch;
use std::io::Write;

const NOW: i64 = 1_800_000_000;

fn game(pid: u32) -> GameProcess {
    GameProcess { pid, started: 100 }
}

fn append(log: &Path, text: &str) {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

fn text_of(part: &ConsolePart) -> String {
    let bytes = std::fs::read(&part.path).unwrap();
    String::from_utf8(bytes[part.from as usize..part.to as usize].to_vec()).unwrap()
}

/// The mark a look that saves one gave.
fn mark_in(look: Look) -> ConsoleMark {
    match look {
        Look::Started(m) | Look::StartedOver(m) | Look::Closed(m) => m,
        Look::Same => panic!("nothing to save"),
    }
}

fn any(_: u32) -> bool {
    true
}

/// A game (pid 7) that wrote `ours` after `before` was in the log, closed.
fn played(log: &Path, before: &str, ours: &str) -> ConsoleMark {
    append(log, before);
    let mut watch = Watch::new(log.to_path_buf(), Vec::new()).unwrap();
    watch.look(&[game(7)], &any);
    append(log, ours);
    mark_in(watch.look(&[], &any))
}

#[test]
fn only_the_last_games_lines_are_taken() {
    let dir = Scratch::new("console_log_between");
    let log = dir.path().join("qconsole.log");
    let mark = played(&log, "online chat\n", "our game\n");
    // Played online from Steam since, with the console log on.
    append(&log, "online again\n");
    let part = part_of(&mark, false, NOW).unwrap();
    assert_eq!(text_of(&part), "our game\n");
}

#[test]
fn a_game_still_running_gives_what_it_has_written_so_far() {
    let dir = Scratch::new("console_log_running");
    let log = dir.path().join("qconsole.log");
    append(&log, "older\n");
    let mut watch = Watch::new(log.clone(), vec![game(3)]).unwrap();
    let mark = mark_in(watch.look(&[game(3), game(7)], &any));
    append(&log, "so far\n");
    let part = part_of(&mark, true, NOW).unwrap();
    assert_eq!(text_of(&part), "so far\n");
    assert_eq!(part.written_unix_secs, NOW);
}

#[test]
fn a_game_no_studio_saw_close_gives_nothing() {
    let dir = Scratch::new("console_log_unseen_end");
    let log = dir.path().join("qconsole.log");
    let mut watch = Watch::new(log.clone(), Vec::new()).unwrap();
    let mark = mark_in(watch.look(&[game(7)], &any));
    append(&log, "our game\nand perhaps another\n");
    assert_eq!(part_of(&mark, false, NOW), None);
    // The same pid, given to a later game, isn't it.
    let later = GameProcess {
        pid: 7,
        started: 200,
    };
    assert!(!mark.game.is_in(&[later]));
    assert!(mark.game.is_in(&[later, game(7)]));
}

#[test]
fn a_log_deleted_and_written_afresh_since_gives_nothing() {
    let dir = Scratch::new("console_log_replaced");
    let log = dir.path().join("qconsole.log");
    let mark = played(&log, "older\n", "our game\n");
    std::fs::remove_file(&log).unwrap();
    assert_eq!(part_of(&mark, false, NOW), None);
    append(
        &log,
        "a long online game, longer than all there was before\n",
    );
    assert_eq!(part_of(&mark, false, NOW), None);
}

#[test]
fn a_first_game_in_a_log_replaced_since_gives_nothing() {
    // It started at byte 0, which any file has: only its end tells.
    let dir = Scratch::new("console_log_replaced_first");
    let log = dir.path().join("qconsole.log");
    let mark = played(&log, "", "our game\n");
    assert_eq!(text_of(&part_of(&mark, false, NOW).unwrap()), "our game\n");
    std::fs::remove_file(&log).unwrap();
    append(&log, "an online game\n");
    assert_eq!(part_of(&mark, false, NOW), None);
}

#[test]
fn a_log_cleared_while_the_game_runs_starts_over() {
    let dir = Scratch::new("console_log_cleared");
    let log = dir.path().join("qconsole.log");
    append(&log, "older lines\n");
    let mut watch = Watch::new(log.clone(), Vec::new()).unwrap();
    watch.look(&[game(7)], &any);
    std::fs::remove_file(&log).unwrap();
    append(&log, "after\n");
    let cleared = watch.look(&[game(7)], &any);
    assert!(matches!(cleared, Look::StartedOver(_)), "{cleared:?}");
    append(&log, "the clear\n");
    let part = part_of(&mark_in(cleared), true, NOW).unwrap();
    assert_eq!(text_of(&part), "after\nthe clear\n");
}

#[test]
fn a_game_that_wrote_nothing_gives_nothing() {
    let dir = Scratch::new("console_log_nothing");
    let log = dir.path().join("qconsole.log");
    assert_eq!(part_of(&played(&log, "older\n", ""), false, NOW), None);
}

#[test]
fn a_game_this_studio_did_not_start_is_not_marked() {
    let dir = Scratch::new("console_log_stranger");
    let mut watch = Watch::new(dir.path().join("qconsole.log"), vec![game(3)]).unwrap();
    assert_eq!(watch.look(&[game(3)], &any), Look::Same);
    assert_eq!(watch.look(&[game(3), game(9)], &|_| false), Look::Same);
}

#[test]
fn a_mark_saved_reads_back_and_a_later_games_mark_is_kept() {
    let dir = Scratch::new("console_log_mark");
    let log = dir.path().join("qconsole.log");
    let path = dir.path().join("reports").join("console_log.json");
    let mark = played(&log, "older\n", "our game\n");
    save_mark(&path, &mark).unwrap();
    assert_eq!(load_mark(&path), Some(mark.clone()));

    let mut later = mark.clone();
    later.game.pid = 8;
    save_mark(&path, &later).unwrap();
    save_if_still_last(&path, &mark);
    assert_eq!(load_mark(&path), Some(later));
}

#[test]
fn a_resumed_watch_notes_the_end() {
    let dir = Scratch::new("console_log_resumed");
    let log = dir.path().join("qconsole.log");
    append(&log, "older\n");
    let mut watch = Watch::new(log.clone(), Vec::new()).unwrap();
    let mark = mark_in(watch.look(&[game(7)], &any));
    append(&log, "our game\n");
    let closed = mark_in(Watch::resumed(mark).look(&[], &any));
    append(&log, "online\n");
    assert_eq!(
        text_of(&part_of(&closed, false, NOW).unwrap()),
        "our game\n"
    );
}
