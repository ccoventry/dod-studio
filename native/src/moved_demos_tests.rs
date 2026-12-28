use super::*;
use crate::test_support::Scratch;
use crate::utils::demo_hasher::{DemoEnd, demo_key_text};

fn request(demos: &[KnownDemo], dirs: &[PathBuf]) -> LocateRequest {
    LocateRequest {
        demos: demos.to_vec(),
        search_dirs: dirs.to_vec(),
        ..Default::default()
    }
}

fn locate(
    demos: &[KnownDemo],
    dirs: &[PathBuf],
    on_search: &mut dyn FnMut(usize),
) -> Vec<MissingDemo> {
    locate_missing_demos(&request(demos, dirs), &mut |p| {
        if let LocateProgress::Searching { missing } = p {
            on_search(missing);
        }
    })
}

fn locate_limited(
    demos: &[KnownDemo],
    dirs: &[PathBuf],
    limits: LocateLimits,
    elapsed: &mut dyn FnMut() -> Duration,
) -> Vec<MissingDemo> {
    let mut around = Surroundings {
        elapsed,
        in_cloud: &mut |_| false,
    };
    locate_within(&request(demos, dirs), limits, &mut around, &mut |_| {}).missing
}

/// The whole answer, with a clock that never runs out and `in_cloud` as the
/// cloud.
fn locate_with_cloud(ask: &LocateRequest, in_cloud: &mut dyn FnMut(&Path) -> bool) -> Located {
    let mut around = Surroundings {
        elapsed: &mut || Duration::ZERO,
        in_cloud,
    };
    locate_within(ask, LOCATE_LIMITS, &mut around, &mut |_| {})
}

/// Writes `content` at `path`, its folders made, and returns the row a
/// project would have of it.
fn demo_at(path: &Path, content: &[u8]) -> KnownDemo {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
    KnownDemo {
        cut_off: false,
        path: path.to_string_lossy().into_owned(),
        file_key: demo_key_text(path).unwrap(),
        file_tail: DemoEnd::of(path).map(|end| end.text().to_owned()),
    }
}

/// `row` as a project saved before a demo's end was (#1972) has it.
fn with_no_end(row: KnownDemo) -> KnownDemo {
    KnownDemo {
        file_tail: None,
        ..row
    }
}

/// A demo longer than its key reads, and copies of it with the same size and
/// start: one whose last byte is wrong, one cut short and padded with zeros.
fn whole_and_damaged() -> (Vec<u8>, [Vec<u8>; 2]) {
    let whole: Vec<u8> = (0..200_000).map(|i| (i * 7 % 251) as u8).collect();
    let mut last_byte = whole.clone();
    last_byte[199_999] ^= 1;
    let mut padded = whole.clone();
    padded[150_000..].fill(0);
    (whole, [last_byte, padded])
}

/// A row for the demo `content` that is not at `path`.
fn gone_from(scratch: &Scratch, path: &Path, content: &[u8]) -> KnownDemo {
    let probe = demo_at(&scratch.path().join("probe").join("probe.dem"), content);
    std::fs::remove_file(&probe.path).unwrap();
    KnownDemo {
        cut_off: false,
        path: path.to_string_lossy().into_owned(),
        ..probe
    }
}

fn candidates(found: &[MissingDemo]) -> Vec<Option<String>> {
    found.iter().map(|m| m.candidate.clone()).collect()
}

fn text(path: &Path) -> Option<String> {
    Some(path.to_string_lossy().into_owned())
}

#[test]
fn a_moved_demo_is_found_by_its_key_in_a_subfolder() {
    let scratch = Scratch::new("locate_moved");
    let old = scratch.path().join("old");
    let new = scratch.path().join("archive").join("2026");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    let moved = old.join("match.dem");
    let kept = old.join("kept.dem");
    std::fs::write(&moved, b"HLDEMO the moved one").unwrap();
    std::fs::write(&kept, b"HLDEMO still here").unwrap();
    let key = demo_key_text(&moved).unwrap();
    std::fs::rename(&moved, new.join("renamed.dem")).unwrap();
    // Same size, different content: must not be taken for it.
    std::fs::write(new.join("decoy.dem"), b"HLDEMO the moved two").unwrap();

    let demos = vec![
        KnownDemo {
            cut_off: false,
            path: moved.to_string_lossy().into_owned(),
            file_key: key,
            file_tail: None,
        },
        KnownDemo {
            cut_off: false,
            path: kept.to_string_lossy().into_owned(),
            file_key: demo_key_text(&kept).unwrap(),
            file_tail: None,
        },
    ];
    let mut searched = Vec::new();
    let found = locate(&demos, &[scratch.path().to_path_buf()], &mut |n| {
        searched.push(n)
    });

    assert_eq!(found.len(), 1, "only the missing demo is reported");
    // The page is told once, before the walk, how many it looks for.
    assert_eq!(searched, vec![1]);
    assert_eq!(found[0].path, moved.to_string_lossy());
    assert_eq!(
        found[0].candidate.as_deref(),
        Some(new.join("renamed.dem").to_string_lossy().as_ref())
    );
}

