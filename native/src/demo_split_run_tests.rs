use super::*;
use crate::demo_split::{demo_segments, header_protocol, quick_demo_segments, quick_maps};
use crate::test_support::{
    Scratch, asks_for_repair, ci_fixture, ci_fixture_with_an_empty_directory, demo_in_own_folder,
    two_map_demo,
};

/// Damage inside one network frame's messages, its header intact: the
/// repair finds no hole in it, so Studio offers no Repair and leaves
/// Split on. The split's strict parse still stops at the damage; what it
/// says must not send the user to Repair.
#[test]
fn a_demo_damaged_inside_a_frame_split_does_not_point_at_the_repair() {
    let dir = Scratch::new("split_frame_damaged");
    let demo = dir.join("damaged.dem");
    let mut bytes = ci_fixture();
    let parsed = dem::open_demo_from_bytes(&bytes).unwrap();
    let spans: Vec<_> = parsed
        .directory
        .entries
        .iter()
        .flat_map(|e| &e.frames)
        .filter_map(|f| match &f.frame_data {
            dem::types::FrameData::NetworkMessage(n) => n.1.source_span.clone(),
            _ => None,
        })
        .filter(|span| span.len() > 64)
        .collect();
    bytes[spans[spans.len() / 2].clone()].fill(0xEE);
    std::fs::write(&demo, &bytes).unwrap();
    assert_eq!(analysis::repair::find_first_hole(&bytes), None);
    let err = split_file_with_progress(&demo, Keep::AtLeast(60.0), &[], &mut |_| {})
        .expect_err("the strict parse stops at the damage");
    assert!(err.starts_with("could not read the demo"), "{err}");
    assert!(!err.contains("Repair"), "{err}");
    // The parser's reason, not its dump of every byte after the damage.
    assert!(err.chars().count() < 300, "{err}");
}

#[test]
fn a_split_keeps_the_maps_of_a_minute_or_more() {
    let seg = |i: usize, start: f32, end: f32| MapSegment {
        index: i,
        map: "dod_lennon2".into(),
        map_checksum: 0,
        start_seconds: start,
        end_seconds: end,
        frames: 0,
    };
    // wsod25_grp3_h1_dyelife: 21:28 of lennon2, then 14 s of the next half.
    assert_eq!(
        keep_at_least(&[seg(0, -2.0, 1288.0), seg(1, 1288.0, 1302.0)], 60.0),
        [0]
    );
    assert_eq!(
        keep_at_least(
            &[
                seg(0, 0.0, 1200.0),
                seg(1, 1200.0, 2400.0),
                seg(2, 2400.0, 2410.0)
            ],
            60.0
        ),
        [0, 1]
    );
    // All short: keep them all rather than write nothing.
    assert_eq!(
        keep_at_least(&[seg(0, 0.0, 20.0), seg(1, 20.0, 30.0)], 60.0),
        [0, 1]
    );
}

#[test]
fn a_cancelled_split_writes_nothing_and_says_so() {
    let (dir, demo) = scratch_with_fixture("cancel");
    let done =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| true).unwrap();
    assert!(done.cancelled);
    assert!(done.written.is_empty());
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(left.len(), 1, "only the original");
}

/// A scratch folder with `ci_fixture.dem` in it as `m.dem`.
fn scratch_with_fixture(name: &str) -> (Scratch, std::path::PathBuf) {
    let dir = Scratch::new(format!("split_{name}"));
    let demo = dir.join("m.dem");
    std::fs::write(&demo, ci_fixture()).unwrap();
    (dir, demo)
}

