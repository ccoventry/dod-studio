use super::*;
use crate::review_keys::clock_text;

fn queue_text(lines: &[&str]) -> String {
    std::iter::once(QUEUE_HEADER)
        .chain(lines.iter().copied())
        .collect::<Vec<_>>()
        .join("\n")
}

fn highlight(demo: &str, verdict: Option<Verdict>) -> Highlight {
    Highlight {
        demo: demo.to_string(),
        key: "0".to_string(),
        player: String::new(),
        kills: vec![10.0],
        from: 1,
        to: 1,
        verdict,
        note: String::new(),
        spectate: None,
        details: Vec::new(),
    }
}

fn kill_detail(victim: &str, weapon: &str) -> KillDetail {
    KillDetail {
        victim: victim.to_string(),
        weapon: weapon.to_string(),
    }
}

#[test]
fn a_queue_line_carries_each_kills_victim_and_weapon() {
    let line = format!(
        "p.dem\t1\t\t5,9\t1\t2\t-\t\t-\tgskiLL{PART_SEP}K98{KILL_SEP}{{$T}} Brain{PART_SEP}Colt"
    );
    let (queue, _) = parse_queue(&queue_text(&[&line])).unwrap();
    assert_eq!(
        queue[0].details,
        vec![
            kill_detail("gskiLL", "K98"),
            kill_detail("{$T} Brain", "Colt")
        ]
    );
    assert_eq!(queue[0].spectate, None);
}

#[test]
fn details_that_are_not_one_per_kill_are_dropped() {
    assert_eq!(parse_details(Some("a"), 2), vec![]);
    assert_eq!(parse_details(None, 1), vec![]);
    assert_eq!(parse_details(Some(" "), 1), vec![]);
    // A kill with no weapon part keeps its victim.
    assert_eq!(parse_details(Some("a"), 1), vec![kill_detail("a", "")]);
}

#[test]
fn a_kill_time_reads_as_the_vcr_bar_shows_it() {
    assert_eq!(clock_text(356.7), "5:56");
    assert_eq!(clock_text(5.0), "0:05");
    assert_eq!(clock_text(-1.0), "0:00");
}

#[test]
fn the_kill_list_stands_out_the_next_kill() {
    use crate::review_keys::KillState::{Later, Next, Past};
    let mut h = highlight("a", None);
    h.kills = vec![356.0, 363.0, 370.0];
    h.details = vec![
        kill_detail("gskiLL", "K98"),
        kill_detail("Brain", ""),
        kill_detail("", ""),
    ];
    let states = |clock| {
        kill_lines(&h, clock)
            .into_iter()
            .map(|l| l.state)
            .collect::<Vec<_>>()
    };
    assert_eq!(states(KillClock::At(352.0)), vec![Next, Later, Later]);
    // A kill counts as come once the clock reaches it.
    assert_eq!(states(KillClock::At(356.0)), vec![Past, Next, Later]);
    assert_eq!(states(KillClock::At(371.0)), vec![Past, Past, Past]);
    assert_eq!(states(KillClock::Ended), vec![Past, Past, Past]);
    assert_eq!(states(KillClock::Unknown), vec![Later, Later, Later]);
    let texts: Vec<String> = kill_lines(&h, KillClock::Ended)
        .into_iter()
        .map(|l| l.text)
        .collect();
    assert_eq!(
        texts,
        vec!["1  5:56  gskiLL  K98", "2  6:03  Brain", "3  6:10"]
    );
}

#[test]
fn the_box_lists_the_kills_while_playing_and_at_the_end() {
    use crate::review_keys::KillState::{Next, Past};
    let mut review = review_of(vec![highlight("a", None)], playing());
    let now = review.keys_from;
    let kills = |r: &Review, clock| panel_view(r, now, clock, 1.0).0.expect("a panel").kills;
    assert_eq!(kills(&review, Some(8.0))[0].state, Next);
    review.phase = Phase::Waiting;
    assert_eq!(kills(&review, Some(8.0))[0].state, Past);
    review.phase = Phase::Loading {
        since: Instant::now(),
        frames: 0,
        seen_loading: false,
        said_slow: false,
    };
    assert!(kills(&review, None).is_empty());
}

/// The box's header, one string per line.
fn header_text(review: &Review, clock: Option<f64>, speed: f32) -> Vec<String> {
    let now = review.keys_from;
    panel_view(review, now, clock, speed)
        .0
        .expect("a panel")
        .header
        .iter()
        .map(|l| l.text())
        .collect()
}

