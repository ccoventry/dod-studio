//! The Demo Auditor's Consolidate (#872): every demo an audit found moves
//! into one folder. Only each duplicate group's kept copy moves; the other
//! copies go to the Recycle Bin. A move logs itself so one Undo puts every
//! demo back.
//!
//! [`plan`] decides everything up front, with no writes: where each demo
//! goes, which names clash, what stays, what is copied between drives and
//! whether it fits. [`run`] re-plans from the same request (the frontend's
//! preview is never trusted as the plan) and does it.
//!
//! Demos inside an install's game folder stay where they are unless the
//! request asks for them, since the game plays demos from there (the audit's
//! `InUse::GameFolder`). A move never replaces a file. A move between drives
//! is a copy, checked for size, then a delete of the original.
//!
//! The audit pairs copies by size and first 64 KiB, so before a copy is
//! recycled it is compared byte for byte with the kept copy, wherever that
//! has moved to (`demo_compare`, as the Duplicates delete does). One that
//! differs stays where it is and is reported.
//!
//! What else stays: Studio's own copies, demos whose data is only in the
//! cloud, and the other copies of a demo converted in place from protocol 47
//! (`stays`). A converted demo that moves takes its kept original and its
//! convert record with it (`moving`). `log` is the Undo log.
//!
//! A run and an Undo hold the protocol-47 record lock from start to end: a
//! convert, a Rename Demos batch or a second Studio's Consolidate would move
//! the same files.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::messages::consolidate as msg;
use crate::patch::protocol47_files::{kept, lock, record};

mod log;
mod moving;
mod stays;

pub use log::{UndoableBatch, undoable};
pub use stays::About;

use moving::{MoveError, free_kept_name, move_pair, resolve};

/// Where the logs go under the app's data folder, beside Rename Demos'.
pub const LOG_FOLDER: &str = "demo_consolidate_logs";

/// How the moved demos sit under the destination.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Every demo straight in the destination.
    #[default]
    Flat,
    /// Each demo's folders below the audited folder it was found in, kept.
    Subfolders,
}

/// One demo the audit listed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditedDemo {
    pub path: String,
    pub size: u64,
    /// Inside an install's game folder (`<install>\dod`).
    #[serde(default)]
    pub game_folder: bool,
    /// For a copy to recycle: its group's kept copy, which it must match
    /// byte for byte. Empty for a demo that moves.
    #[serde(default)]
    pub keep: String,
}

/// What the frontend asks for.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Request {
    pub destination: String,
    #[serde(default)]
    pub layout: Layout,
    /// Move (and recycle) demos inside an install's game folder too.
    #[serde(default)]
    pub include_game_folders: bool,
    /// The folders the audit walked, for [`Layout::Subfolders`].
    #[serde(default)]
    pub roots: Vec<String>,
    /// Each group's kept copy, and every demo without copies.
    pub keep: Vec<AuditedDemo>,
    /// Every group's other copies.
    pub recycle: Vec<AuditedDemo>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PlannedMove {
    pub from: String,
    pub to: String,
    pub size: u64,
    /// To another drive: a copy, then a delete.
    pub cross_drive: bool,
    /// Given `_2`, `_3`… because the name was taken.
    pub renamed: bool,
    /// The originals an in-place protocol-47 convert kept beside it, which
    /// move with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<KeptPair>,
}

/// A converted demo's kept original and where it goes with it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeptPair {
    pub from: String,
    pub to: String,
}

/// A copy to recycle once it matches the kept copy.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PlannedRecycle {
    pub path: String,
    pub keep: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Plan {
    pub destination: String,
    pub moves: Vec<PlannedMove>,
    pub recycle: Vec<PlannedRecycle>,
    /// Demos left where they are because they're in a game folder.
    pub stay_in_game_folders: usize,
    /// Copies not recycled because they're in a game folder.
    pub copies_in_game_folders: usize,
    /// Demos already in the destination, left as they are.
    pub already_there: usize,
    /// Demos whose data is only in the cloud: moving one would download it
    /// and take it off the cloud drive.
    pub stay_online_only: usize,
    /// Copies not recycled because the demo their group keeps is left where
    /// it is (in the cloud, or one of Studio's own files).
    pub copies_of_staying: usize,
    /// Copies not recycled because they were converted from protocol 47 in
    /// place: that convert's Undo needs them and the original beside them.
    pub converted_copies: usize,
    /// Kept originals that move with their converted demos.
    pub kept_originals: usize,
    pub renamed: usize,
    pub move_bytes: u64,
    /// The part of `move_bytes` copied from another drive.
    pub copy_bytes: u64,
    /// Free on the destination's drive.
    pub free_bytes: u64,
    /// `copy_bytes` fits in `free_bytes`.
    pub enough_space: bool,
}