#[test]
fn each_map_gets_its_own_outcome_and_one_failing_does_not_stop_another() {
    let (_dir, demo) = scratch_with_fixture("report");
    let mut events = Vec::new();
    // Map 6 doesn't exist: it fails, map 1 is still written.
    let report = split_file_report(
        &demo,
        Keep::These(&[0, 5, 0]),
        &[],
        &mut |p| events.push(p),
        &|| false,
    )
    .unwrap();
    assert!(!report.cancelled);
    assert_eq!(report.written.len(), 1, "map 1, once though asked twice");
    assert_eq!(report.written[0].index, 0);
    assert!(std::path::Path::new(&report.written[0].path).is_file());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].index, 5);
    assert!(report.failed[0].error.contains("no map 6"));
    // Callers that treat a failed map as the split failing are told the
    // file map 1 still wrote.
    let error = report.clone().unless_failed().unwrap_err();
    assert!(error.contains("no map 6"), "{error}");
    assert!(error.contains("(still written: m_split1_"), "{error}");

    let stages = |index: usize| -> Vec<&str> {
        let mut s: Vec<&str> = events
            .iter()
            .filter(|p| p.index == Some(index))
            .map(|p| p.stage)
            .collect();
        s.dedup();
        s
    };
    assert_eq!(stages(0), ["waiting", "writing", "checking", "finished"]);
    assert_eq!(stages(5), ["waiting", "failed"]);
    let finished = events.iter().find(|p| p.stage == "finished").unwrap();
    assert_eq!(
        finished.file.as_ref().map(|w| &w.path),
        Some(&report.written[0].path)
    );
    let failed = events.iter().find(|p| p.stage == "failed").unwrap();
    assert!(failed.error.as_deref().unwrap().contains("no map 6"));
    // Reading comes first, and the whole split ends at 100%.
    assert_eq!(events[0].stage, "reading");
    let last = events.last().unwrap();
    assert_eq!((last.done, last.parts), (2, 2));
    assert!((last.fraction - 1.0).abs() < 1e-6);
}

/// The first multi-map demo in `DOD_SPLIT_DEMOS` (or the PRE install's
/// `dod`), copied to a scratch folder: every map is written, side by side.
#[test]
#[ignore = "needs real multi-map demos (DOD_SPLIT_DEMOS or the PRE install)"]
fn every_map_of_a_real_multi_map_demo_is_written() {
    let folder = std::env::var_os("DOD_SPLIT_DEMOS").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(
            r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
        )
    });
    let source = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dem"))
        .find(|p| {
            let bytes = std::fs::read(p).unwrap();
            quick_maps(&bytes, header_protocol(&bytes).unwrap_or(48)).len() >= 2
                && dem::open_demo_from_bytes(&bytes).is_ok()
        })
        .unwrap_or_else(|| panic!("no multi-map demo in {}", folder.display()));
    let dir = Scratch::new("split_real");
    let demo = dir.join("m.dem");
    std::fs::copy(&source, &demo).unwrap();
    let maps = quick_demo_segments(&demo).unwrap();
    let all: Vec<usize> = maps.iter().map(|s| s.index).collect();
    let started = std::time::Instant::now();
    let report = split_file_report(&demo, Keep::These(&all), &[], &mut |_| {}, &|| false).unwrap();
    eprintln!(
        "{}: {} maps in {:.1} s",
        source.display(),
        all.len(),
        started.elapsed().as_secs_f32()
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(
        report.written.iter().map(|w| w.index).collect::<Vec<_>>(),
        all
    );
}

#[test]
fn a_cancelled_split_says_so_for_every_map() {
    let (_dir, demo) = scratch_with_fixture("cancel_each");
    let mut events = Vec::new();
    let report = split_file_report(
        &demo,
        Keep::These(&[0]),
        &[],
        &mut |p| events.push(p),
        &|| true,
    )
    .unwrap();
    assert!(report.cancelled && report.written.is_empty() && report.failed.is_empty());
    assert_eq!(events.last().map(|p| p.stage), Some("cancelled"));
}

#[test]
fn a_cancelled_maps_check_reports_no_more_progress() {
    let (_dir, demo) = scratch_with_fixture("cancel_check");
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut checks = 0;
    let report = split_file_report(
        &demo,
        Keep::These(&[0]),
        &[],
        &mut |p| {
            if p.stage == "checking" {
                checks += 1;
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        },
        &|| stop.load(std::sync::atomic::Ordering::SeqCst),
    )
    .unwrap();
    assert!(report.cancelled && report.written.is_empty());
    assert_eq!(checks, 1, "the bar moved on after Cancel");
}

#[test]
fn checks_run_side_by_side_up_to_the_limit_and_keep_their_order() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let now = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    let pulled = AtomicUsize::new(0);
    let jobs = (0..10).inspect(|_| {
        // A job is pulled only once one of the 3 is free.
        assert!(now.load(Ordering::SeqCst) < 3);
        pulled.fetch_add(1, Ordering::SeqCst);
    });
    let work = |j: usize| {
        let n = now.fetch_add(1, Ordering::SeqCst) + 1;
        most.fetch_max(n, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(30));
        now.fetch_sub(1, Ordering::SeqCst);
        j * 2
    };
    let limits = Limits { jobs: 3, bytes: 0 };
    let out = run_bounded(limits, jobs, &|_| 0, &work);
    assert_eq!(out, (0..10).map(|j| j * 2).collect::<Vec<_>>());
    assert_eq!(pulled.load(Ordering::SeqCst), 10);
    let most = most.load(Ordering::SeqCst);
    assert!(most > 1, "ran side by side");
    assert!(most <= 3, "never more than the limit: {most}");
}

