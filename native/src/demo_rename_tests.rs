use super::*;
use crate::test_support::Scratch;

fn player(client_id: Option<u8>, name: &str, team: Option<Team>) -> PlayerFacts<'_> {
    PlayerFacts {
        client_id,
        name,
        steam_id: None,
        team,
        kills: 7,
        deaths: 3,
        score_from_before: false,
    }
}

#[test]
fn listed_demos_get_their_match_and_an_unread_one_gets_none() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    let (_, mut analysis) = crate::run_analyzer_with_progress(&PathBuf::from(fixture), |_, _| {})
        .expect("fixture parses");
    let mut facts = vec![
        facts_from(Path::new(fixture), &analysis),
        DemoFacts {
            path: "C:/demos/broken.dem".into(),
            error: Some("no frames".into()),
            ..DemoFacts::default()
        },
    ];
    let size = std::fs::metadata(fixture).unwrap().len();
    assert_eq!(facts[0].size_bytes, Some(size));
    assert!(!facts[0].score_from_before);
    // The recorder had kills when the recording started.
    for player in &mut analysis.state.players {
        player.has_pre_demo_activity = true;
    }
    assert!(facts_from(Path::new(fixture), &analysis).score_from_before);
    analysis::trim_for_grouping(&mut analysis);
    apply_grouping(&mut facts, &[Some(analysis), None]);
    assert_eq!(facts[0].match_number, Some(1));
    // One bot game alone: nothing says which half.
    assert_eq!(facts[0].half, None);
    assert_eq!(facts[1].match_number, None);
}

#[test]
fn the_recorder_is_the_player_in_the_pov_slot() {
    let players = [
        player(Some(1), "other", Some(Team::Axis)),
        player(None, "left", Some(Team::Allies)),
        player(Some(4), "me", Some(Team::Allies)),
    ];
    assert_eq!(recorder(Some(4), &players).unwrap().name, "me");
    // A slot nobody connected holds, and an HLTV demo's missing slot.
    assert_eq!(recorder(Some(9), &players), None);
    assert_eq!(recorder(None, &players), None);
}

#[test]
fn the_recorders_steam_id_is_kept_when_the_demo_has_one() {
    let mut me = player(Some(4), "me", Some(Team::Allies));
    me.steam_id = analysis::steam_id_of("76561197961831029");
    assert_eq!(
        recorder(Some(4), &[me]).unwrap().steam_id.as_deref(),
        Some("76561197961831029")
    );
    // A bot's or a LAN server's id names nobody.
    assert_eq!(analysis::steam_id_of("PLAYER_3"), None);
}

/// `teams` counts a recorder who ended as a spectator on the side they played,
/// and the name's own side has to be one of those.
#[test]
fn a_recorder_who_ends_as_a_spectator_keeps_their_side() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ));
    let mut analysis = Analysis::try_from_bytes(&std::fs::read(path).unwrap()).unwrap();
    let before = facts_from(path, &analysis).side;
    assert!(before.is_some());
    for player in &mut analysis.state.players {
        player.team = Some(Team::Spectators);
    }
    assert_eq!(facts_from(path, &analysis).side, before);
}

#[test]
fn allies_read_british_on_a_british_map() {
    assert_eq!(side_name(&Team::Allies, false), Some("Allies"));
    assert_eq!(side_name(&Team::Allies, true), Some("British"));
    assert_eq!(side_name(&Team::Axis, true), Some("Axis"));
    assert_eq!(side_name(&Team::Spectators, false), None);
}

fn pair(dir: &Path, from: &str, to: &str) -> RenamePair {
    RenamePair {
        from: dir.join(from).to_string_lossy().to_string(),
        to: dir.join(to).to_string_lossy().to_string(),
    }
}

/// [`pair`] as the log holds it; the demo isn't there, so it has no size.
fn logged(dir: &Path, from: &str, to: &str) -> LoggedRename {
    LoggedRename::of(pair(dir, from, to))
}

#[test]
fn a_batch_renames_logs_and_undoes() {
    let dir = Scratch::new("demo_rename_batch");
    let logs = dir.join("logs");
    std::fs::write(dir.join("a.dem"), b"aaaa").unwrap();
    std::fs::write(dir.join("b.dem"), b"bb").unwrap();

    let outcome = apply(
        &[
            pair(&dir, "a.dem", "me_v_them.dem"),
            pair(&dir, "b.dem", "b.dem"),
        ],
        &logs,
        &dir.join("p47"),
    );
    assert_eq!(outcome.renamed, vec![pair(&dir, "a.dem", "me_v_them.dem")]);
    assert!(outcome.failed.is_empty());
    assert_eq!(std::fs::read(dir.join("me_v_them.dem")).unwrap(), b"aaaa");
    assert!(!dir.join("a.dem").exists());

    let batch = undoable(&logs).unwrap();
    assert_eq!(batch.count, 1);
    assert_eq!(batch.folders, [dir.to_string_lossy()], "#2273");
    assert_eq!(Some(batch.log.clone()), outcome.log);

    let undone = undo_last(&logs, &dir.join("p47"));
    assert_eq!(undone.renamed, vec![pair(&dir, "me_v_them.dem", "a.dem")]);
    assert!(dir.join("a.dem").exists());
    assert_eq!(undoable(&logs), None);
    // Nothing left to undo is not an error.
    assert_eq!(undo_last(&logs, &dir.join("p47")), RenameOutcome::default());
}

/// #2273: Undo's tooltip names each folder once, in the order of the renames.
#[test]
fn the_undo_names_each_folder_once() {
    let dir = Scratch::new("demo_rename_folders");
    let logs = dir.join("logs");
    std::fs::create_dir(dir.join("sub")).unwrap();
    let mut pairs = Vec::new();
    for (from, to) in [
        ("a.dem", "x.dem"),
        ("sub/b.dem", "sub/y.dem"),
        ("c.dem", "z.dem"),
    ] {
        std::fs::write(dir.join(from), b"a").unwrap();
        pairs.push(pair(&dir, from, to));
    }
    assert_eq!(apply(&pairs, &logs, &dir.join("p47")).renamed.len(), 3);
    let folder = |p: &Path| p.to_string_lossy().into_owned();
    assert_eq!(
        undoable(&logs).unwrap().folders,
        [folder(&dir), folder(&dir.join("sub"))]
    );
}

#[test]
fn apply_and_undo_count_every_file_they_try() {
    let dir = Scratch::new("demo_rename_counts");
    let logs = dir.join("logs");
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    std::fs::write(dir.join("taken.dem"), b"t").unwrap();
    let mut counts = Vec::new();
    let outcome = apply_reporting(
        &[
            pair(&dir, "a.dem", "x.dem"),
            // Left alone: not a rename, so not counted.
            pair(&dir, "b.dem", "b.dem"),
            // Refused (never replaces a file), but still counted.
            pair(&dir, "b.dem", "taken.dem"),
        ],
        &logs,
        &dir.join("p47"),
        &mut |done, total| counts.push((done, total)),
    );
    assert_eq!(outcome.renamed.len(), 1);
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(counts, vec![(1, 2), (2, 2)]);

    let mut counts = Vec::new();
    undo_last_reporting(&logs, &dir.join("p47"), &mut |done, total| {
        counts.push((done, total))
    });
    assert_eq!(counts, vec![(1, 1)]);
    assert!(dir.join("a.dem").exists());
}

/// The Undo log is saved as the batch goes, not once it ends, so a batch
/// cut off partway (Studio closed, a crash) keeps the Undo for the renames
/// it did; the batch still has one log (#1945).
#[test]
fn a_batch_cut_off_partway_keeps_the_undo_for_the_renames_done() {
    let dir = Scratch::new("demo_rename_log_each");
    let logs = dir.join("logs");
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    std::fs::write(dir.join("taken.dem"), b"t").unwrap();
    let mut on_disk = Vec::new();
    apply_reporting(
        &[
            pair(&dir, "a.dem", "x.dem"),
            // Refused (never replaces a file): the log keeps the first.
            pair(&dir, "b.dem", "taken.dem"),
            pair(&dir, "b.dem", "y.dem"),
        ],
        &logs,
        &dir.join("p47"),
        &mut |_, _| on_disk.push(undoable(&logs).map(|b| b.count)),
    );
    assert_eq!(on_disk, vec![Some(1), Some(1), Some(2)]);
    assert_eq!(std::fs::read_dir(&logs).unwrap().count(), 1);
    let undone = undo_last(&logs, &dir.join("p47"));
    assert_eq!(undone.renamed.len(), 2, "{undone:?}");
    assert!(dir.join("a.dem").exists() && dir.join("b.dem").exists());
}

/// Every rename of a batch is in its Undo log as soon as it is done, however
/// fast the batch goes, without rewriting the whole log each time: the first
/// writes the log, the rest add a line to its journal, and the end writes
/// the log whole and lets the journal go (#1945; a test cut a batch that
/// saved every half second off with 38 renames unsaved).
#[test]
fn every_rename_is_in_the_undo_log_as_it_is_done_and_the_journal_goes_at_the_end() {
    let dir = Scratch::new("demo_rename_log_journal");
    let logs = dir.join("logs");
    let pairs: Vec<RenamePair> = (0..60)
        .map(|i| {
            std::fs::write(dir.join(format!("d{i}.dem")), b"d").unwrap();
            pair(&dir, &format!("d{i}.dem"), &format!("r{i}.dem"))
        })
        .collect();
    let mut on_disk = Vec::new();
    let mut journal_lines = Vec::new();
    let outcome = apply_reporting(&pairs, &logs, &dir.join("p47"), &mut |_, _| {
        on_disk.push(undoable(&logs).map(|b| b.count));
        let log = undoable(&logs).map(|b| PathBuf::from(b.log)).unwrap();
        journal_lines.push(read_journal(&journal_of(&log)).len());
    });
    assert_eq!(on_disk, (1..=60).map(Some).collect::<Vec<_>>());
    // The log file itself holds the first rename; the journal the rest.
    assert_eq!(journal_lines, (0..60).collect::<Vec<_>>());
    assert_eq!(undoable(&logs).map(|b| b.count), Some(60));
    assert_eq!(outcome.renamed.len(), 60);
    assert_eq!(std::fs::read_dir(&logs).unwrap().count(), 1);
}

