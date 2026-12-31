//! What a batch puts in the game folder before the game starts, and takes
//! out again however it ends: the session and capture-folder junctions, the
//! patched demos copied into `dod/`, and the guards that clean up.

use super::leftovers::Leftovers;
use super::{CaptureJob, EngineEvent, abort};
use crate::log_markdown;
use crate::patch::{SignalFolder, clear_signal_folder, remove_signal_folder, unlink_batch_link};
use crate::shared::paths::ScratchClear;
use crate::sys::folder_link::{FolderLinkError, link_junction};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

pub(super) struct CaptureCleanupGuard {
    exit_trigger: PathBuf,
    /// Whether `exit_trigger`'s name was free when the batch started, so the
    /// guard clears it: one the batch couldn't start over (#2273) is reported
    /// once, by the stop, not again by the clean-up.
    exit_trigger_was_free: bool,
    session_junction: PathBuf,
    /// Whether this batch linked `session_junction`, so the guard unlinks
    /// it: a name the batch refused to link (#2273) is reported once, by the
    /// stop, not again by the clean-up.
    pub(super) session_linked: bool,
    scratch: ScratchClear,
    /// OBS's connection, when this batch is driving one.
    ///
    /// Here rather than in the batch loop because this guard is the only thing
    /// that runs on every exit path the process survives — normal completion,
    /// cancel, a mid-batch crash of the game, an early return. Anywhere else
    /// and a cancelled batch leaves OBS recording indefinitely, filling the
    /// user's drive with no indication that anything is wrong.
    ///
    /// Not a panic, though: release builds are `panic = "abort"`, so nothing
    /// unwinds and no `Drop` runs. That gap, a hard kill and a power cut are
    /// all covered by `obs::recover` on the next start instead.
    pub(super) obs: Option<std::sync::Arc<std::sync::Mutex<Option<crate::obs::ObsClient>>>>,
    /// Copies of demos on another drive a hook-run batch plays from when its
    /// hook DLL is older than #779
    /// (`patch::source_copies`), removed however the batch ends.
    pub(super) source_copies: Vec<PathBuf>,
    _wake_lock: Option<keepawake::KeepAwake>,
}

impl CaptureCleanupGuard {
    /// Arms the guard. [`Workspace::prepare`] does it before anything can
    /// stop the batch, then says which names are the guard's to clear.
    pub(super) fn new(
        exit_trigger: PathBuf,
        session_junction: PathBuf,
        scratch: ScratchClear,
    ) -> Self {
        Self {
            exit_trigger,
            exit_trigger_was_free: false,
            session_junction,
            session_linked: false,
            scratch,
            obs: None,
            source_copies: Vec::new(),
            _wake_lock: keepawake::Builder::default()
                .display(false)
                .idle(true)
                .sleep(true)
                .create()
                .ok(),
        }
    }
}

impl Drop for CaptureCleanupGuard {
    fn drop(&mut self) {
        // First, before anything else can fail: OBS must not be left
        // recording. Best-effort and silent by design — there is nobody left
        // to report to, and a cleanup path that panics is worse than one that
        // quietly does nothing.
        if let Some(obs) = self.obs.take()
            && let Ok(mut guard) = obs.lock()
        {
            if let Some(client) = guard.as_mut() {
                client.stop_record_quietly();
            }
            *guard = None;
        }

        // Only Studio's own signal folder and link go: a real folder of
        // either name may be someone's (#2273).
        if self.exit_trigger_was_free {
            clear_signal_folder(&self.exit_trigger);
        }
        if self.session_linked {
            unlink_batch_link(&self.session_junction);
        }

        if let Some(game_root) = self.exit_trigger.parent() {
            crate::shared::paths::clear_capture_scratch(game_root, self.scratch);
        }
        // Whatever the auto-clear settings say: these are never the user's.
        crate::patch::source_copies::remove_all(self.source_copies.iter().map(PathBuf::as_path));
    }
}