#[test]
fn the_box_shows_the_clock_beside_the_kills() {
    let mut review = review_of(vec![highlight("a", None)], playing());
    let last = |r: &Review, clock, speed| header_text(r, clock, speed).pop();
    assert_eq!(last(&review, Some(341.6), 1.0).as_deref(), Some("Now 5:41"));
    assert_eq!(last(&review, None, 1.0).as_deref(), Some("Kill 1"));
    review.phase = Phase::Waiting;
    assert_eq!(last(&review, Some(370.0), 1.0).as_deref(), Some("Now 6:10"));
}

#[test]
fn the_box_shows_the_speed_when_it_isnt_normal() {
    let review = review_of(vec![highlight("a", None)], playing());
    assert_eq!(
        header_text(&review, Some(341.6), 2.0).pop().as_deref(),
        Some("Now 5:41 | Speed 2x")
    );
}

#[test]
fn the_box_shows_the_header_in_every_phase() {
    let mut h = highlight("a", Some(Verdict::Yes));
    h.player = "m00cat".to_string();
    h.kills = vec![10.0, 12.0, 14.0, 16.0];
    (h.from, h.to) = (2, 3);
    h.note = "nice flick".to_string();
    let mut review = review_of(vec![h, highlight("a", None)], playing());
    let expected = vec![
        "Highlight 1 of 2 | 4 kills | answered yes",
        "1 left to answer",
        "Player m00cat",
        "Kills 2-3 (was 1-4)",
        "Note: nice flick",
    ];
    let with_clock = |r: &Review| header_text(r, Some(11.0), 1.0);
    let mut playing_header = expected.clone();
    playing_header.push("Now 0:11");
    assert_eq!(with_clock(&review), playing_header);
    review.phase = Phase::Waiting;
    assert_eq!(with_clock(&review), playing_header);
    // Loading: no clock yet.
    review.phase = Phase::Loading {
        since: Instant::now(),
        frames: 0,
        seen_loading: false,
        said_slow: false,
    };
    assert_eq!(with_clock(&review), expected);
}

#[test]
fn a_long_note_takes_more_lines_in_the_header() {
    let mut h = highlight("a", None);
    h.note = "word ".repeat(30);
    let review = review_of(vec![h], playing());
    let header = header_text(&review, None, 1.0);
    // Title, what is left, range and three note lines; no player in the
    // queue.
    assert_eq!(header.len(), 6);
    assert!(header[3].starts_with("Note: word"));
}

#[test]
fn the_speed_keys_work_only_while_a_highlight_plays() {
    use crate::review_keys::Action;
    let mut review = review_of(vec![highlight("a", None)], playing());
    let now = review.keys_from;
    let panel = |r: &Review| panel_view(r, now, None, 1.0).0.expect("a panel");
    assert!(panel(&review).key_live(Action::Faster));
    assert!(panel(&review).key_live(Action::Slower));
    // Paused at the end: nothing to speed up.
    review.phase = Phase::Waiting;
    assert!(!panel(&review).key_live(Action::Faster));
    assert!(panel(&review).key_live(Action::Yes));
}

#[test]
fn a_chosen_speed_counts_as_sped_up() {
    let mut review = review_of(vec![highlight("a", None)], playing());
    assert!(!sped(&review));
    review.speed = Some(0.5);
    assert!(sped(&review));
    review.speed = None;
    review.phase = Phase::Playing {
        until: 20.0,
        last: 6.0,
        beat: Instant::now(),
        spans: Vec::new(),
        fast: true,
    };
    assert!(sped(&review));
}

#[test]
fn an_hltv_highlight_names_the_player_the_camera_goes_on() {
    let (queue, _) = parse_queue(&queue_text(&[
        "h.dem\t1\tgskiLL\t5\t1\t1\t-\t\t7",
        "h.dem\t2\tp\t9\t1\t1\t-\tnote\t-",
        "p.dem\t3\tp\t9\t1\t1\t-\tnote",
        "h.dem\t4\tp\t9\t1\t1\t-\t\t40",
    ]))
    .unwrap();
    assert_eq!(queue[0].spectate, Some(7));
    assert_eq!(
        queue[0].camera_line().as_deref(),
        Some("spec_mode 4; ds_spec_target 7")
    );
    // A POV demo's line has no number, or `-`; a number out of range is none.
    assert_eq!(queue[1].spectate, None);
    assert_eq!(queue[2].spectate, None);
    assert_eq!(queue[3].spectate, None);
    assert_eq!(queue[2].camera_line(), None);
}