/// A batch cut off before its end (Studio closed mid-batch) leaves its log
/// and journal, and Undo puts back every rename in both, then lets the
/// journal go (#1945). A line torn by the cut is skipped.
#[test]
fn undo_after_a_batch_cut_off_puts_back_the_journals_renames_too() {
    let dir = Scratch::new("demo_rename_journal_cut_off");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    for name in ["a.dem", "b.dem", "c.dem"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let mut batch = BatchLog::new(&logs);
    for (from, to) in [("a.dem", "x.dem"), ("b.dem", "y.dem"), ("c.dem", "z.dem")] {
        std::fs::rename(dir.join(from), dir.join(to)).unwrap();
        batch.renamed(logged(&dir, from, to));
    }
    let log = batch.path.clone().unwrap();
    // Cut off: no finish, and half a line from a write the cut stopped.
    drop(batch);
    let journal = journal_of(&log);
    let mut torn = std::fs::read(&journal).unwrap();
    torn.extend_from_slice(b"{\"from\":\"half");
    std::fs::write(&journal, torn).unwrap();
    assert_eq!(undoable(&logs).map(|b| b.count), Some(3));
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed.len(), 3, "{undone:?}");
    assert!(
        ["a.dem", "b.dem", "c.dem"]
            .iter()
            .all(|n| dir.join(n).exists())
    );
    assert!(!journal.exists());
    assert_eq!(undoable(&logs), None);
}

/// An Undo taken while a batch runs (another Studio open on the PC) is not
/// overwritten by the batch's end (`finish`): the renames since go to a new log,
/// and the next Undo puts back only those (#1945).
#[test]
fn an_undo_taken_mid_batch_is_not_overwritten() {
    let dir = Scratch::new("demo_rename_undo_mid_batch");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    let mut undone_mid = None;
    apply_reporting(
        &[pair(&dir, "a.dem", "x.dem"), pair(&dir, "b.dem", "y.dem")],
        &logs,
        &records,
        &mut |done, _| {
            if done == 1 {
                undone_mid = Some(undo_last(&logs, &records));
            }
        },
    );
    let undone_mid = undone_mid.unwrap();
    assert_eq!(undone_mid.renamed, vec![pair(&dir, "x.dem", "a.dem")]);
    assert_eq!(undoable(&logs).map(|b| b.count), Some(1));
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed, vec![pair(&dir, "y.dem", "b.dem")]);
    assert!(undone.failed.is_empty(), "{undone:?}");
    assert!(dir.join("a.dem").exists() && dir.join("b.dem").exists());
    assert_eq!(undoable(&logs), None);
}

/// An Undo takes the journal aside before it reads it, so a line a batch in
/// another Studio adds meanwhile goes to a new journal, which the Undo does
/// not read and the batch's end keeps (#1945).
#[test]
fn a_journal_taken_aside_leaves_later_lines_to_a_new_journal() {
    let dir = Scratch::new("demo_rename_journal_taken");
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let log = write_log(
        &logs,
        &RenameLog {
            created_unix_secs: 1,
            renames: vec![logged(&dir, "a.dem", "x.dem")],
            undone: false,
            retrying: false,
            folded: Vec::new(),
        },
    )
    .unwrap();
    append_to_journal(&journal_of(&log), &[logged(&dir, "b.dem", "y.dem")]).unwrap();
    let taken = take_journal(&log).unwrap().unwrap();
    append_to_journal(&journal_of(&log), &[logged(&dir, "c.dem", "z.dem")]).unwrap();
    assert_eq!(
        read_log_without_live_journal(&log).unwrap().renames,
        vec![
            logged(&dir, "a.dem", "x.dem"),
            logged(&dir, "b.dem", "y.dem")
        ]
    );
    assert_eq!(
        read_journal(&journal_of(&log)),
        vec![logged(&dir, "c.dem", "z.dem")]
    );
    assert_eq!(taken_journals(&log), vec![taken]);
}

/// A journal write that failed partway (a full disk, a network folder that
/// dropped) leaves a torn line with no newline; the next write starts on a
/// line of its own, so its first rename is still read (#1945 review).
#[test]
fn a_torn_journal_line_does_not_swallow_the_next_write() {
    let dir = Scratch::new("demo_rename_journal_torn_write");
    let journal = dir.join("rename_1_000.journal");
    std::fs::write(&journal, b"{\"from\":\"a").unwrap();
    let next = logged(&dir, "b.dem", "y.dem");
    append_to_journal(&journal, std::slice::from_ref(&next)).unwrap();
    assert_eq!(read_journal(&journal), vec![next]);
}

/// A batch's end that can't take its journal aside (another program holds
/// it open without letting it move) leaves the log and journal as they are,
/// so the Undo still counts each rename once (#1945 review).
#[cfg(windows)]
#[test]
fn a_batch_end_that_cannot_take_the_journal_aside_counts_each_rename_once() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_journal_held_at_end");
    let logs = dir.join("logs");
    let renames = [("a.dem", "x.dem"), ("b.dem", "y.dem"), ("c.dem", "z.dem")];
    let mut batch = BatchLog::new(&logs);
    for (from, to) in renames {
        std::fs::write(dir.join(from), from).unwrap();
        std::fs::rename(dir.join(from), dir.join(to)).unwrap();
        batch.renamed(logged(&dir, from, to));
    }
    let log = batch.path.clone().unwrap();
    // Readable, but not movable: a sharing violation.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(journal_of(&log))
        .unwrap();
    assert_eq!(batch.finish(), (Some(log), 0));
    assert_eq!(undoable(&logs).map(|b| b.count), Some(renames.len()));
    drop(held);
    assert_eq!(undoable(&logs).map(|b| b.count), Some(renames.len()));
}

/// A journal another program holds from before the batch's last rename to
/// past its end can be neither added to nor taken aside: the renames it
/// could not take go in a log of their own, so every rename keeps its Undo
/// (#1945 review).
#[cfg(windows)]
#[test]
fn a_journal_held_across_the_last_rename_keeps_its_undo_in_a_log_of_its_own() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_journal_held_last");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let renames = [("a.dem", "x.dem"), ("b.dem", "y.dem"), ("c.dem", "z.dem")];
    let mut batch = BatchLog::new(&logs);
    let mut held = None;
    for (i, (from, to)) in renames.into_iter().enumerate() {
        if i == 2 {
            // Readable, but neither movable nor writable: a sharing violation.
            let journal = journal_of(batch.path.as_ref().unwrap());
            held = Some(
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(journal)
                    .unwrap(),
            );
        }
        std::fs::write(dir.join(from), from).unwrap();
        std::fs::rename(dir.join(from), dir.join(to)).unwrap();
        batch.renamed(logged(&dir, from, to));
    }
    assert_eq!(batch.finish().1, 0);
    drop(held);
    let first = undo_last(&logs, &records);
    let second = undo_last(&logs, &records);
    assert_eq!(
        first.renamed.len() + second.renamed.len(),
        renames.len(),
        "{first:?} {second:?}"
    );
    for (from, _) in renames {
        assert!(dir.join(from).exists(), "{from}");
    }
    assert_eq!(undoable(&logs), None);
}

/// The same with no room for a log of their own: those renames have no Undo.
#[cfg(windows)]
#[test]
fn a_batch_whose_held_journal_and_own_log_both_fail_counts_the_rest() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_journal_and_log_fail");
    let logs = dir.join("logs");
    let mut batch = BatchLog::new(&logs);
    let mut held = None;
    for (i, (from, to)) in [("a.dem", "x.dem"), ("b.dem", "y.dem"), ("c.dem", "z.dem")]
        .into_iter()
        .enumerate()
    {
        if i == 2 {
            let log = batch.path.clone().unwrap();
            let mut options = std::fs::OpenOptions::new();
            held = options.read(true).share_mode(1).open(journal_of(&log)).ok();
            assert!(held.is_some());
            // A folder where the next log's temporary file goes.
            let next = log.to_str().unwrap().replace("_000.json", "_001.json");
            let tmp = format!("json.{}.tmp", std::process::id());
            std::fs::create_dir(Path::new(&next).with_extension(tmp)).unwrap();
        }
        std::fs::write(dir.join(to), from).unwrap();
        batch.renamed(logged(&dir, from, to));
    }
    assert_eq!(batch.finish().1, 1);
    drop(held);
    assert_eq!(undoable(&logs).map(|b| b.count), Some(2));
}

