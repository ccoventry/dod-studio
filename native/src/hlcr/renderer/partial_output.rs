//! Where a render, or a combine (#1496), writes until it is finished (#1439).
//!
//! FFmpeg, or the Skip copy, writes `<name>.partial<ext>` beside the finished
//! file's name, and the file takes its real name only once the render ends
//! cleanly. A render that never finishes (Studio closed, crashed, or the PC
//! lost power) so never leaves a file under a finished clip's name. The
//! extension stays last because FFmpeg picks its muxer from it.
//!
//! The renders in flight are listed, and the list is also how a render
//! reserves its name: one is picked and listed under one lock, so two renders
//! of one clip name started together can't pick the same file. Studio's way
//! out removes the listed files after it has ended their FFmpegs.

use lock_recover::lock_or_recover;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What marks an unfinished render's file name, before its extension.
pub const PARTIAL_MARK: &str = ".partial";

/// How long a remove or rename keeps trying while Windows still holds the
/// file: it lets go only once the process that had it open has fully exited.
const RETRY_FOR: Duration = Duration::from_secs(2);
const RETRY_EVERY: Duration = Duration::from_millis(50);

/// The name a render writes `out_file` under until it is finished:
/// `clip.mov` → `clip.partial.mov`.
pub fn partial_path(out_file: &Path) -> PathBuf {
    let stem = out_file.file_stem().unwrap_or_default().to_string_lossy();
    let name = match out_file.extension() {
        Some(ext) => format!("{stem}{PARTIAL_MARK}.{}", ext.to_string_lossy()),
        None => format!("{stem}{PARTIAL_MARK}"),
    };
    out_file.with_file_name(name)
}

/// What an unfinished file is listed under: its path as Windows compares
/// it, which ignores case and takes either slash. Two renders whose clip
/// names differ only in case would otherwise write one file.
fn list_key(partial: &Path) -> String {
    let path: PathBuf = partial.components().collect();
    path.to_string_lossy().to_lowercase()
}

/// The renders in flight in this Studio: each one's unfinished file.
#[derive(Default)]
pub struct InFlight {
    /// By [`list_key`].
    paths: Mutex<HashMap<String, PathBuf>>,
    /// The listed files that are render segments (#1451), not a render's
    /// own name: a segmented render holds one of each, and is one render.
    segments: Mutex<HashSet<PathBuf>>,
    /// The listed files that are a combine's output (#1496), not a render's.
    combines: Mutex<HashSet<PathBuf>>,
    /// Finished videos still under their unfinished name, by [`list_key`]:
    /// their rename failed and the user was told where they are. Known only
    /// until Studio closes.
    unnamed: Mutex<HashSet<String>>,
    /// Studio's way out has begun ([`InFlight::mark_exiting`]).
    exiting: AtomicBool,
}

/// One render's reserved name: where it writes and where it ends up. Keeps
/// the name taken, and the unfinished file on the list, until dropped.
pub struct Reserved<'a> {
    list: &'a InFlight,
    pub out_file: PathBuf,
    pub partial: PathBuf,
}

impl Drop for Reserved<'_> {
    /// Takes the file off the list, except once Studio's way out has begun:
    /// a render that returns as its FFmpeg is ended drops the holds of every
    /// segment it had running (#1512), and the way out must still find and
    /// remove their files whichever side is first.
    fn drop(&mut self) {
        if self.list.exiting.load(Ordering::SeqCst) {
            return;
        }
        self.list.lock().remove(&list_key(&self.partial));
        self.list.lock_segments().remove(&self.partial);
        self.list.lock_combines().remove(&self.partial);
    }
}

/// How removing the unfinished files went.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Removed {
    /// The renders that were in flight (a segmented render's segment
    /// counts with its render, not as one more).
    pub in_flight: usize,
    /// The combines that were in flight (#1496).
    pub combines: usize,
    pub removed: usize,
    /// The files still there, with why.
    pub failed: Vec<(PathBuf, String)>,
}

impl InFlight {
    /// Studio's way out has begun: files dropped from now on stay listed
    /// for [`InFlight::remove_all`].
    pub fn mark_exiting(&self) {
        self.exiting.store(true, Ordering::SeqCst);
    }