/// The batch's links in the game folder and the guards that undo them.
///
/// Field order is drop order: `links` (the junctions) go before `cleanup`
/// (OBS, the exit trigger, the scratch files), the order the batch has
/// always cleaned up in.
pub(super) struct Workspace {
    _links: crate::patch::WorkspaceGuard,
    pub(super) cleanup: CaptureCleanupGuard,
    pub(super) exit_trigger: PathBuf,
    pub(super) session_junction: PathBuf,
    pub(super) pool_junctions: Vec<PathBuf>,
    /// Where the batch's media goes: the primary media folder, or Studio's
    /// own folder when none is set.
    pub(super) export_dir: PathBuf,
}

impl Workspace {
    /// Clears what a previous batch left, links `dodstudio_session` to this
    /// session's media folder and `dod_pool_N` to each capture folder, and
    /// arms the guards. `None` once a failure has been reported; the guard
    /// made so far cleans up as it drops, and `leftovers` holds the links
    /// already made (#1212).
    pub(super) fn prepare(
        config: &crate::patch::PatcherConfig,
        runtime_batch: Option<&crate::patch::runtime_batch::RuntimeBatch>,
        hl_exe_parent: &Path,
        tx: &Sender<EngineEvent>,
        leftovers: &mut Leftovers,
    ) -> Option<Self> {
        // Nothing watches this one (the batch watches the export folder's,
        // `launch::start_game`), so one that isn't Studio's is only logged.
        clear_signal_folder(&hl_exe_parent.join("DOD_BATCH_DONE"));

        let exit_trigger = hl_exe_parent.join("DOD_STUDIO_EXIT_TRIGGER");
        let session_junction = hl_exe_parent.join("dodstudio_session");

        let scratch = ScratchClear {
            auto_clear_logs: config.auto_clear_logs,
            auto_clear_temp_demos: config.auto_clear_temp_demos,
            save_local_patched_copy: config.save_local_patched_copy,
        };
        let mut cleanup =
            CaptureCleanupGuard::new(exit_trigger.clone(), session_junction.clone(), scratch);
        if let Some(batch) = runtime_batch {
            cleanup.source_copies = batch.source_copies.clone();
        }

        // A previous batch's signal folder would read as this one done at
        // once; one that isn't Studio's, or can't be cleared, is left, so the
        // batch can't start. After the guard, which takes the demos already
        // copied for this batch with it.
        if let Some(msg) = signal_folder_stop(&exit_trigger) {
            abort(tx, &msg);
            return None;
        }
        cleanup.exit_trigger_was_free = true;

        #[expect(
            clippy::expect_used,
            reason = "start-up path: Studio's own exe always has a path and a parent folder"
        )]
        let export_dir = config.primary_media_dir.clone().unwrap_or_else(|| {
            let exe_path = std::env::current_exe().expect("Failed to resolve absolute exe path");
            exe_path
                .parent()
                .expect("Exe has no parent directory")
                .to_path_buf()
        });
        let session_dir = if !config.session_id.is_empty() {
            export_dir.join(&config.session_id)
        } else {
            export_dir.clone()
        };
        if let Err(msg) = link_session(&session_junction, &session_dir) {
            abort(tx, &msg);
            return None;
        }
        cleanup.session_linked = true;

        // `build_batch_queue` makes or keeps a capture link beside hl.exe for
        // every drive it routes blocks to. It has no way to clean them up —
        // it returns long before the capture ends — so they are found here,
        // by pointing at this batch's session folders, and unlinked with
        // everything else. Which name each took is not fixed (a real folder
        // in the way makes it take the next, #2350), and another Studio's
        // batch's links point at its own session, so they are not listed.
        let route_junctions = crate::patch::batch_capture_links(config, hl_exe_parent);
        if let Err(msg) =
            link_capture_folders(&config.capture_directories, hl_exe_parent, leftovers)
        {
            abort(tx, &msg);
            return None;
        }
        let pool_junctions = leftovers.pool_junctions().to_vec();

        let links = crate::patch::WorkspaceGuard {
            session_junction: session_junction.clone(),
            exit_trigger: exit_trigger.clone(),
            pool_junctions: pool_junctions.clone(),
            route_junctions,
            scratch,
        };
        Some(Self {
            _links: links,
            cleanup,
            exit_trigger,
            session_junction,
            pool_junctions,
            export_dir,
        })
    }
}