/// An Undo that can't take the batch's journal aside (another program holds
/// it open) puts nothing back and reports each rename with why, so the page
/// says so; the batch stays offered, and the next Undo puts it back (#1945
/// review).
#[cfg(windows)]
#[test]
fn an_undo_that_cannot_take_the_journal_aside_says_why_for_each_rename() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_journal_held_at_undo");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let renames = [("a.dem", "x.dem"), ("b.dem", "y.dem"), ("c.dem", "z.dem")];
    let mut batch = BatchLog::new(&logs);
    for (from, to) in renames {
        std::fs::write(dir.join(from), from).unwrap();
        std::fs::rename(dir.join(from), dir.join(to)).unwrap();
        batch.renamed(logged(&dir, from, to));
    }
    let log = batch.path.clone().unwrap();
    // Cut off: no finish, so the journal is still there.
    drop(batch);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(journal_of(&log))
        .unwrap();
    let refused = undo_last(&logs, &records);
    assert!(refused.renamed.is_empty(), "{refused:?}");
    assert_eq!(refused.failed.len(), renames.len(), "{refused:?}");
    assert!(
        refused
            .failed
            .iter()
            .all(|f| f.error == crate::messages::RENAME_UNDO_LOG_BUSY)
    );
    assert_eq!(undoable(&logs).map(|b| b.count), Some(renames.len()));
    assert!(dir.join("x.dem").exists());
    drop(held);
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed.len(), renames.len(), "{undone:?}");
    assert_eq!(undoable(&logs), None);
}

/// A taken journal the log names in `folded` (its removal failed after the
/// log was saved) is not read again, so its renames are never undone twice
/// (#1945).
#[test]
fn a_folded_journal_left_behind_is_not_read_again() {
    let dir = Scratch::new("demo_rename_journal_folded");
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let mut entry = RenameLog {
        created_unix_secs: 1,
        renames: vec![logged(&dir, "a.dem", "x.dem")],
        undone: false,
        retrying: true,
        folded: Vec::new(),
    };
    let log = write_log(&logs, &entry).unwrap();
    append_to_journal(&journal_of(&log), &[logged(&dir, "b.dem", "y.dem")]).unwrap();
    let taken = take_journal(&log).unwrap().unwrap();
    entry.folded.push(file_name(&taken));
    save_log(&log, &entry).unwrap();
    assert_eq!(
        read_log(&log).unwrap().renames,
        vec![logged(&dir, "a.dem", "x.dem")]
    );
    assert_eq!(undoable(&logs).map(|b| b.count), Some(1));
}

/// A log folder that can't be made leaves the batch without an Undo, and
/// renames the demos all the same; the activity log says why (#1945).
#[test]
fn a_log_folder_that_cannot_be_made_still_renames() {
    let dir = Scratch::new("demo_rename_log_folder_is_a_file");
    let logs = dir.join("logs");
    std::fs::write(&logs, b"not a folder").unwrap();
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    let outcome = apply(&[pair(&dir, "a.dem", "x.dem")], &logs, &dir.join("p47"));
    assert_eq!(outcome.renamed.len(), 1, "{outcome:?}");
    assert_eq!(outcome.log, None);
    assert!(dir.join("x.dem").exists());
}

#[test]
fn undo_reaches_the_batch_before_once_the_newest_is_undone() {
    let dir = Scratch::new("demo_rename_two_batches");
    let logs = dir.join("logs");
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    apply(&[pair(&dir, "a.dem", "b.dem")], &logs, &dir.join("p47"));
    apply(&[pair(&dir, "b.dem", "c.dem")], &logs, &dir.join("p47"));
    undo_last(&logs, &dir.join("p47"));
    assert!(dir.join("b.dem").exists());
    undo_last(&logs, &dir.join("p47"));
    assert!(dir.join("a.dem").exists());
}

#[test]
fn never_replaces_a_file_or_leaves_the_folder() {
    let dir = Scratch::new("demo_rename_refusals");
    let logs = dir.join("logs");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("taken.dem"), b"t").unwrap();

    let outcome = apply(
        &[
            pair(&dir, "a.dem", "taken.dem"),
            pair(&dir, "a.dem", "sub/a.dem"),
            pair(&dir, "a.dem", "a.txt"),
            pair(&dir, "a.dem", "what?.dem"),
            pair(&dir, "a.dem", "trailing.dem."),
            pair(&dir, "missing.dem", "x.dem"),
        ],
        &logs,
        &dir.join("p47"),
    );
    assert!(outcome.renamed.is_empty());
    assert_eq!(outcome.failed.len(), 6);
    assert_eq!(outcome.log, None);
    assert_eq!(std::fs::read(dir.join("taken.dem")).unwrap(), b"t");
    assert!(dir.join("a.dem").exists());
    assert_eq!(undoable(&logs), None);
}

#[test]
fn a_change_of_case_alone_is_allowed() {
    let dir = Scratch::new("demo_rename_case");
    std::fs::write(dir.join("anzio.dem"), b"a").unwrap();
    let outcome = apply(
        &[pair(&dir, "anzio.dem", "Anzio.dem")],
        &dir.join("logs"),
        &dir.join("p47"),
    );
    assert_eq!(outcome.failed, vec![]);
    let names: Vec<String> = std::fs::read_dir(&*dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".dem"))
        .collect();
    assert_eq!(names, vec!["Anzio.dem"]);
}

#[test]
fn demos_are_found_in_subfolders_and_nothing_else_is() {
    let dir = Scratch::new("demo_rename_list");
    std::fs::create_dir_all(dir.join("half2")).unwrap();
    std::fs::write(dir.join("one.dem"), b"").unwrap();
    std::fs::write(dir.join("half2/two.DEM"), b"").unwrap();
    std::fs::write(dir.join("notes.txt"), b"").unwrap();
    let found: Vec<String> = demos_in(&dir).iter().map(|p| file_name(p)).collect();
    assert_eq!(found, vec!["two.DEM", "one.dem"]);
}

/// The original an in-place convert kept is never listed, so never
/// renamed apart from its converted demo (#1553).
#[test]
fn a_kept_original_is_not_listed() {
    let dir = Scratch::new("demo_rename_kept");
    let p48 = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .unwrap();
    let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    let found: Vec<String> = demos_in(&dir).iter().map(|p| file_name(p)).collect();
    assert_eq!(found, vec!["match.dem"]);
}

fn p48_and_p47() -> (Vec<u8>, Vec<u8>) {
    let p48 = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .unwrap();
    let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
    (p48, p47)
}

/// Renaming a converted demo renames its kept original with it, taking
/// the next `_p47` name when the first is taken, and Rename's own Undo
/// puts both back (#1553).
#[test]
fn a_converted_demo_is_renamed_with_its_kept_original() {
    let dir = Scratch::new("demo_rename_pair");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    std::fs::write(dir.join("final_p47.dem"), b"someone else's").unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    assert_eq!(std::fs::read(dir.join("final.dem")).unwrap(), p48);
    assert_eq!(std::fs::read(dir.join("final_p47-2.dem")).unwrap(), p47);
    assert_eq!(
        std::fs::read(dir.join("final_p47.dem")).unwrap(),
        b"someone else's"
    );
    assert!(!dir.join("match_p47.dem").exists());
    undo_last(&logs, &records);
    assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
    assert_eq!(std::fs::read(dir.join("match_p47.dem")).unwrap(), p47);
    assert!(!dir.join("final_p47-2.dem").exists());
}

/// While a convert or Undo holds the record lock, a converted demo is
/// not renamed (its record is being written): refused, nothing moved.
#[test]
fn a_converted_demo_is_not_renamed_while_a_convert_runs() {
    let dir = Scratch::new("demo_rename_pair_locked");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    drop(held);
    assert_eq!(outcome.failed.len(), 1);
    assert!(dir.join("match.dem").exists() && dir.join("match_p47.dem").exists());
}

/// While a convert holds the record lock, a demo no record names yet is
/// not renamed either: the convert may be about to swap it, and its
/// record entry would then stay on the old name (#1945).
#[test]
fn a_demo_no_record_names_is_not_renamed_while_a_convert_runs() {
    let dir = Scratch::new("demo_rename_plain_locked");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("match.dem"), b"m").unwrap();
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    drop(held);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert_eq!(
        outcome.failed[0].error,
        crate::patch::protocol47_files::lock::LockError::Held.to_string()
    );
    assert!(dir.join("match.dem").exists() && !dir.join("final.dem").exists());
    // Free, it is renamed.
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
}

/// Every rename takes the record lock, also with no record folder yet (a
/// first start, before recovery made it), and frees it once done (#1945).
#[test]
fn a_plain_rename_takes_the_lock_and_frees_it() {
    let dir = Scratch::new("demo_rename_no_records");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("x.dem"), b"x").unwrap();
    let outcome = apply(&[pair(&dir, "x.dem", "y.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    // Taken: the lock made its folder. Freed: it can be taken again.
    assert!(
        records
            .join(crate::patch::protocol47_files::lock::LOCK_FILE)
            .is_file()
    );
    assert!(crate::patch::protocol47_files::lock::try_hold(&records).is_ok());
}

/// A convert, Undo or recovery refused while a rename holds the lock names
/// Rename Demos among what may hold it (#1945).
#[test]
fn the_lock_messages_name_rename_demos() {
    use crate::messages::protocol47 as m;
    assert!(m::LOCK_HELD.contains("Rename Demos"));
    assert!(m::RECOVER_SKIPPED_LOCKED.contains("Rename Demos"));
}

/// A record entry naming `demo` (its kept original `kept`) in `records`,
/// in a new batch; returns the batch file.
fn on_record(
    records: &Path,
    demo: &Path,
    kept: &Path,
    state: crate::patch::protocol47_files::record::EntryState,
) -> PathBuf {
    use crate::patch::protocol47_files::record;
    let mut file = record::start_batch(records, 1).unwrap();
    file.batch.entries.push(record::ConvertEntry {
        path: demo.to_path_buf(),
        kept: kept.to_path_buf(),
        size_bytes: 1,
        hash: "00".into(),
        twin: None,
        part: None,
        aside: None,
        volume: None,
        state,
    });
    record::save(&file).unwrap();
    file.path
}

/// A demo a record names with no kept original beside it (undone, so
/// the original again) is renamed only with the lock: its record is
/// rewritten, and a convert running would write it too.
#[test]
fn a_demo_on_record_is_not_renamed_while_a_convert_runs() {
    use crate::patch::protocol47_files::record::EntryState;
    let dir = Scratch::new("demo_rename_on_record_locked");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (_, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p47).unwrap();
    on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Undone,
    );
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    drop(held);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert!(dir.join("match.dem").exists() && !dir.join("final.dem").exists());
    // Free, it is renamed and its record follows.
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
}

/// The kept original can't be renamed (another program has it open):
/// the converted demo's own rename is put back, so the pair stays a pair.
#[cfg(windows)]
#[test]
fn a_pair_whose_kept_original_cannot_move_is_put_back() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_pair_put_back");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    // Readable (so it is told as the kept original), but not movable.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join("match_p47.dem"))
        .unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    drop(held);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert!(outcome.failed[0].error.contains("nothing changed"));
    assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
    assert!(dir.join("match_p47.dem").exists() && !dir.join("final.dem").exists());
}

