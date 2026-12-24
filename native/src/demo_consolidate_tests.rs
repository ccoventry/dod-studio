use super::log::{BatchLog, ConsolidateLog, still_out};
use super::moving::{COPY_CHUNK, copy_file, delete_original, move_file, part_of};
use super::*;
use crate::test_support::Scratch;

/// [`super::plan`] where every demo is an ordinary one.
fn plan(req: &Request, taken: &dyn Fn(&Path) -> bool, free_bytes: u64) -> Result<Plan, String> {
    plan_about(req, taken, free_bytes, &|_| About::Ordinary)
}

fn plan_about(
    req: &Request,
    taken: &dyn Fn(&Path) -> bool,
    free_bytes: u64,
    about: &dyn Fn(&Path) -> About,
) -> Result<Plan, String> {
    super::plan(
        req,
        &Disk {
            taken,
            about,
            real: &|p| p.to_path_buf(),
            same_file: &|_, _| false,
            bin: &|_, _| BinAnswer::Kept,
            free_bytes,
        },
    )
}

/// A test's own log and convert record folders.
struct Folders {
    logs: PathBuf,
    records: PathBuf,
}

impl Folders {
    fn new(dir: &Scratch) -> Self {
        Self {
            logs: dir.path().join("logs"),
            records: dir.path().join("records"),
        }
    }

    fn places(&self) -> Places<'_> {
        Places {
            log_dir: &self.logs,
            convert_records: &self.records,
        }
    }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn moved(from: &Path, to: &Path) -> MovedPair {
    MovedPair {
        from: text(from),
        to: text(to),
        kept: Vec::new(),
    }
}

fn demo(path: &str, size: u64) -> AuditedDemo {
    AuditedDemo {
        path: path.into(),
        size,
        ..AuditedDemo::default()
    }
}

fn game(path: &str) -> AuditedDemo {
    AuditedDemo {
        game_folder: true,
        ..demo(path, 1)
    }
}

fn request(keep: Vec<AuditedDemo>, recycle: Vec<AuditedDemo>) -> Request {
    Request {
        destination: r"F:\Demos".into(),
        keep,
        recycle,
        ..Request::default()
    }
}

fn targets(plan: &Plan) -> Vec<(&str, &str)> {
    plan.moves
        .iter()
        .map(|m| (m.from.as_str(), m.to.as_str()))
        .collect()
}

fn recycled(plan: &Plan) -> Vec<&str> {
    plan.recycle.iter().map(|r| r.path.as_str()).collect()
}

fn nothing_exists(_: &Path) -> bool {
    false
}

#[test]
fn two_different_demos_with_one_name_get_numbered() {
    let req = request(
        vec![
            demo(r"\\?\C:\a\match.dem", 10),
            demo(r"\\?\D:\b\match.dem", 20),
            demo(r"\\?\E:\c\MATCH.dem", 30),
        ],
        vec![],
    );
    let plan = plan(&req, &nothing_exists, u64::MAX).unwrap();
    assert_eq!(
        targets(&plan),
        [
            (r"\\?\C:\a\match.dem", r"F:\Demos\match.dem"),
            (r"\\?\D:\b\match.dem", r"F:\Demos\match_2.dem"),
            (r"\\?\E:\c\MATCH.dem", r"F:\Demos\MATCH_3.dem"),
        ]
    );
    assert_eq!(plan.renamed, 2);
    assert_eq!((plan.move_bytes, plan.copy_bytes), (60, 60));
}

#[test]
fn a_file_already_in_the_destination_is_never_replaced() {
    let req = request(vec![demo(r"C:\x\anzio.dem", 1)], vec![]);
    let taken = |p: &Path| p == Path::new(r"F:\Demos\anzio.dem");
    let plan = plan(&req, &taken, u64::MAX).unwrap();
    assert_eq!(
        targets(&plan),
        [(r"C:\x\anzio.dem", r"F:\Demos\anzio_2.dem")]
    );
}