/// Links `session_junction` to `session_dir` with a junction, after
/// clearing the name ([`clear_link_name`]).
fn link_session(session_junction: &Path, session_dir: &Path) -> Result<(), String> {
    clear_link_name(session_junction)?;
    link_junction(session_junction, session_dir).map_err(|e| e.line(session_junction, session_dir))
}

/// Clears a signal folder the batch is about to watch
/// ([`remove_signal_folder`]): the line the batch stops with when its name
/// is not free, `None` when it is.
pub(super) fn signal_folder_stop(path: &Path) -> Option<String> {
    match remove_signal_folder(path) {
        SignalFolder::Free => None,
        SignalFolder::NotStudios => Some(crate::messages::batch_links::signal_folder_in_the_way(
            path.display(),
        )),
        SignalFolder::Failed(e) => Some(crate::messages::batch_links::signal_folder_not_cleared(
            path.display(),
            e,
        )),
    }
}

/// Frees one of the fixed link names a batch needs beside hl.exe
/// (`dodstudio_session`, `dod_pool_N`) for its link: an earlier batch's
/// junction is unlinked. Anything else there (a real folder, a file, another
/// kind of link) is left as it is and the batch stops with why: the game
/// makes a real folder of a link's name when it records through a link that
/// is gone, so takes may be in it (#2273).
fn clear_link_name(link: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(link) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) if crate::sys::junction::is_junction(link) => crate::sys::junction::remove(link)
            .map_err(|e| {
                crate::messages::batch_links::earlier_capture_link_not_unlinked(link.display(), e)
            }),
        Ok(_) => Err(crate::messages::batch_links::batch_link_name_taken(
            link.display(),
        )),
        Err(e) => {
            Err(crate::messages::batch_links::earlier_capture_link_not_unlinked(link.display(), e))
        }
    }
}

/// Creates each capture folder and links `dod_pool_N` beside hl.exe to it,
/// in order, adding each junction to `leftovers` as it is made; the first
/// failure stops it.
fn link_capture_folders(
    capture_directories: &[PathBuf],
    hl_exe_parent: &Path,
    leftovers: &mut Leftovers,
) -> Result<(), String> {
    for (idx, target_dir) in capture_directories.iter().enumerate() {
        let junction_path = hl_exe_parent.join(format!("dod_pool_{}", idx));
        clear_link_name(&junction_path)?;
        if let Err(e) = std::fs::create_dir_all(target_dir) {
            return Err(crate::messages::capture_dir_create_failed(
                target_dir.display(),
                e,
            ));
        }
        match link_junction(&junction_path, target_dir) {
            Ok(()) => {
                log_markdown(&crate::messages::pool_junction_created(
                    junction_path.display(),
                    target_dir.display(),
                ));
                leftovers.add_pool_junction(junction_path);
            }
            Err(FolderLinkError::UnusablePath) => {
                return Err(crate::messages::capture_dir_unusable_path(
                    junction_path.display(),
                    target_dir.display(),
                ));
            }
            Err(FolderLinkError::Failed(e)) => {
                return Err(crate::messages::capture_dir_link_failed(
                    junction_path.display(),
                    target_dir.display(),
                    e,
                ));
            }
        }
    }
    Ok(())
}

/// Copies each patched demo into `dod/`, where `playdemo` finds it, named
/// with `_` for `-`, adding each copy to `leftovers`. `None` when the batch
/// was cancelled first (`Cancelled` sent) or a demo couldn't be copied (its
/// `Error` sent): the listener has ended the batch by then, so the game
/// must not start (#1212).
pub(super) fn copy_demos_into_game(
    jobs: &[CaptureJob],
    dod_dir: &Path,
    save_local_patched_copy: bool,
    cancel_token: &std::sync::atomic::AtomicBool,
    tx: &Sender<EngineEvent>,
    leftovers: &mut Leftovers,
) -> Option<()> {
    for job in jobs {
        if cancel_token.load(Ordering::Relaxed) {
            let _ = tx.send(EngineEvent::Cancelled);
            return None;
        }
        leftovers.add_demo_copy(copy_demo(job, dod_dir, save_local_patched_copy, tx)?);
    }
    Some(())
}

