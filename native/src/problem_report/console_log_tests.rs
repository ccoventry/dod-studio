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
        other => panic!("nothing to save: {other:?}"),
    }
}

fn by_us(_: u32) -> Owner {
    Owner::ThisStudio
}

fn watch_on(log: &Path) -> Watch {
    Watch::new(log.to_path_buf(), Vec::new(), &by_us)
        .unwrap()
        .unwrap()
}

/// A game (pid 7) that wrote `ours` after `before` was in the log, closed.
fn played(log: &Path, before: &str, ours: &str) -> ConsoleMark {
    append(log, before);
    let mut watch = watch_on(log);
    watch.look(&[game(7)], &by_us);
    append(log, ours);
    mark_in(watch.look(&[], &by_us))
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
    let mut watch = watch_on(&log);
    let mark = mark_in(watch.look(&[game(7)], &by_us));
    append(&log, "so far\n");
    let part = part_of(&mark, true, NOW).unwrap();
    assert_eq!(text_of(&part), "so far\n");
    assert_eq!(part.written_unix_secs, NOW);
}

#[test]
fn a_game_no_studio_saw_close_gives_nothing() {
    let dir = Scratch::new("console_log_unseen_end");
    let log = dir.path().join("qconsole.log");
    let mut watch = watch_on(&log);
    let mark = mark_in(watch.look(&[game(7)], &by_us));
    append(&log, "our game\nand perhaps another\n");
    assert_eq!(part_of(&mark, false, NOW), None);
    // The same pid, given to a later game, isn't it.
    let later = GameProcess {
        pid: 7,
        started: 200,
    };
    assert!(!is_among(&mark.game.into(), &[later]));
    assert!(is_among(&mark.game.into(), &[later, game(7)]));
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
    let mut watch = watch_on(&log);
    watch.look(&[game(7)], &by_us);
    std::fs::remove_file(&log).unwrap();
    append(&log, "after\n");
    let cleared = watch.look(&[game(7)], &by_us);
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
fn a_game_already_open_in_the_same_folder_means_no_watch() {
    // The new hl.exe would only show "one instance" while the open game
    // goes on writing, ours or not.
    let dir = Scratch::new("console_log_already_open");
    let log = dir.path().join("qconsole.log");
    for owner in [Owner::ThisStudio, Owner::SomeoneElse, Owner::Unread] {
        let watch = Watch::new(log.clone(), vec![game(3)], &|_| owner).unwrap();
        let why = if owner == Owner::Unread {
            GaveUp::Unread
        } else {
            GaveUp::OtherGame
        };
        assert_eq!(watch.err(), Some(why), "{owner:?}");
    }
    let mut watch = Watch::new(log, vec![game(3)], &|_| Owner::OtherFolder)
        .unwrap()
        .unwrap();
    let look = watch.look(&[game(3), game(7)], &by_us);
    assert!(matches!(look, Look::Started(_)), "{look:?}");
}

/// Ours is pid 7; pid 9 was started from Steam.
fn nine_is_a_stranger(pid: u32) -> Owner {
    if pid == 9 {
        Owner::SomeoneElse
    } else {
        Owner::ThisStudio
    }
}

#[test]
fn another_game_from_the_folder_at_any_look_gives_up() {
    let dir = Scratch::new("console_log_stranger");
    let log = dir.path().join("qconsole.log");
    let gave_up = Look::GaveUp(GaveUp::OtherGame);
    // Before ours, while HLAE is held up.
    let mut watch = watch_on(&log);
    assert_eq!(watch.look(&[], &nine_is_a_stranger), Look::Same);
    assert_eq!(watch.look(&[game(9)], &nine_is_a_stranger), gave_up);
    // In the look that finds ours.
    let both = [game(7), game(9)];
    assert_eq!(watch_on(&log).look(&both, &nine_is_a_stranger), gave_up);
    // In the look that sees ours gone.
    let mut watch = watch_on(&log);
    watch.look(&[game(7)], &nine_is_a_stranger);
    assert_eq!(watch.look(&[game(9)], &nine_is_a_stranger), gave_up);
    // A second one of this Studio's.
    let mut watch = watch_on(&log);
    watch.look(&[game(7)], &by_us);
    assert_eq!(watch.look(&[game(7), game(8)], &by_us), gave_up);
}

#[test]
fn a_game_windows_says_nothing_about_yet_is_asked_about_again() {
    let dir = Scratch::new("console_log_unread");
    let log = dir.path().join("qconsole.log");
    let unread = |_| Owner::Unread;
    let mut watch = watch_on(&log);
    assert_eq!(watch.look(&[game(7)], &unread), Look::Same);
    let look = watch.look(&[game(7)], &by_us);
    assert!(matches!(look, Look::Started(_)), "{look:?}");

    // Ours can be slow to start: as many looks as it takes.
    let mut watch = watch_on(&log);
    for _ in 0..UNREAD_LOOKS * 3 {
        assert_eq!(watch.look(&[game(7)], &unread), Look::Same);
    }
    let look = watch.look(&[game(7)], &by_us);
    assert!(matches!(look, Look::Started(_)), "{look:?}");

    // Another one beside it that never says, and one gone before it did.
    let both = [game(7), game(9)];
    let last = (0..UNREAD_LOOKS).map(|_| watch.look(&both, &unread)).last();
    assert_eq!(last, Some(Look::GaveUp(GaveUp::Unread)));
    let mut watch = watch_on(&log);
    watch.look(&[game(7)], &unread);
    assert_eq!(watch.look(&[], &by_us), Look::GaveUp(GaveUp::Unread));
}

#[test]
fn any_unread_game_that_closes_before_ours_shows_gives_up() {
    // Two unread ones, in either order of the process list.
    let dir = Scratch::new("console_log_two_unread");
    let log = dir.path().join("qconsole.log");
    for both in [[game(7), game(9)], [game(9), game(7)]] {
        let mut watch = watch_on(&log);
        assert_eq!(watch.look(&both, &|_| Owner::Unread), Look::Same);
        assert_eq!(
            watch.look(&[game(7)], &by_us),
            Look::GaveUp(GaveUp::Unread),
            "{both:?}"
        );
    }
}

#[test]
fn an_unread_game_in_the_look_that_sees_ours_gone_gives_up() {
    let dir = Scratch::new("console_log_unread_at_close");
    let mut watch = watch_on(&dir.path().join("qconsole.log"));
    watch.look(&[game(7)], &by_us);
    assert_eq!(
        watch.look(&[game(9)], &|_| Owner::Unread),
        Look::GaveUp(GaveUp::Unread)
    );
}

#[test]
fn a_start_time_read_only_later_is_the_same_game() {
    let dir = Scratch::new("console_log_start_time");
    let mut watch = watch_on(&dir.path().join("qconsole.log"));
    let unread = GameProcess { pid: 7, started: 0 };
    watch.look(&[unread], &by_us);
    assert_eq!(watch.look(&[game(7)], &by_us), Look::Same);
}

#[test]
fn giving_up_forgets_the_games_own_mark_only() {
    let dir = Scratch::new("console_log_forget");
    let path = dir.path().join("console_log.json");
    let mark = played(&dir.path().join("qconsole.log"), "older\n", "our game\n");
    let give_up = |watched: Option<GameProcess>| {
        let mut newest = Newest { launch: 1, watched };
        write_down(Look::GaveUp(GaveUp::OtherGame), &mut newest, &path);
        assert_eq!(newest.watched, None);
    };
    save_mark(&path, &mark).unwrap();
    give_up(Some(game(8)));
    assert_eq!(load_mark(&path), Some(mark));
    give_up(Some(game(7)));
    assert_eq!(load_mark(&path), None);
}

#[test]
fn an_older_launchs_watch_writes_nothing() {
    // Its launch failed; the next one's game must not become its.
    let dir = Scratch::new("console_log_older_launch");
    let path = dir.path().join("console_log.json");
    let mark = played(&dir.path().join("qconsole.log"), "older\n", "our game\n");
    save_mark(&path, &mark).unwrap();
    let mut older = watch_on(&dir.path().join("qconsole.log"));
    older.game = Some(game(7));
    // No launch has this number, so it isn't the newest: it returns at once,
    // though its game is gone and would be noted as closed.
    watch(older, u64::MAX, &path);
    assert_eq!(load_mark(&path), Some(mark));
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
    assert!(!save_if_still_last(&path, &mark));
    assert_eq!(load_mark(&path), Some(later));
}

#[test]
fn a_resumed_watch_notes_the_end() {
    let dir = Scratch::new("console_log_resumed");
    let log = dir.path().join("qconsole.log");
    append(&log, "older\n");
    let mut watch = watch_on(&log);
    let mark = mark_in(watch.look(&[game(7)], &by_us));
    append(&log, "our game\n");
    let closed = mark_in(Watch::resumed(mark).look(&[], &by_us));
    append(&log, "online\n");
    assert_eq!(
        text_of(&part_of(&closed, false, NOW).unwrap()),
        "our game\n"
    );
}