/// A long check holds up only its own place: once a short one beside it ends,
/// the next starts. Job 0 here ends only when job 3 has started, which a wait
/// for the oldest check never gets to.
#[test]
fn a_check_starts_as_soon_as_any_other_ends() {
    let (last_started, last_starts) = std::sync::mpsc::channel();
    let last_starts = std::sync::Mutex::new(last_starts);
    let work = |j: usize| match j {
        0 => last_starts
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(20))
            .is_ok(),
        3 => last_started.send(()).is_ok(),
        _ => true,
    };
    let limits = Limits { jobs: 2, bytes: 0 };
    let out = run_bounded(limits, 0..4, &|_| 0, &work);
    assert_eq!(out, [true; 4], "job 3 started while job 0 still ran");
}

/// Two big maps are not checked side by side, and one over the limit by
/// itself still runs.
#[test]
fn checks_side_by_side_stay_within_the_bytes_limit() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let now = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    let work = |bytes: usize| {
        let sum = now.fetch_add(bytes, Ordering::SeqCst) + bytes;
        most.fetch_max(sum, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(30));
        now.fetch_sub(bytes, Ordering::SeqCst);
        bytes
    };
    let limits = Limits {
        jobs: 4,
        bytes: 100,
    };
    let run = |jobs: &[usize]| {
        most.store(0, Ordering::SeqCst);
        let out = run_bounded(limits, jobs.iter().copied(), &|j| *j, &work);
        assert_eq!(out, jobs);
        most.load(Ordering::SeqCst)
    };
    assert_eq!(run(&[60, 60, 60]), 60);
    assert!(run(&[60, 40, 60, 40]) <= 100);
    assert_eq!(run(&[300, 10]), 300);
}

#[test]
#[should_panic(expected = "the check broke")]
fn a_check_that_panics_ends_the_split_rather_than_hang_it() {
    let limits = Limits { jobs: 2, bytes: 0 };
    run_bounded(limits, 0..3, &|_| 0, &|j| {
        assert_ne!(j, 1, "the check broke")
    });
}

/// Split now on such a demo fails with the reason and writes nothing, so the
/// queue keeps the demo rather than counting an empty split as done.
#[test]
fn splitting_a_demo_whose_directory_lists_nothing_fails_and_writes_nothing() {
    let dir = Scratch::new("split_empty_directory_split");
    let demo = dir.path().join("empty.dem");
    let bytes = ci_fixture_with_an_empty_directory();
    std::fs::write(&demo, &bytes).unwrap();
    let err = split_file_with_progress(&demo, Keep::AtLeast(60.0), &[], &mut |_| {})
        .expect_err("nothing to split");
    assert_eq!(err, asks_for_repair(&bytes));
    let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "only the demo itself");
}

#[test]
fn two_maps_of_one_demo_are_both_written_and_each_reads_back_alone() {
    let dir = Scratch::new("split_two_maps");
    let demo = dir.join("m.dem");
    std::fs::write(&demo, two_map_demo(f32::MAX, false)).unwrap();
    let maps = quick_demo_segments(&demo).unwrap();
    assert_eq!(maps.len(), 2);
    let mut events = Vec::new();
    let report = split_file_report(
        &demo,
        Keep::These(&[0, 1]),
        &[],
        &mut |p| events.push(p),
        &|| false,
    )
    .unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(
        report.written.iter().map(|w| w.index).collect::<Vec<_>>(),
        [0, 1]
    );
    for w in &report.written {
        let back = quick_demo_segments(std::path::Path::new(&w.path)).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].map, maps[w.index].map);
    }
    // Whichever map ends last, the whole split's share only grows and ends full.
    assert!(events.windows(2).all(|e| e[0].fraction <= e[1].fraction));
    let last = events.last().unwrap();
    assert_eq!((last.done, last.parts), (2, 2));
    assert!((last.fraction - 1.0).abs() < 1e-6);
}