/// One demo into `dod/`: its path there, or `None` once the failure is
/// reported.
fn copy_demo(
    job: &CaptureJob,
    dod_dir: &Path,
    save_local_patched_copy: bool,
    tx: &Sender<EngineEvent>,
) -> Option<PathBuf> {
    let demo_filename = match job.patched_demo_path.file_name() {
        Some(name) => name.to_string_lossy().replace("-", "_"),
        None => {
            abort(
                tx,
                &crate::messages::invalid_demo_path(job.patched_demo_path.display()),
            );
            return None;
        }
    };

    let dest_demo_path = dod_dir.join(&demo_filename);
    let source_path_str = job.patched_demo_path.to_string_lossy().to_lowercase();
    let dest_path_str = dest_demo_path.to_string_lossy().to_lowercase();

    if source_path_str != dest_path_str {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let mut src_file = match std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&job.patched_demo_path)
            {
                Ok(f) => f,
                Err(e) => {
                    abort(tx, &crate::messages::source_demo_open_failed(e));
                    return None;
                }
            };

            let mut dest_file_opt = None;
            for i in 0..5 {
                match std::fs::File::create(&dest_demo_path) {
                    Ok(f) => {
                        dest_file_opt = Some(f);
                        break;
                    }
                    Err(e) => {
                        if e.raw_os_error() == Some(32) && i < 4 {
                            std::thread::sleep(std::time::Duration::from_millis(150));
                            continue;
                        }
                        break;
                    }
                }
            }

            let mut dest_file = match dest_file_opt {
                Some(f) => f,
                None => {
                    abort(
                        tx,
                        &crate::messages::demo_copy_target_busy(
                            dest_demo_path.display(),
                            job.patched_demo_path.display(),
                        ),
                    );
                    return None;
                }
            };

            log_markdown(&crate::messages::io_copy_from("Windows", &source_path_str));
            log_markdown(&crate::messages::io_copy_to("Windows", &dest_path_str));
            match std::io::copy(&mut src_file, &mut dest_file) {
                Ok(bytes) => log_markdown(&crate::messages::io_copy_ok(bytes)),
                Err(e) => {
                    log_markdown(&crate::messages::io_copy_failed(&e));
                    abort(tx, &crate::messages::failed_to_copy_demo(e));
                    return None;
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            log_markdown(&crate::messages::io_copy_from("*nix", &source_path_str));
            log_markdown(&crate::messages::io_copy_to("*nix", &dest_path_str));
            match std::fs::copy(&job.patched_demo_path, &dest_demo_path) {
                Ok(bytes) => log_markdown(&crate::messages::io_copy_ok(bytes)),
                Err(e) => {
                    log_markdown(&crate::messages::io_copy_failed(&e));
                    abort(tx, &crate::messages::failed_to_copy_demo(e));
                    return None;
                }
            }
        }
    }

    if save_local_patched_copy {
        #[expect(
            clippy::expect_used,
            reason = "start-up path: Studio's own exe always has a path and a parent folder"
        )]
        let exe_path = std::env::current_exe().expect("Failed to resolve absolute exe path");
        #[expect(
            clippy::expect_used,
            reason = "a running exe always has a parent folder"
        )]
        let base_dir = exe_path
            .parent()
            .expect("Exe has no parent directory")
            .to_path_buf();
        let demos_dir = base_dir.join("demos");
        let _ = std::fs::create_dir_all(&demos_dir);
        let local_dest = demos_dir.join(&demo_filename);
        match std::fs::copy(&job.patched_demo_path, &local_dest) {
            Ok(_) => log_markdown(&crate::messages::io_saved_local_copy(&demo_filename)),
            Err(e) => log_markdown(&crate::messages::io_local_copy_failed(
                local_dest.display(),
                e,
            )),
        }
    }

    Some(dest_demo_path)
}

