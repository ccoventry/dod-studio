use super::*;
use crate::fast_load::Pace;
use crate::review_keys::clock_text;
use crate::review_queue_file::{
    KILL_SEP, PART_SEP, QUEUE_HEADER, parse_details, parse_kill_seconds, parse_options,
};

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
        kill_seconds: Vec::new(),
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
fn a_queue_line_carries_each_kills_time_in_the_recording() {
    // #1601: an eleventh field, after an empty details field.
    let (queue, _) = parse_queue(&queue_text(&[
        "p.dem\t1\tm00cat\t5,9\t1\t2\t-\t\t-\t\t500.2,503.9",
    ]))
    .unwrap();
    assert_eq!(queue[0].kill_seconds, vec![500.2, 503.9]);
    assert_eq!(queue[0].details, vec![]);
    // An older Studio's line has none.
    let (queue, _) = parse_queue(&queue_text(&["p.dem\t1\tm00cat\t5,9\t1\t2\t-\t"])).unwrap();
    assert_eq!(queue[0].kill_seconds, Vec::<f64>::new());
}

#[test]
fn kill_seconds_that_are_not_one_readable_time_per_kill_are_dropped() {
    assert_eq!(parse_kill_seconds(Some("1.5, 2.5"), 2), vec![1.5, 2.5]);
    assert_eq!(parse_kill_seconds(Some("1.5"), 2), Vec::<f64>::new());
    assert_eq!(parse_kill_seconds(Some("1.5,x"), 2), Vec::<f64>::new());
    assert_eq!(parse_kill_seconds(Some("1.5,inf"), 2), Vec::<f64>::new());
    assert_eq!(parse_kill_seconds(Some(""), 1), Vec::<f64>::new());
    assert_eq!(parse_kill_seconds(None, 1), Vec::<f64>::new());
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
        pace: Pace::Fast,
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
        "Highlight 1 of 2 | answered yes",
        "1 left to answer",
        "Player: m00cat",
        "Demo: a",
        "Kills 2-3 (was 1-4) | Duration 2.0 s",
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
        pace: Pace::Fast,
    };
    assert_eq!(with_clock(&review), expected);
}

#[test]
fn a_long_note_takes_more_lines_in_the_header() {
    let mut h = highlight("a", None);
    h.note = "word ".repeat(30);
    let review = review_of(vec![h], playing());
    let header = header_text(&review, None, 1.0);
    // Title, what is left, demo, range and three note lines; no player in
    // the queue.
    assert_eq!(header.len(), 7);
    assert!(header[4].starts_with("Note: word"));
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
            id: None,
        }
    );
}

#[test]
fn the_header_carries_each_demos_file_as_studio_saw_it() {
    let text = format!(
        "{QUEUE_HEADER}\tgap=8\tcheck=52428800:1766620800123456700:C:/d=1/a b.dem\tcheck=bad:1:C:/b.dem\tfrom=3\nC:/d=1/a b.dem\t1\tp\t5\t1\t1\t-\t"
    );
    let checks = crate::review_queue_file::parse_checks(&text);
    let (queue, options) = parse_queue(&text).unwrap();
    assert_eq!(checks.len(), 1, "{checks:?}");
    let stamp = crate::demo_check::DemoStamp::parse("52428800:1766620800123456700");
    assert!(stamp.is_some());
    assert_eq!(checks.get(&queue[0].demo).copied(), stamp);
    // The other options are read as before.
    assert_eq!((options.gap, options.from), (8.0, Some(3.0)));
    // An older Studio's queue.
    assert!(crate::review_queue_file::parse_checks(&queue_text(&[])).is_empty());
}