/// The record can't follow the rename (it can't be written): the files
/// are put back and the demo is reported not renamed, never renamed
/// with a record that lost it.
#[test]
fn a_rename_the_record_cannot_follow_is_put_back() {
    use crate::patch::protocol47_files::record::{self, EntryState};
    let dir = Scratch::new("demo_rename_record_not_followed");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    let batch = on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    let readonly = |on: bool| {
        let mut perms = std::fs::metadata(&batch).unwrap().permissions();
        perms.set_readonly(on);
        std::fs::set_permissions(&batch, perms).unwrap();
    };
    readonly(true);
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    readonly(false);
    assert!(outcome.renamed.is_empty(), "{outcome:?}");
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
    assert_eq!(std::fs::read(dir.join("match_p47.dem")).unwrap(), p47);
    assert!(!dir.join("final.dem").exists() && !dir.join("final_p47.dem").exists());
    assert_eq!(
        record::read(&batch).unwrap().batch.entries[0].path,
        dir.join("match.dem")
    );
}

/// A rename onto the name another converted demo's live entry holds
/// (that demo renamed away outside Studio) is refused and put back.
#[test]
fn a_rename_onto_another_converted_demos_name_is_refused() {
    use crate::patch::protocol47_files::record::EntryState;
    let dir = Scratch::new("demo_rename_onto_live_entry");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    on_record(
        &records,
        &dir.join("final.dem"),
        &dir.join("final_p47.dem"),
        EntryState::Converted,
    );
    on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert!(dir.join("match.dem").exists() && dir.join("match_p47.dem").exists());
    assert!(!dir.join("final.dem").exists());
}

/// Two sticks used at one letter, the same converted demo path on each:
/// renaming it on this stick moves this stick's entry and leaves the
/// other stick's on its name (#1561).
#[cfg(windows)]
#[test]
fn a_rename_leaves_another_sticks_entry_at_the_same_path_alone() {
    use crate::patch::protocol47_files::record::{self, EntryState};
    let dir = Scratch::new("demo_rename_two_sticks");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    let here = crate::sys::volume::serial_of(dir.path()).unwrap();
    for volume in [here, here.wrapping_add(1)] {
        let batch = on_record(
            &records,
            &dir.join("match.dem"),
            &dir.join("match_p47.dem"),
            EntryState::Converted,
        );
        let mut file = record::read(&batch).unwrap();
        file.batch.entries[0].volume = Some(volume);
        record::save(&file).unwrap();
    }
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    let paths: Vec<(Option<u32>, PathBuf)> = record::batches(&records)
        .iter()
        .map(|b| (b.batch.entries[0].volume, b.batch.entries[0].path.clone()))
        .collect();
    assert!(
        paths.contains(&(Some(here), dir.join("final.dem"))),
        "{paths:?}"
    );
    assert!(
        paths.contains(&(Some(here.wrapping_add(1)), dir.join("match.dem"))),
        "{paths:?}"
    );
}

/// Rename's Undo refused for a pair it can still do later (a convert
/// holds the record lock, which a plain rename waits for too, #1945)
/// keeps that pair on offer; a pair that can never go back (its file
/// gone) is dropped, and the rest are undone once the convert ends (#1561).
#[test]
fn a_rename_undo_refused_for_now_can_be_tried_again() {
    let dir = Scratch::new("demo_rename_undo_retry");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    std::fs::write(dir.join("x.dem"), b"x").unwrap();
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    let outcome = apply(
        &[
            pair(&dir, "match.dem", "final.dem"),
            pair(&dir, "x.dem", "y.dem"),
            pair(&dir, "a.dem", "b.dem"),
        ],
        &logs,
        &records,
    );
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    std::fs::remove_file(dir.join("y.dem")).unwrap();
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    let undone = undo_last(&logs, &records);
    drop(held);
    assert!(undone.renamed.is_empty(), "{undone:?}");
    assert_eq!(undone.failed.len(), 3, "{undone:?}");
    assert_eq!(undoable(&logs).map(|b| b.count), Some(2));
    let again = undo_last(&logs, &records);
    assert_eq!(
        again.renamed,
        vec![
            pair(&dir, "b.dem", "a.dem"),
            pair(&dir, "final.dem", "match.dem")
        ]
    );
    assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
    assert_eq!(undoable(&logs), None);
}

/// A put-back that fails says where the file is, never "nothing
/// changed".
#[test]
fn a_put_back_that_fails_says_where_the_file_is() {
    let dir = Scratch::new("demo_rename_put_back_fails");
    let moved = [(dir.join("a.dem"), dir.join("gone.dem"))];
    let (text, all_back) = put_back(&moved, "why".into());
    assert!(!all_back);
    assert!(text.contains("putting the rename back failed"), "{text}");
    assert!(text.contains("gone.dem") && !text.contains("nothing changed"));
    std::fs::write(dir.join("b2.dem"), b"b").unwrap();
    let (text, all_back) = put_back(&[(dir.join("b.dem"), dir.join("b2.dem"))], "why".into());
    assert!(all_back);
    assert!(text.contains("nothing changed") && dir.join("b.dem").exists());
}

/// Rename's Undo blocked by another converted demo's live record entry
/// for the old name, whose files are gone (deleted by hand, so no row to
/// Forget it from): the pair can never go back, so it is dropped and the
/// next Undo reaches the batch before (#1561 review).
#[test]
fn a_rename_undo_blocked_by_another_record_moves_on_to_the_batch_before() {
    use crate::patch::protocol47_files::record::EntryState;
    let dir = Scratch::new("demo_rename_undo_taken");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("x.dem"), b"x").unwrap();
    let older = apply(&[pair(&dir, "x.dem", "y.dem")], &logs, &records);
    assert!(older.failed.is_empty(), "{older:?}");
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    // A demo converted at the old name since, then deleted by hand.
    on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    let first = undo_last(&logs, &records);
    assert_eq!(first.failed.len(), 1, "{first:?}");
    assert!(dir.join("final.dem").exists() && dir.join("final_p47.dem").exists());
    let second = undo_last(&logs, &records);
    assert_eq!(second.renamed, vec![pair(&dir, "y.dem", "x.dem")]);
    assert!(dir.join("x.dem").exists());
}

/// A rename refused while a convert holds the record, Undo after Undo,
/// is never given up: once the convert ends the next Undo puts it back
/// (#1561 re-review).
#[test]
fn a_rename_undo_waits_for_a_running_convert_however_often_it_is_pressed() {
    let dir = Scratch::new("demo_rename_undo_waits_convert");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    for _ in 0..3 {
        let undone = undo_last(&logs, &records);
        assert_eq!(undone.failed.len(), 1, "{undone:?}");
        assert!(undone.given_up.is_empty(), "{undone:?}");
        assert_eq!(undoable(&logs).map(|b| b.count), Some(1));
    }
    drop(held);
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed, vec![pair(&dir, "final.dem", "match.dem")]);
    assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
    assert_eq!(undoable(&logs), None);
}

/// A rename whose file another program has open waits for it to let go,
/// however often Undo is pressed (#1561 re-review).
#[cfg(windows)]
#[test]
fn a_rename_undo_waits_for_a_file_another_program_has_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_undo_waits_open");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("x.dem"), b"x").unwrap();
    apply(&[pair(&dir, "x.dem", "y.dem")], &logs, &records);
    // Readable, but not movable: a sharing violation.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join("y.dem"))
        .unwrap();
    for _ in 0..3 {
        let undone = undo_last(&logs, &records);
        assert_eq!(undone.failed.len(), 1, "{undone:?}");
        assert!(undone.given_up.is_empty(), "{undone:?}");
    }
    drop(held);
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed, vec![pair(&dir, "y.dem", "x.dem")]);
}

/// A rename refused twice for a cause not known to clear (here the record
/// can't be written) is given up on the second Undo, which says so; the
/// Undo after reaches the batch before (#1561 review).
#[test]
fn a_rename_undo_refused_twice_for_an_unknown_cause_is_given_up() {
    use crate::patch::protocol47_files::record::EntryState;
    let dir = Scratch::new("demo_rename_undo_given_up");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("x.dem"), b"x").unwrap();
    apply(&[pair(&dir, "x.dem", "y.dem")], &logs, &records);
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    let batch = on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    let readonly = |on: bool| {
        let mut perms = std::fs::metadata(&batch).unwrap().permissions();
        perms.set_readonly(on);
        std::fs::set_permissions(&batch, perms).unwrap();
    };
    readonly(true);
    let first = undo_last(&logs, &records);
    let second = undo_last(&logs, &records);
    readonly(false);
    assert_eq!(first.failed.len(), 1, "{first:?}");
    assert!(first.given_up.is_empty(), "{first:?}");
    assert_eq!(second.given_up, vec![pair(&dir, "match.dem", "final.dem")]);
    assert!(dir.join("final.dem").exists());
    let third = undo_last(&logs, &records);
    assert_eq!(third.renamed, vec![pair(&dir, "y.dem", "x.dem")]);
}

