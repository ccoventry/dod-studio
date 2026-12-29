use super::*;
use crate::test_support::Scratch;
use native::utils::demo_hasher::DemoEnd;

/// A queued demo as the page sends it, scanned by this version.
fn queued_row(demo: KnownDemo) -> QueuedDemo {
    QueuedDemo {
        demo,
        modified_unix_secs: None,
        outdated: false,
    }
}

#[test]
fn a_skipped_demo_gets_a_plain_reason_from_its_contents() {
    let dir = Scratch::new("plain_scan_failure");
    let short = dir.path().join("short.dem");
    let text = dir.path().join("text.dem");
    let corrupt = dir.path().join("corrupt.dem");
    std::fs::write(&short, b"hello").unwrap();
    std::fs::write(&text, vec![b'x'; 2048]).unwrap();
    let mut demo = b"HLDEMO\0\0".to_vec();
    demo.resize(2048, 0xAB);
    std::fs::write(&corrupt, demo).unwrap();

    let r = "Failed to read demo header: failed to fill whole buffer";
    assert_eq!(
        plain_scan_failure(&short, r),
        crate::messages::SCAN_FAIL_TOO_SHORT
    );
    assert_eq!(
        plain_scan_failure(&text, "Failed to parse demo: x"),
        crate::messages::SCAN_FAIL_NOT_A_DEMO
    );
    assert_eq!(
        plain_scan_failure(&corrupt, "Failed to parse demo: x"),
        crate::messages::SCAN_FAIL_CORRUPT
    );
    let io = "Failed to read file: Access is denied. (os error 5)";
    assert_eq!(plain_scan_failure(&corrupt, io), io);
}

#[test]
fn skipped_demos_are_reported_in_file_order_with_their_reason() {
    let rows = skipped_demo_rows(vec![
        (5, "b.dem".into(), "Failed to parse demo: eof".into()),
        (2, "a.dem".into(), "Failed to read file: denied".into()),
    ]);
    assert_eq!(rows[0]["name"], "a.dem");
    assert_eq!(rows[0]["reason"], "Failed to read file: denied");
    assert_eq!(rows[1]["name"], "b.dem");
}

#[test]
fn the_scan_uses_the_worker_setting_within_its_range() {
    assert_eq!(scan_worker_count(5, 100), 5);
    assert_eq!(scan_worker_count(0, 100), 1);
    assert_eq!(scan_worker_count(20, 100), SCAN_WORKERS_MAX);
    // Never more threads than demos.
    assert_eq!(scan_worker_count(8, 3), 3);
    assert_eq!(scan_worker_count(4, 0), 1);
}

#[test]
fn the_scan_status_line_names_a_demo_only_while_one_is_being_parsed() {
    assert_eq!(
        scan_status_line(0, 1, 0, Some("a.dem")),
        "Reading demos: 0 of 1, a.dem"
    );
    assert_eq!(scan_status_line(1, 1, 0, None), "Reading demos: 1 of 1");
    assert_eq!(
        scan_status_line(3, 10, 2, Some("a.dem")),
        "Reading demos: 3 of 10 (2 from the analyzer cache), a.dem"
    );
}

#[test]
fn scan_progress_is_throttled_to_one_line_per_33_ms() {
    let last = std::sync::atomic::AtomicU32::new(u32::MAX);
    assert!(
        progress_emit_due(&last, 0),
        "the first line always goes out"
    );
    assert!(!progress_emit_due(&last, 20));
    assert!(progress_emit_due(&last, 33));
    assert!(!progress_emit_due(&last, 40));
}

#[test]
fn the_listing_line_counts_folders_and_demos() {
    assert_eq!(
        listing_status_line(12, 3),
        "Looking for demos: 12 folders read, 3 demos found"
    );
}

/// A drive-like tree: two demos to find, and deleted ones in the
/// Recycle Bin and System Volume Information.
fn drive_like(scratch: &Scratch) -> PathBuf {
    let root = scratch.path().to_path_buf();
    for dir in [
        "games/dod",
        "$RECYCLE.BIN/S-1-5-21",
        "System Volume Information",
    ] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    for f in [
        "b.dem",
        "games/dod/a.dem",
        "$RECYCLE.BIN/S-1-5-21/$R1A2B3C.dem",
        "System Volume Information/c.dem",
    ] {
        std::fs::write(root.join(f), b"").unwrap();
    }
    root
}

#[test]
fn listing_finds_demos_in_name_order_and_skips_system_folders() {
    let scratch = Scratch::new("list_scan_demos");
    let root = drive_like(&scratch);
    let mut list = Vec::new();
    let mut last = (0, 0);
    let listing = list_scan_demos(
        std::slice::from_ref(&root),
        true,
        &mut list,
        &|| false,
        &mut |folders, demos| last = (folders, demos),
    );
    assert!(listing.listed);
    assert!(!listing.cap.hit());
    assert_eq!(list, [root.join("games/dod/a.dem"), root.join("b.dem")]);
    // The root, games and games/dod; the two system folders not counted.
    assert_eq!(last, (3, 2));
}

