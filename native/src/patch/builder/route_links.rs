//! Each capture drive's folder link beside `hl.exe`
//! (`_dodstudio_capture_link_<N>`), which a batch's clips are recorded
//! through when each keeps the drive the plan gave it: which name each
//! drive's link takes, making the links once the clips are routed, and
//! finding a batch's own links when it ends (#2350).
//!
//! A name is only ever used for Studio's own link. The game makes a real
//! folder of a link's name when it records through a link that is gone (a
//! kept patched demo played by hand), so takes may be in one: such a folder,
//! empty or not, a file or another kind of link is left as it is, and the
//! drive's link takes the next name ([`capture_link_name`]). A link of
//! Studio's that points somewhere else is an earlier batch's, and is pointed
//! at this batch's session folder, unless a game is running, when it may be
//! another Studio's batch recording through it ([`OtherBatches`]). The batch
//! stops before the game starts only when a drive it records to gets no
//! link at all.

use crate::sys::folder_link::{junction_target, link_junction};
use std::path::{Path, PathBuf};

/// What the name of every capture drive's link beside `hl.exe` starts with.
pub const CAPTURE_LINK_PREFIX: &str = "_dodstudio_capture_link_";

/// What older Studios named a capture drive's link: `_route_<N>`. One left
/// behind is unlinked when a batch is built ([`remove_old_route_links`]).
const OLD_ROUTE_LINK_PREFIX: &str = "_route_";

/// How many names one drive's link tries before the batch stops: plenty for
/// a few folders in the way, and few enough to read in the log.
const NAMES_PER_DRIVE: usize = 10;

/// The `attempt`th name (from 1) capture drive `drive_idx`'s link tries
/// beside `hl.exe`: `_dodstudio_capture_link_0`, then
/// `_dodstudio_capture_link_0_2` and on. Two drives never share one.
pub fn capture_link_name(drive_idx: usize, attempt: usize) -> String {
    if attempt <= 1 {
        format!("{CAPTURE_LINK_PREFIX}{drive_idx}")
    } else {
        format!("{CAPTURE_LINK_PREFIX}{drive_idx}_{attempt}")
    }
}

/// Whether another batch may be recording through a link beside the game
/// while this one is built. Studio runs one batch at a time
/// (`capture_manager::claim_batch`), but a second Studio may run one of its
/// own, and nothing records which links are its: a running game is the only
/// sign, so while one runs, no link Studio did not point at this batch's
/// folder is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherBatches {
    /// No game is running, so no batch records through any link.
    NoneRunning,
    /// A game is running, which may be another Studio's batch.
    MayBeRunning,
}

impl OtherBatches {
    /// Read from the process list now.
    pub fn now() -> Self {
        if crate::sys::process::game_pids().is_empty() {
            Self::NoneRunning
        } else {
            Self::MayBeRunning
        }
    }
}

/// What is at a link's name beside the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameState {
    /// Nothing.
    Free,
    /// A junction to this batch's session folder.
    LinkHere,
    /// A junction to another folder, or to one that is gone.
    LinkElsewhere,
    /// A real folder (empty or not), a file or another kind of link.
    NotALink,
    /// It could not be read.
    Unreadable(std::io::ErrorKind),
}

/// What making a drive's link takes at the name picked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkStep {
    /// It is there already, pointing at the session folder.
    Keep,
    /// It is an earlier batch's: point it at the session folder.
    Repoint,
    /// The name is free: make it.
    Make,
}

/// The step that uses a name in `state`, or `None` when the name is left
/// as it is and the next one is tried.
fn step_for(state: NameState, others: OtherBatches) -> Option<LinkStep> {
    match state {
        NameState::Free => Some(LinkStep::Make),
        NameState::LinkHere => Some(LinkStep::Keep),
        NameState::LinkElsewhere if others == OtherBatches::NoneRunning => Some(LinkStep::Repoint),
        NameState::LinkElsewhere | NameState::NotALink | NameState::Unreadable(_) => None,
    }
}

/// One capture drive's link, picked and not made yet.
#[derive(Debug)]
struct DriveLink {
    path: PathBuf,
    session_dir: PathBuf,
    step: LinkStep,
}