/// The log is written through a temporary file: none is left behind, and
/// a log rewritten by Undo reads back.
#[test]
fn a_rename_log_leaves_no_temporary_file() {
    let dir = Scratch::new("demo_rename_log_tmp");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("x.dem"), b"x").unwrap();
    apply(&[pair(&dir, "x.dem", "y.dem")], &logs, &records);
    undo_last(&logs, &records);
    let names: Vec<String> = std::fs::read_dir(&logs)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(names.iter().all(|n| n.ends_with(".json")), "{names:?}");
    assert_eq!(undoable(&logs), None);
}

/// A chain inside one batch (A to B, then B to C) whose last rename can't be
/// undone yet (another program has C open): the earlier pair waits with it,
/// however often Undo is pressed, and both go back once C is free (#1561).
#[cfg(windows)]
#[test]
fn a_chain_in_one_batch_waits_together_for_a_file_another_program_has_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_undo_chain");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    let outcome = apply(
        &[pair(&dir, "a.dem", "b.dem"), pair(&dir, "b.dem", "c.dem")],
        &logs,
        &records,
    );
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join("c.dem"))
        .unwrap();
    for _ in 0..3 {
        let undone = undo_last(&logs, &records);
        assert!(undone.given_up.is_empty(), "{undone:?}");
        assert_eq!(undoable(&logs).map(|b| b.count), Some(2), "{undone:?}");
    }
    drop(held);
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed.len(), 2, "{undone:?}");
    assert!(dir.join("a.dem").exists());
    assert!(!dir.join("b.dem").exists() && !dir.join("c.dem").exists());
    assert_eq!(undoable(&logs), None);
}

/// The mirror of a chain (B to C, then A to B): Undo while the file now at
/// B is open elsewhere. The first pair's file can't go back onto B until
/// that one has, so it waits with it instead of being dropped (#1561).
#[cfg(windows)]
#[test]
fn a_mirrored_chain_in_one_batch_waits_together_for_a_file_another_program_has_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_undo_mirror");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    let outcome = apply(
        &[pair(&dir, "b.dem", "c.dem"), pair(&dir, "a.dem", "b.dem")],
        &logs,
        &records,
    );
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join("b.dem"))
        .unwrap();
    for _ in 0..3 {
        let undone = undo_last(&logs, &records);
        assert!(undone.given_up.is_empty(), "{undone:?}");
        assert_eq!(undoable(&logs).map(|b| b.count), Some(2), "{undone:?}");
    }
    drop(held);
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.renamed.len(), 2, "{undone:?}");
    assert_eq!(std::fs::read(dir.join("a.dem")).unwrap(), b"a");
    assert_eq!(std::fs::read(dir.join("b.dem")).unwrap(), b"b");
    assert!(!dir.join("c.dem").exists());
    assert_eq!(undoable(&logs), None);
}

/// Rename Demos' Undo puts a converted demo back onto the name another
/// stick's entry also carries (its files are not here): that entry is
/// another stick's, not another converted demo on this one, so it neither
/// follows the rename nor holds the old name against its Undo (#1561).
#[cfg(windows)]
#[test]
fn a_rename_of_a_converted_demo_goes_back_while_another_stick_holds_its_name() {
    use crate::patch::protocol47_files::record::{self, EntryState};
    let dir = Scratch::new("demo_rename_undo_other_stick");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    let here = crate::sys::volume::serial_of(dir.path()).unwrap();
    for volume in [None, Some(here.wrapping_add(1))] {
        let batch = on_record(
            &records,
            &dir.join("match.dem"),
            &dir.join("match_p47.dem"),
            EntryState::Converted,
        );
        let mut file = record::read(&batch).unwrap();
        file.batch.entries[0].volume = volume;
        record::save(&file).unwrap();
    }
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    let undone = undo_last(&logs, &records);
    assert!(undone.failed.is_empty(), "{undone:?}");
    assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
    assert!(dir.join("match_p47.dem").exists());
    let paths: Vec<(Option<u32>, PathBuf)> = record::batches(&records)
        .iter()
        .map(|b| (b.batch.entries[0].volume, b.batch.entries[0].path.clone()))
        .collect();
    assert!(
        paths.iter().all(|(_, p)| *p == dir.join("match.dem")),
        "{paths:?}"
    );
}

fn follow_tmps(records: &Path) -> usize {
    std::fs::read_dir(records)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".follow.tmp"))
                .count()
        })
        .unwrap_or(0)
}

/// A converted demo whose own rename fails (another program has it open
/// with no sharing) leaves no temporary record behind.
#[cfg(windows)]
#[test]
fn a_converted_demo_that_cannot_move_leaves_no_temporary_record() {
    use crate::patch::protocol47_files::record::EntryState;
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_demo_held_no_tmp");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dir.join("match.dem"))
        .unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    drop(held);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert_eq!(follow_tmps(&records), 0);
}

/// The kept original can't move: the demo goes back and no temporary
/// record is left.
#[cfg(windows)]
#[test]
fn a_converted_pair_put_back_leaves_no_temporary_record() {
    use crate::patch::protocol47_files::record::EntryState;
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("demo_rename_kept_held_no_tmp");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let (p48, p47) = p48_and_p47();
    std::fs::write(dir.join("match.dem"), &p48).unwrap();
    std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
    on_record(
        &records,
        &dir.join("match.dem"),
        &dir.join("match_p47.dem"),
        EntryState::Converted,
    );
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join("match_p47.dem"))
        .unwrap();
    let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
    drop(held);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert!(dir.join("match.dem").exists());
    assert_eq!(follow_tmps(&records), 0);
}

/// A file that cannot go back keeps the half-done rename's temporary
/// record for the next recovery; once every file is back it is removed.
#[test]
fn a_rename_whose_files_cannot_be_put_back_keeps_its_temporary_record() {
    use crate::patch::protocol47_files::{follow, record::EntryState};
    let dir = Scratch::new("demo_rename_stuck_keeps_tmp");
    let records = dir.join("p47");
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    on_record(
        &records,
        &dir.join("a.dem"),
        &dir.join("a_p47.dem"),
        EntryState::Converted,
    );
    let planned = [(dir.join("a.dem"), dir.join("b.dem"))];
    let prepared = follow::prepare_follow(&records, &planned, None).unwrap();
    assert_eq!(follow_tmps(&records), 1);
    // The moved file is not where the put-back looks: it cannot go back.
    let stuck = [(dir.join("a.dem"), dir.join("gone.dem"))];
    let text = give_up(Some(&prepared), &stuck, "why".into());
    assert!(text.contains("putting the rename back failed"), "{text}");
    assert_eq!(follow_tmps(&records), 1);
    // Back where it was: nothing is half done any more.
    let back = [(dir.join("a.dem"), dir.join("b.dem"))];
    give_up(Some(&prepared), &back, "why".into());
    assert_eq!(follow_tmps(&records), 0);
}

/// The one file in `dir` named `name`, as text.
fn text_of(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name)).ok()
}

/// A demo recorded, copied or found on another stick under the name a rename
/// gave: Undo took it for the renamed one and gave it that one's old name.
#[test]
fn an_undo_leaves_another_demo_that_has_the_name_now_alone() {
    let dir = Scratch::new("rename_undo_other_demo");
    let (logs, records) = (dir.join("logs"), dir.join("records"));
    std::fs::write(dir.join("a.dem"), b"mine").unwrap();
    apply(&[pair(dir.path(), "a.dem", "b.dem")], &logs, &records);
    std::fs::rename(dir.join("b.dem"), dir.join("kept.dem")).unwrap();
    std::fs::write(dir.join("b.dem"), b"another demo").unwrap();
    let undone = undo_last(&logs, &records);
    assert!(undone.renamed.is_empty(), "{undone:?}");
    assert_eq!(
        undone.failed[0].error,
        crate::messages::rename_undo::OTHER_DEMO
    );
    assert_eq!(
        text_of(dir.path(), "b.dem").as_deref(),
        Some("another demo")
    );
    assert_eq!(text_of(dir.path(), "a.dem"), None);
    // The renamed demo back under its name: the Undo still works.
    std::fs::rename(dir.join("kept.dem"), dir.join("b.dem")).unwrap();
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("mine"));
}

/// Undo pressed while the stick is out: it said the demos were gone and the
/// batch was never offered again.
#[test]
fn an_undo_while_the_drive_is_out_can_be_tried_again() {
    let dir = Scratch::new("rename_undo_drive_out");
    let (logs, records, stick) = (dir.join("logs"), dir.join("records"), dir.join("stick"));
    std::fs::create_dir(&stick).unwrap();
    std::fs::write(stick.join("a.dem"), b"mine").unwrap();
    apply(&[pair(&stick, "a.dem", "b.dem")], &logs, &records);
    std::fs::rename(&stick, dir.join("out")).unwrap();
    let undone = undo_last(&logs, &records);
    assert_eq!(
        undone.failed[0].error,
        crate::messages::rename_undo::FOLDER_GONE
    );
    assert_eq!(undoable(&logs).map(|b| b.count), Some(1), "still offered");
    std::fs::rename(dir.join("out"), &stick).unwrap();
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(&stick, "a.dem").as_deref(), Some("mine"));
}