#[test]
fn cancel_stops_the_listing_and_says_so() {
    let scratch = Scratch::new("list_scan_cancel");
    let root = drive_like(&scratch);
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let cancelled = || cancel.load(std::sync::atomic::Ordering::SeqCst);
    let mut list = Vec::new();
    let mut calls = 0;
    let listing = list_scan_demos(
        std::slice::from_ref(&root),
        true,
        &mut list,
        &cancelled,
        &mut |_, _| {
            calls += 1;
            // The first call is the start line; cancel on the next.
            if calls == 2 {
                cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        },
    );
    assert!(!listing.listed);
    assert!(!listing.cap.hit(), "a cancel is not a cap");
    assert_eq!(calls, 2, "nothing more is read once cancelled");

    // Cancelled before it starts: nothing is listed.
    let mut list = Vec::new();
    assert!(
        !list_scan_demos(
            std::slice::from_ref(&root),
            true,
            &mut list,
            &cancelled,
            &mut |_, _| {}
        )
        .listed
    );
    assert!(list.is_empty());
}

/// Lists `dirs` with nothing cancelled; the demos relative to `root`.
fn list_rel(root: &Path, dirs: &[PathBuf], subfolders: bool) -> (Vec<String>, Listing) {
    let mut list = Vec::new();
    let listing = list_scan_demos(dirs, subfolders, &mut list, &|| false, &mut |_, _| {});
    let mut rel: Vec<String> = list
        .iter()
        .map(|p| {
            p.strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
        })
        .collect();
    rel.sort();
    (rel, listing)
}

#[test]
fn test_made_demos_are_left_out_and_counted_and_a_players_split_stays() {
    let scratch = Scratch::new("list_test_demos");
    let root = drive_like(&scratch);
    std::fs::create_dir_all(root.join("games/dod/dstest")).unwrap();
    for f in [
        "dstest_a.dem",
        "games/dod/dstest/c.dem",
        "games/dod/a_split1_anzio.dem",
        "games/dod/recovered_m1_h2_v1.dem",
        "games/dod/a (1).dem",
    ] {
        std::fs::write(root.join(f), b"").unwrap();
    }
    let (found, listing) = list_rel(&root, std::slice::from_ref(&root), true);
    assert_eq!(
        found,
        [
            "b.dem",
            "games/dod/a (1).dem",
            "games/dod/a.dem",
            "games/dod/a_split1_anzio.dem",
            "games/dod/recovered_m1_h2_v1.dem",
        ]
    );
    assert_eq!(listing.test_demos, 2);

    // The test folder picked itself: its demos are listed.
    let picked = root.join("games/dod/dstest");
    let (found, listing) = list_rel(&root, std::slice::from_ref(&picked), true);
    assert_eq!(found, ["games/dod/dstest/c.dem"]);
    assert_eq!(listing.test_demos, 0);
}

#[test]
fn a_test_made_demo_picked_by_hand_is_not_left_out() {
    // Picked files are in the list before the folders are walked.
    let scratch = Scratch::new("list_picked_test_demo");
    let root = drive_like(&scratch);
    let picked = root.join("dstest_a.dem");
    std::fs::write(&picked, b"").unwrap();
    let mut list = vec![picked.clone()];
    let listing = list_scan_demos(&[], true, &mut list, &|| false, &mut |_, _| {});
    assert_eq!(list, std::slice::from_ref(&picked));
    assert_eq!(listing.test_demos, 0);

    // Dropped together with its folder: added, so not counted as left out.
    let folder = std::slice::from_ref(&root);
    let listing = list_scan_demos(folder, true, &mut list, &|| false, &mut |_, _| {});
    assert!(list.contains(&picked));
    assert_eq!(listing.test_demos, 0);
}

#[test]
fn without_subfolders_only_the_folders_own_demos_are_listed() {
    let scratch = Scratch::new("list_no_subfolders");
    let root = drive_like(&scratch);
    std::fs::write(root.join("UPPER.DEM"), b"").unwrap();
    let (demos, listing) = list_rel(&root, std::slice::from_ref(&root), false);
    assert_eq!(demos, ["UPPER.DEM", "b.dem"]);
    assert!(listing.listed);
    assert!(!listing.cap.hit(), "no subfolders is a choice, not a cap");
}

#[test]
fn an_upper_case_dem_is_listed() {
    let scratch = Scratch::new("list_upper_dem");
    let root = scratch.path().to_path_buf();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/MATCH.DEM"), b"").unwrap();
    std::fs::write(root.join("Final.Dem"), b"").unwrap();
    let (demos, _) = list_rel(&root, std::slice::from_ref(&root), true);
    assert_eq!(demos, ["Final.Dem", "sub/MATCH.DEM"]);
}

#[test]
fn the_depth_cap_stops_the_walk_and_says_so() {
    let scratch = Scratch::new("list_depth_cap");
    let root = scratch.path().to_path_buf();
    // d1/.../d6 is SCAN_MAX_DEPTH (6) levels down: its demo is not read.
    let mut deep = root.clone();
    for level in 1..=SCAN_MAX_DEPTH {
        deep = deep.join(format!("d{level}"));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join(format!("at{level}.dem")), b"").unwrap();
    }
    let (demos, listing) = list_rel(&root, std::slice::from_ref(&root), true);
    assert_eq!(demos.len(), SCAN_MAX_DEPTH - 1, "{demos:?}");
    assert!(demos.iter().all(|d| !d.ends_with("at6.dem")));
    assert!(listing.listed);
    assert!(listing.cap.depth);
    assert!(!listing.cap.entries);
    assert_eq!(listing.cap.max_depth, 6);
    assert_eq!(
        crate::messages::scan::stopped_short(&listing.cap),
        "Scan: some demos may be missing: folders more than 6 levels down were not read. Pick a folder further down to scan the rest."
    );
}

