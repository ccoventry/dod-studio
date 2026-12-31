//! The batch workspace (junctions, exit trigger) and the legacy
//! channel-based patch worker.

use super::*;

pub struct WorkspaceGuard {
    pub session_junction: std::path::PathBuf,
    pub exit_trigger: std::path::PathBuf,
    pub pool_junctions: Vec<std::path::PathBuf>,
    /// The capture links (`_dodstudio_capture_link_N`) `build_batch_queue`
    /// made or kept beside `hl.exe` for this batch, one per drive it routes
    /// blocks to ([`batch_capture_links`]).
    ///
    /// These were once made but never unlinked: the only thing that removed
    /// one was the *next* batch reusing that index, so a link sat in the game
    /// folder indefinitely after a capture. Tracked here so they go the same way
    /// as the pool junctions — when the batch ends, not when another begins.
    pub route_junctions: Vec<std::path::PathBuf>,
    pub scratch: crate::shared::paths::ScratchClear,
}

impl Drop for WorkspaceGuard {
    fn drop(&mut self) {
        // Only Studio's own links and signal folders go: a real folder of
        // one of these names may hold takes (#2273).
        for link in std::iter::once(&self.session_junction)
            .chain(self.pool_junctions.iter())
            .chain(self.route_junctions.iter())
        {
            unlink_batch_link(link);
        }
        clear_signal_folder(&self.exit_trigger);
        if let Some(game_root) = self.exit_trigger.parent() {
            remove_take_links(game_root);
            crate::shared::paths::clear_capture_scratch(game_root, self.scratch);
        }
    }
}

