//! Repairing damaged demos on disk (#15): finding them in folders, and writing
//! each one's repair next to it as `<name>_repaired.dem`. The repair itself
//! is `analysis::repair`, bytes in and bytes out; this is the files around it.
//!
//! The original is never changed, moved or deleted, and no existing file is
//! ever overwritten: the repair goes to the first free name.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use analysis::repair::{
    FirstHole, Refusal, RepairHooks, RepairOutcome, RepairReport, find_first_hole,
    lost_directory_with, missing_end_with, repair_demo,
};

use crate::walk::scan_dir;

/// What a repair adds to the original's name.
const REPAIRED_SUFFIX: &str = "_repaired";
/// A demo's header, which its frames follow.
const DEMO_HEADER_BYTES: usize = 544;
/// Names tried before giving up on finding a free one.
const MAX_NAME_TRIES: usize = 1000;

/// A demo with a hole in it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct DamagedDemo {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub first_hole: FirstHole,
    /// The newest repair of it next to it ([`repairs_beside`], and with its
    /// header and signon: [`recording_start`]) that this search read and
    /// found whole, if any.
    pub repaired: Option<PathBuf>,
}

/// What [`find_damaged_demos`] made of a folder. Every `.dem` its walk listed
/// is in one of these, is a demo with no hole or is another game's. The walk
/// passes over a subfolder it can't list, so that one's demos are in none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DamagedSearch {
    pub damaged: Vec<DamagedDemo>,
    /// Named `.dem` with no demo in them: empty, only zeros, or cut inside
    /// the header (a copy that failed). There is nothing to repair.
    pub empty: Vec<PathBuf>,
    /// Long enough for a demo, with something else where its header goes: the
    /// start of a recording can be damaged while the rest is there, so these
    /// are never called empty.
    pub bad_start: Vec<PathBuf>,
    /// Those that couldn't be read, so nothing is known of them.
    pub unread: Vec<UnreadDemo>,
}

/// A demo that couldn't be read, and why.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct UnreadDemo {
    pub path: PathBuf,
    pub error: String,
}

/// What [`repair_file`] did.
#[derive(Clone, Debug, PartialEq)]
pub enum FileRepair {
    /// The demo has no hole: nothing written.
    NotDamaged,
    /// The repair, written to `path`.
    Repaired { path: PathBuf, report: RepairReport },
    /// The repair failed a check: nothing written.
    Refused {
        report: RepairReport,
        reasons: Vec<Refusal>,
    },
}

/// The name a repair of `original` is written to: `<stem>_repaired.dem` next
/// to it, or `_repaired-2.dem`, `-3` and so on when that is taken. `None`
/// when every name up to [`MAX_NAME_TRIES`] is.
pub fn repaired_path(original: &Path) -> Option<PathBuf> {
    let dir = original.parent().unwrap_or_else(|| Path::new(""));
    let stem = original.file_stem()?.to_string_lossy();
    (1..=MAX_NAME_TRIES)
        .map(|n| dir.join(repair_name(&stem, n)))
        .find(|p| !p.exists())
}

/// The `n`th name a repair of a demo named `stem` takes (counting from 1):
/// `<stem>_repaired.dem`, then `<stem>_repaired-<n>.dem`.
fn repair_name(stem: &str, n: usize) -> String {
    if n == 1 {
        format!("{stem}{REPAIRED_SUFFIX}.dem")
    } else {
        format!("{stem}{REPAIRED_SUFFIX}-{n}.dem")
    }
}

/// Which of [`repaired_path`]'s names `file_name` is for a demo named
/// `stem`: 1 for `<stem>_repaired.dem`, `n` for `<stem>_repaired-<n>.dem`
/// (2 up to [`MAX_NAME_TRIES`]), compared without regard to case, as Windows
/// names are. `None` for any other name.
pub fn repair_number(stem: &str, file_name: &str) -> Option<usize> {
    let rest = strip_prefix_any_case(file_name, stem)?;
    let rest = strip_prefix_any_case(rest, REPAIRED_SUFFIX)?;
    let at = rest.len().checked_sub(".dem".len())?;
    let (number, ext) = (rest.get(..at)?, rest.get(at..)?);
    if !ext.eq_ignore_ascii_case(".dem") {
        return None;
    }
    if number.is_empty() {
        return Some(1);
    }
    let digits = number.strip_prefix('-')?;
    let n: usize = digits.parse().ok()?;
    // Only the spelling `repair_name` writes: no sign, no leading zero.
    (n.to_string() == digits && (2..=MAX_NAME_TRIES).contains(&n)).then_some(n)
}