    // The list stays valid after a panic mid-update: each change is one
    // insert or remove.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, PathBuf>> {
        lock_or_recover(&self.paths)
    }

    fn lock_segments(&self) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
        lock_or_recover(&self.segments)
    }

    fn lock_combines(&self) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
        lock_or_recover(&self.combines)
    }

    /// Reserves `<stem><ext>` in `dir`, or the first free `<stem>_N<ext>`. A
    /// name is taken when a file has it, a render in flight reserved it, or a
    /// finished video this Studio couldn't rename is still there under its
    /// partial name. Any other leftover partial file of a free name is from a
    /// render that never finished: the new render overwrites it, and the
    /// activity log says so.
    pub fn reserve(&self, dir: &Path, stem: &str, ext: &str) -> Reserved<'_> {
        let mut paths = self.lock();
        let unnamed = lock_or_recover(&self.unnamed);
        let taken = |out_file: &Path| {
            let partial = partial_path(out_file);
            let key = list_key(&partial);
            out_file.exists()
                || paths.contains_key(&key)
                || (unnamed.contains(&key) && partial.exists())
        };
        let mut counter = 1;
        let mut out_file = dir.join(format!("{stem}{ext}"));
        while taken(&out_file) {
            out_file = dir.join(format!("{stem}_{counter}{ext}"));
            counter += 1;
        }
        drop(unnamed);
        let partial = partial_path(&out_file);
        paths.insert(list_key(&partial), partial.clone());
        drop(paths);
        if partial.exists() {
            crate::log_markdown(&crate::messages::render::leftover_partial_replaced(
                partial.display(),
            ));
        }
        Reserved {
            list: self,
            out_file,
            partial,
        }
    }

    /// Lists `out_file`'s unfinished file as one this Studio is writing,
    /// without looking for a free name: for a render segment (#1451), whose
    /// name its folder already makes its own. Studio's way out removes it
    /// like any other; the finished segments beside it stay for the resume.
    pub fn hold(&self, out_file: PathBuf) -> Reserved<'_> {
        let partial = partial_path(&out_file);
        self.lock().insert(list_key(&partial), partial.clone());
        self.lock_segments().insert(partial.clone());
        Reserved {
            list: self,
            out_file,
            partial,
        }
    }

    /// Lists `out_file`'s unfinished file for a combine (#1496), which
    /// writes there until it is finished, so a combine Studio's way out
    /// stops leaves nothing under `out_file` and a file already there stays
    /// as it was. The user picked `out_file` (the save dialog asked before
    /// overwriting one), so no free name is looked for: see
    /// [`InFlight::finish_replacing`]. `None` when a render or another
    /// combine is writing that name now: two FFmpegs would write one file,
    /// and the first to finish would unlist it for both.
    pub fn hold_combine(&self, out_file: PathBuf) -> Option<Reserved<'_>> {
        let partial = partial_path(&out_file);
        match self.lock().entry(list_key(&partial)) {
            Entry::Occupied(_) => return None,
            Entry::Vacant(free) => free.insert(partial.clone()),
        };
        self.lock_combines().insert(partial.clone());
        Some(Reserved {
            list: self,
            out_file,
            partial,
        })
    }

    /// Gives a finished combine its real name, replacing a file already
    /// there. Retries for a moment while Windows still holds the file.
    pub fn finish_replacing(&self, reserved: &Reserved) -> std::io::Result<()> {
        retrying(|| std::fs::rename(&reserved.partial, &reserved.out_file))
    }

    /// Gives a finished render its real name and returns where it is. When a
    /// file took the reserved name meanwhile (something outside Studio), the
    /// render gets the next free name instead: a finished clip is never
    /// overwritten. Retries for a moment while Windows still holds the file; one
    /// that can't be renamed keeps its partial name from later renders.
    pub fn finish(&self, reserved: &Reserved) -> std::io::Result<PathBuf> {
        let mut target = reserved.out_file.clone();
        // Held until the rename is done, so the fallback name stays ours.
        let mut fallback = None;
        if target.exists() {
            let dir = target.parent().unwrap_or(Path::new("")).to_path_buf();
            let stem = target
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let ext = target
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let other = self.reserve(&dir, &stem, &ext);
            target = other.out_file.clone();
            fallback = Some(other);
        }
        let renamed = retrying(|| std::fs::rename(&reserved.partial, &target));
        if renamed.is_err() {
            lock_or_recover(&self.unnamed).insert(list_key(&reserved.partial));
        }
        drop(fallback);
        renamed.map(|()| target)
    }

    /// Removes every listed file that is on disk, retrying the ones their
    /// just-ended process still holds until one deadline for all of them. A
    /// file already gone counts as neither removed nor failed.
    pub fn remove_all(&self) -> Removed {
        let mut left: Vec<PathBuf> = self.lock().values().cloned().collect();
        let segments = self.lock_segments().len();
        let combines = self.lock_combines().len();
        let mut result = Removed {
            in_flight: left.len().saturating_sub(segments + combines),
            combines,
            ..Removed::default()
        };
        let deadline = Instant::now() + RETRY_FOR;
        let mut errors: Vec<(PathBuf, String)> = Vec::new();
        loop {
            errors.clear();
            left.retain(|path| match std::fs::remove_file(path) {
                Ok(()) => {
                    result.removed += 1;
                    false
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => {
                    errors.push((path.clone(), e.to_string()));
                    true
                }
            });
            if left.is_empty() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(RETRY_EVERY);
        }
        result.failed = errors;
        result
    }
}