#[test]
fn a_queue_reads_every_field() {
    let text = queue_text(&[
        "C:/demos/a.dem\t3\tm00cat\t100.5,104,110.25\t2\t3\t-\tnice flick",
        "C:/demos/a.dem\t7\tm00cat\t200\t1\t1\tyes\t",
    ]);
    let (queue, options) = parse_queue(&text).unwrap();
    assert_eq!(options, Options::default());
    assert_eq!(queue.len(), 2);
    assert_eq!(queue[0].demo, "C:/demos/a.dem");
    assert_eq!(queue[0].key, "3");
    assert_eq!(queue[0].player, "m00cat");
    assert_eq!(queue[0].kills, vec![100.5, 104.0, 110.25]);
    assert_eq!((queue[0].from, queue[0].to), (2, 3));
    assert_eq!(queue[0].verdict, None);
    assert_eq!(queue[0].note, "nice flick");
    assert_eq!(queue[1].verdict, Some(Verdict::Yes));
    assert_eq!(queue[1].note, "");
}

#[test]
fn a_trailing_empty_note_may_be_missing() {
    let (queue, _) = parse_queue(&queue_text(&["d.dem\t1\tp\t5\t1\t1\tno"])).unwrap();
    assert_eq!(queue[0].note, "");
    assert_eq!(queue[0].verdict, Some(Verdict::No));
}

#[test]
fn a_range_outside_the_kills_is_pulled_in() {
    let (queue, _) = parse_queue(&queue_text(&["d.dem\t1\tp\t5,6\t0\t9\t-\t"])).unwrap();
    assert_eq!((queue[0].from, queue[0].to), (1, 2));
}

#[test]
fn the_header_carries_the_fast_forward_options() {
    let text = format!("{QUEUE_HEADER}\tgap=8\tspeed=6\tnew=1\nd.dem\t1\tp\t5\t1\t1\t-\t");
    let (_, options) = parse_queue(&text).unwrap();
    assert_eq!(
        options,
        Options {
            gap: 8.0,
            speed: 6.0,
            from: None,
        }
    );
}

#[test]
fn from_here_on_the_header_starts_at_the_first_highlight_after_it() {
    let text = format!("{QUEUE_HEADER}\tfrom=400.5\nd.dem\t1\tp\t5\t1\t1\t-\t");
    let (_, options) = parse_queue(&text).unwrap();
    assert_eq!(options.from, Some(400.5));
    assert_eq!(parse_options("from=-1\tfrom=x".split('\t')).from, None);
    let mut queue = vec![
        highlight("a", None),
        highlight("a", None),
        highlight("a", None),
    ];
    queue[0].kills = vec![356.0, 363.0];
    queue[1].kills = vec![402.9];
    queue[2].kills = vec![428.0];
    assert_eq!(start_index(&queue, None), Ok(0));
    // In the middle of the first highlight: the next one.
    assert_eq!(start_index(&queue, Some(360.0)), Ok(1));
    // At a first kill exactly: that one.
    assert_eq!(start_index(&queue, Some(428.0)), Ok(2));
    // Past every highlight: the first, said so.
    assert_eq!(start_index(&queue, Some(500.0)), Err(0));
}

#[test]
fn waiting_for_a_load_in_progress_skips_the_frames_a_fresh_viewdemo_needs() {
    // It empties the seek queue too, so it takes the queue like the others.
    let _held = crate::demo_seek::tests::hold_queue_for_test();
    let mut review = review_of(vec![highlight("a", None)], Phase::Waiting);
    let before = generation();
    wait_for_load_in_progress(&mut review);
    assert!(matches!(
        review.phase,
        Phase::Loading {
            frames: SETTLE_FRAMES,
            seen_loading: true,
            ..
        }
    ));
    // The Review tab fills its boxes for the highlight.
    assert_ne!(generation(), before);
}

/// The user's `viewdemo; ds_demo_seek_to 10:05` queued a seek for the demo
/// that is loading; the review takes that load over, so the seek must not fire
/// on the review's demo when the load ends (#1578, #1624).
#[test]
fn taking_over_a_load_in_progress_drops_the_seek_queued_for_it() {
    let _held = crate::demo_seek::tests::hold_queue_for_test();
    crate::demo_seek::tests::queue_seek_for_test(605.0);
    let mut review = review_of(vec![highlight("a", None)], Phase::Waiting);
    wait_for_load_in_progress(&mut review);
    assert!(!crate::demo_seek::tests::is_a_seek_queued());
}

#[test]
fn a_highlight_past_the_end_of_the_demo_read_is_refused() {
    assert_eq!(ends_too_soon(500.0, &[420.0, 430.0]), None);
    assert_eq!(ends_too_soon(430.0, &[420.0, 430.0]), None);
    assert_eq!(
        ends_too_soon(425.4, &[420.0, 430.0]).as_deref(),
        Some("the demo ends at 425 s, before the last kill at 430 s")
    );
}