/// `text` without `prefix` at its start, compared without regard to case.
fn strip_prefix_any_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .and_then(|_| text.get(prefix.len()..))
}

/// The repairs written next to `original`, oldest first: every file with a
/// name [`repair_number`] knows, whichever older ones were deleted since. A
/// folder that can't be read lists none.
pub fn repairs_beside(original: &Path) -> Vec<PathBuf> {
    let Some(stem) = original.file_stem().map(|s| s.to_string_lossy()) else {
        return Vec::new();
    };
    let dir = original
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut repairs: Vec<(usize, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name();
            let n = repair_number(&stem, name.to_str()?)?;
            Some((n, original.with_file_name(name)))
        })
        .collect();
    repairs.sort_by_key(|(n, _)| *n);
    repairs.into_iter().map(|(_, path)| path).collect()
}

/// Repairs the demo at `path` and writes the result next to it
/// ([`repaired_path`]). Writes nothing for a demo with no hole or a repair
/// that fails a check.
///
/// # Errors
/// The file cannot be read, the repair cannot be made, or the result cannot
/// be written; each names the file.
pub fn repair_file(path: &Path, hooks: RepairHooks) -> Result<FileRepair, String> {
    let bytes = fs::read(path)
        .map_err(|e| crate::messages::cannot_read(&path.display().to_string(), &e))?;
    let outcome = repair_demo(&bytes, hooks)
        .map_err(|e| crate::messages::cannot_repair(&path.display().to_string(), &e))?;
    drop(bytes);
    match outcome {
        RepairOutcome::NotDamaged => Ok(FileRepair::NotDamaged),
        RepairOutcome::Refused { report, reasons } => Ok(FileRepair::Refused { report, reasons }),
        RepairOutcome::Repaired { bytes, report } => {
            let out = write_new(path, &bytes)?;
            Ok(FileRepair::Repaired { path: out, report })
        }
    }
}

/// Writes `bytes` to the first free repair name for `original`, by way of a
/// temporary file ([`part_path`]) that takes the name once it is whole: a
/// half-written repair would be listed as a damaged demo of its own. It is
/// dated like the original, as a copy would be: Rename Demos' `{date}`, the
/// matches' order and the lists sorted by date all go by the recording's
/// ([`date_as_new`]).
fn write_new(original: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let Some(out) = repaired_path(original) else {
        return Err(crate::messages::no_free_name(
            &original.display().to_string(),
        ));
    };
    let part = part_path(&out);
    let written = fs::File::create(&part)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            // A date that can't be read or set leaves today's.
            if let Ok(recorded) = fs::metadata(original).and_then(|m| m.modified()) {
                let _ = f.set_modified(date_as_new(recorded, SystemTime::now()));
            }
            f.sync_all()
        })
        .map_err(|e| crate::messages::cannot_write(&out.display().to_string(), &e))
        .and_then(|()| reads_back(&part, bytes, &out))
        .and_then(|()| take_free_name(original, &part));
    if written.is_err() {
        // Nothing to keep: the next repair writes it again.
        let _ = fs::remove_file(&part);
    }
    written
}

/// The modified time of a file written `now` for what was recorded at
/// `recorded`: that second, with the fraction of `now`'s. One written again
/// under a deleted one's name can have its size, and every memory of what a
/// file holds goes by its size and modified time: with the same time too, it
/// would be taken for the old file.
pub fn date_as_new(recorded: SystemTime, now: SystemTime) -> SystemTime {
    let since_1970 = |time: SystemTime| time.duration_since(UNIX_EPOCH).ok();
    match (since_1970(recorded), since_1970(now)) {
        (Some(recorded), Some(now)) => {
            UNIX_EPOCH + Duration::new(recorded.as_secs(), now.subsec_nanos())
        }
        _ => recorded,
    }
}