/// Every capture drive's link name for a batch, by drive index, before any
/// is made: picked by [`pick_capture_links`], or the first names when the
/// batch makes none ([`CaptureLinks::unpicked`]).
#[derive(Debug, Default)]
pub(super) struct CaptureLinks {
    /// Each drive's pick, or why none could be picked (raised only when a
    /// clip is routed to that drive).
    drives: Vec<std::io::Result<DriveLink>>,
    /// Each drive's names left as they are, as activity-log lines, by drive
    /// index: logged only for the drives a clip is routed to
    /// ([`CaptureLinks::passed_over_for`]), since a drive with no clip gets
    /// no link and so used no next name.
    passed_over: Vec<Vec<String>>,
}

impl CaptureLinks {
    /// No picks: a batch that makes no capture link (Watch in Game, OBS)
    /// names each drive's first name and reads nothing beside the game.
    pub(super) fn unpicked() -> Self {
        Self::default()
    }

    /// The name drive `drive_idx`'s clips are recorded through.
    pub(super) fn name(&self, drive_idx: usize) -> String {
        self.drives
            .get(drive_idx)
            .and_then(|pick| pick.as_ref().ok())
            .and_then(|link| link.path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| capture_link_name(drive_idx, 1))
    }

    /// The activity-log lines for the names left as they are on the drives
    /// in `drives`, the drives a clip is routed to, in drive order.
    pub(super) fn passed_over_for(&self, drives: &std::collections::HashSet<usize>) -> Vec<String> {
        self.passed_over
            .iter()
            .enumerate()
            .filter(|(drive_idx, _)| drives.contains(drive_idx))
            .flat_map(|(_, lines)| lines.iter().cloned())
            .collect()
    }
}

/// `capture_dir`'s session folder for this batch, which its link points
/// at: `<capture_dir>/<session_id>`, made absolute.
pub(super) fn session_dir(
    config: &crate::patch::PatcherConfig,
    capture_dir: &Path,
) -> std::io::Result<PathBuf> {
    let absolute = std::path::absolute(capture_dir)?;
    Ok(if config.session_id.is_empty() {
        absolute
    } else {
        absolute.join(&config.session_id)
    })
}

/// Picks every capture drive's link name beside `hl.exe` in `game_root`,
/// reading only what is there (nothing is made or changed but old
/// `_route_<N>` links, [`remove_old_route_links`]). Each name left as it is
/// gets a line, which [`make_capture_links`] logs for the drives in use.
pub(super) fn pick_capture_links(
    config: &crate::patch::PatcherConfig,
    game_root: &Path,
    others: OtherBatches,
) -> CaptureLinks {
    remove_old_route_links(game_root, others);
    let (drives, passed_over) = config
        .capture_directories
        .iter()
        .enumerate()
        .map(|(drive_idx, dir)| {
            let mut passed_over = Vec::new();
            let pick = pick_drive_link(config, game_root, drive_idx, dir, others, &mut passed_over);
            (pick, passed_over)
        })
        .unzip();
    CaptureLinks {
        drives,
        passed_over,
    }
}

/// The first of drive `drive_idx`'s names ([`capture_link_name`]) that can
/// be its link, with a line in `passed_over` for each name left as it is
/// before it; errors naming the capture folder when none can, or when its
/// path can't be made absolute.
fn pick_drive_link(
    config: &crate::patch::PatcherConfig,
    game_root: &Path,
    drive_idx: usize,
    capture_dir: &Path,
    others: OtherBatches,
    passed_over: &mut Vec<String>,
) -> std::io::Result<DriveLink> {
    let session_dir = session_dir(config, capture_dir)?;
    for attempt in 1..=NAMES_PER_DRIVE {
        let path = game_root.join(capture_link_name(drive_idx, attempt));
        let state = name_state(&path, &session_dir);
        if let Some(step) = step_for(state, others) {
            return Ok(DriveLink {
                path,
                session_dir,
                step,
            });
        }
        passed_over.push(passed_over_line(&path, state));
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        crate::messages::batch_links::capture_link_names_taken(
            capture_dir.display(),
            game_root.join(capture_link_name(drive_idx, 1)).display(),
            NAMES_PER_DRIVE,
        ),
    ))
}

/// The activity-log line for a name left as it is.
fn passed_over_line(path: &Path, state: NameState) -> String {
    use crate::messages::batch_links as msg;
    match state {
        NameState::LinkElsewhere => msg::capture_link_left_while_a_game_runs(path.display()),
        NameState::Unreadable(kind) => msg::capture_link_name_unreadable(path.display(), kind),
        _ => msg::capture_link_name_not_a_link(path.display()),
    }
}