#[test]
fn bad_fast_forward_options_fall_back_or_clamp() {
    let parse = |fields: &str| parse_options(fields.split('\t'));
    assert_eq!(parse("gap=x\tspeed=NaN"), Options::default());
    assert_eq!(
        parse("gap=-3\tspeed=99"),
        Options {
            gap: 0.0,
            speed: 16.0,
            from: None,
        }
    );
    assert_eq!(parse("gap=inf"), Options::default());
}

#[test]
fn a_bad_queue_says_why() {
    assert!(
        parse_queue("hello")
            .unwrap_err()
            .contains("not a review queue")
    );
    assert!(
        parse_queue(QUEUE_HEADER)
            .unwrap_err()
            .contains("no highlights")
    );
    assert!(
        parse_queue(&queue_text(&["d.dem\t1\tp\tx\t1\t1\t-\t"]))
            .unwrap_err()
            .contains("kill times")
    );
    assert!(
        parse_queue(&queue_text(&["d.dem\t1"]))
            .unwrap_err()
            .contains("fields")
    );
}

#[test]
fn maybe_is_read_and_sent_like_any_answer() {
    let (queue, _) = parse_queue(&queue_text(&[
        "d.dem\t1\tp\t5\t1\t1\tmaybe\t",
        "d.dem\t2\tp\t9\t1\t1\t-\t",
    ]))
    .unwrap();
    assert_eq!(queue[0].verdict, Some(Verdict::Maybe));
    assert_eq!(queue[1].verdict, None);
    assert_eq!(
        answer_label(&queue[0], Verdict::Maybe),
        "REVIEW\td.dem\t1\tmaybe\t1\t1\t"
    );
}

#[test]
fn playback_runs_from_before_the_first_kill_to_after_the_last() {
    let mut h = highlight("a", None);
    h.kills = vec![100.0, 112.0];
    assert_eq!(h.window(), (100.0 - LEAD, 112.0 + TAIL));
    h.kills = vec![1.0];
    assert_eq!(h.window(), (0.0, 1.0 + TAIL));
}

#[test]
fn an_answer_is_one_tab_separated_line() {
    let mut h = highlight("C:/d/a.dem", None);
    h.key = "4".to_string();
    h.kills = vec![1.0, 2.0, 3.0];
    (h.from, h.to) = (2, 3);
    h.note = "two\tlines\nhere ".to_string();
    assert_eq!(
        answer_label(&h, Verdict::Yes),
        "REVIEW\tC:/d/a.dem\t4\tyes\t2\t3\ttwo lines here"
    );
}

#[test]
fn a_note_is_cut_to_its_limit() {
    assert_eq!(clean_note(&"x".repeat(NOTE_MAX + 50)).len(), NOTE_MAX);
}

#[test]
fn a_typed_kill_must_be_one_of_the_kills() {
    assert_eq!(typed_kill(" 2 ", 3), Some(2));
    assert_eq!(typed_kill("0", 3), None);
    assert_eq!(typed_kill("4", 3), None);
    assert_eq!(typed_kill("two", 3), None);
}

#[test]
fn viewdemo_reaches_a_demo_from_the_game_folder() {
    let dod = r"C:\Steam\common\Half-Life\dod";
    assert_eq!(
        viewdemo_line(dod, r"C:\Steam\common\Half-Life\dod\demos\a b.dem").unwrap(),
        "viewdemo \"demos/a b.dem\"\n"
    );
    assert_eq!(
        viewdemo_line(dod, r"c:/steam/common/Half-Life/dod/x.dem").unwrap(),
        "viewdemo \"x.dem\"\n"
    );
    assert_eq!(
        viewdemo_line(dod, r"C:\Users\me\Downloads\m.dem").unwrap(),
        "viewdemo \"../../../../Users/me/Downloads/m.dem\"\n"
    );
}