/// Checks that the file at `part`, to be named `out`, holds `bytes`: people
/// delete the damaged original once its repair is saved. It sees another
/// program's write to the same file, and a drive that fails at once; the system
/// can answer from memory, so not every failing drive.
fn reads_back(part: &Path, bytes: &[u8], out: &Path) -> Result<(), String> {
    match fs::read(part) {
        Ok(saved) if saved == bytes => Ok(()),
        Ok(_) => Err(crate::messages::saved_wrong(&out.display().to_string())),
        Err(e) => Err(crate::messages::cannot_write(
            &out.display().to_string(),
            &e,
        )),
    }
}

/// The temporary file a repair to be named `out` is written to. One left by a
/// Studio that ended while it wrote is written over.
fn part_path(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// Renames the whole repair at `part` to the first free repair name for
/// `original`. The name is claimed with `create_new` first, since a rename
/// writes over a file: one that appeared since the name was chosen is kept
/// and the next name is tried instead.
fn take_free_name(original: &Path, part: &Path) -> Result<PathBuf, String> {
    for _ in 0..MAX_NAME_TRIES {
        let Some(out) = repaired_path(original) else {
            break;
        };
        let cannot_write =
            |e: &std::io::Error| crate::messages::cannot_write(&out.display().to_string(), e);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
        {
            Ok(claim) => {
                drop(claim);
                if let Err(e) = fs::rename(part, &out) {
                    // The empty file is ours, made a moment ago.
                    let _ = fs::remove_file(&out);
                    return Err(cannot_write(&e));
                }
                return Ok(out);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(cannot_write(&e)),
        }
    }
    Err(crate::messages::no_free_name(
        &original.display().to_string(),
    ))
}

/// Whether a repair of the demo in `bytes` has a hole to cut out: its frames
/// stop reading before the end ([`find_first_hole`], the repair's own test).
/// A demo the analyzer flags as damaged inside a frame whose header reads has
/// none, and [`repair_file`] would call it not damaged; Studio offers Repair
/// only where this says yes. Takes the bytes, not the path, so Studio reads a
/// damaged demo once for this and for its maps.
pub fn is_repairable(bytes: &[u8]) -> bool {
    find_first_hole(bytes).is_some()
}

/// Whether the file at `path` starts with a demo's whole header. One cut off
/// inside it, or left empty or as zeros, holds no recording: it has no hole
/// to find and no directory to have lost.
///
/// # Errors
/// When the file can't be opened or a read of it fails: no answer either way.
pub fn holds_demo_header(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut header = Vec::with_capacity(DEMO_HEADER_BYTES);
    fs::File::open(path)?
        .take(DEMO_HEADER_BYTES as u64)
        .read_to_end(&mut header)?;
    Ok(is_demo_header(&header))
}

/// Whether `start`, a file's first bytes, holds a demo's whole header.
fn is_demo_header(start: &[u8]) -> bool {
    start.len() >= DEMO_HEADER_BYTES && start.starts_with(b"HLDEMO")
}

/// Whether a file is a demo of a Source game, which this game doesn't play.
fn is_source_demo(bytes: &[u8]) -> bool {
    bytes.starts_with(b"HL2DEMO") || bytes.starts_with(b"PBDEMS2")
}

/// What a demo and its repair share, byte for byte: the header but for the
/// directory's address, which ends it, and the signon after it. `None` for a
/// demo whose signon doesn't read, which has no repair.
fn recording_start(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let signon_end = analysis::repair::signon_end(bytes)?;
    Some((
        bytes.get(..DEMO_HEADER_BYTES - 4)?,
        bytes.get(DEMO_HEADER_BYTES..signon_end)?,
    ))
}

/// Whether the file at `path` starts as the recording that starts with
/// `start` ([`recording_start`]). A file that can't be read doesn't.
fn starts_like(path: &Path, (header, signon): (&[u8], &[u8])) -> bool {
    use std::io::Read;
    let length = DEMO_HEADER_BYTES + signon.len();
    let mut read = Vec::with_capacity(length);
    let whole = fs::File::open(path)
        .and_then(|file| file.take(length as u64).read_to_end(&mut read))
        .is_ok_and(|n| n == length);
    whole && read.starts_with(header) && read.ends_with(signon)
}

/// Whether the demo at `path` has lost its directory
/// ([`analysis::repair::lost_directory`]): a file cut off before its end,
/// which the console's `playdemo` refuses until it is repaired, while
/// `viewdemo` plays it up to the cut (#1983). Reads the
/// header and the directory only, a few hundred bytes, so a batch can ask it
/// of every demo it plays.
///
/// # Errors
/// When the file can't be opened or a read of it fails: no answer either way.
pub fn lost_directory_in(path: &Path) -> std::io::Result<bool> {
    checked_in(path, |len, read_at| lost_directory_with(len, read_at))
}

/// Whether the demo at `path` is a finished recording that lacks its end
/// ([`analysis::repair::missing_end_with`]), which a new copy or download of it
/// can bring back. Reads as little as [`lost_directory_in`].
///
/// # Errors
/// As [`lost_directory_in`].
pub fn missing_end_in(path: &Path) -> std::io::Result<bool> {
    checked_in(path, |len, read_at| missing_end_with(len, read_at))
}

/// Reads part of a file at an offset, for [`checked_in`].
type ReadAt<'a> = dyn FnMut(u64, &mut [u8]) -> std::io::Result<()> + 'a;

/// What `check(file length, read_at)` says of the file at `path`.
fn checked_in(
    path: &Path,
    check: impl FnOnce(u64, &mut ReadAt<'_>) -> std::io::Result<bool>,
) -> std::io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    check(len, &mut |at, buf| {
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(buf)
    })
}

/// Every demo with a hole in `folder` (and its subfolders when `recursive`),
/// sorted by path. A repair is read like any other demo: a whole one has no
/// hole, and one damaged since (a copy cut off partway) is listed. The files
/// it could say nothing of are listed apart ([`DamagedSearch`]).
/// `progress(done, total, demo)` is called before each demo is read; `cancel`
/// stops the search, keeping what it found.
pub fn find_damaged_demos(
    folder: &Path,
    recursive: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &Path),
) -> DamagedSearch {
    let mut demos = Vec::new();
    if recursive {
        scan_dir(folder, &mut demos, cancel, &None);
    } else if let Ok(entries) = fs::read_dir(folder) {
        demos.extend(
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dem"))
                }),
        );
    }
    demos.sort();
    let total = demos.len();
    let mut found = DamagedSearch::default();
    // The demos read and found whole, and how each damaged one starts.
    let mut whole: HashSet<PathBuf> = HashSet::new();
    let mut starts: Vec<Option<(Vec<u8>, Vec<u8>)>> = Vec::new();
    for (done, path) in demos.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress(done, total, path);
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                found.unread.push(UnreadDemo {
                    path: path.clone(),
                    error: e.to_string(),
                });
                continue;
            }
        };
        if !is_demo_header(&bytes) {
            if bytes.len() < DEMO_HEADER_BYTES || bytes.iter().all(|&b| b == 0) {
                found.empty.push(path.clone());
            } else if !is_source_demo(&bytes) {
                found.bad_start.push(path.clone());
            }
        } else if let Some(first_hole) = find_first_hole(&bytes) {
            starts.push(recording_start(&bytes).map(|(a, b)| (a.to_vec(), b.to_vec())));
            found.damaged.push(DamagedDemo {
                size_bytes: bytes.len() as u64,
                repaired: None,
                path: path.clone(),
                first_hole,
            });
        } else {
            whole.insert(path.clone());
        }
    }
    for (demo, start) in found.damaged.iter_mut().zip(&starts) {
        let Some((header, signon)) = start else {
            continue;
        };
        demo.repaired = repairs_beside(&demo.path)
            .into_iter()
            .rev()
            .find(|repair| whole.contains(repair) && starts_like(repair, (header, signon)));
    }
    progress(total, total, folder);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dodstudio-repair-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture() -> Vec<u8> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn damaged_fixture() -> Vec<u8> {
        let mut bytes = fixture();
        let at = bytes.len() / 2;
        bytes[at..at + 300_000].fill(0xEE);
        bytes
    }

    fn no_hooks() -> (
        impl FnMut(analysis::repair::RepairProgress),
        impl Fn() -> bool,
    ) {
        (|_| {}, || false)
    }

    #[test]
    fn a_repair_is_named_after_the_original_and_never_takes_a_used_name() {
        let dir = temp_dir("names");
        let demo = dir.join("match.dem");
        assert_eq!(repaired_path(&demo), Some(dir.join("match_repaired.dem")));
        fs::write(dir.join("match_repaired.dem"), b"x").unwrap();
        assert_eq!(repaired_path(&demo), Some(dir.join("match_repaired-2.dem")));
        fs::write(dir.join("match_repaired-2.dem"), b"x").unwrap();
        assert_eq!(repaired_path(&demo), Some(dir.join("match_repaired-3.dem")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn repair_number_reads_back_every_name_a_repair_takes() {
        for n in [1, 2, 3, 10, MAX_NAME_TRIES] {
            assert_eq!(repair_number("match", &repair_name("match", n)), Some(n));
        }
        assert_eq!(repair_number("match", "MATCH_Repaired-3.DEM"), Some(3));
        for name in [
            "match.dem",
            "match_repaired",
            "match_repaired-1.dem",
            "match_repaired-02.dem",
            "match_repaired-+2.dem",
            "match_repaired-x.dem",
            "match_repaired-1001.dem",
            "match_repaired.dem.bak",
            "match_repaired-2_split1_armory.dem",
            "other_repaired.dem",
            "matchx_repaired.dem",
        ] {
            assert_eq!(repair_number("match", name), None, "{name}");
        }
    }

    #[test]
    fn a_damaged_demo_is_repaired_beside_it_and_the_original_is_untouched() {
        let dir = temp_dir("write");
        let demo = dir.join("broken.dem");
        let damaged = damaged_fixture();
        fs::write(&demo, &damaged).unwrap();
        fs::write(dir.join("broken_repaired.dem"), b"someone else's file").unwrap();
        let (mut progress, cancel) = no_hooks();
        let outcome = repair_file(
            &demo,
            RepairHooks {
                progress: &mut progress,
                is_cancelled: &cancel,
            },
        )
        .unwrap();
        let FileRepair::Repaired { path, report } = outcome else {
            panic!("not repaired: {outcome:?}");
        };
        assert_eq!(path, dir.join("broken_repaired-2.dem"));
        assert_eq!(report.holes.len(), 1);
        assert_eq!(fs::read(&demo).unwrap(), damaged);
        assert_eq!(
            fs::read(dir.join("broken_repaired.dem")).unwrap(),
            b"someone else's file"
        );
        assert!(analysis::integrity::check_demo_bytes(&fs::read(&path).unwrap()).is_ok());
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            3,
            "no temporary file left"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_repair_that_cannot_be_written_leaves_nothing_under_its_name() {
        let dir = temp_dir("no_write");
        let demo = dir.join("m.dem");
        let out = dir.join("m_repaired.dem");
        // A folder where the temporary file would go, so writing it fails.
        fs::create_dir(part_path(&out)).unwrap();
        let err = write_new(&demo, b"x").unwrap_err();
        assert!(err.contains(&out.display().to_string()), "{err}");
        assert!(!out.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_healthy_demo_gets_no_repair_written() {
        let dir = temp_dir("healthy");
        let demo = dir.join("fine.dem");
        fs::write(&demo, fixture()).unwrap();
        let (mut progress, cancel) = no_hooks();
        let hooks = RepairHooks {
            progress: &mut progress,
            is_cancelled: &cancel,
        };
        assert_eq!(repair_file(&demo, hooks), Ok(FileRepair::NotDamaged));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_demo_with_a_hole_is_repairable() {
        assert!(is_repairable(&damaged_fixture()));
        assert!(!is_repairable(&fixture()));
    }

    /// The fixture cut off right after a whole frame (#1983): its frames
    /// walk to the end, but its directory went with the end of the file.
    fn cut_on_a_frame_edge() -> Vec<u8> {
        let whole = fixture();
        // Cut anywhere, the hole starts at the frame the cut went through.
        let edge = find_first_hole(&whole[..whole.len() / 2])
            .expect("a hole")
            .byte_offset as usize;
        whole[..edge].to_vec()
    }

    #[test]
    fn a_demo_cut_off_with_nothing_left_over_is_repairable() {
        assert!(is_repairable(&cut_on_a_frame_edge()));
    }

    #[test]
    fn a_files_lost_directory_is_read_from_the_file() {
        let dir = temp_dir("cut_read");
        let demo = dir.join("cut.dem");
        fs::write(&demo, cut_on_a_frame_edge()).unwrap();
        fs::write(dir.join("fine.dem"), fixture()).unwrap();
        assert!(lost_directory_in(&demo).unwrap());
        assert!(!lost_directory_in(&dir.join("fine.dem")).unwrap());
        assert!(missing_end_in(&demo).unwrap());
        assert!(!missing_end_in(&dir.join("fine.dem")).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_opened_has_no_answer() {
        let dir = temp_dir("cut_gone");
        assert!(lost_directory_in(&dir.join("gone.dem")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_demos_list_a_cut_off_one_and_say_why() {
        let dir = temp_dir("cut");
        fs::write(dir.join("cut.dem"), cut_on_a_frame_edge()).unwrap();
        fs::write(dir.join("fine.dem"), fixture()).unwrap();
        let cancel = AtomicBool::new(false);
        let found = find_damaged_demos(&dir, false, &cancel, &mut |_, _, _| {}).damaged;
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].first_hole.no_directory);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_repairs_are_listed_oldest_first_gaps_and_case_included() {
        let dir = temp_dir("beside");
        for name in [
            "m.dem",
            "m_repaired.dem",
            "m_repaired-2.dem",
            "m_repaired-4.dem",
            "M_Repaired-3.DEM",
            "m_repaired-x.dem",
            "m_repaired-02.dem",
            "m_repaired-1.dem",
            "other_repaired.dem",
        ] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let names: Vec<String> = repairs_beside(&dir.join("m.dem"))
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "m_repaired.dem",
                "m_repaired-2.dem",
                "M_Repaired-3.DEM",
                "m_repaired-4.dem"
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // Part of #2273: the first repair can be deleted since, which leaves
    // only `broken_repaired-2.dem`.
    #[test]
    fn a_damaged_demo_whose_only_repair_is_a_later_one_was_repaired() {
        let dir = temp_dir("later");
        fs::write(dir.join("broken.dem"), damaged_fixture()).unwrap();
        fs::write(dir.join("broken_repaired-2.dem"), fixture()).unwrap();
        let cancel = AtomicBool::new(false);
        let found = find_damaged_demos(&dir, false, &cancel, &mut |_, _, _| {}).damaged;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].repaired, Some(dir.join("broken_repaired-2.dem")));
        let _ = fs::remove_dir_all(&dir);
    }

    /// What is remembered of a repair is its name alone, and any demo can
    /// have it: "Repaired before" is only said of a repair of this recording
    /// that the search read.
    #[test]
    fn another_recording_with_a_repairs_name_is_no_repair() {
        let dir = temp_dir("other_repair");
        let demo = dir.join("m.dem");
        fs::write(&demo, damaged_fixture()).unwrap();
        let mut other = fixture();
        // The map checksum its header ends with, before the directory's
        // address.
        other[DEMO_HEADER_BYTES - 8] ^= 0x55;
        let beside = dir.join("m_repaired.dem");
        fs::write(&beside, other).unwrap();
        let cancel = AtomicBool::new(false);
        let repaired = |cancel: &AtomicBool, stop_at: usize| {
            let mut on_demo = |done: usize, _: usize, _: &Path| {
                cancel.store(done >= stop_at, Ordering::Relaxed);
            };
            let found = find_damaged_demos(&dir, false, cancel, &mut on_demo).damaged;
            found[0].repaired.clone()
        };
        assert_eq!(repaired(&cancel, 9), None);
        fs::remove_file(&beside).unwrap();
        let (mut progress, is_cancelled) = no_hooks();
        let hooks = RepairHooks {
            progress: &mut progress,
            is_cancelled: &is_cancelled,
        };
        let written = repair_file(&demo, hooks).unwrap();
        assert!(matches!(written, FileRepair::Repaired { .. }));
        cancel.store(false, Ordering::Relaxed);
        assert_eq!(repaired(&cancel, 9), Some(beside));
        // A search stopped before it read the repair says nothing of it.
        cancel.store(false, Ordering::Relaxed);
        assert_eq!(repaired(&cancel, 0), None);
    }

    #[test]
    fn a_repair_that_reads_back_wrong_is_not_kept() {
        let dir = temp_dir("read_back");
        let part = dir.join("m_repaired.dem.part");
        fs::write(&part, b"what was written").unwrap();
        let out = dir.join("m_repaired.dem");
        assert_eq!(reads_back(&part, b"what was written", &out), Ok(()));
        let err = reads_back(&part, b"what was meant..", &out).unwrap_err();
        assert!(err.contains("m_repaired.dem"), "{err}");
    }

    #[test]
    fn a_demo_whose_repairs_are_damaged_was_not_repaired_by_them() {
        let dir = temp_dir("bad_repairs");
        fs::write(dir.join("m.dem"), damaged_fixture()).unwrap();
        fs::write(dir.join("m_repaired-2.dem"), cut_on_a_frame_edge()).unwrap();
        let cancel = AtomicBool::new(false);
        let repaired = || {
            let found = find_damaged_demos(&dir, false, &cancel, &mut |_, _, _| {}).damaged;
            assert_eq!(found.len(), 2, "{found:?}");
            found[0].repaired.clone()
        };
        assert_eq!(repaired(), None);
        // The newest whole one is named, though a damaged and an empty one
        // are newer.
        fs::write(dir.join("m_repaired-3.dem"), b"").unwrap();
        fs::write(dir.join("m_repaired.dem"), fixture()).unwrap();
        assert_eq!(repaired(), Some(dir.join("m_repaired.dem")));
        let _ = fs::remove_dir_all(&dir);
    }

    // Part of #2273: a file was left out for its name alone.
    #[test]
    fn a_damaged_file_named_like_a_repair_is_found() {
        let dir = temp_dir("damaged_repair");
        fs::write(dir.join("m_repaired.dem"), cut_on_a_frame_edge()).unwrap();
        fs::write(dir.join("m_repaired_split1_armory.dem"), damaged_fixture()).unwrap();
        fs::write(dir.join("n_repaired.dem"), fixture()).unwrap();
        let cancel = AtomicBool::new(false);
        let found = find_damaged_demos(&dir, false, &cancel, &mut |_, _, _| {}).damaged;
        let paths: Vec<_> = found.iter().map(|d| d.path.clone()).collect();
        assert_eq!(
            paths,
            [
                dir.join("m_repaired.dem"),
                dir.join("m_repaired_split1_armory.dem")
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Some recordings end their signon in two section ends, and a repair in
    /// one: the demo never knew its own repair, and each run wrote another.
    #[test]
    fn a_repair_of_a_demo_with_two_section_ends_is_known_again() {
        let dir = temp_dir("find_two_ends");
        let whole = fixture();
        let e0 = analysis::repair::signon_end(&whole).unwrap();
        let mut bytes = whole.clone();
        bytes.splice(e0..e0, whole[e0 - 9..e0].to_vec());
        let at = bytes.len() / 2;
        bytes[at..at + 100_000].fill(0xEE);
        // With no directory: the frames alone say what is in it.
        bytes[540..544].fill(0);
        let demo = dir.join("m.dem");
        fs::write(&demo, &bytes).unwrap();
        analysis::repair::no_hooks(|hooks| repair_file(&demo, hooks)).unwrap();
        let found = find_damaged_demos(&dir, false, &AtomicBool::new(false), &mut |_, _, _| {});
        let of_demo = found.damaged.iter().find(|d| d.path == demo).unwrap();
        assert!(of_demo.repaired.is_some(), "{found:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_damaged_demos_are_found_and_a_whole_repair_is_not() {
        let dir = temp_dir("find");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("fine.dem"), fixture()).unwrap();
        fs::write(dir.join("sub").join("broken.dem"), damaged_fixture()).unwrap();
        fs::write(dir.join("sub").join("broken_repaired.dem"), fixture()).unwrap();
        let cancel = AtomicBool::new(false);
        let found = find_damaged_demos(&dir, true, &cancel, &mut |_, _, _| {}).damaged;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, dir.join("sub").join("broken.dem"));
        assert_eq!(
            found[0].repaired,
            Some(dir.join("sub").join("broken_repaired.dem"))
        );
        assert_eq!(
            find_damaged_demos(&dir, false, &cancel, &mut |_, _, _| {}),
            DamagedSearch::default()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A copy that failed leaves an empty file or one of zeros, and a file
    /// can refuse to be read: none is a demo that was checked and is fine.
    #[test]
    fn files_that_hold_no_demo_or_cannot_be_read_are_told_apart_from_fine_ones() {
        let dir = temp_dir("nothing_to_check");
        fs::write(dir.join("fine.dem"), fixture()).unwrap();
        fs::write(dir.join("empty.dem"), b"").unwrap();
        fs::write(dir.join("header_cut.dem"), &fixture()[..300]).unwrap();
        fs::write(dir.join("zeros.dem"), vec![0; 1_000_000]).unwrap();
        let mut start_gone = fixture();
        start_gone[..512].fill(0);
        fs::write(dir.join("start_gone.dem"), start_gone).unwrap();
        // Another game's, which has nothing to do here.
        let mut source = b"HL2DEMO\0".to_vec();
        source.resize(2_000, 7);
        fs::write(dir.join("source.dem"), &source).unwrap();
        source[..7].copy_from_slice(b"PBDEMS2");
        fs::write(dir.join("source2.dem"), source).unwrap();
        // A dangling link stands in for a file the system won't open.
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("z.dem")).unwrap();
        let cancel = AtomicBool::new(false);
        let found = find_damaged_demos(&dir, true, &cancel, &mut |_, _, _| {});
        assert!(found.damaged.is_empty(), "{found:?}");
        assert_eq!(
            found.empty,
            ["empty.dem", "header_cut.dem", "zeros.dem"].map(|n| dir.join(n))
        );
        assert_eq!(found.bad_start, [dir.join("start_gone.dem")]);
        #[cfg(unix)]
        assert_eq!(found.unread[0].path, dir.join("z.dem"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// On Windows a file another program holds for itself can't be read.
    #[cfg(windows)]
    #[test]
    fn a_demo_another_program_holds_is_listed_as_unread() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("held");
        fs::write(dir.join("held.dem"), fixture()).unwrap();
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join("held.dem"))
            .unwrap();
        let cancel = AtomicBool::new(false);
        let found = find_damaged_demos(&dir, true, &cancel, &mut |_, _, _| {});
        assert!(found.damaged.is_empty(), "{found:?}");
        assert_eq!(found.unread[0].path, dir.join("held.dem"));
        assert!(!found.unread[0].error.is_empty());
        drop(_held);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A repair written again keeps the recording's second and still has another
    /// time than the one deleted before.
    #[test]
    fn a_file_written_again_is_told_from_the_one_before() {
        let at = |secs, nanos| UNIX_EPOCH + Duration::new(secs, nanos);
        let recorded = at(1_200_000_000, 900_000_000);
        let first = date_as_new(recorded, at(1_800_000_000, 100));
        let again = date_as_new(recorded, at(1_800_000_009, 200));
        assert_eq!(first, at(1_200_000_000, 100));
        assert_eq!(again, at(1_200_000_000, 200));
    }

    /// Rename Demos' `{date}` is the file's: a repair made today named a
    /// match of years ago with today's date.
    #[test]
    fn a_repair_is_dated_like_the_original() {
        let dir = temp_dir("dated");
        let demo = dir.join("old.dem");
        fs::write(&demo, damaged_fixture()).unwrap();
        let recorded = UNIX_EPOCH + Duration::from_secs(1_200_000_000);
        fs::File::options()
            .write(true)
            .open(&demo)
            .unwrap()
            .set_modified(recorded)
            .unwrap();
        let out = write_new(&demo, b"x").unwrap();
        let dated = fs::metadata(out).unwrap().modified().unwrap();
        assert!(dated.duration_since(recorded).unwrap() < Duration::from_secs(1));
        assert_ne!(dated, recorded);
        let _ = fs::remove_dir_all(&dir);
    }
}