/// A path without the `\\?\` (or `\\?\UNC\`) prefix the audit's canonical
/// paths carry, with backslashes.
fn plain(path: &str) -> String {
    let text = path.replace('/', "\\");
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_string(),
    }
}

/// For comparing: plain, ASCII lower case (same byte length, so a prefix
/// found here slices the plain form), no trailing separator.
fn comparable(path: &str) -> String {
    plain(path).trim_end_matches('\\').to_ascii_lowercase()
}

/// `c:` for `c:\x\y.dem`, `\\nas\share` for a UNC path.
fn drive_of(comparable: &str) -> String {
    if let Some(rest) = comparable.strip_prefix(r"\\") {
        let mut parts = rest.splitn(3, '\\');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        return format!(r"\\{server}\{share}");
    }
    comparable
        .split('\\')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn is_inside(comparable: &str, folder: &str) -> bool {
    comparable
        .strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('\\'))
}

fn is_demo(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dem"))
}

/// Where `source` goes under `dest`.
fn target_for(source: &str, dest: &Path, layout: Layout, roots: &[String]) -> PathBuf {
    let shown = plain(source);
    let name = Path::new(&shown)
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    if layout == Layout::Flat {
        return dest.join(name);
    }
    let lower = shown.to_ascii_lowercase();
    // The deepest audited folder holding it: a folder picked inside another
    // keeps the shorter path.
    let root = roots
        .iter()
        .map(|r| comparable(r))
        .filter(|r| !r.is_empty() && is_inside(&lower, r))
        .max_by_key(|r| r.len());
    match root {
        Some(r) => dest.join(&shown[r.len() + 1..]),
        None => dest.join(name),
    }
}

/// `target`, or `name_2.dem`, `name_3.dem`… when `taken` says it's in use.
fn free_name(target: PathBuf, taken: impl Fn(&Path) -> bool) -> (PathBuf, bool) {
    if !taken(&target) {
        return (target, false);
    }
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = target
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = target.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 2;
    loop {
        let candidate = parent.join(format!("{stem}_{n}{ext}"));
        if !taken(&candidate) {
            return (candidate, true);
        }
        n += 1;
    }
}

/// What a plan asks the disk.
pub struct Disk<'a> {
    /// Whether a name is taken.
    pub taken: &'a dyn Fn(&Path) -> bool,
    pub about: &'a dyn Fn(&Path) -> About,
    /// The destination drive's free space.
    pub free_bytes: u64,
}

/// The request's demos, sorted by what each is.
#[derive(Default)]
struct Listed<'a> {
    /// The demos that move, unless they stay for where they are.
    keep: Vec<&'a AuditedDemo>,
    /// The copies to recycle, unless they stay.
    copies: Vec<&'a AuditedDemo>,
    /// Kept originals, by the converted demo each belongs to.
    originals: HashMap<String, Vec<&'a AuditedDemo>>,
    /// Kept demos that stay whatever the request says, and with them the
    /// copies of them.
    staying: HashSet<String>,
    /// Demos that stay beside an online-only kept original of theirs.
    beside_online: HashSet<String>,
    /// Every demo to keep, moved or not: none is ever recycled.
    kept: HashSet<String>,
}

fn sort_out<'a>(req: &'a Request, about: &dyn Fn(&Path) -> About, out: &mut Plan) -> Listed<'a> {
    let mut listed = Listed::default();
    let mut seen = HashSet::new();
    // The kept demos first: a path in both lists is one to keep.
    let all = req.keep.iter().map(|d| (d, true));
    for (demo, is_kept) in all.chain(req.recycle.iter().map(|d| (d, false))) {
        let cmp = comparable(&demo.path);
        if !is_demo(&demo.path) || !seen.insert(cmp.clone()) {
            continue;
        }
        if is_kept {
            listed.kept.insert(cmp.clone());
        }
        match about(Path::new(&demo.path)) {
            About::Ordinary if is_kept => listed.keep.push(demo),
            About::Ordinary => listed.copies.push(demo),
            About::StudioFile => {
                listed.staying.insert(cmp);
            }
            About::OnlineOnly(converted) => {
                out.stay_online_only += 1;
                listed.staying.insert(cmp);
                listed
                    .beside_online
                    .extend(converted.map(|c| comparable(&c.to_string_lossy())));
            }
            About::KeptOriginalOf(converted) => listed
                .originals
                .entry(comparable(&converted.to_string_lossy()))
                .or_default()
                .push(demo),
        }
    }
    listed.keep.sort_by_key(|d| comparable(&d.path));
    listed
}