#[test]
fn a_cancel_while_the_second_map_is_checked_leaves_only_what_the_report_lists() {
    let dir = Scratch::new("split_two_maps_cancel");
    let demo = dir.join("m.dem");
    std::fs::write(&demo, two_map_demo(f32::MAX, false)).unwrap();
    // Cancel comes while map 2 is checked: map 1 may have been saved by then
    // or not, so the disk is held to what the report says.
    let stop = std::sync::atomic::AtomicBool::new(false);
    let report = split_file_report(
        &demo,
        Keep::These(&[0, 1]),
        &[],
        &mut |p| {
            if p.stage == "checking" && p.index == Some(1) {
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        },
        &|| stop.load(std::sync::atomic::Ordering::SeqCst),
    )
    .unwrap();
    assert!(report.cancelled, "map 2 was still being checked");
    assert!(report.failed.is_empty());
    assert!(report.written.iter().all(|w| w.index == 0));
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(
        files,
        1 + report.written.len(),
        "the demo and what it saved"
    );
}

#[test]
fn a_two_map_demo_splits_into_both_maps() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_both", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    assert_eq!(segs.len(), 2, "{segs:?}");
    assert!(segs.iter().all(|s| s.seconds() >= 60.0), "{segs:?}");
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1]);
    assert!(done.left_out.is_empty(), "{:?}", done.left_out);
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 3, "the demo and a piece for each map");
}

/// A map a split leaves out as too short is named in what it returns, with
/// its length, so the message that ends the split can say so (#2368).
#[test]
fn a_split_names_the_map_it_left_out_as_too_short() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_short", &two_map_demo(10.0, false));
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    assert!(!done.cancelled);
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0]);
    let [left] = &done.left_out[..] else {
        panic!("{:?}", done.left_out);
    };
    assert_eq!(left.index, 1);
    assert_eq!(left.map, done.written[0].map, "the fixture's map again");
    assert!((9.0..=10.0).contains(&left.seconds), "{left:?}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the demo and its first map's piece");
}

/// A cut-off demo of two maps, closed on a frame stamped 0 s as a repair
/// made it: its second map, minutes long, read as 0 s and only the first
/// was written. Both are (#2368).
#[test]
fn a_cut_off_two_map_demo_closed_at_0_s_splits_into_both_maps() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_cut", &two_map_demo(f32::MAX, true));
    let segs = demo_segments(&demo).unwrap();
    assert_eq!(segs.len(), 2, "{segs:?}");
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1], "{done:?}");
    assert!(done.left_out.is_empty(), "{:?}", done.left_out);
    // The piece closes on its own last frame, so it reads its real length.
    assert!(done.written[1].seconds > 60.0, "{:?}", done.written[1]);
    let pieces = std::fs::read_dir(dir.path()).unwrap().count() - 1;
    assert_eq!(pieces, 2);
}

/// A cut-off demo whose last map is only its signon, cut before its first
/// full snapshot (the recording stopped as the next map loaded), closed on
/// a frame stamped 0 s as a repair made it before #2368. That map has
/// nothing to cut out: it is left out and named, and the split goes on.
#[test]
fn a_cut_off_demo_whose_last_map_is_only_a_signon_still_splits() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_signon", &two_map_demo(-1.0, true));
    let segs = demo_segments(&demo).unwrap();
    assert_eq!(segs.len(), 2, "{segs:?}");
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0], "{done:?}");
    let left: Vec<usize> = done.left_out.iter().map(|l| l.index).collect();
    assert_eq!(left, [1], "{done:?}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the demo and its first map's piece");
}

/// A cut-off demo closed at 0 s whose last map is a real stub of a few
/// seconds: it is left out as too short, named with its real length, not
/// written as a piece of its own (#2368).
#[test]
fn a_cut_off_demo_leaves_out_a_short_last_map_with_its_real_length() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_cut_short", &two_map_demo(10.0, true));
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0], "{done:?}");
    let [left] = &done.left_out[..] else {
        panic!("{:?}", done.left_out);
    };
    assert_eq!(left.index, 1);
    assert!((9.0..=10.0).contains(&left.seconds), "{left:?}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the demo and its first map's piece");
}

/// Each piece is written under a temporary name and renamed into place, so
/// a split that fails after writing one leaves the pieces it wrote, each
/// whole, and no temporary file (#2368).
#[test]
fn a_split_that_fails_after_a_map_leaves_no_part_file() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_fails", &two_map_demo(f32::MAX, false));
    let err = split_file_cancellable(&demo, Keep::These(&[0, 99]), &[], &mut |_| {}, &|| false)
        .unwrap_err();
    assert!(!err.is_empty());
    let files: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        files.len(),
        2,
        "the demo and its first map's piece: {files:?}"
    );
    assert!(!files.iter().any(|f| f.ends_with(".part")), "{files:?}");
}