#[test]
fn a_folder_picked_twice_or_inside_another_is_listed_once() {
    let scratch = Scratch::new("list_twice");
    let root = drive_like(&scratch);
    let dod = root.join("games/dod");
    let upper = PathBuf::from(root.to_string_lossy().to_uppercase());
    let (demos, _) = list_rel(&root, &[root.clone(), dod, upper], true);
    assert_eq!(demos, ["b.dem", "games/dod/a.dem"]);
}

#[test]
fn visited_folders_key_each_folder_by_where_it_really_is() {
    // `L:/link` is a junction to `D:/demos`: both roots key the same,
    // so the second is not walked, and a folder below either is one.
    let (mut visited, walk) = VisitedFolders::with_keys(vec![
        (PathBuf::from("D:/demos"), "d:/demos".into()),
        (PathBuf::from("L:/link"), "d:/demos".into()),
        (PathBuf::from("D:/demos/sub"), "d:/demos/sub".into()),
    ]);
    assert_eq!(
        walk,
        [PathBuf::from("D:/demos"), PathBuf::from("D:/demos/sub")]
    );
    // Another root, met inside the first: walked as a root of its own.
    assert!(!visited.first_visit(Path::new("D:/demos/sub")));
    assert!(visited.first_visit(Path::new("D:/demos/sub/2024")));
    assert!(!visited.first_visit(Path::new("D:/Demos/SUB/2024")));
    assert!(visited.first_visit(Path::new("D:/demos/other")));
    assert!(!visited.first_visit(Path::new("D:/demos/other/")));
}

/// A junction loop (`sub/loop` → the root) and the same folder picked
/// through a junction: every demo once, and the walk ends.
#[cfg(windows)]
#[test]
fn a_junction_loop_or_a_junction_root_lists_every_demo_once() {
    let scratch = Scratch::new("list_junction");
    let root = drive_like(&scratch);
    let link = root.join("games/loop");
    native::sys::junction::create(&link, &root).unwrap();
    let (demos, listing) = list_rel(&root, &[root.clone(), link.clone()], true);
    let _ = native::sys::junction::remove(&link);
    assert_eq!(demos, ["b.dem", "games/dod/a.dem"]);
    assert!(!listing.cap.hit());
}

#[test]
fn a_known_unchanged_demo_is_skipped_and_a_changed_one_is_not() {
    let scratch = Scratch::new("skip_known");
    let a = scratch.path().join("a.dem");
    let b = scratch.path().join("b.dem");
    let c = scratch.path().join("c.dem");
    std::fs::write(&a, b"HLDEMO aaaa").unwrap();
    std::fs::write(&b, b"HLDEMO bbbb").unwrap();
    std::fs::write(&c, b"HLDEMO cccc").unwrap();
    let key_b_before = demo_file_key(&b).unwrap();
    std::fs::write(&b, b"HLDEMO bbbb, re-recorded").unwrap();

    let known = vec![
        // Same file, different case and slashes: still a match.
        queued_row(KnownDemo {
            cut_off: false,
            path: a.to_string_lossy().to_uppercase().replace('\\', "/"),
            file_key: demo_file_key(&a).unwrap(),
            file_tail: None,
        }),
        // Changed on disk since it was queued: scanned again.
        queued_row(KnownDemo {
            cut_off: false,
            path: b.to_string_lossy().into_owned(),
            file_key: key_b_before,
            file_tail: None,
        }),
    ];
    let mut reported = Vec::new();
    let sorted = skip_known(
        vec![a, b.clone(), c.clone()],
        &known,
        &mut read_whole(&scratch),
        &|| false,
        &mut |done, total| reported.push((done, total)),
    )
    .unwrap();

    // Each key read is reported, so the queue's line moves while a big
    // folder's keys are read.
    assert_eq!(reported, [(1, 3), (2, 3), (3, 3)]);
    assert_eq!(sorted.unchanged, 1);
    assert_eq!(sorted.to_scan, vec![b.clone(), c.clone()]);
    assert_eq!(sorted.keys, vec![demo_file_key(&b), demo_file_key(&c)]);
    assert!(sorted.copies.is_empty());
    // Another size, which the analyzer cache tells by itself.
    assert!(sorted.replaced.is_empty());
}