/// Decides the whole consolidation without touching a file.
pub fn plan(req: &Request, disk: &Disk<'_>) -> Result<Plan, String> {
    let dest_text = plain(req.destination.trim());
    if dest_text.trim().is_empty() {
        return Err(msg::NO_DESTINATION.to_string());
    }
    // `F:\Demos\` → `F:\Demos`, but a drive root keeps its separator:
    // `F:` alone names the drive's current folder.
    let trimmed = dest_text.trim().trim_end_matches('\\');
    let dest = if trimmed.ends_with(':') {
        PathBuf::from(format!("{trimmed}\\"))
    } else {
        PathBuf::from(trimmed)
    };
    let dest_cmp = comparable(&dest.to_string_lossy());
    let mut out = Plan {
        destination: dest.to_string_lossy().into_owned(),
        free_bytes: disk.free_bytes,
        ..Plan::default()
    };
    let mut listed = sort_out(req, disk.about, &mut out);

    // Names already held: every demo that stays in the destination, first,
    // so a moved demo never takes one of theirs.
    let mut claimed: HashSet<String> = HashSet::new();
    let mut to_move = Vec::new();
    for demo in std::mem::take(&mut listed.keep) {
        let cmp = comparable(&demo.path);
        if demo.game_folder && !req.include_game_folders {
            out.stay_in_game_folders += 1;
        } else if is_inside(&cmp, &dest_cmp) {
            out.already_there += 1;
            claimed.insert(cmp);
        } else if listed.beside_online.contains(&cmp) {
            out.stay_online_only += 1;
            listed.staying.insert(cmp);
        } else {
            to_move.push(demo);
        }
    }
    for demo in to_move {
        let wanted = target_for(&demo.path, &dest, req.layout, &req.roots);
        let originals = listed.originals.get(&comparable(&demo.path));
        plan_move(
            demo,
            wanted,
            originals.map_or(&[], Vec::as_slice),
            disk.taken,
            &mut claimed,
            &mut out,
        );
    }
    plan_recycle(req, &listed, &mut out);
    out.enough_space = out.copy_bytes <= disk.free_bytes;
    Ok(out)
}

/// Adds the move of `demo` to `wanted`, or the first free name after it,
/// with the `originals` kept beside it.
fn plan_move(
    demo: &AuditedDemo,
    wanted: PathBuf,
    originals: &[&AuditedDemo],
    on_disk: &dyn Fn(&Path) -> bool,
    claimed: &mut HashSet<String>,
    out: &mut Plan,
) {
    let (to, renamed) = free_name(wanted, |p| {
        claimed.contains(&comparable(&p.to_string_lossy())) || on_disk(p)
    });
    claimed.insert(comparable(&to.to_string_lossy()));
    let mut kept = Vec::new();
    for original in originals {
        let name = free_kept_name(&to, &|p| {
            claimed.contains(&comparable(&p.to_string_lossy())) || on_disk(p)
        });
        if let Some(name) = name {
            claimed.insert(comparable(&name.to_string_lossy()));
            kept.push(KeptPair {
                from: original.path.clone(),
                to: name.to_string_lossy().into_owned(),
            });
        }
    }
    let size = demo.size + originals.iter().map(|o| o.size).sum::<u64>();
    let drive = |path: &str| drive_of(&comparable(path));
    let cross_drive = drive(&demo.path) != drive(&out.destination);
    out.renamed += usize::from(renamed);
    out.kept_originals += kept.len();
    out.move_bytes += size;
    if cross_drive {
        out.copy_bytes += size;
    }
    out.moves.push(PlannedMove {
        from: demo.path.clone(),
        to: to.to_string_lossy().into_owned(),
        size,
        cross_drive,
        renamed,
        kept,
    });
}