/// A demo saved over while the review ran is another recording: the review
/// says so and never tells the engine to open it.
#[test]
fn a_demo_changed_since_studio_checked_it_is_not_loaded() {
    // A file that is there, with a stamp it can't have.
    let demo = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let mut h = highlight(demo, None);
    h.player = "m00cat".to_string();
    // Answered in a fast-forwarded gap, at a speed of the keys' choosing.
    let mut phase = playing();
    if let Phase::Playing { fast, .. } = &mut phase {
        *fast = true;
    }
    let mut review = review_of(vec![h], phase);
    review.loaded = None;
    review.speed = Some(2.0);
    let stamp = crate::demo_check::DemoStamp::parse("1:1").unwrap();
    review.handed.insert(demo.to_string(), stamp);
    go_to(&mut review, 0);
    assert!(!RAN.with(|ran| ran.borrow().iter().any(|l| l.contains("viewdemo"))));
    assert!(!sped(&review), "nothing plays on sped up behind the tab");
    // Why, on one line of the Review tab.
    let line = detail(&review.queue[0], &review.phase);
    assert!(line.contains(crate::demo_check::CHANGED), "{line}");
    assert!(line.chars().count() <= 85, "{line}");
}

/// Waiting for a demo that is gone would take the whole load's time.
#[test]
fn a_demo_that_is_gone_is_not_loaded() {
    let demo = concat!(env!("CARGO_MANIFEST_DIR"), "/no such demo.dem");
    let mut review = review_of(vec![highlight(demo, None)], Phase::Waiting);
    review.loaded = None;
    go_to(&mut review, 0);
    assert!(!RAN.with(|ran| ran.borrow().iter().any(|l| l.contains("viewdemo"))));
    let why = match &review.phase {
        Phase::Failed(why) => why.as_str(),
        other => panic!("{other:?}"),
    };
    assert_eq!(why, crate::demo_check::GONE);
    assert!(demo_changed(&review), "Next leaves the demo");
}

/// Its drive may be back in a moment: loaded and waited for, as any demo.
#[test]
fn a_demo_whose_folder_is_away_is_still_loaded() {
    let demo = std::env::current_exe()
        .unwrap()
        .with_file_name("no such folder")
        .join("x.dem");
    let demo = highlight(&demo.to_string_lossy(), None);
    let mut review = review_of(vec![demo], Phase::Waiting);
    review.loaded = None;
    go_to(&mut review, 0);
    assert!(RAN.with(|ran| ran.borrow().iter().any(|l| l.contains("viewdemo"))));
}

/// None of a changed demo's highlights can play, so one Next or Back leaves
/// it; a highlight that failed on its own is passed alone.
#[test]
fn only_a_changed_demo_is_left_whole() {
    let mut review = review_of(vec![highlight("a", None)], Phase::Waiting);
    assert!(!demo_changed(&review));
    review.phase = Phase::Failed("the demo stopped".into());
    assert!(!demo_changed(&review));
    fail(&mut review, crate::demo_check::CHANGED.into());
    assert!(demo_changed(&review));
}