/// The move itself refuses a taken name, whatever the look before it said.
#[test]
fn a_move_never_replaces_a_demo_that_took_the_name_meanwhile() {
    let dir = Scratch::new("rename_no_replace");
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    let e = move_with_cache(&dir.join("a.dem"), &dir.join("b.dem")).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
    let not_done = not_moved(&e);
    assert_eq!(not_done.why, crate::messages::RENAME_TARGET_EXISTS);
    assert_eq!(not_done.retry, Retry::Never);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("a"));
    assert_eq!(text_of(dir.path(), "b.dem").as_deref(), Some("b"));
}

/// A log written before sizes were kept still undoes.
#[test]
fn a_log_without_sizes_still_undoes() {
    let line = br#"{"from":"C:/d/a.dem","to":"C:/d/b.dem"}"#;
    let logged: LoggedRename = serde_json::from_slice(line).unwrap();
    assert_eq!(logged.size_bytes, None);
    assert_eq!(logged.drive, logged::DriveSigns::default());
    assert_eq!(serde_json::to_vec(&logged).unwrap(), line);
    let dir = Scratch::new("rename_undo_no_size");
    std::fs::write(dir.join("b.dem"), b"mine").unwrap();
    let old = LoggedRename {
        size_bytes: None,
        drive: logged::DriveSigns::default(),
        ..LoggedRename::of(pair(&dir, "a.dem", "b.dem"))
    };
    let (logs, records) = (dir.join("logs"), dir.join("records"));
    std::fs::create_dir(&logs).unwrap();
    let log = RenameLog {
        created_unix_secs: 1,
        undone: false,
        retrying: false,
        renames: vec![old],
        folded: Vec::new(),
    };
    save_log(&logs.join("rename_1.json"), &log).unwrap();
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("mine"));
}

/// The drive a test says a demo is on: its number, and the folder behind it on
/// a `subst` drive.
fn drive(volume: Option<u32>, folder_behind: Option<&str>) -> logged::DriveSigns {
    logged::DriveSigns {
        volume,
        folder_behind: folder_behind.map(str::to_string),
    }
}

/// Why the Undo of `l` is refused on `now`, and whether it waits.
fn refused_on(l: &LoggedRename, now: Option<logged::DriveSigns>) -> Option<(String, bool)> {
    let refusal = l.refusal_on(now.as_ref(), Retry::WhenItEnds);
    refusal.map(|n| (n.why, n.retry == Retry::WhenItEnds))
}

/// The drive out, or another stick at its letter: the rename waits for the
/// right one, however often Undo is pressed. A folder deleted for good is
/// given up after one more try.
#[test]
fn an_undo_waits_for_the_drive_the_demo_is_on() {
    use crate::messages::rename_undo as m;
    let dir = Scratch::new("rename_undo_volumes");
    std::fs::write(dir.join("b.dem"), b"mine").unwrap();
    let on_stick = LoggedRename {
        drive: drive(Some(7), None),
        ..logged(&dir, "a.dem", "b.dem")
    };
    let waits = |why: &str| Some((why.to_string(), true));
    assert_eq!(refused_on(&on_stick, Some(drive(Some(7), None))), None);
    assert_eq!(refused_on(&on_stick, None), waits(m::FOLDER_GONE));
    let other_stick = refused_on(&on_stick, Some(drive(Some(8), None)));
    assert_eq!(other_stick, waits(m::OTHER_DRIVE));
    let gone = logged(&dir.join("gone"), "a.dem", "b.dem");
    let given_up = Some((m::FOLDER_GONE.to_string(), false));
    assert_eq!(refused_on(&gone, Some(gone.drive.clone())), given_up);
}

/// A drive that has a number only now, or only had one then, may be another
/// one, whatever is in the demo's folder there.
#[test]
fn an_undo_waits_on_a_drive_it_cannot_tell() {
    let dir = Scratch::new("rename_undo_untold_drive");
    std::fs::write(dir.join("b.dem"), b"mine").unwrap();
    let on = |folder: &Path, volume| LoggedRename {
        drive: drive(volume, None),
        ..logged(folder, "a.dem", "b.dem")
    };
    let another_size = LoggedRename {
        size_bytes: Some(1),
        ..on(&dir, Some(7))
    };
    let untold = Some((
        crate::messages::rename_undo::DRIVE_NOT_TOLD.to_string(),
        true,
    ));
    let none = || Some(drive(None, None));
    assert_eq!(refused_on(&on(&dir, Some(7)), none()), untold);
    assert_eq!(refused_on(&on(&dir.join("gone"), Some(7)), none()), untold);
    assert_eq!(refused_on(&another_size, none()), untold);
    let no_size = LoggedRename {
        size_bytes: None,
        ..on(&dir, Some(7))
    };
    assert_eq!(refused_on(&no_size, none()), untold);
    let now_told = || Some(drive(Some(7), None));
    assert_eq!(refused_on(&on(&dir, None), now_told()), untold);
    assert_eq!(
        refused_on(&on(&dir, None), none()),
        None,
        "it never has one"
    );
    let old_log = LoggedRename {
        size_bytes: None,
        ..on(&dir, None)
    };
    assert_eq!(refused_on(&old_log, now_told()), None, "from before either");
}

/// A `subst` letter given to another folder of the same disk: the number is
/// the disk's, so only the folder tells them apart.
#[test]
fn an_undo_waits_for_the_folder_behind_a_subst_letter() {
    let dir = Scratch::new("rename_undo_subst_moved");
    std::fs::write(dir.join("b.dem"), b"mine").unwrap();
    let on_a = LoggedRename {
        drive: drive(Some(7), Some("/a")),
        ..logged(&dir, "a.dem", "b.dem")
    };
    let other = Some((crate::messages::rename_undo::OTHER_DRIVE.to_string(), true));
    assert_eq!(refused_on(&on_a, Some(drive(Some(7), Some("/a")))), None);
    assert_eq!(refused_on(&on_a, Some(drive(Some(7), Some("/b")))), other);
    assert_eq!(refused_on(&on_a, Some(drive(Some(7), None))), other);
}

/// A demo on a `subst` drive is logged with the number of the disk behind it,
/// and with the folder.
#[cfg(windows)]
#[test]
fn a_rename_on_a_subst_drive_logs_the_disk_and_folder_behind_it() {
    let dir = Scratch::new("rename_on_subst");
    std::fs::create_dir(dir.join("Demos")).unwrap();
    std::fs::write(dir.join("Demos").join("b.dem"), b"mine").unwrap();
    let letter = crate::sys::subst_drive::test_drive::TestDrive::over(dir.path());
    let on_it = logged(&letter.root().join("Demos"), "a.dem", "b.dem").drive;
    assert!(on_it.volume.is_some());
    assert_eq!(on_it.volume, crate::sys::volume::serial_of(dir.path()));
    let behind = dir.join("Demos").to_string_lossy().to_lowercase();
    assert_eq!(on_it.folder_behind.as_deref(), behind.get(2..));
}

/// A stick that is out for a month may be lost: it no longer holds back the
/// batches before it.
#[test]
fn an_undo_waits_a_month_for_a_drive() {
    let (now, day) = (1_000_000_000, 24 * 60 * 60);
    let retry = |days: u64| logged::missing_drive_retry(now - days * day, now);
    assert_eq!(retry(0), Retry::WhenItEnds);
    assert_eq!(retry(29), Retry::WhenItEnds);
    assert_eq!(retry(31), Retry::Unknown);
    let later = logged::missing_drive_retry(u64::MAX, now);
    assert_eq!(later, Retry::WhenItEnds, "the clock was set back");
}

/// The log keeps the drive's own number, which tells another stick at its
/// letter from it.
#[cfg(windows)]
#[test]
fn a_rename_logs_the_volume_it_is_on() {
    let dir = Scratch::new("rename_logs_volume");
    std::fs::write(dir.join("b.dem"), b"mine").unwrap();
    let volume = crate::sys::volume::serial_of(dir.path());
    assert!(volume.is_some());
    assert_eq!(logged(&dir, "a.dem", "b.dem").drive, drive(volume, None));
}

/// A batch of one demo renamed at `created` on a drive that is out.
#[cfg(windows)]
fn batch_on_a_missing_drive(created: u64) -> RenameLog {
    let letter = ('D'..='Z')
        .map(|l| format!("{l}:\\"))
        .find(|root| std::fs::metadata(root).is_err())
        .expect("a free drive letter");
    RenameLog {
        created_unix_secs: created,
        undone: false,
        retrying: false,
        renames: vec![logged(Path::new(&letter), "a.dem", "b.dem")],
        folded: Vec::new(),
    }
}

/// Undo pressed twice with the drive out still offers it.
#[cfg(windows)]
#[test]
fn an_undo_pressed_twice_with_the_drive_out_is_still_offered() {
    let dir = Scratch::new("rename_undo_twice");
    let (logs, records) = (dir.join("logs"), dir.join("records"));
    std::fs::create_dir(&logs).unwrap();
    let log = batch_on_a_missing_drive(now_unix_secs());
    save_log(&logs.join("rename_1.json"), &log).unwrap();
    for _ in 0..3 {
        let undone = undo_last(&logs, &records);
        assert!(undone.given_up.is_empty(), "{undone:?}");
        assert_eq!(undoable(&logs).map(|b| b.count), Some(1));
    }
}

/// Past the month it is tried once more, and the batch before it is next.
#[cfg(windows)]
#[test]
fn a_drive_out_for_a_month_no_longer_holds_back_older_renames() {
    let dir = Scratch::new("rename_undo_month");
    let (logs, records) = (dir.join("logs"), dir.join("records"));
    std::fs::create_dir(&logs).unwrap();
    let out = batch_on_a_missing_drive(2);
    std::fs::write(dir.join("d.dem"), b"mine").unwrap();
    let older = RenameLog {
        created_unix_secs: 1,
        renames: vec![logged(&dir, "c.dem", "d.dem")],
        ..batch_on_a_missing_drive(1)
    };
    save_log(&logs.join("rename_2.json"), &out).unwrap();
    save_log(&logs.join("rename_1.json"), &older).unwrap();
    assert!(undo_last(&logs, &records).given_up.is_empty());
    assert_eq!(undo_last(&logs, &records).given_up.len(), 1);
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(dir.path(), "c.dem").as_deref(), Some("mine"));
}