/// The memory of whole demos read, in `scratch`.
fn read_whole(scratch: &Scratch) -> WholeFiles<'static> {
    WholeFiles::new(scratch.path().join("audit_keys.json"), &|| false)
}

/// #1972: a copy damaged after its start put over a queued demo is scanned
/// again, past the cache; a row with no saved end gets it from its own file.
#[test]
fn a_queued_demos_end_is_compared_or_filled_in() {
    let scratch = Scratch::new("skip_known_end");
    let a = scratch.path().join("a.dem");
    let mut bytes = vec![7u8; 100_000];
    std::fs::write(&a, &bytes).unwrap();
    let end = DemoEnd::of(&a).map(|end| end.text().to_owned());
    let queued = queued_row(KnownDemo {
        cut_off: false,
        path: a.to_string_lossy().into_owned(),
        file_key: demo_file_key(&a).unwrap(),
        file_tail: end.clone(),
    });
    let older = QueuedDemo {
        demo: KnownDemo {
            file_tail: None,
            ..queued.demo.clone()
        },
        modified_unix_secs: modified_unix_secs(&a),
        ..queued
    };
    let sort = |known: &QueuedDemo| {
        skip_known(
            vec![a.clone()],
            std::slice::from_ref(known),
            &mut read_whole(&scratch),
            &|| false,
            &mut |_, _| {},
        )
        .unwrap()
    };
    let sorted = sort(&queued);
    assert_eq!((sorted.unchanged, sorted.file_tails.len()), (1, 0));
    let sorted = sort(&older);
    assert_eq!((sorted.unchanged, sorted.file_tails.len()), (1, 1));
    assert_eq!(sorted.file_tails[0].path, queued.demo.path);
    assert_eq!(sorted.file_tails[0].file_tail, end);

    bytes[99_999] ^= 1;
    std::fs::write(&a, &bytes).unwrap();
    let sorted = sort(&queued);
    assert_eq!(sorted.unchanged, 0);
    assert_eq!(sorted.to_scan, vec![a.clone()]);
    assert_eq!(sorted.replaced, vec![a.clone()]);
}