/// Runs `op` until it succeeds or [`RETRY_FOR`] has passed, returning its last
/// error then. For a file a process that just ended may still hold. A file
/// that isn't there fails at once: waiting won't bring it back. Blocking.
pub(super) fn retrying(mut op: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let began = Instant::now();
    loop {
        match op() {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(e),
            Err(e) if began.elapsed() >= RETRY_FOR => return Err(e),
            Err(_) => std::thread::sleep(RETRY_EVERY),
        }
    }
}

/// Removes what a stopped or failed render wrote of its partial file, trying
/// for a moment while another program (a virus scan, a thumbnail reader) has it
/// open. The name is the job's own reservation, so whatever is there is this
/// job's, or a leftover of a render that never finished. One that stays is
/// logged; the next render of that clip writes over it.
pub(super) async fn remove_partial_output(partial: &Path) {
    let file = partial.to_path_buf();
    let removed =
        tokio::task::spawn_blocking(move || retrying(|| std::fs::remove_file(&file))).await;
    let why = match removed {
        Ok(Ok(())) => return,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => return,
        Ok(Err(e)) => e.to_string(),
        Err(e) => e.to_string(),
    };
    crate::log_markdown(&crate::messages::render::partial_not_removed(
        partial.display(),
        why,
    ));
}