#[test]
fn next_out_of_a_changed_demo_lands_on_the_next_demo_or_ends_the_review() {
    let changed = |queue: Vec<Highlight>| {
        let mut review = review_of(queue, Phase::Waiting);
        fail(&mut review, crate::demo_check::CHANGED.into());
        Some(review)
    };
    let queue = ["a", "a", "a", "b"].map(|demo| highlight(demo, None));
    let mut guard = changed(queue.to_vec());
    advance(&mut guard);
    assert_eq!(guard.as_ref().expect("the review goes on").at, 3);
    let mut guard = changed(queue[..3].to_vec());
    advance(&mut guard);
    assert!(guard.is_none(), "no later demo: the review is over");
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
            id: None,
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
    // A line may have 7 to 11 fields: the error names the least, not a
    // count a newer line no longer has.
    assert!(
        parse_queue(&queue_text(&["d.dem\t1"]))
            .unwrap_err()
            .ends_with("has 2 fields, fewer than the 7 a highlight needs")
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
fn a_note_box_takes_no_more_than_is_sent() {
    for (res, name) in [
        (include_str!("../ui/Review.res"), "ReviewNote"),
        (include_str!("../ui/ReviewForm.res"), "FormNote"),
    ] {
        let (_, from) = res.split_once(&format!("\"{name}\"")).expect(name);
        let (control, _) = from.split_once('}').expect(name);
        let words: Vec<&str> = control.split_whitespace().collect();
        let max = format!("\"{NOTE_MAX}\"");
        assert!(
            words.contains(&"\"maxchars\"") && words.contains(&max.as_str()),
            "{name}"
        );
    }
}

#[test]
fn a_typed_kill_must_be_one_of_the_kills() {
    assert_eq!(typed_kill(" 2 ", 3), Some(2));
    assert_eq!(typed_kill("0", 3), None);
    assert_eq!(typed_kill("4", 3), None);
    assert_eq!(typed_kill("two", 3), None);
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
        handed: Default::default(),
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
fn the_demo_keys_are_lit_only_in_a_review_of_several_demos() {
    let several = |demos: &[&str]| {
        let review = review_of(
            demos.iter().map(|d| highlight(d, None)).collect(),
            Phase::Waiting,
        );
        let now = review.keys_from;
        panel_view(&review, now, None, 1.0)
            .0
            .expect("a panel")
            .several_demos
    };
    assert!(!several(&["a", "a"]));
    assert!(several(&["a", "b"]));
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
            pace: Pace::Fast,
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
            pace: Pace::Fast,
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

/// A load's age well inside [`crate::review_load::LOAD_TIMEOUT`].
const SOON: Duration = Duration::from_secs(5);

/// A load's age just past [`crate::review_load::LOAD_TIMEOUT`].
const PAST: Duration = Duration::from_secs(181);

thread_local! {
    /// The lines the review ran on this test's thread ([`run`]).
    static RAN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Called by [`run`] in test builds: keeps the line for this thread's test.
pub(super) fn record_run(line: &str) {
    RAN.with(|ran| ran.borrow_mut().push(line.to_string()));
}

fn ran_stop_line() -> bool {
    RAN.with(|ran| ran.borrow().iter().any(|l| l == STOP_LOAD_LINE))
}

/// When a load that has run for `waited` began.
fn began_ago(waited: Duration) -> Instant {
    Instant::now()
        .checked_sub(waited)
        .expect("the clock reaches back that far")
}

/// Loading since `since`, not yet seen loading.
fn loading_since(since: Instant) -> Phase {
    Phase::Loading {
        since,
        frames: SETTLE_FRAMES,
        seen_loading: false,
        said_slow: false,
        pace: Pace::Fast,
    }
}

/// Loading since `since`, and seen loading.
fn seen_loading_since(since: Instant) -> Phase {
    Phase::Loading {
        since,
        frames: SETTLE_FRAMES,
        seen_loading: true,
        said_slow: false,
        pace: Pace::Fast,
    }
}

fn player(active: bool, loading: bool) -> crate::demo_seek::Clock {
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

/// A two-highlight review on its first, loading for `waited`; the record of
/// what the review ran starts empty.
fn loading_review(waited: Duration) -> Option<Review> {
    RAN.with(|ran| ran.borrow_mut().clear());
    Some(review_of(
        vec![highlight("a", None), highlight("b", None)],
        loading_since(began_ago(waited)),
    ))
}

#[test]
fn a_review_whose_demo_still_loads_after_three_minutes_stops_it_and_ends() {
    let _statics = crate::review_ask::tests::statics();
    crate::spectator_follow::hold_for_review(true);
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, Some(player(true, true)), Pace::Fast);
    // Ended, not left on a failed highlight while the load reads on (#1994).
    assert!(guard.is_none());
    assert!(ran_stop_line(), "the load is stopped");
    assert!(!crate::spectator_follow::review_holds());
    assert_eq!(
        crate::review_ask::status(),
        crate::review_ask::Status::ReviewEnded(LOAD_TIMEOUT_TAB)
    );
    crate::review_ask::review_started();
}

#[test]
fn a_review_whose_demo_never_started_loading_fails_only_that_highlight() {
    // The player read, and not loading: `viewdemo` didn't open the file.
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, Some(player(false, false)), Pace::Fast);
    let review = guard.expect("the review goes on");
    assert_eq!(
        review.phase,
        Phase::Failed(crate::review_load::NEVER_STARTED.into())
    );
    assert!(!ran_stop_line(), "no load to stop");
    // No player read at all: the file isn't blamed.
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, None, Pace::Fast);
    let review = guard.expect("the review goes on");
    assert_eq!(
        review.phase,
        Phase::Failed(crate::review_load::PLAYER_UNREAD.into())
    );
    assert!(!ran_stop_line(), "no load to stop");
}

#[test]
fn a_load_that_ended_on_the_timeout_frame_is_not_stopped() {
    for clock in [player(true, false), player(false, false)] {
        let mut guard = loading_review(PAST);
        if let Some(Review {
            phase: Phase::Loading { seen_loading, .. },
            ..
        }) = guard.as_mut()
        {
            *seen_loading = true;
        }
        step_loading(&mut guard, Some(clock), Pace::Fast);
        // Read: it plays (no seek in a host build, so it fails there);
        // stopped: its highlight fails. Either way the review goes on.
        let review = guard.expect("the review goes on");
        assert!(!matches!(review.phase, Phase::Loading { .. }));
        assert!(!ran_stop_line());
    }
}

#[test]
fn a_review_whose_demo_still_loads_after_three_minutes_waits_while_fast_load_is_off() {
    // At the engine's own pace the load is never stopped, only warned about (#1994).
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, Some(player(true, true)), Pace::SettingOff);
    let review = guard.expect("the review still runs");
    assert!(matches!(
        review.phase,
        Phase::Loading {
            pace: Pace::SettingOff,
            said_slow: true,
            ..
        }
    ));
    assert!(!ran_stop_line(), "the load is not stopped");
    // A demo never seen loading still fails its highlight: no load to wait for.
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, Some(player(false, false)), Pace::SettingOff);
    let review = guard.expect("the review goes on");
    assert_eq!(
        review.phase,
        Phase::Failed(crate::review_load::NEVER_STARTED.into())
    );
}

#[test]
fn a_load_past_three_minutes_is_not_stopped_when_fast_load_is_turned_on() {
    // The slow line's own advice, followed after three minutes: the time
    // spent at the engine's pace does not count against the fast load.
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, Some(player(true, true)), Pace::SettingOff);
    step_loading(&mut guard, Some(player(true, true)), Pace::Fast);
    let review = guard.expect("the review still runs");
    assert!(matches!(
        review.phase,
        Phase::Loading {
            pace: Pace::Fast,
            said_slow: true,
            ..
        }
    ));
    assert!(!ran_stop_line(), "the load is not stopped");
}