/// Deletes the demos the batch copied into `dod/`.
pub(super) fn remove_demo_copies(active_dest_paths: &[PathBuf]) {
    for path in active_dest_paths {
        let _ = std::fs::remove_file(path);
    }
}

/// The files and links a launched batch removes when it ends, before its
/// guards run.
pub(super) struct BatchFiles<'a> {
    /// The demos copied into `dod/`, which only a failed or cancelled batch
    /// removes here.
    pub(super) demo_copies: &'a [PathBuf],
    pub(super) cfg_path: &'a Path,
    pub(super) dummy_path: &'a Path,
    pub(super) exit_trigger: &'a Path,
    pub(super) session_junction: &'a Path,
    pub(super) pool_junctions: &'a [PathBuf],
}

impl BatchFiles<'_> {
    /// The demo copies first, then the rest.
    pub(super) fn remove_with_demo_copies(&self) {
        remove_demo_copies(self.demo_copies);
        self.remove();
    }

    /// Everything but the demo copies.
    pub(super) fn remove(&self) {
        std::fs::remove_file(self.cfg_path).ok();
        // Only Studio's own signal folders and links go (#2273).
        clear_signal_folder(self.dummy_path);
        clear_signal_folder(self.exit_trigger);
        unlink_batch_link(self.session_junction);
        for junction in self.pool_junctions {
            unlink_batch_link(junction);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// A Cancel before the first demo's turn: the batch's demos, patched
    /// straight into `dod/`, all go, and a source elsewhere stays.
    #[test]
    fn a_batch_cancelled_as_its_demos_are_copied_leaves_none_of_them() {
        let root = Scratch::new("workspace_copy_cancelled");
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        let patched = [1, 2, 3].map(|n| dod.join(format!("dodstudio_chain_0{n}.dem")));
        let elsewhere = root.join("match.dem");
        let others = dod.join("dodstudio_chain_04.dem");
        let jobs: Vec<CaptureJob> = patched
            .iter()
            .chain([&elsewhere])
            .map(|demo| CaptureJob {
                patched_demo_path: demo.clone(),
            })
            .collect();
        for demo in patched.iter().chain([&elsewhere, &others]) {
            std::fs::write(demo, b"HLDEMO").unwrap();
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::atomic::AtomicBool::new(true);

        let mut leftovers = Leftovers::with_demos_in(&dod, &jobs);
        let copied = copy_demos_into_game(&jobs, &dod, false, &cancel, &tx, &mut leftovers);
        assert!(copied.is_none());
        assert!(matches!(rx.try_recv(), Ok(EngineEvent::Cancelled)));
        drop(leftovers);

        for demo in &patched {
            assert!(!demo.exists(), "{} was left behind", demo.display());
        }
        assert!(elsewhere.exists());
        assert!(others.exists(), "not one of this batch's");
    }

    /// One already in `dod/` is listed once, one copied there is added.
    #[test]
    fn each_demo_in_the_game_folder_is_listed_once() {
        let root = Scratch::new("workspace_copy_listed_once");
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        let jobs = [dod.join("dodstudio_chain_01.dem"), root.join("match.dem")].map(|demo| {
            std::fs::write(&demo, b"HLDEMO").unwrap();
            CaptureJob {
                patched_demo_path: demo,
            }
        });
        let (tx, _rx) = std::sync::mpsc::channel();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut leftovers = Leftovers::with_demos_in(&dod, &jobs);
        copy_demos_into_game(&jobs, &dod, false, &cancel, &tx, &mut leftovers).unwrap();
        assert_eq!(
            leftovers.demo_copies(),
            [dod.join("dodstudio_chain_01.dem"), dod.join("match.dem")]
        );
    }

    /// A regression guard for #198's fix, not the retry behaviour itself --
    /// `remove_file_retrying` (`shared/paths.rs`) already covers that in
    /// isolation. This just confirms the guard still calls it correctly and
    /// leaves everything else in `dod/` untouched.
    #[test]
    fn dropping_the_guard_removes_primer_and_chain_demos_when_enabled() {
        let root = Scratch::new("cleanup_guard_on");
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        std::fs::write(dod.join("dodstudio_primer.dem"), b"x").unwrap();
        std::fs::write(dod.join("dodstudio_chain_01.dem"), b"x").unwrap();
        std::fs::write(dod.join("dodstudio_chain_02.dem"), b"x").unwrap();
        std::fs::write(dod.join("not_a_chain_demo.dem"), b"x").unwrap();

        {
            let _guard = CaptureCleanupGuard::new(
                root.join("exit_trigger"),
                root.join("session_junction"),
                ScratchClear {
                    auto_clear_temp_demos: true,
                    ..Default::default()
                },
            );
        }

        assert!(!dod.join("dodstudio_primer.dem").exists());
        assert!(!dod.join("dodstudio_chain_01.dem").exists());
        assert!(!dod.join("dodstudio_chain_02.dem").exists());
        assert!(
            dod.join("not_a_chain_demo.dem").exists(),
            "must not touch an unrelated file"
        );
    }

    /// `save_local_patched_copy` means the user asked to keep these files --
    /// the guard must not clean them up even with `auto_clear_temp_demos` on.
    #[test]
    fn dropping_the_guard_keeps_demos_when_a_local_copy_was_requested() {
        let root = Scratch::new("cleanup_guard_keep");
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        std::fs::write(dod.join("dodstudio_primer.dem"), b"x").unwrap();
        std::fs::write(dod.join("dodstudio_chain_01.dem"), b"x").unwrap();

        {
            let _guard = CaptureCleanupGuard::new(
                root.join("exit_trigger"),
                root.join("session_junction"),
                ScratchClear {
                    auto_clear_temp_demos: true,
                    save_local_patched_copy: true,
                    ..Default::default()
                },
            );
        }

        assert!(dod.join("dodstudio_primer.dem").exists());
        assert!(dod.join("dodstudio_chain_01.dem").exists());
    }

    /// A hook-run batch's copies of demos from another drive go with the
    /// guard, whatever the auto-clear settings say (#434).
    #[test]
    fn dropping_the_guard_removes_the_batchs_source_copies() {
        let root = Scratch::new("cleanup_guard_copies");
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        let copy = dod.join("dodstudio_src_01_match.dem");
        std::fs::write(&copy, b"x").unwrap();
        std::fs::write(dod.join("match.dem"), b"x").unwrap();

        {
            let mut guard = CaptureCleanupGuard::new(
                root.join("exit_trigger"),
                root.join("session_junction"),
                ScratchClear::default(),
            );
            guard.source_copies = vec![copy.clone()];
        }

        assert!(!copy.exists());
        assert!(dod.join("match.dem").exists());
    }

    /// A launched batch's end removes its quit cfg, both signal folders, the
    /// session link and every capture-folder link, and leaves what they
    /// point at alone.
    #[cfg(windows)]
    #[test]
    fn a_batchs_files_and_links_are_removed_but_not_what_they_point_at() {
        let root = Scratch::new("capture_engine_batch_files");
        let game = root.join("game");
        let target = root.join("takes");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("take.avi"), b"x").unwrap();
        std::fs::create_dir_all(&game).unwrap();
        let mut leftovers = Leftovers::default();
        link_capture_folders(std::slice::from_ref(&target), &game, &mut leftovers).unwrap();
        let pools = leftovers.pool_junctions().to_vec();
        leftovers.launched();
        assert_eq!(pools, [game.join("dod_pool_0")]);
        let session = game.join("dodstudio_session");
        link_session(&session, &target).unwrap();
        let cfg = game.join("dod_quit.cfg");
        std::fs::write(&cfg, "quit\n").unwrap();
        let dummy = root.join("DOD_BATCH_DONE");
        let trigger = game.join("DOD_STUDIO_EXIT_TRIGGER");
        std::fs::create_dir_all(dummy.join("take0000")).unwrap();
        std::fs::create_dir_all(trigger.join("take0000").join("all")).unwrap();
        let demo = game.join("dodstudio_chain_01.dem");
        std::fs::write(&demo, b"x").unwrap();
        let demo_copies = [demo.clone()];

        let files = BatchFiles {
            demo_copies: &demo_copies,
            cfg_path: &cfg,
            dummy_path: &dummy,
            exit_trigger: &trigger,
            session_junction: &session,
            pool_junctions: &pools,
        };
        files.remove();
        for gone in [&cfg, &dummy, &trigger, &session, &pools[0]] {
            assert!(
                std::fs::symlink_metadata(gone).is_err(),
                "{} is left",
                gone.display()
            );
        }
        assert!(demo.exists(), "a finished batch's demo copies stay here");
        assert!(target.join("take.avi").exists());

        files.remove_with_demo_copies();
        assert!(!demo.exists());
    }

    /// #2273: plain `remove_dir` before linking deleted an empty real folder
    /// of a link's name, and the batch's end did too. A real folder there is
    /// left as it is, and the batch stops before the game starts.
    #[cfg(windows)]
    #[test]
    fn a_real_folder_with_a_link_name_is_left_and_stops_the_batch() {
        let root = Scratch::new("workspace_real_link_names");
        let game = root.join("game");
        let target = root.join("takes");
        std::fs::create_dir_all(&target).unwrap();
        let pool = game.join("dod_pool_0");
        std::fs::create_dir_all(&pool).unwrap();
        let mut leftovers = Leftovers::default();
        let err =
            link_capture_folders(std::slice::from_ref(&target), &game, &mut leftovers).unwrap_err();
        assert_eq!(
            err,
            crate::messages::batch_links::batch_link_name_taken(pool.display())
        );
        assert!(leftovers.pool_junctions().is_empty());
        drop(leftovers);
        assert!(pool.is_dir(), "the empty real folder stays");

        let session = game.join("dodstudio_session");
        std::fs::create_dir_all(session.join("dodstudio_chain_01_b1")).unwrap();
        let err = link_session(&session, &target).unwrap_err();
        assert_eq!(
            err,
            crate::messages::batch_links::batch_link_name_taken(session.display())
        );
        assert!(session.join("dodstudio_chain_01_b1").is_dir());
    }

    /// An earlier batch's links of the same names are Studio's: unlinked and
    /// made again, pointing at this batch's folders.
    #[cfg(windows)]
    #[test]
    fn an_earlier_batchs_links_are_made_again() {
        let root = Scratch::new("workspace_earlier_links");
        let game = root.join("game");
        let old = root.join("old");
        let new = root.join("new");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        let pool = game.join("dod_pool_0");
        let session = game.join("dodstudio_session");
        crate::sys::junction::create(&pool, &old).unwrap();
        crate::sys::junction::create(&session, &old).unwrap();
        let mut leftovers = Leftovers::default();
        link_capture_folders(std::slice::from_ref(&new), &game, &mut leftovers).unwrap();
        link_session(&session, &new).unwrap();
        std::fs::write(new.join("take.avi"), b"x").unwrap();
        assert!(pool.join("take.avi").is_file());
        assert!(session.join("take.avi").is_file());
        std::fs::remove_dir(&session).unwrap();
    }

    /// #2273: a launched batch's end left nothing of a real folder with a
    /// signal folder's name. Real folders of the link and signal names stay;
    /// a signal folder the game made goes.
    #[cfg(windows)]
    #[test]
    fn a_batchs_end_leaves_real_folders_of_its_names() {
        let root = Scratch::new("capture_engine_batch_files_real");
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let session = game.join("dodstudio_session");
        let pool = game.join("dod_pool_0");
        std::fs::create_dir(&session).unwrap();
        std::fs::create_dir(&pool).unwrap();
        let trigger = game.join("DOD_STUDIO_EXIT_TRIGGER");
        std::fs::create_dir_all(&trigger).unwrap();
        std::fs::write(trigger.join("notes.txt"), b"mine").unwrap();
        let dummy = root.join("DOD_BATCH_DONE");
        std::fs::create_dir_all(dummy.join("take0000")).unwrap();
        let cfg = game.join("dod_quit.cfg");
        let pools = [pool.clone()];

        BatchFiles {
            demo_copies: &[],
            cfg_path: &cfg,
            dummy_path: &dummy,
            exit_trigger: &trigger,
            session_junction: &session,
            pool_junctions: &pools,
        }
        .remove();
        assert!(session.is_dir());
        assert!(pool.is_dir());
        assert!(trigger.join("notes.txt").is_file());
        assert!(
            std::fs::symlink_metadata(&dummy).is_err(),
            "the game's own signal folder goes"
        );
    }

    /// `root` written with forward slashes, the way a capture folder can be
    /// typed into Destinations (#1846).
    #[cfg(windows)]
    fn forward_slashed(root: &Path, rest: &str) -> PathBuf {
        PathBuf::from(format!("{}/{rest}", root.display()).replace('\\', "/"))
    }

    /// A capture folder typed with forward slashes, with or without a
    /// trailing one and with a space in it, links like any other: `mklink`
    /// read `/captures` as a switch and stopped every batch (#1846).
    #[cfg(windows)]
    #[test]
    fn a_capture_folder_typed_with_forward_slashes_links() {
        let root = Scratch::new("workspace_forward_slashes");
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let plain = forward_slashed(&root, "captures/test");
        let trailing = forward_slashed(&root, "my captures/test/");
        let mut leftovers = Leftovers::default();
        link_capture_folders(&[plain.clone(), trailing.clone()], &game, &mut leftovers).unwrap();
        std::fs::write(plain.join("take.avi"), b"x").unwrap();
        std::fs::write(trailing.join("take.avi"), b"x").unwrap();
        assert!(game.join("dod_pool_0").join("take.avi").is_file());
        assert!(game.join("dod_pool_1").join("take.avi").is_file());

        let session_dir = plain.join("session_1");
        std::fs::create_dir_all(&session_dir).unwrap();
        std::fs::write(session_dir.join("take.avi"), b"x").unwrap();
        let session = game.join("dodstudio_session");
        link_session(&session, &session_dir).unwrap();
        assert!(session.join("take.avi").is_file());
        std::fs::remove_dir(&session).unwrap();
        drop(leftovers);

        // The game folder typed with forward slashes too: the link side of
        // each call.
        let slashed_game = forward_slashed(&root, "slashed_game/");
        std::fs::create_dir_all(&slashed_game).unwrap();
        let mut leftovers = Leftovers::default();
        link_capture_folders(std::slice::from_ref(&plain), &slashed_game, &mut leftovers).unwrap();
        assert!(
            root.join("slashed_game")
                .join("dod_pool_0")
                .join("take.avi")
                .is_file()
        );
        let session = slashed_game.join("dodstudio_session");
        link_session(&session, &session_dir).unwrap();
        assert!(
            root.join("slashed_game")
                .join("dodstudio_session")
                .join("take.avi")
                .is_file()
        );
        std::fs::remove_dir(&session).unwrap();
    }

    /// A capture folder that can't be made partway through stops the
    /// linking, and the links already made go with the batch (#1212).
    #[cfg(windows)]
    #[test]
    fn a_link_that_fails_partway_leaves_the_earlier_links_to_be_removed() {
        let root = Scratch::new("workspace_link_partway");
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let good = root.join("takes");
        let blocker = root.join("a_file");
        std::fs::write(&blocker, b"x").unwrap();
        let mut leftovers = Leftovers::default();
        let err = link_capture_folders(
            &[good.clone(), blocker.join("takes")],
            &game,
            &mut leftovers,
        )
        .unwrap_err();
        assert!(
            err.starts_with("Failed to create capture directory"),
            "{err}"
        );
        assert_eq!(leftovers.pool_junctions(), [game.join("dod_pool_0")]);
        drop(leftovers);
        assert!(std::fs::symlink_metadata(game.join("dod_pool_0")).is_err());
        assert!(good.is_dir(), "the capture folder itself stays");
    }
}