/// The renders running in this Studio.
pub fn in_flight() -> &'static InFlight {
    static LIST: std::sync::OnceLock<InFlight> = std::sync::OnceLock::new();
    LIST.get_or_init(InFlight::default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn the_partial_name_keeps_the_extension_last() {
        assert_eq!(
            partial_path(Path::new("D:/export/Kill streak.mov")),
            Path::new("D:/export/Kill streak.partial.mov")
        );
        assert_eq!(
            partial_path(Path::new("D:/export/a.b_hud.mp4")),
            Path::new("D:/export/a.b_hud.partial.mp4")
        );
        assert_eq!(
            partial_path(Path::new("D:/export/raw")),
            Path::new("D:/export/raw.partial")
        );
    }

    /// #1698: a segment's hold dropped after the way out began
    /// (its render returned as the FFmpegs were ended) keeps its file listed,
    /// so the way out still removes it.
    #[test]
    fn a_hold_dropped_while_exiting_is_still_removed() {
        let dir = Scratch::new("partial_exit_drop");
        let list = InFlight::default();
        let held = list.hold(dir.join("0003.seg"));
        std::fs::write(&held.partial, b"half").unwrap();
        let partial = held.partial.clone();
        list.mark_exiting();
        drop(held);
        let removed = list.remove_all();
        assert_eq!(removed.removed, 1);
        assert!(!partial.exists());
    }

    #[test]
    fn a_name_takes_the_first_free_suffix_past_files_on_disk() {
        let dir = Scratch::new("partial_reserve_disk");
        std::fs::write(dir.join("Kill.mov"), b"done").unwrap();
        let list = InFlight::default();
        let reserved = list.reserve(&dir, "Kill", ".mov");
        assert_eq!(reserved.out_file, dir.join("Kill_1.mov"));
        assert_eq!(reserved.partial, dir.join("Kill_1.partial.mov"));
    }

    /// Windows ignores case in file names: `Ace` and `ace` started together
    /// would write one file.
    #[test]
    fn two_renders_whose_names_differ_only_in_case_get_two_files() {
        let dir = Scratch::new("partial_reserve_case");
        let list = InFlight::default();
        let _first = list.reserve(&dir, "\u{c9}lan Ace", ".mov");
        let second = list.reserve(&dir, "\u{e9}lan ace", ".mov");
        assert_eq!(second.out_file, dir.join("\u{e9}lan ace_1.mov"));
        assert!(
            list.hold_combine(dir.join("\u{e9}LAN ACE.mov")).is_none(),
            "a combine can't write the first render's file"
        );
        // Dropping one gives back its own name only.
        drop(second);
        assert_eq!(
            list.reserve(&dir, "\u{e9}lan ace", ".mov").out_file,
            dir.join("\u{e9}lan ace_1.mov")
        );
    }

    /// Two renders of one clip name started together: the second must not
    /// pick the name the first holds, though neither has written yet.
    #[test]
    fn two_renders_of_one_name_get_two_files() {
        let dir = Scratch::new("partial_reserve_two");
        let list = InFlight::default();
        let first = list.reserve(&dir, "Kill", ".mov");
        let second = list.reserve(&dir, "Kill", ".mov");
        assert_eq!(first.out_file, dir.join("Kill.mov"));
        assert_eq!(second.out_file, dir.join("Kill_1.mov"));
        drop(first);
        // Given back once the first render ends without a file.
        assert_eq!(
            list.reserve(&dir, "Kill", ".mov").out_file,
            dir.join("Kill.mov")
        );
    }

    /// A partial file a crashed Studio left: its name is free again, not
    /// skipped for good.
    #[test]
    fn a_leftover_partial_file_does_not_take_its_name() {
        let dir = Scratch::new("partial_reserve_leftover");
        std::fs::write(dir.join("Kill.partial.mov"), b"half").unwrap();
        let list = InFlight::default();
        assert_eq!(
            list.reserve(&dir, "Kill", ".mov").out_file,
            dir.join("Kill.mov")
        );
    }

    #[test]
    fn a_finished_render_takes_its_real_name() {
        let dir = Scratch::new("partial_finish");
        let list = InFlight::default();
        let reserved = list.reserve(&dir, "clip", ".mov");
        std::fs::write(&reserved.partial, b"frames").unwrap();
        assert_eq!(list.finish(&reserved).unwrap(), dir.join("clip.mov"));
        assert_eq!(std::fs::read(dir.join("clip.mov")).unwrap(), b"frames");
        assert!(!reserved.partial.exists());
    }

    #[test]
    fn a_finished_render_never_overwrites_a_clip_that_took_its_name() {
        let dir = Scratch::new("partial_taken");
        let list = InFlight::default();
        let reserved = list.reserve(&dir, "clip", ".mov");
        std::fs::write(&reserved.partial, b"frames").unwrap();
        std::fs::write(dir.join("clip.mov"), b"earlier clip").unwrap();
        let done = list.finish(&reserved).unwrap();
        assert_eq!(done, dir.join("clip_1.mov"));
        assert_eq!(
            std::fs::read(dir.join("clip.mov")).unwrap(),
            b"earlier clip"
        );
        assert_eq!(std::fs::read(&done).unwrap(), b"frames");
    }

    /// A retry of a render whose video couldn't be renamed wrote over that
    /// video, which the user was told is good (#2273).
    #[test]
    fn a_finished_video_that_kept_its_partial_name_is_not_written_over() {
        let dir = Scratch::new("partial_unnamed");
        let list = InFlight::default();
        let mut reserved = list.reserve(&dir, "clip", ".mov");
        std::fs::write(&reserved.partial, b"frames").unwrap();
        // No folder of that name, so the rename fails.
        reserved.out_file = dir.join("gone").join("clip.mov");
        assert!(list.finish(&reserved).is_err());
        let partial = reserved.partial.clone();
        drop(reserved);
        assert_eq!(
            list.reserve(&dir, "clip", ".mov").out_file,
            dir.join("clip_1.mov")
        );
        assert_eq!(std::fs::read(&partial).unwrap(), b"frames");

        // Renamed by the user since: the name is free again.
        std::fs::remove_file(&partial).unwrap();
        assert_eq!(
            list.reserve(&dir, "clip", ".mov").out_file,
            dir.join("clip.mov")
        );
    }

    #[test]
    fn removing_in_flight_files_leaves_finished_ones() {
        let dir = Scratch::new("partial_in_flight");
        let list = InFlight::default();
        let running = list.reserve(&dir, "a", ".mov");
        std::fs::write(&running.partial, b"half").unwrap();
        std::fs::write(dir.join("b.mov"), b"done").unwrap();
        // A render that finished and was renamed: its entry is gone with it.
        drop(list.reserve(&dir, "b_done", ".mov"));
        // A render listed whose file is not on disk yet.
        let _not_started = list.reserve(&dir, "c", ".mov");

        let result = list.remove_all();
        assert_eq!(
            result,
            Removed {
                in_flight: 2,
                combines: 0,
                removed: 1,
                failed: vec![]
            }
        );
        assert!(!running.partial.exists());
        assert!(dir.join("b.mov").exists());
    }

    /// A render segment (#1451): the one being written goes on Studio's way
    /// out, the finished one beside it stays for the resume.
    #[test]
    fn a_held_segment_is_removed_on_the_way_out_and_its_finished_neighbour_kept() {
        let dir = Scratch::new("partial_hold");
        let list = InFlight::default();
        std::fs::write(dir.join("0000.seg"), b"done").unwrap();
        let writing = list.hold(dir.join("0001.seg"));
        assert_eq!(writing.partial, dir.join("0001.partial.seg"));
        std::fs::write(&writing.partial, b"half").unwrap();
        let _clip = list.reserve(&dir, "clip", ".mov");
        let removed = list.remove_all();
        assert_eq!((removed.in_flight, removed.removed), (1, 1));
        assert!(!writing.partial.exists());
        assert!(dir.join("0000.seg").exists());
    }

    /// A combine (#1496): counted as one, its unfinished file removed on the
    /// way out, and the file already under its name left as it was.
    #[test]
    fn a_held_combine_is_removed_on_the_way_out_and_the_old_output_kept() {
        let dir = Scratch::new("partial_combine");
        let list = InFlight::default();
        std::fs::write(dir.join("joined.mp4"), b"old").unwrap();
        let writing = list.hold_combine(dir.join("joined.mp4")).unwrap();
        assert_eq!(writing.partial, dir.join("joined.partial.mp4"));
        std::fs::write(&writing.partial, b"half").unwrap();
        let removed = list.remove_all();
        assert_eq!(
            (removed.in_flight, removed.combines, removed.removed),
            (0, 1, 1)
        );
        assert!(!writing.partial.exists());
        assert_eq!(std::fs::read(dir.join("joined.mp4")).unwrap(), b"old");
    }

    #[test]
    fn a_finished_combine_replaces_the_file_under_its_name() {
        let dir = Scratch::new("partial_combine_finish");
        let list = InFlight::default();
        std::fs::write(dir.join("joined.mp4"), b"old").unwrap();
        let writing = list.hold_combine(dir.join("joined.mp4")).unwrap();
        std::fs::write(&writing.partial, b"new").unwrap();
        list.finish_replacing(&writing).unwrap();
        assert_eq!(std::fs::read(dir.join("joined.mp4")).unwrap(), b"new");
        assert!(!writing.partial.exists());
    }

    /// A combine saved as the name a running render reserved: refused, so
    /// two FFmpegs never write one file. Free again once the render ends.
    #[test]
    fn a_combine_onto_a_name_a_render_is_writing_is_refused() {
        let dir = Scratch::new("partial_combine_taken");
        let list = InFlight::default();
        let render = list.reserve(&dir, "clip", ".mov");
        assert!(list.hold_combine(dir.join("clip.mov")).is_none());
        // And the render's entry is still listed: refusing changed nothing.
        assert_eq!(list.remove_all().in_flight, 1);
        drop(render);
        assert!(list.hold_combine(dir.join("clip.mov")).is_some());
    }

    #[test]
    fn a_second_combine_onto_one_name_is_refused() {
        let dir = Scratch::new("partial_combine_twice");
        let list = InFlight::default();
        let _first = list.hold_combine(dir.join("joined.mp4")).unwrap();
        assert!(list.hold_combine(dir.join("joined.mp4")).is_none());
    }
}