/// A copy damaged in its middle has the size, start and end of the whole demo
/// (#1584). It is scanned beside it, and the page hears that it is no copy,
/// where a true one of either is skipped.
#[test]
fn a_copy_damaged_in_its_middle_is_scanned_and_said_to_differ() {
    let scratch = Scratch::new("skip_damaged_middle");
    let bytes = vec![7u8; 400_000];
    let mut damaged = bytes.clone();
    damaged[150_000..200_000].fill(0);
    let demo = |name: &str, bytes: &[u8]| {
        let path = scratch.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let (whole, stick) = (demo("whole.dem", &bytes), demo("stick.dem", &damaged));
    let (again, stick_again) = (demo("again.dem", &bytes), demo("stick 2.dem", &damaged));
    let row = queued_row(KnownDemo {
        cut_off: false,
        path: whole.to_string_lossy().into_owned(),
        file_key: demo_file_key(&whole).unwrap(),
        file_tail: DemoEnd::of(&whole).map(|end| end.text().to_owned()),
    });
    let sorted = skip_known(
        vec![again.clone(), stick_again.clone(), stick.clone()],
        &[row],
        &mut read_whole(&scratch),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(sorted.to_scan, vec![stick.clone()]);
    let mut copies: Vec<_> = sorted
        .copies
        .iter()
        .map(|c| (PathBuf::from(&c.path), PathBuf::from(&c.same_as), c.queued))
        .collect();
    copies.sort();
    assert_eq!(
        copies,
        [
            (again.clone(), whole.clone(), true),
            (stick_again, stick.clone(), false)
        ]
    );
    let mut differing: Vec<_> = sorted
        .differing
        .iter()
        .map(|d| (PathBuf::from(&d.path), PathBuf::from(&d.other)))
        .collect();
    differing.sort();
    assert_eq!(differing, [(stick.clone(), again), (stick, whole)]);
    let holds = |d: &DifferingDemos| (d.path_holds.clone(), d.other_holds.clone());
    let [first, second] = &sorted.differing[..] else {
        panic!("two pairs");
    };
    assert_eq!(holds(first), holds(second));
    assert_ne!(first.path_holds, first.other_holds);
}

/// A row that an older Studio scanned, with no saved end, is left to the page,
/// which hears that the whole demo isn't a copy of the damaged one.
#[test]
fn a_whole_demo_is_said_to_differ_from_an_old_row_of_a_damaged_one() {
    let scratch = Scratch::new("skip_old_row");
    let bytes = vec![7u8; 400_000];
    let mut damaged = bytes.clone();
    damaged[150_000..200_000].fill(0);
    let (whole, stick) = (
        scratch.path().join("whole.dem"),
        scratch.path().join("stick.dem"),
    );
    std::fs::write(&whole, &bytes).unwrap();
    std::fs::write(&stick, &damaged).unwrap();
    let row = QueuedDemo {
        outdated: true,
        ..queued_row(KnownDemo {
            cut_off: false,
            path: stick.to_string_lossy().into_owned(),
            file_key: demo_file_key(&stick).unwrap(),
            file_tail: None,
        })
    };
    // Its own file is scanned again too, or isn't.
    for list in [
        vec![whole.clone()],
        vec![whole.clone(), stick.clone()],
        vec![stick.clone(), whole.clone()],
    ] {
        let sorted = skip_known(
            list,
            std::slice::from_ref(&row),
            &mut read_whole(&scratch),
            &|| false,
            &mut |_, _| {},
        )
        .unwrap();
        assert!(sorted.copies.is_empty());
        let [pair] = &sorted.differing[..] else {
            panic!("said once");
        };
        assert_eq!(
            (Path::new(&pair.path), Path::new(&pair.other)),
            (whole.as_path(), stick.as_path())
        );
    }
}

/// Cancel during the "checking which demos are already queued" step ends it
/// at the file where the stop was asked, not after the whole folder (#1992):
/// the step returns nothing and no further file is keyed.
#[test]
fn cancel_stops_keying_at_the_file_it_was_asked_on() {
    let scratch = Scratch::new("skip_cancel");
    let files: Vec<PathBuf> = (0..10)
        .map(|i| {
            let p = scratch.path().join(format!("d{i}.dem"));
            std::fs::write(&p, format!("HLDEMO demo {i}")).unwrap();
            p
        })
        .collect();
    let keyed = std::cell::Cell::new(0u32);
    let out = skip_known(
        files,
        &[],
        &mut read_whole(&scratch),
        &|| keyed.get() >= 3,
        &mut |done, _| keyed.set(done),
    );
    assert!(out.is_none());
    assert_eq!(keyed.get(), 3, "no file past the stop is keyed");
}

/// A copy of a queued demo, and a second copy within the scan, are
/// reported without being kept for parsing. Within the scan the shorter
/// name is kept even though it sorts after its copy.
#[test]
fn identical_copies_are_skipped_before_parsing() {
    let scratch = Scratch::new("skip_copies");
    let queued = scratch.path().join("queued.dem");
    let copy = scratch.path().join("queued copy.dem");
    let fresh = scratch.path().join("fresh.dem");
    let fresh_copy = scratch.path().join("fresh - Copy.dem");
    std::fs::write(&queued, b"HLDEMO the queued one").unwrap();
    std::fs::write(&copy, b"HLDEMO the queued one").unwrap();
    std::fs::write(&fresh, b"HLDEMO a new one").unwrap();
    std::fs::write(&fresh_copy, b"HLDEMO a new one").unwrap();
    let known = vec![queued_row(KnownDemo {
        cut_off: false,
        path: queued.to_string_lossy().into_owned(),
        file_key: demo_file_key(&queued).unwrap(),
        file_tail: None,
    })];

    let sorted = skip_known(
        vec![
            // "fresh - Copy.dem" sorts first (' ' < '.'), as the scan's
            // list is.
            copy.clone(),
            fresh_copy.clone(),
            fresh.clone(),
            queued.clone(),
        ],
        &known,
        &mut read_whole(&scratch),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();

    assert_eq!(sorted.to_scan, vec![fresh.clone()]);
    assert_eq!(sorted.unchanged, 1);
    assert_eq!(
        sorted.copies,
        vec![
            ScanCopy {
                path: copy.to_string_lossy().into_owned(),
                same_as: queued.to_string_lossy().into_owned(),
                queued: true,
                kept_original: false,
            },
            ScanCopy {
                path: fresh_copy.to_string_lossy().into_owned(),
                same_as: fresh.to_string_lossy().into_owned(),
                queued: false,
                kept_original: false,
            },
        ]
    );
}

#[test]
fn a_count_is_throttled_but_always_ends_on_the_last() {
    use std::sync::atomic::AtomicU32;
    let last = AtomicU32::new(u32::MAX);
    assert!(count_progress_due(&last, 0, 1, 10));
    assert!(!count_progress_due(&last, 10, 2, 10));
    assert!(!count_progress_due(&last, 32, 3, 10));
    assert!(count_progress_due(&last, 33, 4, 10));
    // The last demo goes out however soon after the one before.
    assert!(count_progress_due(&last, 34, 10, 10));
}

#[test]
fn missing_scan_paths_names_only_the_paths_that_are_gone() {
    let scratch = Scratch::new("missing_scan_paths");
    let here = scratch.path().to_string_lossy().to_string();
    let gone = scratch.path().join("deleted").to_string_lossy().to_string();
    assert_eq!(missing_scan_paths(&[here, gone.clone()]), vec![gone]);
}

fn fixture_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-fixtures/ci_fixture.dem")
}

#[test]
fn a_scanned_demo_carries_its_highlights_version_and_where_a_stall_stops_it() {
    let path = fixture_path();
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut analysis = ::analysis::Analysis::try_from_bytes(&bytes).unwrap();
    analysis.demo_info.stall_stop_secs = Some(335.5);
    let highlights = (
        100.0,
        Vec::new(),
        true,
        None,
        0,
        None,
        std::sync::Arc::new(Vec::new()),
    );
    let identity = FileIdentity {
        key: Some("1-00".into()),
        tail: Some("aa".into()),
    };
    let maps = WallMaps::default();
    let demo = serialized_demo(
        &path,
        "ci_fixture.dem".into(),
        identity,
        highlights,
        &analysis,
        &maps,
    );
    assert_eq!(demo.file_key.as_deref(), Some("1-00"));
    assert_eq!(demo.file_tail.as_deref(), Some("aa"));
    assert_eq!(
        demo.highlights_version,
        ::analysis::highlights::HIGHLIGHTS_VERSION
    );
    assert!(
        demo.highlights_version > 0,
        "0 means 'scanned before it was recorded'"
    );
    let json = serde_json::to_value(&demo).unwrap();
    assert_eq!(json["stall_stop_secs"], 335.5, "the offer to repair it");
    assert_eq!(
        json["highlights_version"],
        ::analysis::highlights::HIGHLIGHTS_VERSION
    );
}

#[test]
fn a_scanned_highlight_carries_each_kills_facts() {
    let path = fixture_path();
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let analysis = ::analysis::Analysis::try_from_bytes(&bytes).unwrap();
    let found = ::analysis::highlights::highlights(&analysis);
    let highlight = found.shown().next().expect("a highlight");
    let kills: Vec<_> = highlight.kills.iter().map(|k| k.frame_index).collect();
    let streak: SerializedStreak = serde_json::from_value(serde_json::json!({
        "start_tick": kills[0], "end_tick": kills[0], "source_demo": "a.dem",
        "target_player": null, "kill_count": kills.len(), "timeline_string": "",
        "duration_string": "", "player_index": highlight.slot.unwrap(),
        "kills": kills.iter().map(|tick| (*tick, 1.0, "K98")).collect::<Vec<_>>(),
        "start_index": 0, "end_index": kills.len() - 1, "total_demo_frames": 1,
        "demo_fps": 100.0, "viewdemo_times": [],
    }))
    .unwrap();
    assert!(streak.through.is_empty(), "an older project's");
    let frames = std::sync::Arc::new(Vec::new());
    let highlights = (100.0, vec![streak.into()], true, None, 0, None, frames);
    let maps = WallMaps::default();
    let unread = FileIdentity {
        key: None,
        tail: None,
    };
    let demo = serialized_demo(&path, "a.dem".into(), unread, highlights, &analysis, &maps);
    // One entry per kill: an empty list would read as an older scan's.
    assert_eq!(demo.streaks[0].shots.len(), kills.len());
    assert_eq!(demo.streaks[0].through, vec![None; kills.len()]);
}

#[test]
fn a_demo_from_an_older_project_has_highlights_version_0() {
    let old = r#"{"path":"D:/demos/a.dem","name":"a.dem","tickrate":100.0,"is_pov":true,
        "local_player_index":null,"playback_frames":10,"streaks":[]}"#;
    let demo: SerializedDemo = serde_json::from_str(old).unwrap();
    assert_eq!(demo.highlights_version, 0);
}

#[test]
fn the_frontend_mirrors_the_highlights_version() {
    let js = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/scan_version.js"),
    )
    .unwrap();
    let line = format!(
        "export const HIGHLIGHTS_VERSION = {};",
        ::analysis::highlights::HIGHLIGHTS_VERSION
    );
    assert!(
        js.contains(&line),
        "studio/src/scan_version.js must say `{line}`"
    );
}