#[test]
fn a_load_past_three_minutes_waits_on_a_build_without_fast_loading() {
    let mut guard = loading_review(PAST);
    step_loading(&mut guard, Some(player(true, true)), Pace::NotPatched);
    assert!(guard.is_some(), "the review still runs");
    assert!(!ran_stop_line(), "the load is not stopped");
}

#[test]
fn a_slow_load_names_fast_load_on_the_box_and_the_tab_while_it_is_off() {
    let mut phase = seen_loading_since(began_ago(SLOW_LOAD + Duration::from_secs(1)));
    if let Phase::Loading { pace, .. } = &mut phase {
        *pace = Pace::SettingOff;
    }
    let mut h = highlight("a", None);
    h.player = "m00cat".to_string();
    h.kills = vec![1.0, 2.0, 3.0, 4.0, 5.0];
    let review = review_of(vec![h], phase);
    let (panel, _) = panel_view(&review, Instant::now(), None, 1.0);
    let status = panel.expect("a panel").status;
    assert!(status.contains("ds_demo_fast_load is 0"), "{status}");
    let line = detail(&review.queue[0], &review.phase);
    assert!(line.contains("ds_demo_fast_load is 0"), "{line}");
    assert!(line.chars().count() <= 85, "{line}");
}

#[test]
fn a_review_whose_demo_is_loading_inside_three_minutes_waits() {
    let mut guard = loading_review(SOON);
    step_loading(&mut guard, Some(player(true, true)), Pace::Fast);
    let review = guard.expect("the review still runs");
    assert!(matches!(review.phase, Phase::Loading { .. }));
}