fn plan_recycle(req: &Request, listed: &Listed<'_>, out: &mut Plan) {
    for copy in &listed.copies {
        let cmp = comparable(&copy.path);
        // Never a demo that is also being kept: the lists come from the
        // frontend.
        if listed.kept.contains(&cmp) {
            continue;
        }
        if copy.game_folder && !req.include_game_folders {
            out.copies_in_game_folders += 1;
        } else if listed.originals.contains_key(&cmp) || listed.beside_online.contains(&cmp) {
            out.converted_copies += 1;
        } else if listed.staying.contains(&comparable(&copy.keep)) {
            out.copies_of_staying += 1;
        } else {
            out.recycle.push(PlannedRecycle {
                path: copy.path.clone(),
                keep: copy.keep.clone(),
            });
        }
    }
}

/// [`plan`] against the real disk. A name a live protocol-47 convert record
/// holds is taken too, file or not: two entries for one file would hide one
/// of them.
pub fn plan_on_disk(req: &Request, convert_records: &Path) -> Result<Plan, String> {
    let dest = PathBuf::from(plain(req.destination.trim()));
    if dest.as_os_str().is_empty() {
        return Err(msg::NO_DESTINATION.to_string());
    }
    if dest.exists() && !dest.is_dir() {
        return Err(msg::destination_bad(&dest));
    }
    let on_record: HashSet<String> = record::live_entries(convert_records)
        .iter()
        .flat_map(|l| [&l.entry.path, &l.entry.kept])
        .map(|p| comparable(&p.to_string_lossy()))
        .collect();
    let teller = stays::Teller::new();
    plan(
        req,
        &Disk {
            taken: &|p| {
                p.symlink_metadata().is_ok()
                    || on_record.contains(&comparable(&p.to_string_lossy()))
            },
            about: &|p| teller.about(p),
            // An unreadable drive never blocks the move.
            free_bytes: crate::sys::disk::get_available_bytes(&dest).unwrap_or(u64::MAX),
        },
    )
}

/// One move done, as the log keeps it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MovedPair {
    pub from: String,
    pub to: String,
    /// The kept originals of a converted demo, moved with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<KeptPair>,
}

impl MovedPair {
    /// Every file of the move as `(from, to)`, the demo first.
    fn files(&self) -> impl Iterator<Item = (&str, &str)> {
        std::iter::once((self.from.as_str(), self.to.as_str()))
            .chain(self.kept.iter().map(|k| (k.from.as_str(), k.to.as_str())))
    }

    /// The move that puts this one back.
    fn reversed(&self) -> Self {
        Self {
            from: self.to.clone(),
            to: self.from.clone(),
            kept: self
                .kept
                .iter()
                .map(|k| KeptPair {
                    from: k.to.clone(),
                    to: k.from.clone(),
                })
                .collect(),
        }
    }
}

/// A move or a recycle that didn't happen, and why.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Failure {
    pub path: String,
    pub error: String,
    /// A copy whose bytes differ from the kept copy's: a different demo,
    /// marked "Not an exact copy" like the Duplicates delete marks it.
    pub not_a_copy: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Outcome {
    pub moved: Vec<MovedPair>,
    pub failed: Vec<Failure>,
    pub recycled: Vec<String>,
    pub recycle_failed: Vec<Failure>,
    pub cancelled: bool,
    /// The log that undoes this batch, when anything moved.
    pub log: Option<String>,
}

/// Which step a progress report is about.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Moving,
    /// Comparing each copy with the kept one before recycling.
    Checking,
    Recycling,
    Undoing,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Progress {
    pub step: Step,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
}

/// Where a run keeps its Undo log and finds the protocol-47 convert records
/// a converted demo's move updates.
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    pub log_dir: &'a Path,
    pub convert_records: &'a Path,
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Does the consolidation `req` asks for: re-plans it, refuses it when the
/// copies don't fit, moves every demo, then recycles the copies (not after
/// a Cancel). `on_progress` gets every step; the caller throttles.
pub fn run(
    req: &Request,
    places: Places<'_>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<Outcome, String> {
    let _lock = lock::try_hold(places.convert_records).map_err(|e| e.to_string())?;
    log::clear_cut_off(places.log_dir);
    let plan = plan_on_disk(req, places.convert_records)?;
    if !plan.enough_space {
        return Err(msg::not_enough_space(
            plan.copy_bytes,
            plan.free_bytes,
            Path::new(&plan.destination),
        ));
    }
    run_plan(&plan, places, cancel, on_progress)
}