/// A big folder listed first (a whole `dod/`) must not use up the entry
/// budget before a demo one folder down from its old place is reached:
/// the live failure that broke #477's test.
#[test]
fn a_nearby_move_is_found_even_behind_a_big_folder() {
    let scratch = Scratch::new("locate_budget");
    let big = scratch.path().join("big");
    let mut deep = big.clone();
    for level in 0..4 {
        deep = deep.join(format!("level{level}"));
        std::fs::create_dir_all(&deep).unwrap();
        for i in 0..20 {
            std::fs::write(deep.join(format!("f{i}.txt")), b"x").unwrap();
        }
    }
    let project = scratch.path().join("project");
    std::fs::create_dir_all(project.join("subfolder")).unwrap();
    let moved = project.join("match.dem");
    std::fs::write(&moved, b"HLDEMO moved one level down").unwrap();
    let key = demo_key_text(&moved).unwrap();
    std::fs::rename(&moved, project.join("subfolder").join("match.dem")).unwrap();

    let demos = vec![KnownDemo {
        cut_off: false,
        path: moved.to_string_lossy().into_owned(),
        file_key: key,
        file_tail: None,
    }];
    // 30 entries: the big tree has 84, the project folder 1, then its
    // subfolder 1. Depth-first from `big` spent them all first.
    let limits = LocateLimits {
        max_entries: 30,
        ..LOCATE_LIMITS
    };
    let found = locate_limited(&demos, &[project.clone(), big], limits, &mut || {
        std::time::Duration::ZERO
    });
    assert_eq!(
        found[0].candidate.as_deref(),
        Some(
            project
                .join("subfolder")
                .join("match.dem")
                .to_string_lossy()
                .as_ref()
        )
    );
}

/// A demo `levels` folders below the search folder, searched with the
/// real limits and a clock that never runs out.
fn search_levels_down(name: &str, levels: usize) -> MissingDemo {
    let scratch = Scratch::new(name);
    let original = scratch.path().join("match.dem");
    std::fs::write(&original, b"HLDEMO the one that moved").unwrap();
    let key = demo_key_text(&original).unwrap();
    let mut dir = scratch.path().to_path_buf();
    for level in 0..levels {
        dir = dir.join(format!("level{level}"));
    }
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::rename(&original, dir.join("match.dem")).unwrap();
    let demos = vec![KnownDemo {
        cut_off: false,
        path: original.to_string_lossy().into_owned(),
        file_key: key,
        file_tail: None,
    }];
    let mut found = locate_limited(
        &demos,
        &[scratch.path().to_path_buf()],
        LOCATE_LIMITS,
        &mut || std::time::Duration::ZERO,
    );
    found.remove(0)
}

#[test]
fn a_demo_three_folders_down_is_found() {
    let found = search_levels_down("locate_depth3", 3);
    assert!(found.candidate.is_some(), "{found:?}");
    assert!(!found.search_stopped_early);
}

#[test]
fn a_demo_four_folders_down_is_not_found() {
    let found = search_levels_down("locate_depth4", 4);
    assert!(found.candidate.is_none(), "{found:?}");
}

#[test]
fn the_time_budget_stops_the_search_and_says_so() {
    let scratch = Scratch::new("locate_time");
    let original = scratch.path().join("match.dem");
    std::fs::write(&original, b"HLDEMO the one that moved").unwrap();
    let key = demo_key_text(&original).unwrap();
    std::fs::create_dir_all(scratch.path().join("sub")).unwrap();
    std::fs::rename(&original, scratch.path().join("sub").join("match.dem")).unwrap();
    let demos = vec![KnownDemo {
        cut_off: false,
        path: original.to_string_lossy().into_owned(),
        file_key: key,
        file_tail: None,
    }];
    // The clock starts past the budget: nothing is read.
    let found = locate_limited(
        &demos,
        &[scratch.path().to_path_buf()],
        LOCATE_LIMITS,
        &mut || LOCATE_LIMITS.budget,
    );
    assert!(found[0].candidate.is_none());
    assert!(found[0].search_stopped_early);
    // With time left, the same search finds it and does not say stopped.
    let found = locate_limited(
        &demos,
        &[scratch.path().to_path_buf()],
        LOCATE_LIMITS,
        &mut || LOCATE_LIMITS.budget / 2,
    );
    assert!(found[0].candidate.is_some());
    assert!(!found[0].search_stopped_early);
}

#[test]
fn a_missing_demo_with_no_key_or_no_match_is_reported_without_a_candidate() {
    let scratch = Scratch::new("locate_none");
    std::fs::write(scratch.path().join("other.dem"), b"HLDEMO other").unwrap();
    let gone = scratch.path().join("gone.dem");
    let demos = vec![
        KnownDemo {
            cut_off: false,
            path: gone.to_string_lossy().into_owned(),
            file_key: String::new(),
            file_tail: None,
        },
        KnownDemo {
            cut_off: false,
            path: scratch
                .path()
                .join("gone2.dem")
                .to_string_lossy()
                .into_owned(),
            file_key: "999-0000000000000000".to_string(),
            file_tail: None,
        },
    ];
    let mut searched = Vec::new();
    let found = locate(&demos, &[scratch.path().to_path_buf()], &mut |n| {
        searched.push(n)
    });
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|m| m.candidate.is_none()), "{found:?}");
    // Only the demo with a key can be looked for (#958).
    assert_eq!(searched, vec![1]);
}