#[test]
fn a_slow_load_says_so_on_the_box_and_the_tab_after_a_minute() {
    let review = review_of(
        vec![highlight("a", None)],
        seen_loading_since(began_ago(SLOW_LOAD + Duration::from_secs(1))),
    );
    let (panel, _) = panel_view(&review, Instant::now(), None, 1.0);
    let status = crate::review_load::SLOW_LOAD_STATUS;
    assert_eq!(panel.expect("a panel").status, status);
    assert!(status.chars().count() <= 60);
    assert!(detail(&review.queue[0], &review.phase).contains("on a cloud drive?"));
    // Under a minute it is an ordinary load.
    let review = review_of(vec![highlight("a", None)], loading_since(began_ago(SOON)));
    let (panel, _) = panel_view(&review, Instant::now(), None, 1.0);
    assert_eq!(panel.expect("a panel").status, "Loading the demo...");
    assert!(detail(&review.queue[0], &review.phase).ends_with("loading the demo..."));
}

#[test]
fn the_tabs_slow_load_line_fits_for_a_named_highlight() {
    let mut h = highlight("a", None);
    h.player = "m00cat".to_string();
    h.kills = vec![1.0, 2.0, 3.0, 4.0, 5.0];
    let line = detail(&h, &seen_loading_since(began_ago(SLOW_LOAD + SOON)));
    assert!(line.chars().count() <= 85, "{line}");
    assert!(line.ends_with("A local copy loads fast."));
}

#[test]
fn a_demo_never_seen_loading_is_not_called_slow() {
    // A missing file: the player never loads, so no cloud-drive line.
    let review = review_of(
        vec![highlight("a", None)],
        loading_since(began_ago(SLOW_LOAD + SOON)),
    );
    let (panel, _) = panel_view(&review, Instant::now(), None, 1.0);
    assert_eq!(panel.expect("a panel").status, "Loading the demo...");
    assert!(detail(&review.queue[0], &review.phase).ends_with("loading the demo..."));
    let mut guard = Some(review);
    step_loading(&mut guard, None, Pace::Fast);
    let review = guard.expect("the review waits on");
    assert!(matches!(
        review.phase,
        Phase::Loading {
            said_slow: false,
            ..
        }
    ));
}

#[test]
fn a_slow_load_is_said_to_the_console_once_past_a_minute() {
    let review = review_of(vec![highlight("a", None)], loading_since(Instant::now()));
    assert!(!say_slow_load(&review, SOON, Pace::Fast));
    assert!(say_slow_load(&review, SLOW_LOAD, Pace::Fast));
}

#[test]
fn the_tab_line_after_a_slow_load_fits_the_tab() {
    assert!(LOAD_TIMEOUT_TAB.chars().count() <= 85, "{LOAD_TIMEOUT_TAB}");
    assert!(LOAD_TIMEOUT_TAB.contains("local disk"));
    assert_eq!(STOP_LOAD_LINE, "disconnect\n");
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

#[test]
fn a_note_nobody_typed_in_stays_whole_as_the_boxes_are_read() {
    let mut h = highlight("a.dem", None);
    h.note = "é".repeat(NOTE_MAX);
    put_inputs(&mut h, ("1".into(), "1".into(), None));
    assert_eq!(h.note, "é".repeat(NOTE_MAX));
    put_inputs(&mut h, ("1".into(), "1".into(), Some("new".into())));
    assert_eq!(h.note, "new");
}

#[test]
fn a_review_says_which_one_it_is() {
    use crate::review_queue_file::with_id;
    let text = format!("{QUEUE_HEADER}\tgap=8\tid=1798790000123\nd.dem\t1\tp\t5\t1\t1\t-\t");
    let id = parse_queue(&text).unwrap().1.id;
    assert_eq!(id, Some(1_798_790_000_123));
    assert_eq!(
        with_id("REVIEW_END\tdone", id),
        "REVIEW_END\tdone\tid=1798790000123"
    );
    assert_eq!(with_id("REVIEW_END\tdone", None), "REVIEW_END\tdone");
}