/// What is at `path`, for a link to `session_dir`.
fn name_state(path: &Path, session_dir: &Path) -> NameState {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => NameState::Free,
        Err(e) => NameState::Unreadable(e.kind()),
        Ok(_) => match crate::sys::junction::target(path) {
            Some(target) if names_the_same_folder(&target, session_dir) => NameState::LinkHere,
            Some(_) => NameState::LinkElsewhere,
            None => NameState::NotALink,
        },
    }
}

/// Whether a junction's `target` (as [`crate::sys::junction::target`] reads
/// it) is `folder`, as [`link_junction`] would write it. Windows paths
/// compare without case.
fn names_the_same_folder(target: &Path, folder: &Path) -> bool {
    let Ok(written) = junction_target(folder) else {
        return false;
    };
    target.to_string_lossy().eq_ignore_ascii_case(&written)
}

/// Makes the link of every drive in `drives` that a clip is routed to, as
/// picked: each session folder first, so one that can't be made stops the
/// batch with no link of this batch made or changed yet, then each link.
/// The names those drives passed over are logged first; another drive's are
/// not, since it gets no link.
///
/// Errors, before the game starts, when a drive in `drives` got no name
/// ([`pick_capture_links`]), when its session folder can't be made, and when
/// its link can't be made or pointed at it: its takes would land nowhere
/// Studio looks, and no other name would fare better, since that fails for
/// the game's folder or the drive, not for a name.
pub(super) fn make_capture_links(
    links: CaptureLinks,
    drives: &std::collections::HashSet<usize>,
) -> std::io::Result<()> {
    for line in links.passed_over_for(drives) {
        crate::log_markdown(&line);
    }
    let mut used = Vec::with_capacity(drives.len());
    for (drive_idx, pick) in links.drives.into_iter().enumerate() {
        if drives.contains(&drive_idx) {
            used.push(pick?);
        }
    }
    for link in &used {
        std::fs::create_dir_all(&link.session_dir).map_err(|e| {
            std::io::Error::new(
                e.kind(),
                crate::messages::batch_links::session_folder_not_made(
                    link.session_dir.display(),
                    &e,
                ),
            )
        })?;
    }
    for link in &used {
        make_drive_link(link)?;
    }
    Ok(())
}

/// Takes `link`'s step; the error names the link and its folder.
///
/// An earlier batch's link is unlinked (what it points at stays) and made
/// again rather than rewritten in place (`junction::repoint`): nothing
/// records through it before the game starts, and `repoint` reads the
/// target's full path, which resolves a `subst` drive to the folder behind
/// it, so the batch's end would not know the link for its own.
fn make_drive_link(link: &DriveLink) -> std::io::Result<()> {
    let make = || {
        link_junction(&link.path, &link.session_dir)
            .map_err(|e| std::io::Error::other(e.line(&link.path, &link.session_dir)))
    };
    match link.step {
        LinkStep::Keep => Ok(()),
        LinkStep::Repoint => {
            crate::sys::junction::remove(&link.path).map_err(|e| {
                std::io::Error::new(
                    e.kind(),
                    crate::messages::batch_links::earlier_capture_link_not_unlinked(
                        link.path.display(),
                        &e,
                    ),
                )
            })?;
            make()
        }
        LinkStep::Make => make(),
    }
}