#[test]
fn nothing_missing_means_no_search_to_report() {
    let scratch = Scratch::new("locate_present");
    let here = scratch.path().join("here.dem");
    std::fs::write(&here, b"HLDEMO here").unwrap();
    let demos = vec![KnownDemo {
        cut_off: false,
        path: here.to_string_lossy().into_owned(),
        file_key: demo_key_text(&here).unwrap(),
        file_tail: None,
    }];
    let mut searched = Vec::new();
    let found = locate(&demos, &[scratch.path().to_path_buf()], &mut |n| {
        searched.push(n)
    });
    assert!(found.is_empty());
    assert!(searched.is_empty());
}

#[test]
fn one_file_is_offered_to_one_of_two_rows_that_are_the_same_demo() {
    let scratch = Scratch::new("locate_one_file_two_rows");
    let new = scratch.path().join("new");
    demo_at(&new.join("b.dem"), b"HLDEMO twice in the queue");
    let old = scratch.path().join("old");
    let rows = [
        gone_from(&scratch, &old.join("a.dem"), b"HLDEMO twice in the queue"),
        gone_from(&scratch, &old.join("b.dem"), b"HLDEMO twice in the queue"),
    ];
    let found = locate(&rows, std::slice::from_ref(&new), &mut |_| {});
    // The row with the file's own name gets it, though it is the second.
    assert_eq!(candidates(&found), vec![None, text(&new.join("b.dem"))]);
}

#[test]
fn two_rows_that_are_the_same_demo_get_a_file_each() {
    let scratch = Scratch::new("locate_two_files_two_rows");
    let new = scratch.path().join("new");
    demo_at(&new.join("a.dem"), b"HLDEMO twice in the queue");
    demo_at(&new.join("sub").join("b.dem"), b"HLDEMO twice in the queue");
    let old = scratch.path().join("old");
    let rows = [
        gone_from(&scratch, &old.join("x.dem"), b"HLDEMO twice in the queue"),
        gone_from(&scratch, &old.join("a.dem"), b"HLDEMO twice in the queue"),
    ];
    let found = locate(&rows, std::slice::from_ref(&new), &mut |_| {});
    assert_eq!(
        candidates(&found),
        vec![
            text(&new.join("sub").join("b.dem")),
            text(&new.join("a.dem"))
        ]
    );
}

#[test]
fn of_two_copies_in_a_folder_the_one_with_the_demos_name_is_offered() {
    let scratch = Scratch::new("locate_two_files_one_row");
    let new = scratch.path().join("new");
    // Listed first: a space sorts before a dot.
    demo_at(&new.join("match - Copy.dem"), b"HLDEMO copied");
    demo_at(&new.join("match.dem"), b"HLDEMO copied");
    let row = gone_from(
        &scratch,
        &scratch.path().join("old/match.dem"),
        b"HLDEMO copied",
    );
    let found = locate(&[row], std::slice::from_ref(&new), &mut |_| {});
    assert_eq!(candidates(&found), vec![text(&new.join("match.dem"))]);
}

#[test]
fn a_file_another_row_uses_is_passed_over_for_a_free_copy() {
    let scratch = Scratch::new("locate_taken");
    let new = scratch.path().join("new");
    demo_at(&new.join("a.dem"), b"HLDEMO taken");
    let row = gone_from(&scratch, &scratch.path().join("old/a.dem"), b"HLDEMO taken");
    let mut ask = request(&[row], std::slice::from_ref(&new));
    // As the queue may spell it: another case, the other slash.
    ask.taken = vec![
        new.join("a.dem")
            .to_string_lossy()
            .replace('\\', "/")
            .to_uppercase(),
    ];
    let found = locate_missing_demos(&ask, &mut |_| {});
    assert_eq!(candidates(&found), vec![None]);
    demo_at(&new.join("free.dem"), b"HLDEMO taken");
    let found = locate_missing_demos(&ask, &mut |_| {});
    assert_eq!(candidates(&found), vec![text(&new.join("free.dem"))]);
}

/// The request after `rows[0]` was located by hand at `to`, with no folder
/// to search: only the same place is looked at.
fn after_locating(located: &Path, to: &Path, others: &[KnownDemo]) -> LocateRequest {
    LocateRequest {
        moved: Some(MovedFile {
            from: located.to_string_lossy().into_owned(),
            to: to.to_string_lossy().into_owned(),
        }),
        ..request(others, &[])
    }
}