#[test]
fn a_demo_on_another_drive_goes_by_its_full_path_when_the_hook_opens_it() {
    let dod = r"C:\Steam\common\Half-Life\dod";
    assert_eq!(
        viewdemo_line_with(dod, r"F:\WSOD 25\demos\m.dem", Ok(())).unwrap(),
        "viewdemo \"F:/WSOD 25/demos/m.dem\"\n"
    );
    assert!(
        viewdemo_line_with(dod, r"F:\Grüße\m.dem", Ok(()))
            .unwrap_err()
            .contains("can't open")
    );
    // A demo at the drive's root.
    assert_eq!(
        viewdemo_line_with(dod, "d:/m.dem", Ok(())).unwrap(),
        "viewdemo \"d:/m.dem\"\n"
    );
    let off = viewdemo_line_with(dod, r"F:\Downloads\m.dem", Err("it is off".into()));
    assert!(
        off.unwrap_err()
            .contains("another drive than the game, and it is off")
    );
    // No drive letter to open it by: a network path.
    assert!(
        viewdemo_line_with(dod, r"\\server\share\m.dem", Ok(()))
            .unwrap_err()
            .contains("another drive")
    );
    let long = format!(r"F:\{}\m.dem", "d".repeat(240));
    assert!(
        viewdemo_line_with(dod, &long, Ok(()))
            .unwrap_err()
            .contains("too long")
    );
}

#[test]
fn the_heading_counts_demos_and_what_is_left() {
    let mut review = review_of(
        vec![
            highlight("a", Some(Verdict::Yes)),
            highlight("a", None),
            highlight("b", None),
        ],
        Phase::Waiting,
    );
    review.at = 2;
    assert_eq!(
        tab_heading(&review),
        "Demo 2 of 2, highlight 1 of 1 | 3 of 3 overall, 2 left"
    );
    review.at = 0;
    assert_eq!(
        tab_heading(&review),
        "Demo 1 of 2, highlight 1 of 2 | 1 of 3 overall, 2 left"
    );
}

fn tab_heading(review: &Review) -> String {
    crate::review_progress::tab_heading(&review.progress().expect("a highlight"))
}

#[test]
fn the_form_title_names_the_highlight_the_player_and_the_kills() {
    let mut review = review_of(
        vec![highlight("a", None), highlight("a", None)],
        Phase::Waiting,
    );
    review.queue[1].player = "gorilla".to_string();
    review.queue[1].kills = vec![1.0, 2.0, 3.0, 4.0];
    assert_eq!(
        form_title(&review).as_deref(),
        Some("Highlight 1 of 2 | 1 kill")
    );
    review.at = 1;
    assert_eq!(
        form_title(&review).as_deref(),
        Some("Highlight 2 of 2 | gorilla | 4 kills")
    );
    review.queue[1].verdict = Some(Verdict::Maybe);
    assert_eq!(
        form_title(&review).as_deref(),
        Some("Highlight 2 of 2 | gorilla | 4 kills | answered maybe")
    );
}

fn review_of(queue: Vec<Highlight>, phase: Phase) -> Review {
    Review {
        options: Options::default(),
        at: 0,
        phase,
        loaded: Some("a".to_string()),
        keys_from: Instant::now(),
        hushed: true,
        speed: None,
        places: crate::review_progress::demo_places(&queue),
        left: unanswered(&queue),
        queue,
    }
}

fn playing() -> Phase {
    Phase::Playing {
        until: 20.0,
        last: 6.0,
        beat: Instant::now(),
        spans: Vec::new(),
        fast: false,
    }
}

#[test]
fn the_keys_answer_while_a_highlight_plays_and_at_its_end() {
    // The settings' defaults (both on): no cvar in a host build.
    let mut review = review_of(vec![highlight("a", None)], Phase::Waiting);
    let now = review.keys_from;
    let (panel, mode) = panel_view(&review, now, None, 1.0);
    assert_eq!(mode, KeyMode::Live);
    assert!(panel.is_some_and(|p| p.keys && p.mode == KeyMode::Live));
    review.phase = playing();
    let (panel, mode) = panel_view(&review, now, None, 1.0);
    assert_eq!(mode, KeyMode::Live);
    assert!(panel.is_some_and(|p| p.keys && p.mode == KeyMode::Live && p.status.is_empty()));
}

#[test]
fn the_keys_do_nothing_while_the_form_shows() {
    // Typing a Y in the note must not answer, should it reach the game.
    assert_eq!(under_form(KeyMode::Live, true), KeyMode::Locked);
    assert_eq!(under_form(KeyMode::Live, false), KeyMode::Live);
    // E opens the form in the lockout too (#1744): X or S typed in its
    // boxes must not act either.
    assert_eq!(under_form(KeyMode::Lockout, true), KeyMode::Locked);
    assert_eq!(under_form(KeyMode::Lockout, false), KeyMode::Lockout);
    // Off stays off: the form doesn't take keys the review doesn't.
    assert_eq!(under_form(KeyMode::Off, true), KeyMode::Off);
}