#[test]
fn a_demo_already_in_the_destination_stays_and_keeps_its_name() {
    let req = request(
        vec![demo(r"F:\Demos\old\m.dem", 5), demo(r"C:\m.dem", 5)],
        vec![],
    );
    let plan = plan(
        &Request {
            layout: Layout::Subfolders,
            roots: vec![r"C:\".into(), r"F:\Demos".into()],
            ..req
        },
        &nothing_exists,
        u64::MAX,
    )
    .unwrap();
    assert_eq!(plan.already_there, 1);
    assert_eq!(targets(&plan), [(r"C:\m.dem", r"F:\Demos\m.dem")]);

    // Flat: the one already there claims its name first.
    let req = request(
        vec![demo(r"C:\anzio.dem", 1), demo(r"F:\Demos\anzio.dem", 1)],
        vec![],
    );
    let flat = self::plan(&req, &nothing_exists, u64::MAX).unwrap();
    assert_eq!(flat.already_there, 1);
    assert_eq!(targets(&flat), [(r"C:\anzio.dem", r"F:\Demos\anzio_2.dem")]);
}

#[test]
fn subfolders_are_kept_below_the_deepest_audited_folder() {
    let req = Request {
        layout: Layout::Subfolders,
        roots: vec![r"C:\".into(), r"C:\Users\x\Demos".into(), r"E:\".into()],
        ..request(
            vec![
                demo(r"\\?\C:\Users\x\Demos\wsod\day1\a.dem", 1),
                demo(r"\\?\C:\other\b.dem", 1),
                demo(r"\\?\E:\c.dem", 1),
                demo(r"\\?\G:\stray\d.dem", 1),
            ],
            vec![],
        )
    };
    let plan = plan(&req, &nothing_exists, u64::MAX).unwrap();
    assert_eq!(
        targets(&plan),
        [
            (r"\\?\C:\other\b.dem", r"F:\Demos\other\b.dem"),
            (
                r"\\?\C:\Users\x\Demos\wsod\day1\a.dem",
                r"F:\Demos\wsod\day1\a.dem"
            ),
            (r"\\?\E:\c.dem", r"F:\Demos\c.dem"),
            // Under no audited folder: straight in the destination.
            (r"\\?\G:\stray\d.dem", r"F:\Demos\d.dem"),
        ]
    );
}

#[test]
fn only_kept_copies_move_and_the_others_are_recycled() {
    let req = request(
        vec![demo(r"C:\keep.dem", 1)],
        vec![
            demo(r"D:\copy.dem", 1),
            // Listed as kept too: never recycled.
            demo(r"c:\KEEP.dem", 1),
            demo(r"D:\notes.txt", 1),
        ],
    );
    let plan = plan(&req, &nothing_exists, u64::MAX).unwrap();
    assert_eq!(targets(&plan), [(r"C:\keep.dem", r"F:\Demos\keep.dem")]);
    assert_eq!(recycled(&plan), [r"D:\copy.dem"]);
}

#[test]
fn game_folder_demos_stay_unless_asked_for() {
    let req = request(
        vec![game(r"C:\HL\dod\pov.dem"), demo(r"C:\x\b.dem", 1)],
        vec![game(r"C:\HL\dod\copy.dem")],
    );
    let plan_default = plan(&req, &nothing_exists, u64::MAX).unwrap();
    assert_eq!(targets(&plan_default), [(r"C:\x\b.dem", r"F:\Demos\b.dem")]);
    assert_eq!(plan_default.stay_in_game_folders, 1);
    assert_eq!(plan_default.copies_in_game_folders, 1);
    assert!(plan_default.recycle.is_empty());

    let ticked = Request {
        include_game_folders: true,
        ..req
    };
    let plan_ticked = self::plan(&ticked, &nothing_exists, u64::MAX).unwrap();
    assert_eq!(plan_ticked.moves.len(), 2);
    assert_eq!(recycled(&plan_ticked), [r"C:\HL\dod\copy.dem"]);
}

#[test]
fn only_moves_between_drives_need_space() {
    let req = request(
        vec![demo(r"F:\x\a.dem", 100), demo(r"C:\b.dem", 50)],
        vec![],
    );
    let plan = plan(&req, &nothing_exists, 60).unwrap();
    assert_eq!(plan.move_bytes, 150);
    assert_eq!(plan.copy_bytes, 50);
    assert!(plan.enough_space);
    assert!(
        !plan
            .moves
            .iter()
            .find(|m| m.from == r"F:\x\a.dem")
            .unwrap()
            .cross_drive
    );
    let tight = self::plan(&req, &nothing_exists, 49).unwrap();
    assert!(!tight.enough_space);
}

#[test]
fn no_destination_is_refused() {
    let req = Request {
        destination: "  ".into(),
        ..request(vec![], vec![])
    };
    assert!(plan(&req, &nothing_exists, 0).is_err());
}

#[test]
fn drives_compare_by_letter_or_share() {
    assert_eq!(drive_of(&comparable(r"\\?\C:\a\b.dem")), "c:");
    assert_eq!(drive_of(&comparable(r"\\?\UNC\nas\d\x.dem")), r"\\nas\d");
    assert_eq!(drive_of(&comparable(r"\\nas\d\y\z.dem")), r"\\nas\d");
}

#[test]
fn a_batch_moves_logs_recycles_and_undoes() {
    let dir = Scratch::new("consolidate_batch");
    let folders = Folders::new(&dir);
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("sub").join("a.dem"), b"aaaa").unwrap();
    std::fs::write(src.join("b.dem"), b"bb").unwrap();
    std::fs::write(src.join("copy.dem"), b"bb").unwrap();
    let dest = dir.path().join("all");
    let path = |p: PathBuf| p.to_string_lossy().into_owned();
    let req = Request {
        destination: path(dest.clone()),
        layout: Layout::Subfolders,
        roots: vec![path(src.clone())],
        keep: vec![
            demo(&path(src.join("sub").join("a.dem")), 4),
            demo(&path(src.join("b.dem")), 2),
        ],
        recycle: vec![],
        include_game_folders: false,
    };
    let mut reports = Vec::new();
    let outcome = run(&req, folders.places(), &AtomicBool::new(false), &mut |p| {
        reports.push(p.clone())
    })
    .unwrap();
    assert_eq!(outcome.moved.len(), 2, "{outcome:?}");
    assert!(outcome.failed.is_empty());
    assert_eq!(
        std::fs::read(dest.join("sub").join("a.dem")).unwrap(),
        b"aaaa"
    );
    assert!(!src.join("b.dem").exists());
    let last = reports.last().unwrap();
    assert_eq!((last.files_done, last.bytes_done), (2, 6));

    let batch = undoable(&folders.logs).unwrap();
    assert_eq!(batch.count, 2);
    let undone = undo_last(folders.places(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!(undone.moved.len(), 2);
    assert!(src.join("sub").join("a.dem").exists());
    assert!(src.join("b.dem").exists());
    assert_eq!(undoable(&folders.logs), None);
    assert_eq!(
        undo_last(folders.places(), &AtomicBool::new(false), &mut |_| {}).unwrap(),
        Outcome::default()
    );
}

/// A batch whose kept copy moved into the destination: the copies are
/// compared with it where it is now.
fn moved_batch(dir: &Scratch) -> (Plan, Outcome, PathBuf, PathBuf, PathBuf) {
    use crate::demo_compare::tests::demo_bytes;
    let src = dir.path().join("src");
    let dest = dir.path().join("all");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    let kept_was = src.join("m.dem");
    let kept_now = dest.join("m.dem");
    let same = src.join("same.dem");
    let other = src.join("other.dem");
    std::fs::write(&kept_now, demo_bytes(1)).unwrap();
    std::fs::write(&same, demo_bytes(1)).unwrap();
    std::fs::write(&other, demo_bytes(2)).unwrap();
    let copy = |p: &Path| PlannedRecycle {
        path: text(p),
        keep: text(&kept_was),
    };
    let plan = Plan {
        recycle: vec![copy(&same), copy(&other)],
        ..Plan::default()
    };
    let outcome = Outcome {
        moved: vec![moved(&kept_was, &kept_now)],
        ..Outcome::default()
    };
    (plan, outcome, same, other, kept_now)
}

#[test]
fn only_a_byte_for_byte_copy_of_the_moved_kept_demo_is_recycled() {
    let dir = Scratch::new("consolidate_check");
    let (plan, mut outcome, same, other, _) = moved_batch(&dir);
    let mut steps = Vec::new();
    let recyclable = check_copies(&plan, &mut outcome, &AtomicBool::new(false), &mut |p| {
        steps.push((p.step, p.files_done, p.files_total))
    });
    assert_eq!(recyclable, [same.to_string_lossy().into_owned()]);
    assert_eq!(outcome.recycle_failed.len(), 1);
    let refused = &outcome.recycle_failed[0];
    assert_eq!(refused.path, other.to_string_lossy());
    assert!(refused.not_a_copy);
    assert!(
        refused.error.contains("not an exact copy"),
        "{}",
        refused.error
    );
    assert_eq!(steps.last(), Some(&(Step::Checking, 2, 2)));
}

#[test]
fn a_copy_whose_kept_demo_is_gone_or_is_itself_is_not_recycled() {
    let dir = Scratch::new("consolidate_check_gone");
    let (mut plan, mut outcome, same, _, kept_now) = moved_batch(&dir);
    std::fs::remove_file(&kept_now).unwrap();
    plan.recycle.truncate(1);
    let itself = dir.path().join("itself.dem");
    std::fs::write(&itself, b"x").unwrap();
    let itself = itself.to_string_lossy().into_owned();
    plan.recycle.push(PlannedRecycle {
        path: itself.clone(),
        keep: itself,
    });
    let no = AtomicBool::new(false);
    assert!(check_copies(&plan, &mut outcome, &no, &mut |_| {}).is_empty());
    let errors: Vec<(&str, bool)> = outcome
        .recycle_failed
        .iter()
        .map(|f| (f.error.as_str(), f.not_a_copy))
        .collect();
    assert!(errors[0].0.contains("no longer there"), "{errors:?}");
    assert!(errors[1].0.contains("is the copy being kept"), "{errors:?}");
    assert!(errors.iter().all(|(_, not_a_copy)| !not_a_copy));
    assert!(same.exists());
}

#[test]
fn a_cancel_before_the_check_recycles_nothing() {
    let dir = Scratch::new("consolidate_check_cancel");
    let (plan, mut outcome, _, _, _) = moved_batch(&dir);
    let recyclable = check_copies(&plan, &mut outcome, &AtomicBool::new(true), &mut |_| {});
    assert!(recyclable.is_empty());
    assert!(outcome.cancelled);
}

#[test]
fn a_run_keeps_a_copy_that_differs_and_says_why() {
    use crate::demo_compare::tests::demo_bytes;
    let dir = Scratch::new("consolidate_differs");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("m.dem"), demo_bytes(1)).unwrap();
    std::fs::write(src.join("m_other.dem"), demo_bytes(2)).unwrap();
    let dest = dir.path().join("all");
    let path = |p: PathBuf| p.to_string_lossy().into_owned();
    let size = demo_bytes(1).len() as u64;
    let req = Request {
        destination: path(dest.clone()),
        keep: vec![demo(&path(src.join("m.dem")), size)],
        recycle: vec![AuditedDemo {
            keep: path(src.join("m.dem")),
            ..demo(&path(src.join("m_other.dem")), size)
        }],
        ..Request::default()
    };
    let outcome = run(
        &req,
        Folders::new(&dir).places(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.moved.len(), 1, "{outcome:?}");
    assert!(outcome.recycled.is_empty());
    assert_eq!(outcome.recycle_failed.len(), 1);
    assert!(outcome.recycle_failed[0].not_a_copy);
    // Studio remembers the two as different from where the kept one is now.
    assert_eq!(
        outcome.recycle_failed[0].kept_at,
        Some(text(&dest.join("m.dem")))
    );
    assert!(src.join("m_other.dem").exists());
    assert!(dest.join("m.dem").exists());
}

#[test]
fn a_copy_keeps_the_modified_time_and_never_replaces() {
    let dir = Scratch::new("consolidate_copy");
    let from = dir.path().join("a.dem");
    let to = dir.path().join("b.dem");
    std::fs::write(&from, vec![7u8; COPY_CHUNK + 10]).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    std::fs::File::options()
        .write(true)
        .open(&from)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let mut bytes = 0;
    assert!(copy_file(&from, &to, &AtomicBool::new(false), &mut |n| bytes += n).is_ok());
    assert_eq!(bytes, COPY_CHUNK as u64 + 10);
    assert_eq!(std::fs::metadata(&to).unwrap().modified().unwrap(), old);
    // A second copy onto it is refused.
    assert!(copy_file(&from, &to, &AtomicBool::new(false), &mut |_| {}).is_err());
    // A cancelled copy leaves nothing behind.
    let c = dir.path().join("c.dem");
    assert!(matches!(
        copy_file(&from, &c, &AtomicBool::new(true), &mut |_| {}),
        Err(MoveError::Cancelled)
    ));
    assert!(!c.exists());
}

#[test]
fn a_move_never_replaces_and_reports_a_missing_source() {
    let dir = Scratch::new("consolidate_refuse");
    let a = dir.path().join("a.dem");
    let b = dir.path().join("b.dem");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    let no = AtomicBool::new(false);
    assert!(matches!(
        move_file(&a, &b, &no, &mut |_| {}),
        Err(MoveError::Failed(_))
    ));
    assert_eq!(std::fs::read(&b).unwrap(), b"b");
    let gone = dir.path().join("gone.dem");
    assert!(matches!(
        move_file(&gone, &dir.path().join("x.dem"), &no, &mut |_| {}),
        Err(MoveError::Failed(_))
    ));
}

/// The toast shows only the first failure's text, so it names the demo.
#[test]
fn a_failed_move_names_the_demo() {
    let dir = Scratch::new("consolidate_fail_names");
    let gone = dir.path().join("gone.dem");
    let plan = Plan {
        moves: vec![PlannedMove {
            from: gone.to_string_lossy().into_owned(),
            to: dir
                .path()
                .join("all")
                .join("gone.dem")
                .to_string_lossy()
                .into_owned(),
            size: 1,
            cross_drive: false,
            renamed: false,
            kept: vec![],
        }],
        ..Plan::default()
    };
    let outcome = run_plan(
        &plan,
        Folders::new(&dir).places(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    let error = &outcome.failed[0].error;
    assert!(error.contains(&gone.display().to_string()), "{error}");
    assert!(
        error.contains(crate::messages::consolidate::SOURCE_GONE),
        "{error}"
    );
}

#[test]
fn a_cancelled_undo_keeps_what_it_did_not_reach() {
    let dir = Scratch::new("consolidate_undo_cancel");
    let folders = Folders::new(&dir);
    let log = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(dir.path()),
        moves: vec![moved(Path::new("a"), Path::new("b"))],
        ..ConsolidateLog::default()
    };
    let p = log::new_log_path(&folders.logs, 1).unwrap();
    log::save(&p, &log).unwrap();
    let outcome = undo_last(folders.places(), &AtomicBool::new(true), &mut |_| {}).unwrap();
    assert!(outcome.cancelled);
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);
}

/// A copy is written under another name until it is whole, so one cut off is
/// never listed as a demo, and what an earlier cut left is written over.
#[test]
fn a_copy_takes_its_name_only_once_it_is_whole() {
    let dir = Scratch::new("consolidate_part");
    let (from, to) = (dir.join("a.dem"), dir.join("b.dem"));
    std::fs::write(&from, b"whole").unwrap();
    std::fs::write(part_of(&to), b"half of an earlier one").unwrap();
    assert!(!is_demo(&text(&part_of(&to))));
    let seen_early = std::cell::Cell::new(false);
    copy_file(&from, &to, &AtomicBool::new(false), &mut |_| {
        seen_early.set(to.exists())
    })
    .unwrap();
    assert!(!seen_early.get());
    assert_eq!(std::fs::read(&to).unwrap(), b"whole");
    assert!(!part_of(&to).exists());
}

/// Studio closed in the middle of a batch: the demos that moved can be put
/// back, the one noted but not moved is no part of it, and the half-written
/// copy goes.
#[test]
fn a_batch_cut_off_keeps_its_undo() {
    let dir = Scratch::new("consolidate_cut");
    let folders = Folders::new(&dir);
    let (src, dest) = (dir.join("src"), dir.join("all"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    let pair = |name: &str| moved(&src.join(name), &dest.join(name));
    for name in ["a.dem", "b.dem", "c.dem"] {
        std::fs::write(src.join(name), name).unwrap();
    }
    let log = BatchLog::start(&folders.logs, 5, &text(&dest)).unwrap();
    for name in ["a.dem", "b.dem", "c.dem"] {
        log.about_to_move(&pair(name)).unwrap();
        if name != "c.dem" {
            std::fs::rename(src.join(name), dest.join(name)).unwrap();
        }
    }
    std::fs::write(part_of(&dest.join("c.dem")), b"half").unwrap();
    drop(log);

    assert!(still_out(&pair("c.dem")).is_empty());
    assert_eq!(still_out(&pair("a.dem")), [pair("a.dem")]);
    assert_eq!(undoable(&folders.logs).unwrap().count, 2);
    let outcome = undo_last(folders.places(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!(outcome.moved.len(), 2, "{outcome:?}");
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    for name in ["a.dem", "b.dem", "c.dem"] {
        assert_eq!(std::fs::read(src.join(name)).unwrap(), name.as_bytes());
    }
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
    assert_eq!(undoable(&folders.logs), None);
}

/// A virus scan opens the part file while it is written: the copy waits for
/// it rather than fail.
#[cfg(windows)]
#[test]
fn a_copy_held_open_for_a_moment_still_takes_its_name() {
    use crate::sys::file_in_use::IN_USE_PAUSE;
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("consolidate_part_held");
    let (from, to) = (dir.join("from.dem"), dir.join("to.dem"));
    std::fs::write(&from, b"demo").unwrap();
    let mut scan = None;
    copy_file(&from, &to, &AtomicBool::new(false), &mut |_| {
        // Shared for reading and writing, not for a rename.
        let mut open = std::fs::File::options();
        let held = open.read(true).share_mode(3).open(part_of(&to)).unwrap();
        scan = Some(std::thread::spawn(move || {
            std::thread::sleep(IN_USE_PAUSE);
            drop(held);
        }));
    })
    .unwrap();
    scan.unwrap().join().unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"demo");
}

/// A batch cut off in its first copy left nothing to undo: the next run
/// clears its log and its half-written copy.
#[test]
fn a_batch_cut_off_before_a_demo_moved_is_cleared_up() {
    let dir = Scratch::new("consolidate_cut_first");
    let folders = Folders::new(&dir);
    let (from, to) = (dir.join("a.dem"), dir.join("a2.dem"));
    std::fs::write(&from, b"a").unwrap();
    let log = BatchLog::start(&folders.logs, 5, &text(dir.path())).unwrap();
    log.about_to_move(&moved(&from, &to)).unwrap();
    std::fs::write(part_of(&to), b"half").unwrap();
    drop(log);
    assert_eq!(undoable(&folders.logs), None);
    let undone = undo_last(folders.places(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!(undone, Outcome::default());
    assert!(from.exists() && !part_of(&to).exists());
    assert_eq!(std::fs::read_dir(&folders.logs).unwrap().count(), 0);
}

/// An Undo cut off leaves only what it had not put back.
#[test]
fn an_undo_cut_off_is_carried_on_by_the_next() {
    let dir = Scratch::new("consolidate_undo_cut");
    let folders = Folders::new(&dir);
    let (src, dest) = (dir.join("src"), dir.join("all"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    // `back` is home already, `out` is not.
    std::fs::write(src.join("back.dem"), b"1").unwrap();
    std::fs::write(dest.join("out.dem"), b"2").unwrap();
    let mut log = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(&dest),
        moves: ["back.dem", "out.dem"]
            .map(|n| moved(&src.join(n), &dest.join(n)))
            .to_vec(),
        ..ConsolidateLog::default()
    };
    let p = log::new_log_path(&folders.logs, 1).unwrap();
    log::save(&p, &log).unwrap();
    log::start_undo(&p, &mut log).unwrap();
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);
    let outcome = undo_last(folders.places(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!((outcome.moved.len(), outcome.failed.len()), (1, 0));
    assert!(src.join("out.dem").exists());
    assert_eq!(undoable(&folders.logs), None);
}

/// With no Undo log there is no batch.
#[test]
fn nothing_moves_when_the_undo_log_cannot_be_written() {
    let dir = Scratch::new("consolidate_no_log");
    let folders = Folders::new(&dir);
    // A file where the log folder should be.
    std::fs::write(&folders.logs, b"").unwrap();
    let demo_path = dir.join("a.dem");
    std::fs::write(&demo_path, b"a").unwrap();
    let req = Request {
        destination: text(&dir.join("all")),
        keep: vec![demo(&text(&demo_path), 1)],
        ..Request::default()
    };
    let no = AtomicBool::new(false);
    assert!(run(&req, folders.places(), &no, &mut |_| {}).is_err());
    assert!(demo_path.exists());
}

/// A convert, a Rename Demos batch or another Studio's Consolidate holds the
/// record lock: neither a run nor an Undo starts.
#[test]
fn nothing_moves_while_another_job_holds_the_records() {
    let dir = Scratch::new("consolidate_lock");
    let folders = Folders::new(&dir);
    let demo_path = dir.join("a.dem");
    std::fs::write(&demo_path, b"a").unwrap();
    let req = Request {
        destination: text(&dir.join("all")),
        keep: vec![demo(&text(&demo_path), 1)],
        ..Request::default()
    };
    let no = AtomicBool::new(false);
    let held = lock::try_hold(&folders.records).unwrap();
    assert!(run(&req, folders.places(), &no, &mut |_| {}).is_err());
    assert!(undo_last(folders.places(), &no, &mut |_| {}).is_err());
    assert!(demo_path.exists());
    drop(held);
    assert!(run(&req, folders.places(), &no, &mut |_| {}).is_ok());
}

#[test]
fn studio_files_and_online_only_demos_stay_with_their_copies() {
    let copy_of = |path: &str, keep: &str| AuditedDemo {
        keep: keep.into(),
        ..demo(path, 1)
    };
    let req = request(
        vec![
            demo(r"C:\appdata\trimmed\a.dem", 1),
            demo(r"G:\My Drive\b.dem", 1),
            demo(r"C:\c.dem", 1),
        ],
        vec![
            copy_of(r"D:\a.dem", r"C:\appdata\trimmed\a.dem"),
            copy_of(r"D:\b.dem", r"G:\My Drive\b.dem"),
            copy_of(r"G:\My Drive\c.dem", r"C:\c.dem"),
            copy_of(r"D:\c.dem", r"C:\c.dem"),
        ],
    );
    let about = |p: &Path| match text(p) {
        t if t.contains("appdata") => About::StudioFile,
        t if t.starts_with("G:") => About::OnlineOnly(None),
        _ => About::Ordinary,
    };
    let plan = plan_about(&req, &nothing_exists, u64::MAX, &about).unwrap();
    assert_eq!(targets(&plan), [(r"C:\c.dem", r"F:\Demos\c.dem")]);
    assert_eq!(recycled(&plan), [r"D:\c.dem"]);
    assert_eq!((plan.stay_online_only, plan.copies_of_staying), (2, 2));
}

#[test]
fn a_kept_original_goes_where_its_converted_demo_goes() {
    // Two folders hold the same converted pair. The audit keeps the demo of
    // one and the kept original of the other.
    let req = Request {
        keep: vec![
            demo(r"C:\one\m.dem", 10),
            demo(r"D:\two\m_p47.dem", 10),
            // A demo of its own that merely has such a name.
            demo(r"C:\other\m_p47.dem", 5),
        ],
        recycle: vec![
            AuditedDemo {
                keep: r"C:\one\m.dem".into(),
                ..demo(r"D:\two\m.dem", 10)
            },
            AuditedDemo {
                keep: r"D:\two\m_p47.dem".into(),
                ..demo(r"C:\one\m_p47.dem", 10)
            },
        ],
        ..request(vec![], vec![])
    };
    let about = |p: &Path| match text(p).as_str() {
        r"D:\two\m_p47.dem" => About::KeptOriginalOf(r"D:\two\m.dem".into()),
        r"C:\one\m_p47.dem" => About::KeptOriginalOf(r"C:\one\m.dem".into()),
        _ => About::Ordinary,
    };
    let plan = plan_about(&req, &nothing_exists, u64::MAX, &about).unwrap();
    assert_eq!(
        targets(&plan),
        [
            (r"C:\one\m.dem", r"F:\Demos\m.dem"),
            (r"C:\other\m_p47.dem", r"F:\Demos\m_p47_2.dem"),
        ]
    );
    assert_eq!(
        plan.moves[0].kept,
        [KeptPair {
            from: r"C:\one\m_p47.dem".into(),
            to: r"F:\Demos\m_p47.dem".into(),
        }]
    );
    assert_eq!((plan.kept_originals, plan.move_bytes), (1, 25));
    // The other pair stays whole: neither half is recycled or moved.
    assert!(plan.recycle.is_empty());
    assert_eq!(plan.converted_copies, 1);
}

/// A converted pair whose original is only in the cloud stays whole.
#[test]
fn a_converted_demo_stays_beside_its_online_only_original() {
    let req = request(vec![demo(r"C:\m.dem", 1), demo(r"C:\m_p47.dem", 1)], vec![]);
    let about = |p: &Path| match text(p).as_str() {
        r"C:\m_p47.dem" => About::OnlineOnly(Some(r"C:\m.dem".into())),
        _ => About::Ordinary,
    };
    let plan = plan_about(&req, &nothing_exists, u64::MAX, &about).unwrap();
    assert!(plan.moves.is_empty());
    assert_eq!(plan.stay_online_only, 2);
}

/// A demo converted in place (#1553), its original beside it and the convert
/// record that names both.
struct ConvertedPair {
    demo_at: PathBuf,
    kept_at: PathBuf,
    dest: PathBuf,
    record: PathBuf,
    size: u64,
}

impl ConvertedPair {
    fn new(dir: &Scratch, folders: &Folders) -> Self {
        use crate::patch::protocol47::tests_support::as_protocol_47;
        use crate::patch::protocol47_files::record::{
            BatchFile, ConvertBatch, ConvertEntry, EntryState,
        };
        use crate::patch::protocol47_files::swap::hash_text;
        let (src, dest) = (dir.join("src"), dir.join("all"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::create_dir_all(&folders.records).unwrap();
        let converted = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let (demo_at, kept_at) = (src.join("m.dem"), src.join("m_p47.dem"));
        std::fs::write(&demo_at, &converted).unwrap();
        std::fs::write(&kept_at, as_protocol_47(&converted)).unwrap();
        let record = BatchFile {
            path: folders.records.join("convert_1_000.json"),
            batch: ConvertBatch {
                created_unix_secs: 1,
                entries: vec![ConvertEntry {
                    path: demo_at.clone(),
                    kept: kept_at.clone(),
                    size_bytes: converted.len() as u64,
                    hash: hash_text(&converted),
                    twin: None,
                    part: None,
                    aside: None,
                    volume: crate::sys::volume::serial_of(&src),
                    state: EntryState::Converted,
                }],
            },
        };
        record::save(&record).unwrap();
        Self {
            demo_at,
            kept_at,
            dest,
            record: record.path,
            size: converted.len() as u64,
        }
    }

    fn on_record(&self) -> (PathBuf, PathBuf) {
        let entry = record::read(&self.record).unwrap().batch.entries.remove(0);
        (entry.path, entry.kept)
    }

    fn request(&self) -> Request {
        Request {
            destination: text(&self.dest),
            keep: vec![
                demo(&text(&self.demo_at), self.size),
                demo(&text(&self.kept_at), self.size),
            ],
            ..Request::default()
        }
    }
}

/// A demo converted in place (#1553) moves with the original kept beside it,
/// under the name that ties them, and the convert record follows both ways.
#[test]
fn a_converted_pair_moves_whole_and_its_record_follows() {
    let dir = Scratch::new("consolidate_p47");
    let folders = Folders::new(&dir);
    let pair = ConvertedPair::new(&dir, &folders);
    let (demo_at, kept_at, dest) = (&pair.demo_at, &pair.kept_at, &pair.dest);
    // The destination has an unrelated m.dem, so the pair is numbered.
    std::fs::write(dest.join("m.dem"), b"another").unwrap();
    let req = pair.request();
    let no = AtomicBool::new(false);
    let outcome = run(&req, folders.places(), &no, &mut |_| {}).unwrap();
    assert!(outcome.failed.is_empty(), "{outcome:?}");
    assert_eq!(outcome.moved.len(), 1);
    let (new_demo, new_kept) = (dest.join("m_2.dem"), dest.join("m_2_p47.dem"));
    assert!(new_demo.exists() && new_kept.exists());
    assert!(!demo_at.exists() && !kept_at.exists());
    assert_eq!(kept::converted_partner(&new_kept), Some(new_demo.clone()));
    assert_eq!(pair.on_record(), (new_demo.clone(), new_kept));

    let undone = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert!(undone.failed.is_empty(), "{undone:?}");
    assert!(demo_at.exists() && kept_at.exists() && !new_demo.exists());
    assert_eq!(pair.on_record(), (demo_at.clone(), kept_at.clone()));

    // A copy that is a converted demo with its original beside it is never
    // recycled, whatever the plan says.
    let copy = Plan {
        recycle: vec![PlannedRecycle {
            path: text(demo_at),
            keep: text(&dest.join("m.dem")),
        }],
        ..Plan::default()
    };
    let mut refused = Outcome::default();
    assert!(check_copies(&copy, &mut refused, &no, &mut |_| {}).is_empty());
    assert!(refused.recycle_failed[0].error.contains("protocol 47"));
}

/// An Undo cut off once the converted demo is back, while its original is
/// still copied: the original is in the destination alone, and the next Undo
/// puts it back.
#[test]
fn an_undo_cut_off_between_a_demo_and_its_original_puts_the_original_back() {
    use crate::patch::protocol47_files::follow::follow_rename;
    use crate::sys::volume::serial_of;
    let dir = Scratch::new("consolidate_p47_undo_cut");
    let folders = Folders::new(&dir);
    let pair = ConvertedPair::new(&dir, &folders);
    let (new_demo, new_kept) = (pair.dest.join("m.dem"), pair.dest.join("m_p47.dem"));
    let no = AtomicBool::new(false);
    run(&pair.request(), folders.places(), &no, &mut |_| {}).unwrap();
    assert!(new_demo.exists() && new_kept.exists());

    let (path, mut log) = log::newest(&folders.logs).unwrap().unwrap();
    log::start_undo(&path, &mut log).unwrap();
    std::fs::write(part_of(&pair.kept_at), b"half").unwrap();
    // The convert records' start-up recovery follows the demo alone.
    let back = [(new_demo, pair.demo_at.clone())];
    follow_rename(&folders.records, &back, serial_of(&pair.dest)).unwrap();
    std::fs::rename(&back[0].0, &back[0].1).unwrap();

    // The next job's clean-up keeps the log.
    log::clear_cut_off(&folders.logs);
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);
    let undone = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert_eq!(undone.moved, [moved(&new_kept, &pair.kept_at)]);
    assert!(undone.failed.is_empty(), "{undone:?}");
    assert_eq!(
        kept::kept_originals_of(&pair.demo_at),
        std::slice::from_ref(&pair.kept_at)
    );
    assert!(!part_of(&pair.kept_at).exists());
    assert_eq!(
        pair.on_record(),
        (pair.demo_at.clone(), pair.kept_at.clone())
    );
    assert_eq!(undoable(&folders.logs), None);
}

/// The pair fails halfway (its original's new name is taken) and the demo's
/// old place is taken too, so the demo stays where it went: that is what the
/// outcome and the Undo log say.
#[test]
fn a_demo_that_could_not_go_back_is_logged_where_it_is() {
    let dir = Scratch::new("consolidate_stuck");
    let folders = Folders::new(&dir);
    let pair = ConvertedPair::new(&dir, &folders);
    let (new_demo, new_kept) = (pair.dest.join("m.dem"), pair.dest.join("m_p47.dem"));
    let no = AtomicBool::new(false);
    let outcome = run(&pair.request(), folders.places(), &no, &mut |p| {
        // Between the demo's move and its original's.
        if p.bytes_done > 0 && !new_kept.exists() {
            std::fs::write(&new_kept, b"in the way").unwrap();
            std::fs::write(&pair.demo_at, b"in the way too").unwrap();
        }
    })
    .unwrap();
    assert_eq!(outcome.moved, [moved(&pair.demo_at, &new_demo)]);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert!(outcome.failed[0].error.contains("could not go back"));
    assert_eq!(std::fs::metadata(&new_demo).unwrap().len(), pair.size);
    assert!(pair.kept_at.exists());

    // Once its old place is free, the Undo puts it back beside its original.
    std::fs::remove_file(&pair.demo_at).unwrap();
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);
    let undone = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert!(undone.failed.is_empty(), "{undone:?}");
    assert_eq!(std::fs::metadata(&pair.demo_at).unwrap().len(), pair.size);
    assert_eq!(undoable(&folders.logs), None);
}

#[test]
fn the_files_of_a_move_that_stand_are_told_one_by_one() {
    let kept = |n: u8| KeptPair {
        from: format!("old_{n}"),
        to: format!("new_{n}"),
    };
    let pair = MovedPair {
        kept: vec![kept(1), kept(2)],
        ..moved(Path::new("old"), Path::new("new"))
    };
    assert_eq!(pair.part(|_| true), std::slice::from_ref(&pair));
    assert!(pair.part(|_| false).is_empty());
    let with_demo = pair.part(|at| at != "new_1");
    assert_eq!(with_demo[0].kept, [kept(2)]);
    // Without its demo, an original is a move of its own.
    let alone = pair.part(|at| at == "new_2");
    assert_eq!(alone, [moved(Path::new("old_2"), Path::new("new_2"))]);
}

/// The original is deleted only after its copy is whole; when that delete
/// says it failed, whichever file is certain to be there is kept.
#[test]
fn a_copy_is_dropped_only_when_the_original_is_still_there() {
    let dir = Scratch::new("consolidate_delete_original");
    let (from, to) = (dir.join("from.dem"), dir.join("to.dem"));
    let refused = || Err(std::io::ErrorKind::PermissionDenied.into());
    std::fs::write(&from, b"demo").unwrap();
    std::fs::write(&to, b"demo").unwrap();
    assert!(matches!(
        delete_original(&from, &to, refused),
        Err(MoveError::Failed(_))
    ));
    assert!(from.exists() && !to.exists());

    // The delete worked, or its drive went: the copy may be the only one.
    std::fs::rename(&from, &to).unwrap();
    assert!(delete_original(&from, &to, refused).is_ok());
    assert_eq!(std::fs::read(&to).unwrap(), b"demo");
}

/// The drive the demos went to is unplugged, or another has its letter.
#[test]
fn an_undo_waits_for_the_drive_the_demos_are_on() {
    let dir = Scratch::new("consolidate_undo_away");
    let folders = Folders::new(&dir);
    let (src, dest) = (dir.join("src"), dir.join("all"));
    std::fs::create_dir_all(&src).unwrap();
    let another_volume = crate::sys::volume::serial_of(dir.path()).map(|serial| !serial);
    let log = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(&dest),
        volume: another_volume,
        moves: vec![moved(&src.join("a.dem"), &dest.join("a.dem"))],
        ..ConsolidateLog::default()
    };
    let p = log::new_log_path(&folders.logs, 1).unwrap();
    log::save(&p, &log).unwrap();
    let no = AtomicBool::new(false);
    let refused = undo_last(folders.places(), &no, &mut |_| {}).unwrap_err();
    assert!(refused.contains("isn't there"), "{refused}");
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);

    // The drive is back.
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("a.dem"), b"a").unwrap();
    let back = ConsolidateLog {
        volume: another_volume.map(|serial| !serial),
        ..log
    };
    log::save(&p, &back).unwrap();
    let undone = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert_eq!(undone.moved.len(), 1, "{undone:?}");
    assert!(src.join("a.dem").exists());
}

/// A cut-off batch whose drive is away, with another file at the demo's old
/// place since, still has its Undo once the drive is back.
#[test]
fn a_cut_off_batch_on_a_drive_that_is_away_keeps_its_log() {
    let dir = Scratch::new("consolidate_cut_away");
    let folders = Folders::new(&dir);
    let from = dir.join("a.dem");
    std::fs::write(&from, b"another").unwrap();
    let log = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(&dir.join("all")),
        volume: crate::sys::volume::serial_of(dir.path()).map(|serial| !serial),
        moves: vec![moved(&from, &dir.join("all").join("a.dem"))],
        undoing: true,
        ..ConsolidateLog::default()
    };
    let p = log::new_log_path(&folders.logs, 1).unwrap();
    log::save(&p, &log).unwrap();
    log::clear_cut_off(&folders.logs);
    assert!(p.exists());
}

/// That batch is the one Undo is about, and it waits: an older one is not
/// undone in its place.
#[test]
fn no_older_batch_is_undone_while_a_cut_off_ones_drive_is_away() {
    let dir = Scratch::new("consolidate_cut_away_older");
    let folders = Folders::new(&dir);
    let (old_home, old_at) = (dir.join("old.dem"), dir.join("older").join("old.dem"));
    std::fs::create_dir_all(dir.join("older")).unwrap();
    std::fs::write(&old_at, b"old").unwrap();
    let from = dir.join("a.dem");
    std::fs::write(&from, b"another").unwrap();
    let older = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(&dir.join("older")),
        moves: vec![moved(&old_home, &old_at)],
        ..ConsolidateLog::default()
    };
    let cut_off = ConsolidateLog {
        created_unix_secs: 2,
        destination: text(&dir.join("all")),
        volume: crate::sys::volume::serial_of(dir.path()).map(|serial| !serial),
        moves: vec![moved(&from, &dir.join("all").join("a.dem"))],
        undoing: true,
        ..ConsolidateLog::default()
    };
    for log in [&older, &cut_off] {
        let p = log::new_log_path(&folders.logs, log.created_unix_secs).unwrap();
        log::save(&p, log).unwrap();
    }
    assert_eq!(undoable(&folders.logs).unwrap().created_unix_secs, 2);
    let no = AtomicBool::new(false);
    let refused = undo_last(folders.places(), &no, &mut |_| {}).unwrap_err();
    assert!(refused.contains("isn't there"), "{refused}");
    assert!(old_at.exists() && !old_home.exists());
}

/// Deleting the folder is not its drive going away: nothing is left to undo,
/// and an older batch can be.
#[cfg(windows)]
#[test]
fn an_undo_of_a_folder_deleted_since_ends() {
    let dir = Scratch::new("consolidate_undo_deleted");
    let folders = Folders::new(&dir);
    let dest = dir.join("all");
    let log = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(&dest),
        volume: crate::sys::volume::serial_of(dir.path()),
        moves: vec![moved(&dir.join("a.dem"), &dest.join("a.dem"))],
        ..ConsolidateLog::default()
    };
    let p = log::new_log_path(&folders.logs, 1).unwrap();
    log::save(&p, &log).unwrap();
    let no = AtomicBool::new(false);
    let undone = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert_eq!(undone.failed.len(), 1);
    assert_eq!(undoable(&folders.logs), None);
}

#[test]
fn a_demo_that_did_not_go_back_stays_in_the_log_unless_it_never_can() {
    let dir = Scratch::new("consolidate_undo_failed");
    let folders = Folders::new(&dir);
    let (src, dest) = (dir.join("src"), dir.join("all"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    // One gone since, one whose old place is taken, one whose old folder
    // can't be made for now.
    std::fs::write(dest.join("taken.dem"), b"1").unwrap();
    std::fs::write(src.join("taken.dem"), b"another").unwrap();
    std::fs::write(dest.join("later.dem"), b"2").unwrap();
    std::fs::write(src.join("sub"), b"a file where the folder was").unwrap();
    let later = src.join("sub").join("later.dem");
    let log = ConsolidateLog {
        created_unix_secs: 1,
        destination: text(&dest),
        moves: vec![
            moved(&src.join("gone.dem"), &dest.join("gone.dem")),
            moved(&src.join("taken.dem"), &dest.join("taken.dem")),
            moved(&later, &dest.join("later.dem")),
        ],
        ..ConsolidateLog::default()
    };
    let p = log::new_log_path(&folders.logs, 1).unwrap();
    log::save(&p, &log).unwrap();
    let no = AtomicBool::new(false);
    let outcome = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert_eq!((outcome.moved.len(), outcome.failed.len()), (0, 3));
    assert!(dest.join("taken.dem").exists() && dest.join("later.dem").exists());
    // Windows' own words stay out of what the toast shows.
    for failure in &outcome.failed {
        assert!(!failure.error.contains("os error"), "{}", failure.error);
    }
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);

    std::fs::remove_file(src.join("sub")).unwrap();
    let again = undo_last(folders.places(), &no, &mut |_| {}).unwrap();
    assert_eq!((again.moved.len(), again.failed.len()), (1, 0));
    assert!(later.exists());
    assert_eq!(undoable(&folders.logs), None);
}

/// A journal that can't be read for a moment is not an empty one: the
/// cut-off batch keeps its log, and no older batch is undone in its place.
#[test]
fn a_journal_that_cannot_be_read_now_keeps_its_batch() {
    let dir = Scratch::new("consolidate_journal_held");
    let folders = Folders::new(&dir);
    let (src, dest) = (dir.join("src"), dir.join("all"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    let pair = moved(&src.join("a.dem"), &dest.join("a.dem"));
    let log = BatchLog::start(&folders.logs, 5, &text(&dest)).unwrap();
    log.about_to_move(&pair).unwrap();
    std::fs::write(dest.join("a.dem"), b"a").unwrap();
    drop(log);
    // A folder can't be read as a file.
    let journal = folders.logs.join("consolidate_5_000.journal");
    let aside = folders.logs.join("aside");
    std::fs::rename(&journal, &aside).unwrap();
    std::fs::create_dir(&journal).unwrap();

    let no = AtomicBool::new(false);
    assert!(undo_last(folders.places(), &no, &mut |_| {}).is_err());
    std::fs::remove_dir(&journal).unwrap();
    std::fs::rename(&aside, &journal).unwrap();
    assert_eq!(undoable(&folders.logs).unwrap().count, 1);
}

/// The destination picked as `Z:\All`, a mapped drive: the audit writes the
/// demos there as `\\nas\demos\All\…`.
#[test]
fn a_destination_reached_by_another_path_knows_its_own_demos() {
    let req = Request {
        destination: r"Z:\All".into(),
        layout: Layout::Subfolders,
        roots: vec![r"Z:\".into()],
        ..request(
            vec![
                demo(r"\\?\UNC\nas\demos\All\m.dem", 1),
                demo(r"\\?\UNC\nas\demos\old\n.dem", 10),
                demo(r"\\?\C:\m.dem", 100),
            ],
            vec![],
        )
    };
    let mapped = |p: &Path| PathBuf::from(text(p).replacen(r"Z:", r"\\nas\demos", 1));
    let plan = super::plan(
        &req,
        &Disk {
            taken: &nothing_exists,
            about: &|_| About::Ordinary,
            real: &mapped,
            same_file: &|_, _| false,
            bin: &|_, _| BinAnswer::Kept,
            free_bytes: u64::MAX,
        },
    )
    .unwrap();
    assert_eq!(plan.already_there, 1);
    assert_eq!(
        targets(&plan),
        [
            (r"\\?\UNC\nas\demos\old\n.dem", r"Z:\All\old\n.dem"),
            // The one already there has its name.
            (r"\\?\C:\m.dem", r"Z:\All\m_2.dem"),
        ]
    );
    // Only the demo from another drive is a copy.
    assert_eq!(plan.copy_bytes, 100);
}

/// The same with a real link (a junction on Windows), and a queue row that
/// names a demo through it.
#[test]
fn a_linked_destination_moves_nothing_that_is_in_it() {
    let dir = Scratch::new("consolidate_link");
    let folders = Folders::new(&dir);
    let (real, link) = (dir.join("real"), dir.join("link"));
    std::fs::create_dir_all(&real).unwrap();
    #[cfg(windows)]
    crate::sys::junction::create(&link, &real).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).unwrap();
    std::fs::write(real.join("m.dem"), b"m").unwrap();
    let audited = text(&std::fs::canonicalize(real.join("m.dem")).unwrap());
    let req = Request {
        destination: text(&link),
        keep: vec![demo(&audited, 1)],
        ..Request::default()
    };
    let plan = plan_on_disk(&req, &folders.records).unwrap();
    assert_eq!((plan.already_there, plan.moves.len()), (1, 0));

    // A row's demo is known by its real path, also after it has moved.
    for name in ["m.dem", "moved_since.dem"] {
        let real = real_path(&text(&real.join(name)));
        assert_eq!(real_path(&text(&link.join(name))), real);
    }
}

/// The destination is also shared on the network and was picked that way; a
/// hard link stands in for the share.
#[test]
fn a_demo_that_is_the_destinations_own_file_is_not_moved_beside_itself() {
    let dir = Scratch::new("consolidate_own_share");
    let folders = Folders::new(&dir);
    let (audited, shared) = (dir.join("audited"), dir.join("shared"));
    std::fs::create_dir_all(&audited).unwrap();
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(audited.join("m.dem"), b"m").unwrap();
    std::fs::hard_link(audited.join("m.dem"), shared.join("m.dem")).unwrap();
    // Another demo of a name that is taken there is numbered as ever.
    std::fs::write(audited.join("n.dem"), b"n").unwrap();
    std::fs::write(shared.join("n.dem"), b"another").unwrap();
    let req = Request {
        destination: text(&shared),
        keep: ["m.dem", "n.dem"]
            .map(|name| demo(&text(&audited.join(name)), 1))
            .to_vec(),
        ..Request::default()
    };
    let plan = plan_on_disk(&req, &folders.records).unwrap();
    assert_eq!(plan.already_there, 1);
    assert_eq!(
        targets(&plan),
        [(
            text(&audited.join("n.dem")).as_str(),
            text(&shared.join("n_2.dem")).as_str()
        )]
    );
}

#[test]
fn a_copy_the_recycle_bin_would_not_keep_stays() {
    let copy = |path: &str| AuditedDemo {
        keep: r"C:\m.dem".into(),
        ..demo(path, 7)
    };
    let req = request(
        vec![demo(r"C:\m.dem", 7)],
        vec![
            copy(r"D:\m.dem"),
            copy(r"\\?\UNC\nas\demos\m.dem"),
            copy(r"E:\m.dem"),
        ],
    );
    let plan = super::plan(
        &req,
        &Disk {
            taken: &nothing_exists,
            about: &|_| About::Ordinary,
            real: &|p| p.to_path_buf(),
            same_file: &|_, _| false,
            bin: &|p, size| match text(p) {
                p if p.contains("UNC") => BinAnswer::NoBin,
                p if p.starts_with("E:") => BinAnswer::BinTooSmall,
                _ => {
                    assert_eq!(size, 7);
                    BinAnswer::Kept
                }
            },
            free_bytes: u64::MAX,
        },
    )
    .unwrap();
    assert_eq!(recycled(&plan), [r"D:\m.dem"]);
    assert_eq!((plan.copies_without_bin, plan.copies_over_bin), (1, 1));
}

#[test]
fn a_cancel_during_the_recycling_leaves_the_copies_not_reached() {
    let dir = Scratch::new("consolidate_recycle_cancel");
    let copy = dir.join("copy.dem");
    std::fs::write(&copy, b"a").unwrap();
    let mut outcome = Outcome::default();
    let cancel = AtomicBool::new(true);
    recycle_copies(vec![text(&copy)], &mut outcome, &cancel, &mut |_| {});
    assert!(outcome.cancelled && copy.exists());
    assert!(outcome.recycled.is_empty() && outcome.recycle_failed.is_empty());
}