#[test]
fn a_folder_that_moved_whole_is_followed_into_its_sibling_folders() {
    let scratch = Scratch::new("locate_same_place");
    let (old, new) = (
        scratch.path().join("g/demos"),
        scratch.path().join("h/x/demos"),
    );
    demo_at(&new.join("2024/b.dem"), b"HLDEMO b");
    let others = [
        gone_from(&scratch, &old.join("2024/b.dem"), b"HLDEMO b"),
        gone_from(&scratch, &old.join("2024/never.dem"), b"HLDEMO never"),
    ];
    let ask = after_locating(&old.join("2025/a.dem"), &new.join("2025/a.dem"), &others);
    let found = locate_missing_demos(&ask, &mut |_| {});
    let place = PathBuf::from(found[0].candidate.clone().unwrap());
    assert_eq!(
        same_path_key(&place.to_string_lossy()),
        same_path_key(&new.join("2024/b.dem").to_string_lossy())
    );
    assert_eq!(found[1].candidate, None);
}

#[test]
fn a_different_file_at_the_same_place_is_not_offered() {
    let scratch = Scratch::new("locate_same_place_other");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    // Same name, same place, same size; not the same demo.
    demo_at(&new.join("b.dem"), b"HLDEMO two");
    let others = [gone_from(&scratch, &old.join("b.dem"), b"HLDEMO one")];
    let ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    assert_eq!(
        candidates(&locate_missing_demos(&ask, &mut |_| {})),
        vec![None]
    );
}

#[test]
fn the_same_place_wins_over_a_copy_the_search_would_reach_first() {
    let scratch = Scratch::new("locate_same_place_first");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    demo_at(&new.join("b.dem"), b"HLDEMO b");
    demo_at(&new.join("sub/b.dem"), b"HLDEMO b");
    let others = [gone_from(&scratch, &old.join("sub/b.dem"), b"HLDEMO b")];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.search_dirs = vec![new.clone()];
    let found = locate_missing_demos(&ask, &mut |_| {});
    assert_eq!(
        same_path_key(found[0].candidate.as_deref().unwrap()),
        same_path_key(&new.join("sub/b.dem").to_string_lossy())
    );
}

#[test]
fn the_moved_roots_leave_out_the_folders_both_paths_end_in() {
    let place = |from: &str, to: &str, path: &str| {
        MovedRoots::of(&MovedFile {
            from: from.into(),
            to: to.into(),
        })
        .and_then(|r| r.place_of(path))
        .map(|p| p.to_string_lossy().replace('\\', "/"))
    };
    // The drive letter changed.
    assert_eq!(
        place(
            "G:/Demos/2025/a.dem",
            "H:/demos/2025/a.dem",
            "g:/demos/2024/b.dem"
        )
        .as_deref(),
        Some("H:/demos/2024/b.dem")
    );
    // The folder was renamed: only what was in it follows.
    let renamed = ("G:/demos/old/a.dem", "G:/demos/new/a.dem");
    assert_eq!(
        place(renamed.0, renamed.1, "G:/demos/old/sub/b.dem").as_deref(),
        Some("G:/demos/new/sub/b.dem")
    );
    assert_eq!(place(renamed.0, renamed.1, "G:/demos/older/b.dem"), None);
    // The demo was renamed where it is: nothing moved.
    assert_eq!(
        place("G:/demos/a.dem", "G:/demos/a2.dem", "G:/demos/b.dem"),
        None
    );
}

/// Marks `path` offline, as a cloud drive does a file whose data isn't on
/// this PC.
#[cfg(windows)]
fn mark_offline(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn SetFileAttributesW(file_name: *const u16, attributes: u32) -> i32;
    }
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated path that outlives the call.
    assert_ne!(
        unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_OFFLINE) },
        0
    );
}

#[cfg(windows)]
#[test]
fn an_online_only_file_is_not_read_and_the_answer_says_so() {
    let scratch = Scratch::new("locate_online_only");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    demo_at(&new.join("b.dem"), b"HLDEMO b");
    mark_offline(&new.join("b.dem"));
    let others = [
        gone_from(&scratch, &old.join("b.dem"), b"HLDEMO b"),
        gone_from(&scratch, &old.join("c.dem"), b"HLDEMO another size"),
    ];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.search_dirs = vec![new.clone()];
    let found = locate_missing_demos(&ask, &mut |_| {});
    assert_eq!(candidates(&found), vec![None, None]);
    assert!(found[0].online_only);
    assert!(!found[1].online_only);
    // One the user picked by hand is read.
    let picked = KnownDemo {
        cut_off: false,
        path: new.join("b.dem").to_string_lossy().into_owned(),
        ..others[0].clone()
    };
    assert_eq!(match_files(&[picked]), vec![FileMatch::Same]);
}

#[test]
fn a_file_is_the_same_different_or_unreadable() {
    let scratch = Scratch::new("match_files");
    let same = demo_at(&scratch.path().join("same.dem"), b"HLDEMO same");
    let changed = demo_at(&scratch.path().join("changed.dem"), b"HLDEMO one");
    std::fs::write(&changed.path, b"HLDEMO two").unwrap();
    let gone = gone_from(&scratch, &scratch.path().join("gone.dem"), b"HLDEMO gone");
    assert_eq!(
        match_files(&[same, changed, gone]),
        vec![FileMatch::Same, FileMatch::Different, FileMatch::Unreadable]
    );
}