/// A queued demo converted in place from protocol 47 (#1553) is neither
/// changed for Start Capture nor scanned again: the same recording with other
/// protocol fields.
#[test]
fn a_demo_converted_in_place_from_protocol_47_is_not_changed() {
    let scratch = Scratch::new("converted_in_place");
    let demo = scratch.path().join("old.dem");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-fixtures/ci_fixture.dem"
    );
    let p48 = std::fs::read(fixture).unwrap();
    let p47 = native::patch::protocol47::with_protocol_swapped(&p48).unwrap();
    std::fs::write(&demo, &p47).unwrap();
    let known = [KnownDemo {
        cut_off: false,
        path: demo.to_string_lossy().into_owned(),
        file_key: demo_file_key(&demo).unwrap(),
        file_tail: None,
    }];
    std::fs::write(&demo, &p48).unwrap();
    assert_ne!(demo_file_key(&demo).unwrap(), known[0].file_key);
    assert!(crate::changed_demos::changed_demos_with_progress(&known, |_, _| {}).is_empty());
    // Nor is a copy of the converted file, whose key isn't the saved one.
    let copy = scratch.path().join("a.dem");
    std::fs::write(&copy, &p48).unwrap();
    let sorted = skip_known(
        vec![copy.clone(), demo.clone()],
        &known.map(queued_row),
        &mut read_whole(&scratch),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();
    assert!(sorted.to_scan.is_empty());
    assert_eq!(sorted.unchanged, 1);
    let copies = sorted.copies;
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].path, copy.to_string_lossy());
    assert_eq!(copies[0].same_as, demo.to_string_lossy());
    assert!(copies[0].queued && !copies[0].kept_original);
}