/// Whether `name` is an older Studio's capture link name, `_route_<N>`.
fn is_old_route_name(name: &str) -> bool {
    name.strip_prefix(OLD_ROUTE_LINK_PREFIX)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Unlinks every `_route_<N>` link an older Studio left beside `hl.exe` in
/// `game_root` (what it points at stays), unless a game is running, when it
/// may be that Studio's batch recording through it. A real folder or file of
/// that name is left as it is, with a line in the activity log: the game
/// made it when it recorded through a missing link, so takes may be in it.
fn remove_old_route_links(game_root: &Path, others: OtherBatches) {
    let Ok(entries) = std::fs::read_dir(game_root) else {
        return;
    };
    let old = entries
        .flatten()
        .filter(|e| is_old_route_name(&e.file_name().to_string_lossy()))
        .map(|e| e.path());
    for path in old {
        if !crate::sys::junction::is_junction(&path) {
            crate::log_markdown(&crate::messages::batch_links::old_route_folder_left(
                path.display(),
            ));
        } else if others == OtherBatches::NoneRunning
            && let Err(e) = crate::sys::junction::remove(&path)
        {
            crate::log_markdown(&crate::messages::batch_links::cleanup_link_failed(
                path.display(),
                e,
            ));
        }
    }
}

/// The capture links beside `hl.exe` in `game_root` that point at one of
/// this batch's session folders (`config`'s capture folders and session):
/// the links its guard unlinks when it ends. Another batch's links point at
/// its own session's folders, and a real folder is no link, so neither is
/// listed.
pub fn batch_capture_links(config: &crate::patch::PatcherConfig, game_root: &Path) -> Vec<PathBuf> {
    let sessions: Vec<PathBuf> = config
        .capture_directories
        .iter()
        .filter_map(|dir| session_dir(config, dir).ok())
        .collect();
    let Ok(entries) = std::fs::read_dir(game_root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(CAPTURE_LINK_PREFIX)
        })
        .map(|e| e.path())
        .filter(|path| {
            crate::sys::junction::target(path).is_some_and(|target| {
                sessions
                    .iter()
                    .any(|session| names_the_same_folder(&target, session))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drives_first_name_says_what_it_is_and_the_next_ones_count_on() {
        assert_eq!(capture_link_name(0, 1), "_dodstudio_capture_link_0");
        assert_eq!(capture_link_name(3, 2), "_dodstudio_capture_link_3_2");
        assert_eq!(
            capture_link_name(1, NAMES_PER_DRIVE),
            "_dodstudio_capture_link_1_10"
        );
    }

    #[test]
    fn two_drives_never_share_a_name() {
        let mut names = std::collections::HashSet::new();
        for drive in 0..30 {
            for attempt in 1..=NAMES_PER_DRIVE {
                assert!(names.insert(capture_link_name(drive, attempt)));
            }
        }
    }

    #[test]
    fn a_free_name_is_made_and_a_link_to_the_session_is_kept() {
        for others in [OtherBatches::NoneRunning, OtherBatches::MayBeRunning] {
            assert_eq!(step_for(NameState::Free, others), Some(LinkStep::Make));
            assert_eq!(step_for(NameState::LinkHere, others), Some(LinkStep::Keep));
        }
    }

    #[test]
    fn a_link_elsewhere_is_repointed_only_while_no_game_runs() {
        assert_eq!(
            step_for(NameState::LinkElsewhere, OtherBatches::NoneRunning),
            Some(LinkStep::Repoint)
        );
        assert_eq!(
            step_for(NameState::LinkElsewhere, OtherBatches::MayBeRunning),
            None
        );
    }

    #[test]
    fn a_real_folder_or_an_unreadable_name_is_never_used() {
        for others in [OtherBatches::NoneRunning, OtherBatches::MayBeRunning] {
            assert_eq!(step_for(NameState::NotALink, others), None);
            assert_eq!(
                step_for(
                    NameState::Unreadable(std::io::ErrorKind::PermissionDenied),
                    others
                ),
                None
            );
        }
    }

    #[test]
    fn only_route_and_a_number_is_an_old_link_name() {
        assert!(is_old_route_name("_route_0"));
        assert!(is_old_route_name("_route_12"));
        assert!(!is_old_route_name("_route_"));
        assert!(!is_old_route_name("_route_0_old"));
        assert!(!is_old_route_name("my_route_0"));
        assert!(!is_old_route_name("_dodstudio_capture_link_0"));
    }

    #[test]
    fn only_the_drives_in_use_log_the_names_they_passed_over() {
        let links = CaptureLinks {
            drives: Vec::new(),
            passed_over: vec![
                vec!["drive 0 left a".to_string()],
                vec!["drive 1 left a".to_string(), "drive 1 left b".to_string()],
                Vec::new(),
            ],
        };
        let used = |drives: &[usize]| links.passed_over_for(&drives.iter().copied().collect());
        assert_eq!(used(&[0]), vec!["drive 0 left a"]);
        assert_eq!(used(&[2]), Vec::<String>::new());
        assert_eq!(
            used(&[1, 0]),
            vec!["drive 0 left a", "drive 1 left a", "drive 1 left b"]
        );
        assert!(
            CaptureLinks::unpicked()
                .passed_over_for(&[0].into())
                .is_empty()
        );
    }

    #[test]
    fn an_unpicked_batch_names_each_drives_first_name() {
        assert_eq!(
            CaptureLinks::unpicked().name(2),
            "_dodstudio_capture_link_2"
        );
    }
}