/// #1972: the same size and first 64 KB, and another end.
#[test]
fn a_damaged_copy_is_not_offered_and_a_whole_one_beside_it_is() {
    let scratch = Scratch::new("locate_damaged");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (whole, damaged) = whole_and_damaged();
    let row = gone_from(&scratch, &old.join("match.dem"), &whole);
    for bytes in &damaged {
        // Under the demo's own name, which a whole copy would win with.
        demo_at(&new.join("match.dem"), bytes);
        let ask = request(std::slice::from_ref(&row), std::slice::from_ref(&new));
        let located = locate_with_cloud(&ask, &mut |_| false);
        assert_eq!(candidates(&located.missing), vec![None]);
        assert_eq!(located.ends_differ, 1);
        // For the page, which says why it isn't offered.
        assert!(located.missing[0].ends_differ);
    }
    demo_at(&new.join("sub").join("renamed.dem"), &whole);
    let found = locate(&[row], std::slice::from_ref(&new), &mut |_| {});
    assert_eq!(
        candidates(&found),
        vec![text(&new.join("sub").join("renamed.dem"))]
    );
    assert!(!found[0].ends_differ, "the whole one is what counts");
}

/// Each demo of a folder that moved finds its own file, and the search ends
/// once it has them all, without reading the folders after.
#[test]
fn a_whole_folder_of_moved_demos_is_found_and_the_search_ends_there() {
    let scratch = Scratch::new("locate_many");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let content = |i: usize| format!("HLDEMO demo number {i:04}");
    let rows: Vec<KnownDemo> = (0..200)
        .map(|i| {
            gone_from(
                &scratch,
                &old.join(format!("{i}.dem")),
                content(i).as_bytes(),
            )
        })
        .collect();
    for i in 0..200 {
        demo_at(&new.join(format!("{i}.dem")), content(i).as_bytes());
    }
    // Copies the search would read next, had it not enough.
    demo_at(&new.join("sub").join("0.dem"), content(0).as_bytes());
    let located = locate_with_cloud(&request(&rows, std::slice::from_ref(&new)), &mut |_| false);
    let expected: Vec<_> = (0..200)
        .map(|i| text(&new.join(format!("{i}.dem"))))
        .collect();
    assert_eq!(candidates(&located.missing), expected);
    assert_eq!(located.files_read, 200);
}

#[test]
fn a_damaged_copy_at_the_same_place_is_not_offered_and_is_counted_once() {
    let scratch = Scratch::new("locate_damaged_place");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (whole, [damaged, _]) = whole_and_damaged();
    demo_at(&new.join("b.dem"), &damaged);
    let others = [gone_from(&scratch, &old.join("b.dem"), &whole)];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.search_dirs = vec![new.clone()];
    let located = locate_with_cloud(&ask, &mut |_| false);
    assert_eq!(candidates(&located.missing), vec![None]);
    assert_eq!(located.ends_differ, 1);
    assert!(located.missing[0].ends_differ);
}

/// A project saved before ends were keeps the rule it had.
#[test]
fn a_row_with_no_saved_end_goes_by_its_key_alone() {
    let scratch = Scratch::new("locate_no_end");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (whole, [damaged, _]) = whole_and_damaged();
    let row = with_no_end(gone_from(&scratch, &old.join("match.dem"), &whole));
    let copy = demo_at(&new.join("match.dem"), &damaged);
    let found = locate(
        std::slice::from_ref(&row),
        std::slice::from_ref(&new),
        &mut |_| {},
    );
    assert_eq!(candidates(&found), vec![text(&new.join("match.dem"))]);
    let picked = KnownDemo {
        path: copy.path,
        ..row
    };
    assert_eq!(match_files(&[picked]), vec![FileMatch::Same]);
}

/// The row from an older project takes either file; the other row only the
/// whole one, so it must not lose it to the first.
#[test]
fn a_row_with_a_saved_end_chooses_before_one_without() {
    let scratch = Scratch::new("locate_end_first");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (whole, [damaged, _]) = whole_and_damaged();
    let rows = [
        with_no_end(gone_from(&scratch, &old.join("a.dem"), &whole)),
        gone_from(&scratch, &old.join("x.dem"), &whole),
    ];
    demo_at(&new.join("a.dem"), &whole);
    demo_at(&new.join("b.dem"), &damaged);
    let found = locate(&rows, std::slice::from_ref(&new), &mut |_| {});
    assert_eq!(
        candidates(&found),
        vec![text(&new.join("b.dem")), text(&new.join("a.dem"))]
    );
}

#[test]
fn a_picked_damaged_copy_is_told_from_the_demo_and_from_another() {
    let scratch = Scratch::new("match_damaged");
    let (whole, damaged) = whole_and_damaged();
    let row = demo_at(&scratch.path().join("whole.dem"), &whole);
    assert_eq!(row.compare(Path::new(&row.path)), FileMatch::Same);
    for bytes in &damaged {
        let copy = scratch.path().join("copy.dem");
        std::fs::write(&copy, bytes).unwrap();
        assert_eq!(row.compare(&copy), FileMatch::DifferentEnd);
    }
    let other = demo_at(&scratch.path().join("other.dem"), b"HLDEMO other");
    assert_eq!(row.compare(Path::new(&other.path)), FileMatch::Different);
}