/// Unlinks one of a batch's links beside `hl.exe` (`dodstudio_session`,
/// `dod_pool_N` or a capture link) when the batch ends; what it points at
/// stays. Nothing there is fine (gone already).
/// Anything that is not a junction (a real folder or a file) is left and
/// logged: the game makes a real folder of a link's name when it records
/// through a link that is missing, so takes may be in it, and Studio never
/// removes a user's folder (#2350). One link at a time: the engine's guard
/// ([`WorkspaceGuard`]) and the batch's ([`TakeLinksGuard`]) can end together
/// on their own threads, and a link gone between the check and the removal
/// would read as such a real folder.
pub fn unlink_batch_link(path: &std::path::Path) {
    static UNLINKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = lock_recover::lock_or_recover(&UNLINKING);
    match std::fs::symlink_metadata(path) {
        Ok(_) if crate::sys::junction::is_junction(path) => {
            if let Err(e) = crate::sys::junction::remove(path) {
                crate::log_markdown(&crate::messages::batch_links::cleanup_link_failed(
                    path.display(),
                    e,
                ));
            }
        }
        Ok(_) => crate::log_markdown(&crate::messages::batch_links::cleanup_left_real_folder(
            path.display(),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => crate::log_markdown(&crate::messages::batch_links::cleanup_link_failed(
            path.display(),
            e,
        )),
    }
}

/// What [`remove_signal_folder`] left at a signal folder's name.
#[derive(Debug)]
pub enum SignalFolder {
    /// Nothing is there now: there was nothing, or it was Studio's and went.
    Free,
    /// Something that isn't Studio's has the name (a folder holding more
    /// than the game writes there, a file or a link), so it is left as it is
    /// and logged.
    NotStudios,
    /// It could not be read or deleted (access denied, a file in it still
    /// open), so it is still there; nothing is logged, the caller says what
    /// it means.
    Failed(std::io::Error),
}

/// Clears one of a batch's signal folders (`DOD_STUDIO_EXIT_TRIGGER` beside
/// `hl.exe`, `DOD_BATCH_DONE`), which the game makes through HLAE's
/// `mirv_movie_filename` and Studio watches for. Only a folder that holds
/// nothing but HLAE's own take folders ([`holds_only_hlae_takes`]) is
/// deleted; anything else of that name is left, since it may be someone's
/// own (#2273). A folder that can't be read or deleted is
/// [`SignalFolder::Failed`], never taken for someone's.
pub fn remove_signal_folder(path: &std::path::Path) -> SignalFolder {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SignalFolder::Free,
        Err(e) => return SignalFolder::Failed(e),
    };
    let studios = meta.is_dir()
        && !meta.file_type().is_symlink()
        && match holds_only_hlae_takes(path) {
            Ok(only_takes) => only_takes,
            Err(e) => return SignalFolder::Failed(e),
        };
    if !studios {
        crate::log_markdown(&crate::messages::batch_links::signal_folder_left(
            path.display(),
        ));
        return SignalFolder::NotStudios;
    }
    match std::fs::remove_dir_all(path) {
        Ok(()) => SignalFolder::Free,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SignalFolder::Free,
        Err(e) => SignalFolder::Failed(e),
    }
}

/// [`remove_signal_folder`] at a batch's end, where nothing waits on the
/// name: a failure (to read the folder or to remove it) is logged.
pub fn clear_signal_folder(path: &std::path::Path) {
    if let SignalFolder::Failed(e) = remove_signal_folder(path) {
        crate::log_markdown(&crate::messages::cleanup_failed("clear", path.display(), e));
    }
}

/// Whether `folder` holds only what HLAE writes under the folder
/// `mirv_movie_filename` names: nothing, or its numbered take folders
/// (`take0000`, its own numbering, `docs/hlae_protocols.md`), whatever is in
/// them. A signal folder is made by starting and stopping a recording at
/// once, so that is all it ever holds.
fn holds_only_hlae_takes(folder: &std::path::Path) -> std::io::Result<bool> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || !is_hlae_take_name(&entry.file_name()) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `take` and four or more digits, the name HLAE gives each take folder.
fn is_hlae_take_name(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy()
        .to_ascii_lowercase()
        .strip_prefix("take")
        .is_some_and(|digits| digits.len() >= 4 && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether this batch routes each clip live (#1489): each block is written
/// through a link of its own ([`take_link_name`]) that Studio may point at
/// another capture drive before the clip starts, rather than through its
/// planned drive's capture link ([`drive_route`]).
///
/// Only with Render While Capturing and takes deleted once their clip is
/// finished (`PatcherConfig::render_while_capturing` is both), so renders
/// free room on the drives as the batch runs, when the hook runs the batch (only it can hold for
/// room; a patched batch never moves a clip), and not in OBS mode, which
/// records outside HLAE's movie path. Decided before any clip is routed, so
/// a batch that can't have the links builds exactly as without them, never
/// fails for them: every capture folder must be there or be made, and take
/// a link from beside `hl.exe` (a network share can't; a test link is made
/// and removed for each), and nothing but our own links may have a clip
/// link's name there ([`TAKE_LINK_PREFIX`]; run after
/// [`remove_take_links`], so what is left is not a link). When one of those
/// fails, the batch keeps the per-drive links and the log says why. A
/// capture folder no clip is planned on is made too and left in place: it
/// is a folder the user named in Settings, and any clip may be sent there.
pub(super) fn live_routes(config: &PatcherConfig, game_root: &std::path::Path) -> bool {
    if !config.render_while_capturing
        || !config.hook_runs_batch
        || config.capture_mode == crate::patch::CaptureMode::Obs
        || config.capture_directories.is_empty()
    {
        return false;
    }
    if let Some(entry) = take_link_names_in(game_root).into_iter().next() {
        crate::log_markdown(&crate::messages::live_routes_off_in_the_way(
            entry.display(),
        ));
        return false;
    }
    let probe = game_root.join(format!("{TAKE_LINK_PREFIX}probe"));
    for dir in &config.capture_directories {
        if let Err(e) = std::fs::create_dir_all(dir) {
            crate::log_markdown(&crate::messages::live_routes_off_no_folder(
                dir.display(),
                e,
            ));
            return false;
        }
        let made = crate::sys::junction::create(&probe, dir)
            .and_then(|()| crate::sys::junction::remove(&probe));
        if let Err(e) = made {
            let _ = crate::sys::junction::remove(&probe);
            crate::log_markdown(&crate::messages::live_routes_off(dir.display(), e));
            return false;
        }
    }
    true
}

/// Every entry beside `hl.exe` in `game_root` with a clip link's name
/// ([`TAKE_LINK_PREFIX`]), link or not.
fn take_link_names_in(game_root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(game_root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(TAKE_LINK_PREFIX)
        })
        .map(|e| e.path())
        .collect()
}

/// Makes each block's own link beside `hl.exe` (`route_link`), pointing at
/// its planned drive's session folder (its take folder's parent, made if
/// missing): where its take goes unless Studio picks another drive before
/// it starts (#1489). [`live_routes`] checked the folders and names first,
/// so this fails only on a race (the game's folder changed meanwhile); the
/// error then names the folder or link.
pub(super) fn make_take_links(jobs: &[PatchJob]) -> std::io::Result<()> {
    for block in jobs.iter().flat_map(|j| j.blocks.iter()) {
        let (Some(link), Some(session)) = (&block.route_link, block.take_folder.parent()) else {
            continue;
        };
        std::fs::create_dir_all(session).map_err(|e| {
            std::io::Error::new(
                e.kind(),
                crate::messages::take_link_folder_failed(session.display(), &e),
            )
        })?;
        crate::sys::junction::create(link, session).map_err(|e| {
            std::io::Error::new(
                e.kind(),
                crate::messages::take_link_failed(link.display(), session.display(), &e),
            )
        })?;
    }
    Ok(())
}

/// Unlinks every per-block link ([`TAKE_LINK_PREFIX`]) beside `hl.exe` in
/// `game_root`: a batch's own when it ends, and any a batch that never ended
/// left behind when the next one starts. Only links go: a real folder of
/// that name is left alone.
pub fn remove_take_links(game_root: &std::path::Path) {
    for path in take_link_names_in(game_root) {
        if crate::sys::junction::is_junction(&path)
            && let Err(e) = crate::sys::junction::remove(&path)
        {
            crate::log_markdown(&crate::messages::take_link_remove_failed(path.display(), e));
        }
    }
}

/// Removes a batch's links beside `hl.exe` when dropped: its clip links
/// ([`remove_take_links`]) and its capture links ([`batch_capture_links`]),
/// from the moment the batch is built, so a batch that ends before its game
/// starts (a copy fails, a link's name is taken, the user cancels) leaves
/// none (#2273). The workspace's own guard removes them too once the game has
/// run; the capture links are looked up at the drop, by the session they
/// point at, so the second removal finds nothing, and never another batch's.
pub struct TakeLinksGuard(PatcherConfig);

impl TakeLinksGuard {
    /// Guards the links of a batch built from `config`.
    pub fn new(config: &PatcherConfig) -> Self {
        Self(config.clone())
    }
}

impl Drop for TakeLinksGuard {
    fn drop(&mut self) {
        let game_root = super::game_root(&self.0);
        remove_take_links(&game_root);
        for link in batch_capture_links(&self.0, &game_root) {
            unlink_batch_link(&link);
        }
    }
}

// ── Channel-based worker spawner ──────────────────────────────────────────────
// Kept for the cancellation test in `patch/engine_tests.rs`, its only caller:
// a batch that patches its demos does it in `studio/src-tauri`'s
// `capture_manager.rs`.

pub fn spawn_patch_batch(
    jobs: Vec<PatchJob>,
    config: PatcherConfig,
    cancel_token: Arc<AtomicBool>,
) -> CaptureWorker {
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel_token_clone = cancel_token.clone();

    let handle = std::thread::spawn(move || {
        let total_jobs = jobs.len();
        if tx.send(PatchEvent::Starting(total_jobs)).is_err() {
            return;
        }

        let mut cancelled = false;
        for (idx, job) in jobs.iter().enumerate() {
            let start_pct = (idx as f32 / total_jobs as f32) * 100.0;
            if tx
                .send(PatchEvent::Progress(job.source_demo.clone(), start_pct))
                .is_err()
            {
                return;
            }

            let patcher = StreamPatcher::new(&job.source_demo, &job.output_demo);
            match patcher.patch(job, &config, &cancel_token_clone) {
                Ok(()) => {
                    let end_pct = ((idx + 1) as f32 / total_jobs as f32) * 100.0;
                    if tx
                        .send(PatchEvent::Progress(job.source_demo.clone(), end_pct))
                        .is_err()
                    {
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                    std::fs::remove_file(&job.output_demo).ok();
                    let _ = tx.send(PatchEvent::Cancelled);
                    cancelled = true;
                    break;
                }
                Err(e) => {
                    if tx
                        .send(PatchEvent::Error(format!(
                            "Failed to patch {}: {}",
                            job.source_demo, e
                        )))
                        .is_err()
                    {
                        return;
                    }
                }
            }
        }

        if !cancelled {
            let _ = tx.send(PatchEvent::Completed);
        }
    });

    CaptureWorker {
        receiver: rx,
        is_running: true,
        cancel_token,
        handle: Some(handle),
    }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