/// A folder scanned for the first time after an in-place convert lists the
/// recording once: the kept `_p47` original is a copy of its converted demo,
/// not a second demo. One that only has the name is a demo like any other.
#[test]
fn a_kept_original_is_a_copy_of_its_converted_demo() {
    let scratch = Scratch::new("kept_original_copy");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-fixtures/ci_fixture.dem"
    );
    let p48 = std::fs::read(fixture).unwrap();
    let p47 = native::patch::protocol47::with_protocol_swapped(&p48).unwrap();
    let (demo, kept) = (
        scratch.path().join("old.dem"),
        scratch.path().join("old_p47.dem"),
    );
    std::fs::write(&demo, &p48).unwrap();
    std::fs::write(&kept, &p47).unwrap();
    let lone = scratch.path().join("lone_p47.dem");
    std::fs::write(&lone, &p47[..p47.len() - 1]).unwrap();
    let sorted = skip_known(
        vec![demo.clone(), kept.clone(), lone.clone()],
        &[],
        &mut read_whole(&scratch),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();
    let copies = &sorted.copies;
    assert_eq!(sorted.to_scan, vec![demo.clone(), lone]);
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].path, kept.to_string_lossy());
    assert_eq!(copies[0].same_as, demo.to_string_lossy());
    assert!(!copies[0].queued);
    assert!(copies[0].kept_original);
}

/// An interrupted copy can have its full size, and so the key of the whole
/// demo (#2059). Copied again, the whole demo is scanned, over the cut-off
/// file or beside it; a cut-off file that is still one is not. So whether the
/// row has its file's end saved (#1972) or knows only that it was cut off.
#[test]
fn a_whole_demo_copied_over_or_beside_its_cut_off_copy_is_scanned() {
    for end_saved in [false, true] {
        a_whole_demo_beside_its_cut_off_copy(end_saved);
    }
}