/// Does `plan`. The caller holds the record lock.
fn run_plan(
    plan: &Plan,
    places: Places<'_>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<Outcome, String> {
    let mut outcome = Outcome::default();
    if !plan.moves.is_empty() {
        let log = log::BatchLog::start(places.log_dir, now_unix_secs(), &plan.destination)
            .map_err(msg::no_undo_log)?;
        move_demos(plan, places, &log, &mut outcome, cancel, on_progress);
        outcome.log = log
            .finish(&outcome.moved)
            .map(|p| p.to_string_lossy().into_owned());
        adopt_volumes(places, &outcome.moved);
    }
    if !outcome.cancelled && !plan.recycle.is_empty() {
        let recyclable = check_copies(plan, &mut outcome, cancel, on_progress);
        if !outcome.cancelled {
            recycle_copies(recyclable, &mut outcome, on_progress);
        }
    }
    Ok(outcome)
}

/// Moves every planned demo, each noted in `log` before its files move.
fn move_demos(
    plan: &Plan,
    places: Places<'_>,
    log: &log::BatchLog,
    outcome: &mut Outcome,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
) {
    let mut progress = Progress {
        step: Step::Moving,
        files_done: 0,
        files_total: plan.moves.len(),
        bytes_done: 0,
        bytes_total: plan.move_bytes,
        current: String::new(),
    };
    for (i, m) in plan.moves.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            break;
        }
        progress.current = plain(&m.from);
        on_progress(&progress);
        let start_bytes = progress.bytes_done;
        let pair = resolve(&plain(&m.from), &m.to, &m.kept);
        let result = log
            .about_to_move(&pair)
            .map_err(|e| MoveError::Failed(msg::move_not_logged(e)))
            .and_then(|()| {
                move_pair(&pair, places.convert_records, cancel, &mut |n| {
                    progress.bytes_done += n;
                    on_progress(&progress);
                })
            });
        // Whatever a demo's copy reported, it counts its own size once.
        progress.bytes_done = start_bytes + m.size;
        progress.files_done = i + 1;
        match result {
            Ok(()) => outcome.moved.push(pair),
            Err(MoveError::Cancelled) => {
                outcome.cancelled = true;
                break;
            }
            Err(MoveError::Failed(error)) => outcome.failed.push(Failure {
                path: m.from.clone(),
                error: msg::not_moved(Path::new(&m.from), &error),
                not_a_copy: false,
            }),
        }
    }
    on_progress(&progress);
}

/// After converted demos moved to another drive, their convert records take
/// that drive's serial, so their Undo isn't taken for another stick's. The
/// caller holds the record lock.
fn adopt_volumes(places: Places<'_>, moved: &[MovedPair]) {
    if moved.iter().all(|m| m.kept.is_empty()) {
        return;
    }
    if let Err(e) = record::adopt_volumes(places.convert_records) {
        crate::log_markdown(&msg::volumes_not_adopted(e));
    }
}

/// The copies that match their kept copy byte for byte, wherever the kept
/// copy is now (moved this batch, or where it was). The others go into
/// `outcome.recycle_failed`. A Cancel stops it, and then nothing is recycled.
fn check_copies(
    plan: &Plan,
    outcome: &mut Outcome,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
) -> Vec<String> {
    let moved_to: HashMap<String, String> = outcome
        .moved
        .iter()
        .flat_map(MovedPair::files)
        .map(|(from, to)| (comparable(from), to.to_string()))
        .collect();
    let mut report = Progress {
        step: Step::Checking,
        files_done: 0,
        files_total: plan.recycle.len(),
        bytes_done: 0,
        bytes_total: 0,
        current: String::new(),
    };
    let mut recyclable = Vec::new();
    for copy in &plan.recycle {
        if cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            return Vec::new();
        }
        report.current = plain(&copy.path);
        on_progress(&report);
        let keep = moved_to.get(&comparable(&copy.keep)).unwrap_or(&copy.keep);
        // The plan leaves these out; looked at again, since a convert can
        // have run between the audit and now.
        if kept::has_kept_original(Path::new(&copy.path)) {
            outcome.recycle_failed.push(Failure {
                path: copy.path.clone(),
                error: msg::copy_is_a_converted_demo(Path::new(&copy.path)),
                not_a_copy: false,
            });
            report.files_done += 1;
            continue;
        }
        match crate::demo_compare::check_same_contents(Path::new(&copy.path), Path::new(keep)) {
            Ok(()) => recyclable.push(copy.path.clone()),
            Err(refusal) => {
                let (error, not_a_copy) = refusal.into_parts();
                outcome.recycle_failed.push(Failure {
                    path: copy.path.clone(),
                    error,
                    not_a_copy,
                });
            }
        }
        report.files_done += 1;
    }
    report.current.clear();
    on_progress(&report);
    recyclable
}