/// A link and the demo it points at are one file, but not one name: the
/// rename would put the link where the only copy is.
#[cfg(unix)]
#[test]
fn a_link_is_not_renamed_over_the_demo_it_points_at() {
    let dir = Scratch::new("rename_link");
    std::fs::write(dir.join("b.dem"), b"mine").unwrap();
    std::os::unix::fs::symlink(dir.join("b.dem"), dir.join("a.dem")).unwrap();
    let to_target = [pair(&dir, "a.dem", "b.dem")];
    let outcome = apply(&to_target, &dir.join("logs"), &dir.join("records"));
    assert_eq!(outcome.failed.len(), 1);
    assert!(move_with_cache(&dir.join("a.dem"), &dir.join("b.dem")).is_err());
    assert_eq!(text_of(dir.path(), "b.dem").as_deref(), Some("mine"));
}

/// A name taken for now (a copy put back under the old name) keeps the batch
/// for one more Undo: given up at once, the next press put back an older one.
#[test]
fn an_undo_blocked_by_a_taken_name_is_tried_once_more() {
    let dir = Scratch::new("rename_undo_taken");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"mine").unwrap();
    std::fs::write(dir.join("c.dem"), b"older").unwrap();
    assert_eq!(
        apply(&[pair(&dir, "c.dem", "d.dem")], &logs, &records)
            .renamed
            .len(),
        1
    );
    assert_eq!(
        apply(&[pair(&dir, "a.dem", "b.dem")], &logs, &records)
            .renamed
            .len(),
        1
    );
    std::fs::write(dir.join("a.dem"), b"a copy").unwrap();
    let blocked = undo_last(&logs, &records);
    assert_eq!(
        blocked.failed[0].error,
        crate::messages::rename_undo::name_taken("a.dem")
    );
    assert!(blocked.given_up.is_empty(), "{blocked:?}");
    std::fs::remove_file(dir.join("a.dem")).unwrap();
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("mine"));
    assert_eq!(text_of(dir.path(), "d.dem").as_deref(), Some("older"));
}

/// The list's names are of the demos that were listed: another recording under
/// a listed name since keeps its own.
#[test]
fn a_demo_changed_since_it_was_listed_keeps_its_name() {
    let dir = Scratch::new("rename_changed");
    let logs = dir.join("logs");
    for name in ["a.dem", "b.dem", "c.dem"] {
        std::fs::write(dir.join(name), b"listed").unwrap();
    }
    let listed = |from: &str, to: &str| {
        let pair = pair(&dir, from, to);
        let (size_bytes, modified_unix_secs) = size_and_date(Path::new(&pair.from));
        ListedRename {
            pair,
            size_bytes,
            modified_unix_secs,
        }
    };
    let mut renames = vec![listed("a.dem", "a2.dem"), listed("b.dem", "b2.dem")];
    // One the list knew nothing of is not held back for it.
    renames.push(ListedRename {
        size_bytes: None,
        modified_unix_secs: None,
        ..listed("c.dem", "c2.dem")
    });
    std::fs::write(dir.join("a.dem"), b"recorded over it").unwrap();
    // One of the same size, recorded at another time.
    std::fs::write(dir.join("d.dem"), b"listed").unwrap();
    renames.push(listed("d.dem", "d2.dem"));
    let date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_100_000_000);
    let again = std::fs::File::options().write(true).open(dir.join("d.dem"));
    again.unwrap().set_modified(date).unwrap();
    let mut counts = Vec::new();
    let mut on_done = |done, total| counts.push((done, total));
    let outcome = apply_listed(&renames, &logs, &dir.join("p47"), &mut on_done);
    assert_eq!(counts, [(1, 4), (2, 4), (3, 4), (4, 4)]);
    assert_eq!(outcome.renamed.len(), 2, "{outcome:?}");
    assert_eq!(outcome.failed.len(), 2);
    assert!(dir.join("d.dem").exists());
    assert_eq!(
        outcome.failed[0].error,
        crate::messages::rename_undo::CHANGED_SINCE_LISTED
    );
    assert_eq!(
        text_of(dir.path(), "a.dem").as_deref(),
        Some("recorded over it")
    );
    // As the page sends one.
    let sent = r#"{"from":"x","to":"y","size_bytes":1,"modified_unix_secs":null}"#;
    let sent: ListedRename = serde_json::from_str(sent).unwrap();
    assert_eq!((sent.pair.from.as_str(), sent.size_bytes), ("x", Some(1)));
}

/// A file made as `aux.dem` through a verbatim path can't be opened or renamed
/// by its normal one, by the game, Explorer or an Undo.
#[test]
fn a_name_windows_keeps_for_a_device_is_refused() {
    let dir = Scratch::new("rename_reserved");
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    for name in ["aux.dem", "CON.dem", "nul.dem", "com1.dem", "Lpt9.x.dem"] {
        let why = refusal(&pair(&dir, "a.dem", name));
        assert_eq!(why, Some(crate::messages::rename_bad_name(name)));
    }
    for name in ["auxx.dem", "a_con.dem", "com10.dem"] {
        assert_eq!(refusal(&pair(&dir, "a.dem", name)), None, "{name}");
    }
}

/// A batch's own demos look like nobody's recording once renamed: the
/// clean-up no longer knows them, and a running batch loses its next one.
#[test]
fn a_batchs_own_demos_are_not_listed() {
    let dir = Scratch::new("rename_chain");
    for name in [
        "dodstudio_chain_01.dem",
        "Dodstudio_Chain_02.DEM",
        "dodstudio_primer.dem",
        "dodstudio_src_01_a.dem",
        "dodstudio_chain_x.dem",
        "mine.dem",
    ] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let names: Vec<String> = demos_in(dir.path()).iter().map(|p| file_name(p)).collect();
    assert_eq!(names, ["dodstudio_chain_x.dem", "mine.dem"]);
}

/// A batch on a slow drive takes a while, and the game records over a demo
/// further down it.
#[test]
fn a_demo_recorded_over_during_the_batch_keeps_its_name() {
    let dir = Scratch::new("rename_over_meanwhile");
    for name in ["a.dem", "b.dem"] {
        std::fs::write(dir.join(name), b"listed").unwrap();
    }
    let renames = [("a.dem", "a2.dem"), ("b.dem", "b2.dem")].map(|(from, to)| {
        let pair = pair(&dir, from, to);
        let (size_bytes, modified_unix_secs) = size_and_date(Path::new(&pair.from));
        ListedRename {
            pair,
            size_bytes,
            modified_unix_secs,
        }
    });
    let mut on_done = |done, _| {
        if done == 1 {
            std::fs::write(dir.join("b.dem"), b"recorded over it").unwrap();
        }
    };
    let outcome = apply_listed(&renames, &dir.join("logs"), &dir.join("p47"), &mut on_done);
    assert_eq!(outcome.renamed.len(), 1, "{outcome:?}");
    assert!(dir.join("a2.dem").exists() && dir.join("b.dem").exists());
}

/// The taken name's second refusal lets the batch go, so the older one can be
/// put back.
#[test]
fn an_undo_whose_name_stays_taken_is_given_up_on_the_second_press() {
    let dir = Scratch::new("rename_undo_stays_taken");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"mine").unwrap();
    apply(&[pair(&dir, "a.dem", "b.dem")], &logs, &records);
    std::fs::write(dir.join("a.dem"), b"a copy").unwrap();
    assert!(undo_last(&logs, &records).given_up.is_empty());
    let given_up = undo_last(&logs, &records);
    assert_eq!(given_up.given_up.len(), 1);
    // The next press puts an older batch back: the reason must not ask for it.
    assert_eq!(
        given_up.failed[0].error,
        crate::messages::rename_undo::name_taken_given_up("a.dem")
    );
    assert_eq!(undoable(&logs), None);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("a copy"));
    assert_eq!(text_of(dir.path(), "b.dem").as_deref(), Some("mine"));
}

/// The mirror of a chain (B to C, then A to B) while a convert runs: neither
/// goes back, and both wait for as long as it takes.
#[test]
fn a_mirrored_chain_waits_together_for_a_running_convert() {
    let dir = Scratch::new("rename_undo_mirror_lock");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    let pairs = [pair(&dir, "b.dem", "c.dem"), pair(&dir, "a.dem", "b.dem")];
    assert!(apply(&pairs, &logs, &records).failed.is_empty());
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    for _ in 0..3 {
        let undone = undo_last(&logs, &records);
        assert!(undone.given_up.is_empty(), "{undone:?}");
        assert_eq!(undoable(&logs).map(|b| b.count), Some(2), "{undone:?}");
        assert_eq!(
            undone.failed[1].error,
            crate::messages::rename_undo::name_taken_by_batch("b.dem")
        );
    }
    drop(held);
    assert_eq!(undo_last(&logs, &records).renamed.len(), 2);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("a"));
    assert_eq!(text_of(dir.path(), "b.dem").as_deref(), Some("b"));
}