/// #2059: a copy that stopped at its full size has the whole demo's key. A row
/// that says only that its file was cut off isn't of the whole one.
#[test]
fn a_whole_demo_is_not_the_cut_off_copy_a_row_was_scanned_from() {
    let scratch = Scratch::new("locate_cut_off");
    let new = scratch.path().join("new");
    let (_, whole) = both_protocols();
    let mut stopped = whole.clone();
    stopped[whole.len() / 2..].fill(0);
    let row = KnownDemo {
        cut_off: true,
        ..with_no_end(gone_from(
            &scratch,
            &scratch.path().join("old/a.dem"),
            &stopped,
        ))
    };
    demo_at(&new.join("a.dem"), &whole);
    assert_eq!(row.compare(&new.join("a.dem")), FileMatch::DifferentEnd);
    let look = |row: &KnownDemo| {
        locate(
            std::slice::from_ref(row),
            std::slice::from_ref(&new),
            &mut |_| {},
        )
    };
    let found = look(&row);
    assert_eq!(candidates(&found), vec![None]);
    assert!(found[0].ends_differ);
    demo_at(&new.join("b.dem"), &stopped);
    assert_eq!(row.compare(&new.join("b.dem")), FileMatch::Same);
    assert_eq!(candidates(&look(&row)), vec![text(&new.join("b.dem"))]);
    // One that says nothing of its end goes by the key, as before.
    let older = KnownDemo {
        cut_off: false,
        ..row
    };
    assert_eq!(candidates(&look(&older)), vec![text(&new.join("a.dem"))]);
}