#[test]
fn a_form_save_is_one_tab_separated_line_without_a_verdict() {
    let mut h = highlight("C:/d/a.dem", Some(Verdict::Yes));
    h.key = "4".to_string();
    h.kills = vec![1.0, 2.0, 3.0];
    (h.from, h.to) = (2, 3);
    h.note = "nice\tflick ".to_string();
    assert_eq!(
        edit_label(&h),
        "REVIEW_EDIT\tC:/d/a.dem\t4\t2\t3\tnice flick"
    );
}

#[test]
fn the_keys_are_locked_while_loading_and_off_on_a_failed_highlight() {
    let mut review = review_of(
        vec![highlight("a", None)],
        Phase::Loading {
            since: Instant::now(),
            frames: 0,
            seen_loading: false,
            said_slow: false,
        },
    );
    let now = review.keys_from;
    let (panel, mode) = panel_view(&review, now, None, 1.0);
    assert_eq!(mode, KeyMode::Locked);
    let panel = panel.expect("a panel");
    assert_eq!(panel.status, "Loading the demo...");
    assert!(panel.keys && panel.mode == KeyMode::Locked);
    // A failed highlight has the Review tab open instead.
    review.phase = Phase::Failed("gone".into());
    assert_eq!(panel_view(&review, now, None, 1.0), (None, KeyMode::Off));
}

#[test]
fn the_answer_keys_do_nothing_for_the_lockout_after_a_highlight_starts() {
    use crate::review_keys::Action;
    let mut review = review_of(vec![highlight("a", None)], playing());
    let started = Instant::now();
    review.keys_from = started + LOCKOUT;
    let (panel, mode) = panel_view(&review, started, None, 1.0);
    assert_eq!(mode, KeyMode::Lockout);
    let panel = panel.expect("a panel");
    // Answers greyed; X-ray, speed, Stop and E lit (#1744).
    assert!(panel.keys && !panel.key_live(Action::Yes));
    assert!(!panel.key_live(Action::Next));
    assert!(panel.key_live(Action::Xray) && panel.key_live(Action::Faster));
    assert!(panel.key_live(Action::Stop) && panel.key_live(Action::Form));
    let half = started + LOCKOUT / 2;
    assert_eq!(key_mode(&review, true, half), KeyMode::Lockout);
    assert_eq!(key_mode(&review, true, started + LOCKOUT), KeyMode::Live);
    // At the end too, should a highlight be shorter than the lockout.
    review.phase = Phase::Waiting;
    assert_eq!(key_mode(&review, true, half), KeyMode::Lockout);
}

#[test]
fn the_poll_runs_only_the_keys_that_act_in_the_lockout() {
    use crate::review_keys::Action;
    let acts = [
        Action::Xray,
        Action::Faster,
        Action::Slower,
        Action::Stop,
        Action::Form,
    ];
    let waits = [
        Action::Yes,
        Action::Maybe,
        Action::No,
        Action::Replay,
        Action::Back,
        Action::Next,
    ];
    let mut review = review_of(vec![highlight("a", None)], playing());
    let started = Instant::now();
    review.keys_from = started + LOCKOUT;
    let last = review.keys_from - Duration::from_nanos(1);
    for a in acts.into_iter().chain(waits) {
        let lockout = acts.contains(&a);
        for now in [started, last] {
            assert_eq!(
                key_acts(Some(&review), true, false, now, a),
                lockout,
                "{a:?}"
            );
        }
        assert!(
            key_acts(Some(&review), true, false, review.keys_from, a),
            "{a:?} at its end"
        );
        // Under the form, with the keys off or with no review, none acts.
        assert!(
            !key_acts(Some(&review), true, true, started, a),
            "{a:?} under the form"
        );
        assert!(
            !key_acts(Some(&review), false, false, started, a),
            "{a:?} keys off"
        );
        assert!(!key_acts(None, true, false, started, a), "{a:?} no review");
    }
    // Nor while the next demo loads, or on a failed highlight.
    for phase in [
        Phase::Loading {
            since: started,
            frames: 0,
            seen_loading: false,
            said_slow: false,
        },
        Phase::Failed("gone".into()),
    ] {
        review.phase = phase;
        let now = review.keys_from;
        assert!(
            acts.into_iter()
                .all(|a| !key_acts(Some(&review), true, false, now, a))
        );
    }
}

#[test]
fn a_stop_mid_seek_names_the_highlight_whose_jump_still_lands() {
    assert_eq!(stopped_line(None), "stopped");
    assert_eq!(
        stopped_line(Some(2)),
        "stopped; the jump to highlight 2 still lands, without its camera"
    );
}