/// The drive fills after the first rename: the page has to say how many have
/// no Undo, not only when none has one.
#[test]
fn a_batch_whose_log_could_only_be_partly_saved_says_how_many_have_no_undo() {
    let dir = Scratch::new("rename_partly_saved");
    let logs = dir.join("logs");
    for name in ["a.dem", "b.dem", "c.dem"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let pairs = [
        pair(&dir, "a.dem", "a2.dem"),
        pair(&dir, "b.dem", "b2.dem"),
        pair(&dir, "c.dem", "c2.dem"),
    ];
    // Folders where the journal and the log's temporary file go.
    let mut on_done = |done, _| {
        if done == 1 {
            let log = undoable(&logs).unwrap().log;
            let tmp = format!("json.{}.tmp", std::process::id());
            for blocked in [
                journal_of(Path::new(&log)),
                Path::new(&log).with_extension(tmp),
            ] {
                std::fs::create_dir(blocked).unwrap();
            }
        }
    };
    let outcome = apply_reporting(&pairs, &logs, &dir.join("p47"), &mut on_done);
    assert_eq!((outcome.renamed.len(), outcome.without_undo), (3, 2));
    assert_eq!(undoable(&logs).unwrap().count, 1);
    // Saved whole, all of them have one.
    std::fs::write(dir.join("d.dem"), b"x").unwrap();
    let whole = apply(
        &[pair(&dir, "d.dem", "d2.dem")],
        &dir.join("l2"),
        &dir.join("p47"),
    );
    assert_eq!(whole.without_undo, 0);
}

/// The commonest way to have no Undo: the log's folder can't be written.
#[test]
fn a_batch_no_log_could_be_written_for_says_none_has_an_undo() {
    let dir = Scratch::new("rename_no_log");
    for name in ["a.dem", "b.dem"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let logs = dir.join("logs");
    std::fs::write(&logs, b"a file where the folder goes").unwrap();
    let pairs = [pair(&dir, "a.dem", "a2.dem"), pair(&dir, "b.dem", "b2.dem")];
    let outcome = apply(&pairs, &logs, &dir.join("p47"));
    assert_eq!((outcome.renamed.len(), outcome.without_undo), (2, 2));
}

/// Another Studio's Undo reached the log halfway: the journal of an undone log
/// is read by nothing, so what went in it since has no Undo either.
#[test]
fn a_batch_undone_elsewhere_whose_rest_could_not_be_saved_counts_it() {
    let dir = Scratch::new("rename_undone_elsewhere");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let names = ["a", "b", "c", "d"];
    for name in names {
        std::fs::write(dir.join(format!("{name}.dem")), b"x").unwrap();
    }
    let pairs = names.map(|n| pair(&dir, &format!("{n}.dem"), &format!("{n}2.dem")));
    let mut on_done = |done, _| {
        if done == 2 {
            let log = undoable(&logs).unwrap().log;
            assert_eq!(undo_last(&logs, &records).renamed.len(), 2);
            // A folder where the next log's temporary file goes.
            let next = log.replace("_000.json", "_001.json");
            assert_ne!(next, log);
            let tmp = format!("json.{}.tmp", std::process::id());
            std::fs::create_dir(Path::new(&next).with_extension(tmp)).unwrap();
        }
    };
    let outcome = apply_reporting(&pairs, &logs, &records, &mut on_done);
    assert_eq!((outcome.renamed.len(), outcome.without_undo), (4, 2));
}

/// The same with one rename the other Studio could not put back: its log is
/// still offered, and its journal read with it, so nothing is lost.
#[test]
fn a_batch_undone_in_part_elsewhere_loses_no_undo() {
    let dir = Scratch::new("rename_undone_in_part");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    let names = ["a", "b", "c", "d"];
    for name in names {
        std::fs::write(dir.join(format!("{name}.dem")), b"x").unwrap();
    }
    let pairs = names.map(|n| pair(&dir, &format!("{n}.dem"), &format!("{n}2.dem")));
    let mut on_done = |done, _| {
        if done == 2 {
            let log = undoable(&logs).unwrap().log;
            std::fs::write(dir.join("a.dem"), b"in the way").unwrap();
            assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
            let next = log.replace("_000.json", "_001.json");
            let tmp = format!("json.{}.tmp", std::process::id());
            std::fs::create_dir(Path::new(&next).with_extension(tmp)).unwrap();
        }
    };
    let outcome = apply_reporting(&pairs, &logs, &records, &mut on_done);
    assert_eq!((outcome.renamed.len(), outcome.without_undo), (4, 0));
    assert_eq!(undoable(&logs).map(|b| b.count), Some(3));
}

/// A first Undo refused for a convert says nothing of a file that takes the old
/// name after it: the press that finds the file asks to move it, and the one
/// after puts the demo back.
#[test]
fn a_name_taken_only_since_the_first_undo_gets_its_own_second_try() {
    let dir = Scratch::new("rename_undo_taken_later");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"mine").unwrap();
    apply(&[pair(&dir, "a.dem", "b.dem")], &logs, &records);
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    assert!(undo_last(&logs, &records).given_up.is_empty());
    drop(held);
    std::fs::write(dir.join("a.dem"), b"a copy").unwrap();
    let found = undo_last(&logs, &records);
    assert!(found.given_up.is_empty(), "{found:?}");
    assert_eq!(
        found.failed[0].error,
        crate::messages::rename_undo::name_taken("a.dem")
    );
    std::fs::remove_file(dir.join("a.dem")).unwrap();
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(dir.path(), "a.dem").as_deref(), Some("mine"));
}

/// B to C, then A to B, with a file at B's old name that stays: neither text of
/// the second press asks for another, which would undo the batch before.
#[test]
fn a_mirrored_chain_given_up_together_asks_for_no_more_undo() {
    use crate::messages::rename_undo as m;
    let dir = Scratch::new("rename_undo_mirror_given_up");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"a").unwrap();
    std::fs::write(dir.join("b.dem"), b"b").unwrap();
    let pairs = [pair(&dir, "b.dem", "c.dem"), pair(&dir, "a.dem", "b.dem")];
    assert!(apply(&pairs, &logs, &records).failed.is_empty());
    std::fs::write(dir.join("a.dem"), b"in the way").unwrap();
    let texts = |outcome: RenameOutcome| -> Vec<String> {
        outcome.failed.into_iter().map(|f| f.error).collect()
    };
    assert_eq!(
        texts(undo_last(&logs, &records)),
        [m::name_taken("a.dem"), m::name_taken_by_batch("b.dem")]
    );
    let second = undo_last(&logs, &records);
    assert_eq!(second.given_up.len(), 2);
    assert_eq!(
        texts(second),
        [
            m::name_taken_given_up("a.dem"),
            m::name_kept_by_batch("b.dem")
        ]
    );
}

/// Tried once stays tried while a convert holds the record: causes that take
/// turns can't hold back the batches before for ever.
#[test]
fn a_demo_tried_once_keeps_its_mark_while_a_convert_runs() {
    let dir = Scratch::new("rename_undo_mark_kept");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    std::fs::write(dir.join("a.dem"), b"mine").unwrap();
    apply(&[pair(&dir, "a.dem", "b.dem")], &logs, &records);
    std::fs::write(dir.join("a.dem"), b"a copy").unwrap();
    assert!(undo_last(&logs, &records).given_up.is_empty());
    std::fs::remove_file(dir.join("a.dem")).unwrap();
    let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
    assert!(undo_last(&logs, &records).given_up.is_empty());
    drop(held);
    std::fs::write(dir.join("a.dem"), b"a copy").unwrap();
    assert_eq!(undo_last(&logs, &records).given_up.len(), 1);
}

/// A log from before each rename had its mark: `retrying` marks them all, also
/// once a convert held up a press in between.
#[test]
fn an_older_logs_retrying_counts_as_tried() {
    for convert_first in [false, true] {
        let dir = Scratch::new("rename_undo_old_mark");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        std::fs::write(dir.join("b.dem"), b"mine").unwrap();
        std::fs::create_dir(&logs).unwrap();
        let log = RenameLog {
            created_unix_secs: 1,
            undone: false,
            retrying: true,
            renames: vec![logged(&dir, "a.dem", "b.dem")],
            folded: Vec::new(),
        };
        save_log(&logs.join("rename_1.json"), &log).unwrap();
        if convert_first {
            let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
            assert!(undo_last(&logs, &records).given_up.is_empty());
            drop(held);
        }
        std::fs::write(dir.join("a.dem"), b"a copy").unwrap();
        assert_eq!(undo_last(&logs, &records).given_up.len(), 1);
    }
}

/// One demo's second try fails while another's first does: the batch is still
/// the one the next Undo is for.
#[test]
fn a_demo_given_up_beside_one_that_waits_leaves_the_batch_offered() {
    let dir = Scratch::new("rename_undo_one_given_up");
    let (logs, records) = (dir.join("logs"), dir.join("p47"));
    for name in ["a.dem", "b.dem", "old.dem"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    apply(&[pair(&dir, "old.dem", "old2.dem")], &logs, &records);
    std::fs::create_dir_all(&logs).unwrap();
    let tried = LoggedRename {
        tried: true,
        ..logged(&dir, "a.dem", "a2.dem")
    };
    let log = RenameLog {
        created_unix_secs: now_unix_secs() + 60,
        undone: false,
        retrying: false,
        renames: vec![tried, logged(&dir, "b.dem", "b2.dem")],
        folded: Vec::new(),
    };
    for name in ["a2.dem", "b2.dem"] {
        std::fs::write(dir.join(name), b"mine").unwrap();
    }
    write_log(&logs, &log).unwrap();
    let undone = undo_last(&logs, &records);
    assert_eq!(undone.given_up, vec![pair(&dir, "a.dem", "a2.dem")]);
    assert_eq!(undoable(&logs).map(|b| b.count), Some(1));
    std::fs::remove_file(dir.join("b.dem")).unwrap();
    assert_eq!(undo_last(&logs, &records).renamed.len(), 1);
    assert_eq!(text_of(dir.path(), "old2.dem").as_deref(), Some("old.dem"));
}
