//! The batch workspace (junctions, exit trigger) and the legacy
//! channel-based patch worker.

use super::*;
use crate::sys::folder_link::link_junction;

pub struct WorkspaceGuard {
    pub session_junction: std::path::PathBuf,
    pub exit_trigger: std::path::PathBuf,
    pub pool_junctions: Vec<std::path::PathBuf>,
    /// The `_route_N` junctions `build_batch_queue` creates beside `hl.exe`, one
    /// per drive a batch routes blocks to.
    ///
    /// These were created but never unlinked: the only thing that removed one
    /// was the *next* batch reusing that index, so a `_route_0` sat in the game
    /// folder indefinitely after a capture. Tracked here so they go the same way
    /// as the pool junctions — when the batch ends, not when another begins.
    pub route_junctions: Vec<std::path::PathBuf>,
    pub scratch: crate::shared::paths::ScratchClear,
}

impl Drop for WorkspaceGuard {
    fn drop(&mut self) {
        // Junction link: remove_dir unlinks without touching the junction target.
        if let Err(e) = std::fs::remove_dir(&self.session_junction)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            crate::log_markdown(&crate::messages::cleanup_session_junction_failed(
                self.session_junction.display(),
                e,
            ));
        }
        for junction in self
            .pool_junctions
            .iter()
            .chain(self.route_junctions.iter())
        {
            unlink_batch_link(junction);
        }
        // Signal dirs (DOD_STUDIO_EXIT_TRIGGER) are directories, not files.
        // Use remove_dir_all; silently ignore NotFound, log anything else.
        if let Err(e) = std::fs::remove_dir_all(&self.exit_trigger)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            crate::log_markdown(&crate::messages::cleanup_exit_trigger_failed(
                self.exit_trigger.display(),
                e,
            ));
        }
        if let Some(game_root) = self.exit_trigger.parent() {
            remove_take_links(game_root);
            crate::shared::paths::clear_capture_scratch(game_root, self.scratch);
        }
    }
}

/// Unlinks one of a batch's `dod_pool_N` or `_route_N` links when the batch
/// ends; what it points at stays. Nothing there is expected (an index the
/// batch did not route to). Anything that is not a junction (a real folder or
/// a file) is left and logged: the game makes a real folder of that name when
/// it records through a link that is missing, so takes may be in it, and
/// Studio never removes a user's folder (#2350).
fn unlink_batch_link(path: &std::path::Path) {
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

/// Makes the `_route_<N>` junction beside `hl.exe` for every drive in
/// `drives` that is a configured capture directory, pointing at its session
/// folder (`<capture_dir>/<session_id>`, made if missing), so a block's
/// `mirv_movie_filename _route_<N>/...` lands on that drive. A junction left
/// from an earlier batch is replaced.
///
/// Errors, before any link is made, when a `_route_<N>` name is taken by a
/// real folder (empty or not), a file or another kind of link
/// ([`clear_route_link`]), when a capture directory's path can't be made
/// absolute, and when a session folder can't be made (a link to a folder
/// that isn't there would lose that drive's takes unseen). A junction that
/// fails to link is only logged (#1915), since its drive's takes won't
/// arrive.
pub(super) fn make_route_junctions(
    config: &PatcherConfig,
    drives: &std::collections::HashSet<usize>,
) -> std::io::Result<()> {
    let game_path_buf = std::path::PathBuf::from(&config.game_path);
    let hl_exe_parent = game_path_buf.parent().unwrap_or(std::path::Path::new(""));
    let routes: Vec<(std::path::PathBuf, &std::path::PathBuf)> = drives
        .iter()
        .filter_map(|&drive_idx| {
            let out_dir = config.capture_directories.get(drive_idx)?;
            Some((hl_exe_parent.join(format!("_route_{drive_idx}")), out_dir))
        })
        .collect();
    // Every name is cleared first, so a folder in the way stops the batch
    // with no link of this batch made yet.
    for (junction_path, _) in &routes {
        clear_route_link(junction_path)?;
    }
    // Every session folder is made next, so one that can't be stops the
    // batch with no link of this batch made either.
    let mut links = Vec::with_capacity(routes.len());
    for (junction_path, out_dir) in routes {
        let absolute_drive = std::path::absolute(out_dir)?;
        let session_dir = if !config.session_id.is_empty() {
            absolute_drive.join(&config.session_id)
        } else {
            absolute_drive
        };
        std::fs::create_dir_all(&session_dir).map_err(|e| {
            std::io::Error::new(
                e.kind(),
                crate::messages::batch_links::session_folder_not_made(session_dir.display(), &e),
            )
        })?;
        links.push((junction_path, session_dir));
    }
    for (junction_path, session_dir) in links {
        if let Err(e) = link_junction(&junction_path, &session_dir) {
            crate::log_markdown(&e.line(&junction_path, &session_dir));
        }
    }
    Ok(())
}

/// Clears the name `path` for a `_route_<N>` link: a junction left from an
/// earlier batch is unlinked (what it points at stays, and a junction whose
/// target is gone is still one), and nothing there is fine. A real folder,
/// empty or not, a file or another kind of link (a directory symlink, which
/// Studio never makes) is refused with an error naming it and is never
/// removed: the game makes such a folder when it records through a missing
/// link, so it may hold takes, and with it in the way every take of the
/// batch would land there and be reported failed (#2350).
fn clear_route_link(path: &std::path::Path) -> std::io::Result<()> {
    let not_cleared = |e: std::io::Error| {
        std::io::Error::new(
            e.kind(),
            crate::messages::batch_links::route_link_not_cleared(path.display(), &e),
        )
    };
    match std::fs::symlink_metadata(path) {
        Ok(_) if crate::sys::junction::is_junction(path) => {
            crate::sys::junction::remove(path).map_err(not_cleared)
        }
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            crate::messages::batch_links::route_folder_in_the_way(path.display()),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(not_cleared(e)),
    }
}

/// Whether this batch routes each clip live (#1489): each block is written
/// through a link of its own ([`take_link_name`]) that Studio may point at
/// another capture drive before the clip starts, rather than through its
/// planned drive's `_route_<N>`.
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

/// Removes a batch's clip links ([`remove_take_links`]) when dropped: from
/// the moment the batch is built, so a batch that ends before its game
/// starts (a copy fails, the user cancels) leaves none beside `hl.exe`. The
/// workspace's own guard removes them too once the game has run; the second
/// removal finds nothing.
pub struct TakeLinksGuard(std::path::PathBuf);

impl TakeLinksGuard {
    /// Guards the links of a batch built from `config`.
    pub fn new(config: &PatcherConfig) -> Self {
        Self(super::game_root(config))
    }
}

impl Drop for TakeLinksGuard {
    fn drop(&mut self) {
        remove_take_links(&self.0);
    }
}

// ── Channel-based worker spawner ──────────────────────────────────────────────
// Retained for the cancellation test and any callers that still reference it.
// The primary patch path now uses the inline patch_worker in capture/select.rs.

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