#[test]
fn with_the_keys_off_they_are_the_games_throughout() {
    let mut review = review_of(vec![highlight("a", None)], playing());
    let now = review.keys_from;
    assert_eq!(key_mode(&review, false, now), KeyMode::Off);
    review.phase = Phase::Waiting;
    assert_eq!(key_mode(&review, false, now), KeyMode::Off);
}

#[test]
fn back_is_greyed_on_the_first_highlight_only() {
    use crate::review_keys::Action;
    let mut review = review_of(
        vec![highlight("a", None), highlight("a", None)],
        Phase::Waiting,
    );
    let now = review.keys_from;
    let first = panel_view(&review, now, None, 1.0).0.expect("a panel");
    assert!(!first.key_live(Action::Back));
    assert!(first.key_live(Action::Next));
    review.at = 1;
    let second = panel_view(&review, now, None, 1.0).0.expect("a panel");
    assert!(second.key_live(Action::Back));
}

#[test]
fn only_a_menu_that_just_came_up_on_its_own_opens_the_review_tab() {
    // ESC: the menu up, nothing in it.
    assert!(menu_opens_tab(false, (true, false, false)));
    // Already up last frame, or brought up around our window or the
    // console window (the console key), or not up at all: left alone.
    assert!(!menu_opens_tab(true, (true, false, false)));
    assert!(!menu_opens_tab(false, (true, true, false)));
    assert!(!menu_opens_tab(false, (true, false, true)));
    assert!(!menu_opens_tab(false, (false, false, false)));
}

#[test]
fn the_detail_says_what_to_do() {
    let mut h = highlight("a", None);
    h.player = "m00cat".to_string();
    h.kills = vec![1.0, 2.0];
    assert_eq!(
        detail(&h, &Phase::Waiting),
        "m00cat, 2 kills -- Yes, Maybe or No?"
    );
    h.verdict = Some(Verdict::No);
    assert_eq!(
        detail(&h, &Phase::Failed("gone".into())),
        "m00cat, 2 kills (answered no) -- can't play this one: gone"
    );
}

fn player_clock(active: bool, loading: bool) -> crate::demo_seek::Clock {
    crate::demo_seek::Clock {
        active,
        loading,
        paused: false,
        now: 0.0,
        start: 0.0,
        end: 100.0,
        time_scale: 1.0,
    }
}

/// A load's age well inside [`LOAD_TIMEOUT`].
const SOON: Duration = Duration::from_secs(5);

/// When a load that has run for `waited` began.
fn began_ago(waited: Duration) -> Instant {
    Instant::now()
        .checked_sub(waited)
        .expect("the clock reaches back that far")
}

/// Loading since `since`, not yet seen loading: with no demo player (a host
/// build) such a load waits rather than counting as stopped.
fn loading_since(since: Instant) -> Phase {
    Phase::Loading {
        since,
        frames: SETTLE_FRAMES,
        seen_loading: false,
        said_slow: false,
    }
}

#[test]
fn a_load_still_going_after_three_minutes_runs_out_of_time() {
    let loading = player_clock(true, true);
    let past = LOAD_TIMEOUT + Duration::from_secs(1);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, past, Some(&loading)),
        LoadNow::TimedOut
    );
    // Never seen loading, or the player not up yet: still out of time.
    assert_eq!(
        load_now(SETTLE_FRAMES, false, past, None),
        LoadNow::TimedOut
    );
    assert_eq!(
        load_now(SETTLE_FRAMES, true, LOAD_TIMEOUT, Some(&loading)),
        LoadNow::Waiting
    );
}

#[test]
fn a_load_that_ended_just_past_three_minutes_is_not_timed_out() {
    let past = LOAD_TIMEOUT + Duration::from_secs(1);
    // Read on the frame the time ran out: it plays.
    let read = player_clock(true, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, past, Some(&read)),
        LoadNow::Read
    );
    // Stopped by itself: only its highlight fails; there is no load to stop.
    let stopped = player_clock(false, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, past, Some(&stopped)),
        LoadNow::Stopped
    );
}

#[test]
fn a_review_whose_demo_did_not_load_in_three_minutes_ends() {
    let since = began_ago(LOAD_TIMEOUT + Duration::from_secs(1));
    let mut guard = Some(review_of(
        vec![highlight("a", None), highlight("b", None)],
        loading_since(since),
    ));
    step(&mut guard);
    // Ended, not left on a failed highlight waiting for Next while the load
    // reads on (#1994).
    assert!(guard.is_none());
}

#[test]
fn a_review_whose_demo_is_loading_inside_three_minutes_waits() {
    let mut guard = Some(review_of(
        vec![highlight("a", None)],
        loading_since(began_ago(SOON)),
    ));
    step(&mut guard);
    let review = guard.expect("the review still runs");
    assert!(matches!(review.phase, Phase::Loading { .. }));
}