fn a_whole_demo_beside_its_cut_off_copy(end_saved: bool) {
    let scratch = Scratch::new(format!("skip_fuller_{end_saved}"));
    let whole = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-fixtures/ci_fixture.dem"
    ))
    .unwrap();
    let mut stopped = whole.clone();
    stopped[whole.len() / 2..].fill(0);
    let queued = scratch.path().join("queued.dem");
    let beside = scratch.path().join("beside.dem");
    std::fs::write(&queued, &stopped).unwrap();
    std::fs::write(&beside, &whole).unwrap();
    assert_eq!(demo_file_key(&queued), demo_file_key(&beside));
    let known = |path: &Path, cut_off| {
        queued_row(KnownDemo {
            path: path.to_string_lossy().into_owned(),
            file_key: demo_file_key(path).unwrap(),
            file_tail: DemoEnd::of(path)
                .filter(|_| end_saved)
                .map(|end| end.text().to_owned()),
            cut_off,
        })
    };
    // A row an older Studio scanned: it says neither.
    let old_row = |path: &Path| {
        let mut row = known(path, false);
        row.demo.file_tail = None;
        row.outdated = true;
        row
    };
    let scan = |paths: &[&PathBuf], known: &[QueuedDemo]| {
        let paths = paths.iter().map(|p| p.to_path_buf()).collect();
        let mut whole = read_whole(&scratch);
        let sorted = skip_known(paths, known, &mut whole, &|| false, &mut |_, _| {}).unwrap();
        let copies: Vec<_> = sorted
            .copies
            .into_iter()
            .map(|c| (PathBuf::from(c.path), PathBuf::from(c.same_as), c.queued))
            .collect();
        (sorted.to_scan, sorted.unchanged, copies)
    };
    // Beside it: scanned, and the cut-off one is unchanged.
    let cut = known(&queued, true);
    assert_eq!(
        scan(&[&queued, &beside], std::slice::from_ref(&cut)),
        (vec![beside.clone()], 1, vec![])
    );
    // Once both are queued, another copy of either is a copy.
    let another = scratch.path().join("another.dem");
    std::fs::write(&another, &whole).unwrap();
    for both in [
        [cut.clone(), known(&beside, false)],
        [known(&beside, false), cut.clone()],
    ] {
        let copy = (another.clone(), beside.clone(), true);
        assert_eq!(scan(&[&beside, &another], &both), (vec![], 1, vec![copy]));
    }
    let stopped_too = scratch.path().join("stopped too.dem");
    std::fs::write(&stopped_too, &stopped).unwrap();
    let copy = (stopped_too.clone(), queued.clone(), true);
    assert_eq!(
        scan(&[&stopped_too], std::slice::from_ref(&cut)),
        (vec![], 0, vec![copy])
    );
    // New files with one key: each that ends in its own way is scanned
    // (#1972), and the page leaves out the one whose highlights the other has
    // (#1963).
    let longer = scratch.path().join("the whole demo.dem");
    std::fs::write(&longer, &whole).unwrap();
    assert_eq!(
        scan(&[&queued, &longer], &[]),
        (vec![queued.clone(), longer.clone()], 0, vec![])
    );
    // One of them is enough beside a queued cut-off one.
    let copy = (longer.clone(), another.clone(), false);
    assert_eq!(
        scan(&[&longer, &another], std::slice::from_ref(&cut)),
        (vec![another.clone()], 0, vec![copy])
    );
    // Its row scanned by an older Studio: scanned, never a copy.
    for list in [&[&queued][..], &[&beside, &queued]] {
        let known = [known(&beside, false), old_row(&queued)];
        let unchanged = list.len() as u32 - 1;
        assert_eq!(
            scan(list, &known),
            (vec![queued.clone()], unchanged, vec![])
        );
    }
    // A new file beside such a row, whose own file isn't in this scan: read,
    // since nothing says what the row's is.
    assert_eq!(
        scan(&[&beside], &[old_row(&queued)]),
        (vec![beside.clone()], 0, vec![])
    );
    // New files with the key of an outdated row's file: only that file is
    // scanned, whatever the names, and the whole one too when it is cut off.
    let new = [scratch.path().join("a.dem"), scratch.path().join("b.dem")];
    for path in &new {
        std::fs::write(path, &whole).unwrap();
    }
    let list = [&new[0], &beside, &new[1]];
    assert_eq!(
        scan(&list, &[old_row(&beside)]),
        (
            vec![beside.clone()],
            0,
            new.iter()
                .map(|n| (n.clone(), beside.clone(), false))
                .collect()
        )
    );
    let list = [&new[0], &queued, &new[1]];
    assert_eq!(
        scan(&list, &[old_row(&queued)]),
        (
            vec![new[0].clone(), queued.clone()],
            0,
            vec![(new[1].clone(), new[0].clone(), false)]
        )
    );
    // Over it: scanned again.
    std::fs::write(&queued, &whole).unwrap();
    let copy = (new[0].clone(), queued.clone(), false);
    assert_eq!(
        scan(&[&new[0], &queued], &[cut]),
        (vec![queued.clone()], 0, vec![copy])
    );
    let now = known(&queued, false);
    assert_eq!(
        scan(&[&queued], std::slice::from_ref(&now)),
        (vec![], 1, vec![])
    );
    // Another demo put over it: a file with the old one's key is a new demo.
    std::fs::write(&queued, &whole[..whole.len() / 3]).unwrap();
    assert_eq!(
        scan(&[&new[0], &queued], &[now]),
        (vec![new[0].clone(), queued.clone()], 0, vec![])
    );
}