/// The page compares these words, and sends rows with no `file_tail`.
#[test]
fn what_the_page_sends_and_reads_keeps_its_spelling() {
    let words = serde_json::to_value([
        FileMatch::Same,
        FileMatch::Different,
        FileMatch::DifferentEnd,
        FileMatch::Unreadable,
    ])
    .unwrap();
    assert_eq!(
        words,
        serde_json::json!(["same", "different", "different_end", "unreadable"])
    );
    let row: KnownDemo =
        serde_json::from_str(r#"{"path":"D:/demos/a.dem","file_key":"1-00"}"#).unwrap();
    assert_eq!((row.file_tail, row.cut_off), (None, false));
}

#[test]
fn only_files_of_a_missing_demos_size_are_read() {
    let scratch = Scratch::new("locate_reads");
    let new = scratch.path().join("new");
    demo_at(&new.join("a.dem"), b"HLDEMO of another size");
    demo_at(&new.join("b.dem"), b"HLDEMO of yet another size");
    demo_at(&new.join("c.dem"), b"HLDEMO two");
    demo_at(&new.join("d.dem"), b"HLDEMO one");
    let row = gone_from(&scratch, &scratch.path().join("old/x.dem"), b"HLDEMO one");
    let located = locate_with_cloud(&request(&[row], std::slice::from_ref(&new)), &mut |_| false);
    assert_eq!(candidates(&located.missing), vec![text(&new.join("d.dem"))]);
    assert_eq!(located.files_read, 2, "c.dem and d.dem");
}

#[test]
fn a_file_another_row_uses_is_not_taken_at_the_same_place() {
    let scratch = Scratch::new("locate_same_place_taken");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    demo_at(&new.join("b.dem"), b"HLDEMO b");
    let others = [gone_from(&scratch, &old.join("b.dem"), b"HLDEMO b")];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.taken = vec![new.join("b.dem").to_string_lossy().into_owned()];
    let found = locate_missing_demos(&ask, &mut |_| {});
    assert_eq!(candidates(&found), vec![None]);
}

#[test]
fn a_file_settled_at_the_same_place_is_not_given_to_a_second_row() {
    let scratch = Scratch::new("locate_same_place_once");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    demo_at(&new.join("b.dem"), b"HLDEMO b");
    let others = [
        gone_from(&scratch, &old.join("b.dem"), b"HLDEMO b"),
        // The same demo under another name: nothing is at its place.
        gone_from(&scratch, &old.join("b2.dem"), b"HLDEMO b"),
    ];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.search_dirs = vec![new.clone()];
    let found = locate_missing_demos(&ask, &mut |_| {});
    assert!(found[0].candidate.is_some());
    assert_eq!(found[1].candidate, None);
}

#[test]
fn a_file_in_the_cloud_is_not_read_whatever_marks_it_so() {
    let scratch = Scratch::new("locate_cloud");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    demo_at(&new.join("b.dem"), b"HLDEMO b");
    let others = [gone_from(&scratch, &old.join("b.dem"), b"HLDEMO b")];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.search_dirs = vec![new.clone()];
    let located = locate_with_cloud(&ask, &mut |_| true);
    assert_eq!(candidates(&located.missing), vec![None]);
    assert!(located.missing[0].online_only);
    assert_eq!(located.files_read, 0);
    // Both steps came across it: it is one file.
    assert_eq!(located.files_left_unread, 1);
}

#[test]
fn a_file_both_steps_come_across_is_read_once_and_still_found_for_another_row() {
    let scratch = Scratch::new("locate_read_once");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    // Two demos of one size whose names were swapped on the way.
    demo_at(&new.join("b.dem"), b"HLDEMO c");
    demo_at(&new.join("c.dem"), b"HLDEMO b");
    let others = [
        gone_from(&scratch, &old.join("b.dem"), b"HLDEMO b"),
        gone_from(&scratch, &old.join("c.dem"), b"HLDEMO c"),
    ];
    let mut ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    ask.search_dirs = vec![new.clone()];
    let located = locate_with_cloud(&ask, &mut |_| false);
    assert_eq!(
        candidates(&located.missing),
        vec![text(&new.join("c.dem")), text(&new.join("b.dem"))]
    );
    assert_eq!(located.files_read, 2);
}

/// Look again after the cloud files were made available offline: they are in a
/// folder beside the located demo's, which only the same place leads to.
#[test]
fn a_sibling_folder_is_found_again_only_through_the_located_demo() {
    let scratch = Scratch::new("locate_sibling");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    demo_at(&new.join("2024/b.dem"), b"HLDEMO b");
    let others = [gone_from(&scratch, &old.join("2024/b.dem"), b"HLDEMO b")];
    std::fs::create_dir_all(new.join("2025")).unwrap();
    let mut ask = after_locating(&old.join("2025/a.dem"), &new.join("2025/a.dem"), &others);
    ask.search_dirs = vec![new.join("2025"), old.join("2024")];
    assert!(
        locate_missing_demos(&ask, &mut |_| {})[0]
            .candidate
            .is_some()
    );
    ask.moved = None;
    assert_eq!(locate_missing_demos(&ask, &mut |_| {})[0].candidate, None);
}

#[test]
fn the_same_place_step_says_how_far_it_is() {
    let scratch = Scratch::new("locate_same_place_progress");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let others = [
        gone_from(&scratch, &old.join("b.dem"), b"HLDEMO b"),
        gone_from(&scratch, &old.join("c.dem"), b"HLDEMO c"),
    ];
    let ask = after_locating(&old.join("a.dem"), &new.join("a.dem"), &others);
    let mut said = Vec::new();
    locate_missing_demos(&ask, &mut |p| said.push(p));
    assert_eq!(
        said,
        vec![
            LocateProgress::Searching { missing: 2 },
            LocateProgress::SamePlace { done: 0, total: 2 },
            LocateProgress::SamePlace { done: 1, total: 2 },
            LocateProgress::SamePlace { done: 2, total: 2 },
        ]
    );
}

#[cfg(windows)]
#[test]
fn a_bare_drive_is_searched_from_its_top_folder() {
    assert_eq!(rooted(Path::new("H:")).as_os_str(), r"H:\");
    for same in [r"H:\", r"H:\x", r"\\nas\share", r"\\nas\share\x", "x"] {
        assert_eq!(rooted(Path::new(same)).as_os_str(), same);
    }
}

#[cfg(windows)]
#[test]
fn a_search_of_a_drives_top_folder_gets_the_whole_path() {
    // What the page sends for a demo located at a drive's top folder.
    let here = std::env::current_dir().unwrap();
    let drive = here.to_string_lossy()[..2].to_owned();
    let ask = request(&[], &[PathBuf::from(&drive)]);
    assert_eq!(
        search_folders(&ask, &mut FilePresence::new()),
        vec![PathBuf::from(format!(r"{drive}\"))]
    );
}

/// The fixture, and the same recording as protocol 47 (#1553).
fn both_protocols() -> (Vec<u8>, Vec<u8>) {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    let p48 = std::fs::read(fixture).unwrap();
    let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
    (p47, p48)
}

#[test]
fn a_demo_converted_from_protocol_47_is_still_the_one_that_was_scanned() {
    let scratch = Scratch::new("locate_protocol");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (p47, p48) = both_protocols();
    let row = gone_from(&scratch, &old.join("a.dem"), &p47);
    demo_at(&new.join("moved.dem"), &p48);
    let picked = KnownDemo {
        cut_off: false,
        path: new.join("moved.dem").to_string_lossy().into_owned(),
        ..row.clone()
    };
    assert_eq!(match_files(&[picked]), vec![FileMatch::Same]);
    let found = locate(
        std::slice::from_ref(&row),
        std::slice::from_ref(&new),
        &mut |_| {},
    );
    assert_eq!(candidates(&found), vec![text(&new.join("moved.dem"))]);
    // At the same place too.
    demo_at(&new.join("a.dem"), &p48);
    let ask = after_locating(&old.join("z.dem"), &new.join("z.dem"), &[row]);
    assert!(
        locate_missing_demos(&ask, &mut |_| {})[0]
            .candidate
            .is_some()
    );
}

#[test]
fn one_file_is_offered_once_to_rows_scanned_in_either_protocol() {
    let scratch = Scratch::new("locate_protocol_once");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (p47, p48) = both_protocols();
    let rows = [
        gone_from(&scratch, &old.join("a.dem"), &p47),
        gone_from(&scratch, &old.join("b.dem"), &p48),
    ];
    demo_at(&new.join("b.dem"), &p47);
    let found = locate(&rows, std::slice::from_ref(&new), &mut |_| {});
    assert_eq!(candidates(&found), vec![None, text(&new.join("b.dem"))]);
}

#[test]
fn a_copy_in_each_protocol_goes_to_a_row_each() {
    let scratch = Scratch::new("locate_protocol_each");
    let (old, new) = (scratch.path().join("old"), scratch.path().join("new"));
    let (p47, p48) = both_protocols();
    let rows = [
        gone_from(&scratch, &old.join("a.dem"), &p47),
        gone_from(&scratch, &old.join("b.dem"), &p47),
    ];
    demo_at(&new.join("a.dem"), &p47);
    demo_at(&new.join("b.dem"), &p48);
    let found = locate(&rows, std::slice::from_ref(&new), &mut |_| {});
    assert_eq!(
        candidates(&found),
        vec![text(&new.join("a.dem")), text(&new.join("b.dem"))]
    );
}

/// A demo moved from `old` to `new` with an analyzer cache entry made at
/// `old` under `root`, and the row the move makes.
fn moved_with_entry(root: &Path, old: &Path, new: &Path, content: &[u8]) -> RelocatedDemo {
    let demo = demo_at(old, content);
    let info = analysis::cache::FileInfo::of(old).unwrap();
    analysis::cache::store(
        root,
        old,
        &analysis::cache::DemoRead::now(old, &info).unwrap(),
        &analysis::Analysis::default(),
    )
    .unwrap();
    std::fs::rename(old, new).unwrap();
    RelocatedDemo {
        from: demo.path,
        to: new.to_string_lossy().into_owned(),
        file_key: demo.file_key,
        file_tail: demo.file_tail,
        cut_off: demo.cut_off,
    }
}

#[test]
fn a_relocated_demos_cache_entry_follows_it_when_its_key_matches() {
    let scratch = Scratch::new("follow_cache");
    let root = scratch.path().join("cache");
    let moved = moved_with_entry(
        &root,
        &scratch.path().join("x.dem"),
        &scratch.path().join("y.dem"),
        b"a demo that moved",
    );
    assert_eq!(follow_cache_entries_in(&root, &[moved]), 1);
    assert!(analysis::cache::is_fresh(
        &root,
        &scratch.path().join("y.dem")
    ));
}

/// A damaged copy picked by hand all the same: the entry is of the whole demo.
#[test]
fn a_relocated_demo_whose_file_ends_differently_keeps_no_entry() {
    let scratch = Scratch::new("follow_cache_end");
    let root = scratch.path().join("cache");
    let new = scratch.path().join("y.dem");
    let (whole, [damaged, _]) = whole_and_damaged();
    let moved = moved_with_entry(&root, &scratch.path().join("x.dem"), &new, &whole);
    std::fs::write(&new, &damaged).unwrap();
    assert_eq!(follow_cache_entries_in(&root, &[moved]), 0);
    assert!(!analysis::cache::is_fresh(&root, &new));
}

/// #2059: the entry is of the cut-off copy, and the row says only that.
#[test]
fn a_cut_off_demos_cache_entry_does_not_go_to_the_whole_demo() {
    let scratch = Scratch::new("follow_cache_cut_off");
    let root = scratch.path().join("cache");
    let new = scratch.path().join("y.dem");
    let (_, whole) = both_protocols();
    let mut stopped = whole.clone();
    stopped[whole.len() / 2..].fill(0);
    let moved = RelocatedDemo {
        file_tail: None,
        cut_off: true,
        ..moved_with_entry(&root, &scratch.path().join("x.dem"), &new, &stopped)
    };
    std::fs::write(&new, &whole).unwrap();
    assert_eq!(
        follow_cache_entries_in(&root, std::slice::from_ref(&moved)),
        0
    );
    std::fs::write(&new, &stopped).unwrap();
    assert_eq!(follow_cache_entries_in(&root, &[moved]), 1);
}

#[test]
fn a_relocated_demo_whose_file_has_another_key_keeps_no_entry() {
    let scratch = Scratch::new("follow_cache_other");
    let root = scratch.path().join("cache");
    let mut moved = moved_with_entry(
        &root,
        &scratch.path().join("x.dem"),
        &scratch.path().join("y.dem"),
        b"a demo that moved",
    );
    moved.file_key = "17-0000000000000000".into();
    assert_eq!(follow_cache_entries_in(&root, &[moved.clone()]), 0);
    moved.file_key.clear();
    assert_eq!(follow_cache_entries_in(&root, &[moved]), 0);
    assert!(!analysis::cache::is_fresh(
        &root,
        &scratch.path().join("y.dem")
    ));
}