/// Sends the checked copies to the Recycle Bin.
fn recycle_copies(
    recyclable: Vec<String>,
    outcome: &mut Outcome,
    on_progress: &mut dyn FnMut(&Progress),
) {
    if recyclable.is_empty() {
        return;
    }
    let mut report = Progress {
        step: Step::Recycling,
        files_done: 0,
        files_total: recyclable.len(),
        bytes_done: 0,
        bytes_total: 0,
        current: String::new(),
    };
    on_progress(&report);
    let list: Vec<PathBuf> = recyclable.iter().map(PathBuf::from).collect();
    let errors = crate::sys::recycle_bin::recycle(list, |done| {
        report.files_done = done;
        on_progress(&report);
    });
    for (path, error) in recyclable.into_iter().zip(errors) {
        match error {
            None => outcome.recycled.push(path),
            Some(error) => outcome.recycle_failed.push(Failure {
                error: msg::not_recycled(Path::new(&path), &error),
                path,
                not_a_copy: false,
            }),
        }
    }
}

/// Puts the newest batch not undone yet back, last move first. A demo that
/// has moved again since, or whose old place is taken, is reported and left
/// alone. A Cancel keeps the moves not reached in the log, so the next Undo
/// finishes them, and so does one cut off. Recycled copies stay in the
/// Recycle Bin.
///
/// # Errors
/// Another job holds the convert records, or the log can't be written.
pub fn undo_last(
    places: Places<'_>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<Outcome, String> {
    let _lock = lock::try_hold(places.convert_records).map_err(|e| e.to_string())?;
    log::clear_cut_off(places.log_dir);
    let Some((path, mut log)) = log::newest(places.log_dir) else {
        return Ok(Outcome::default());
    };
    log::start_undo(&path, &mut log).map_err(msg::undo_not_logged)?;
    let sizes: Vec<u64> = log.moves.iter().map(size_now).collect();
    let mut progress = Progress {
        step: Step::Undoing,
        files_done: 0,
        files_total: log.moves.len(),
        bytes_done: 0,
        bytes_total: sizes.iter().sum(),
        current: String::new(),
    };
    let mut outcome = Outcome::default();
    let mut not_reached = Vec::new();
    let pending: Vec<(MovedPair, u64)> = log.moves.drain(..).zip(sizes).rev().collect();
    for (pair, size) in pending {
        if outcome.cancelled || cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            not_reached.push(pair);
            continue;
        }
        progress.current = pair.to.clone();
        on_progress(&progress);
        let start = progress.bytes_done;
        let planned = pair.reversed();
        let back = resolve(&planned.from, &planned.to, &planned.kept);
        let result = move_pair(&back, places.convert_records, cancel, &mut |n| {
            progress.bytes_done += n;
            on_progress(&progress);
        });
        progress.bytes_done = start + size;
        progress.files_done += 1;
        match result {
            Ok(()) => outcome.moved.push(back),
            Err(MoveError::Cancelled) => {
                outcome.cancelled = true;
                not_reached.push(pair);
            }
            Err(MoveError::Failed(error)) => outcome.failed.push(Failure {
                error: msg::not_put_back(Path::new(&pair.to), &error),
                path: pair.to,
                not_a_copy: false,
            }),
        }
    }
    on_progress(&progress);
    adopt_volumes(places, &outcome.moved);
    // Back in the log's order (it was walked last first).
    not_reached.reverse();
    log.undone = not_reached.is_empty();
    log.undoing = false;
    log.moves = not_reached;
    if let Err(e) = log::save(&path, &log) {
        crate::log_markdown(&msg::log_not_saved(path.display(), e));
    }
    outcome.log = Some(path.to_string_lossy().into_owned());
    Ok(outcome)
}

/// The bytes of a moved demo and its kept originals, where they are now.
fn size_now(pair: &MovedPair) -> u64 {
    pair.files()
        .filter_map(|(_, to)| std::fs::metadata(to).ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
#[path = "demo_consolidate_tests.rs"]
mod tests;