#[test]
fn a_slow_load_says_so_on_the_box_and_the_tab_after_a_minute() {
    let review = review_of(
        vec![highlight("a", None)],
        loading_since(began_ago(SLOW_LOAD + Duration::from_secs(1))),
    );
    let (panel, _) = panel_view(&review, Instant::now(), None, 1.0);
    assert_eq!(panel.expect("a panel").status, SLOW_LOAD_STATUS);
    assert!(SLOW_LOAD_STATUS.chars().count() <= 60);
    assert!(detail(&review.queue[0], &review.phase).contains("is it on a cloud drive?"));
    // Under a minute it is an ordinary load.
    let review = review_of(vec![highlight("a", None)], loading_since(began_ago(SOON)));
    let (panel, _) = panel_view(&review, Instant::now(), None, 1.0);
    assert_eq!(panel.expect("a panel").status, "Loading the demo...");
    assert!(detail(&review.queue[0], &review.phase).ends_with("loading the demo..."));
}

#[test]
fn a_slow_load_is_said_to_the_console_once_past_a_minute() {
    let review = review_of(vec![highlight("a", None)], loading_since(Instant::now()));
    assert!(!say_slow_load(&review, SOON));
    assert!(say_slow_load(&review, SLOW_LOAD));
}

#[test]
fn the_tab_line_after_a_slow_load_fits_the_tab() {
    assert!(LOAD_TIMEOUT_TAB.chars().count() <= 85, "{LOAD_TIMEOUT_TAB}");
    assert!(LOAD_TIMEOUT_TAB.contains("local disk"));
    assert_eq!(STOP_LOAD_LINE, "disconnect\n");
}

#[test]
fn a_load_waited_for_is_read_once_the_player_holds_the_demo() {
    let read = player_clock(true, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, SOON, Some(&read)),
        LoadNow::Read
    );
    // Before the settle frames the player may still show the last demo.
    assert_eq!(
        load_now(SETTLE_FRAMES - 1, true, SOON, Some(&read)),
        LoadNow::Waiting
    );
    let loading = player_clock(true, true);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, SOON, Some(&loading)),
        LoadNow::Waiting
    );
}

#[test]
fn a_load_that_stops_while_the_review_waits_fails_at_once() {
    let stopped = player_clock(false, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, SOON, Some(&stopped)),
        LoadNow::Stopped
    );
    assert_eq!(load_now(SETTLE_FRAMES, true, SOON, None), LoadNow::Stopped);
    // Never seen loading: it may not have begun yet, so the timeout decides.
    assert_eq!(
        load_now(SETTLE_FRAMES, false, SOON, Some(&stopped)),
        LoadNow::Waiting
    );
}

#[test]
fn a_long_player_name_is_cut_short_to_fit_the_form_title() {
    let mut review = review_of(vec![highlight("a", None)], Phase::Waiting);
    // The owner's whole project: 426 demos, three-digit counts in a demo.
    review.places[0] = crate::review_progress::DemoPlace {
        demo: 426,
        demos: 426,
        in_demo: 140,
        of_demo: 140,
    };
    review.queue[0].player = "dicE | m00cat [WSOD25 grand final MVP]".to_string();
    review.queue[0].kills = vec![1.0; 12];
    review.queue[0].verdict = Some(Verdict::Maybe);
    let title = form_title(&review).expect("a title");
    assert_eq!(
        title,
        "Demo 426 of 426, highlight 140 of 140 | dicE | m0... | 12 kills | answered maybe"
    );
    // The form's title label holds about 80 characters.
    assert!(title.chars().count() <= 80, "{title}");
    // A name that fits is whole.
    review.queue[0].player = "m00cat".to_string();
    assert!(form_title(&review).expect("a title").contains("| m00cat |"));
}

#[test]
fn an_answer_lowers_the_count_left_once() {
    let mut review = review_of(
        vec![highlight("a", None), highlight("a", None)],
        Phase::Waiting,
    );
    assert_eq!(review.left, 2);
    set_verdict(&mut review, Verdict::Yes);
    assert_eq!(review.left, 1);
    // A second answer to the same highlight leaves the count as it is.
    set_verdict(&mut review, Verdict::No);
    assert_eq!(review.left, 1);
    assert_eq!(review.queue[0].verdict, Some(Verdict::No));
}

/// The form's title for the highlight `review` is on.
fn form_title(review: &Review) -> Option<String> {
    let h = review.queue.get(review.at)?;
    Some(crate::review_form::title(h, &review.progress()?))
}
