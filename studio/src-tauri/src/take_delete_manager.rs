//! Delete Take (#644): the Render tab's button that sends a finished take's
//! folder to the Recycle Bin.
//!
//! Two calls, so the confirm can name the size: `measure_take_folders` checks
//! and measures, `delete_take_folders` checks again and moves. The safety check
//! itself (a real take folder inside a Destinations folder) is
//! `native::hlcr::take_delete`; this layer adds what only the Render tab knows,
//! whether a take is rendering. A queued take may go: deleting it pulls its
//! job from the queue (the confirm says so). Only a rendering one is refused,
//! since FFmpeg holds its files open and the move would fail.

use crate::render_manager::RenderManager;
use crate::settings_manager::SettingsManager;
use crate::take_leaving::Leaving;
use crate::take_readers::{STOP_WAIT, TakeReaders};
use lock_recover::lock_or_recover;
use native::hlcr::render_locate::own_video_in_place;
use native::hlcr::take_cleanup::has_finished_video;
use native::hlcr::take_contents::other_file_in;
use native::hlcr::take_delete::{
    TakeDeletion, Tidied, lost_nothing, plan_take_deletion, recycle_take, remove_emptied_session,
};
use native::log_markdown;
use native::sys::cloud_file::CloudCheck;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Why a take can't be deleted right now, from the statuses of its jobs, or
/// `None` when it can. A take with a HUD pair has two jobs, and either one
/// rendering refuses it. Queued is fine: removing the rows pulls the job.
pub(crate) fn refusal(take_folder: &str, statuses: &[&str]) -> Option<String> {
    if statuses.is_empty() {
        Some(crate::messages::take_not_listed(take_folder))
    } else if statuses.contains(&"Rendering") {
        Some(crate::messages::take_is_rendering(take_folder))
    } else {
        None
    }
}

/// One take as the confirm and the result show it.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct TakeSize {
    pub take_folder: String,
    pub take_key: String,
    pub size_bytes: u64,
}

impl TakeSize {
    fn of(take_folder: &str, plan: &TakeDeletion) -> Self {
        Self {
            take_folder: take_folder.to_string(),
            take_key: plan.take_key.clone(),
            size_bytes: plan.size_bytes,
        }
    }
}

/// One take as the confirm asks about it.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct MeasuredTake {
    #[serde(flatten)]
    pub size: TakeSize,
    /// Each of its streams surely has a complete finished video on disk now,
    /// by clean-up's rule: false too for one that stops early, and for an older
    /// version's render that can't be told to be the take's own. A row can't
    /// say: it holds what was there when it was scanned or rendered.
    pub has_finished_video: bool,
    /// Its folder holds a file that isn't part of the capture, which goes with
    /// it: the finished video itself, rendered into the take, or a user's own.
    pub holds_other_file: bool,
}

/// Checks the take at `folder` and measures it. Blocking.
fn measured(
    folder: &str,
    capture_dirs: &[PathBuf],
    cloud: &mut CloudCheck,
) -> Result<MeasuredTake, String> {
    let path = Path::new(folder);
    let plan = plan_take_deletion(path, capture_dirs)?;
    Ok(MeasuredTake {
        size: TakeSize::of(folder, &plan),
        has_finished_video: has_finished_video(path, |render| own_video_in_place(render, cloud)),
        holds_other_file: other_file_in(path).is_some(),
    })
}

#[derive(Serialize)]
pub struct TakeDeleteFailure {
    pub take_folder: String,
    pub error: String,
    /// Its rows are back in the list. Not when part of the take went, or
    /// Clear Queue emptied the list meanwhile.
    pub listed: bool,
}

/// One take Studio deleted, as the `takes_deleted` event names it (#2272).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub(crate) struct DeletedTake {
    pub take_folder: String,
    /// The block folder it belonged to (`take_record::block_folder_of`), which
    /// a batch's take check names a take by. Sent only when no take is left
    /// in it (`block_is_done`): one that keeps another take still has a clip.
    /// Take cleanup sends it only when the folder itself went.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_folder: Option<String>,
    pub take_key: String,
    /// Every render of it had finished when it went, or of another take of
    /// its clip that went with it, for the one that names the block folder
    /// (`mark_rendered_clips`): the clip is out, so the Last Batch panel
    /// shows it "Captured and rendered".
    pub rendered: bool,
}

impl DeletedTake {
    /// `block_done`: the block folder went with it, or stayed with no take in
    /// it.
    pub(crate) fn new(take_folder: &str, take_key: &str, rendered: bool, block_done: bool) -> Self {
        let block_folder = block_done.then(|| {
            native::hlcr::take_record::block_folder_of(Path::new(take_folder)).map_or_else(
                || take_folder.to_string(),
                |b| b.to_string_lossy().into_owned(),
            )
        });
        Self {
            take_folder: take_folder.to_string(),
            block_folder,
            take_key: take_key.to_string(),
            rendered,
        }
    }
}

/// Whether a take that just went was the last of its block folder. The plan
/// alone can't say: two takes of one block picked together are both planned
/// while the other is there, and a file Studio didn't write keeps the folder.
fn block_is_done(plan: &TakeDeletion) -> bool {
    plan.removes_block
        || native::hlcr::take_record::block_folder_of(&plan.take_folder)
            .is_none_or(|block| !native::hlcr::scanner::is_renderable_take(block))
}

/// `takes` with each clip that is done (its entry names a block folder)
/// marked rendered when any take of it that went with it was: a clip whose
/// video is out isn't shown as deleted because another take of it, never
/// rendered, happened to go last.
fn mark_rendered_clips(mut takes: Vec<DeletedTake>) -> Vec<DeletedTake> {
    let rendered: Vec<PathBuf> = takes
        .iter()
        .filter(|take| take.rendered)
        .filter_map(|take| {
            native::hlcr::take_record::block_folder_of(Path::new(&take.take_folder))
                .map(Path::to_path_buf)
        })
        .collect();
    for take in &mut takes {
        if let Some(block) = &take.block_folder {
            take.rendered |= rendered
                .iter()
                .any(|r| native::hlcr::take_record::same_folder(r, Path::new(block)));
        }
    }
    takes
}

/// Sends `takes_deleted` for takes Studio just deleted (Delete Take, take
/// cleanup, Render While Capturing), so the Last Batch panel stops showing
/// them on disk (#2272). Sends nothing for an empty list. Takes deleted
/// outside Studio are not watched for.
pub(crate) fn send_takes_deleted(app: &AppHandle, takes: Vec<DeletedTake>) {
    if takes.is_empty() {
        return;
    }
    let _ = app.emit("takes_deleted", mark_rendered_clips(takes));
}

#[derive(Serialize)]
pub struct DeleteTakesResult {
    pub deleted: Vec<TakeSize>,
    pub failed: Vec<TakeDeleteFailure>,
}

/// The picked folders in order, each once: a take with a HUD pair is two rows
/// with the same folder.
fn unique(take_folders: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    take_folders
        .into_iter()
        .filter(|f| seen.insert(f.clone()))
        .collect()
}

/// The configured Destinations folders: the only places a take is ever
/// deleted from.
pub(crate) fn capture_dirs(settings: &SettingsManager) -> Vec<PathBuf> {
    lock_or_recover(&settings.inner)
        .target_drives
        .iter()
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Whether a capture batch may still write into `session`, so the emptied
/// folder stays (`take_delete::remove_emptied_session`): a batch of this
/// Studio's is running, a game with HLAE in it is running (a batch outlives a
/// Studio restart, #545, and the reopened Studio isn't watching it: the same
/// check the catch-up waits on), or a manifest still "planned" names it.
pub(crate) fn session_in_use(app: &AppHandle, session: &Path) -> bool {
    a_capture_may_be_running(app) || planned_capture_into(session)
}

/// Whether a capture batch may be writing anywhere: this Studio's, or a game
/// with HLAE in it (a batch outlives a Studio restart, #545).
pub(crate) fn a_capture_may_be_running(app: &AppHandle) -> bool {
    use tauri::Manager;
    app.state::<crate::capture_manager::CaptureManager>()
        .is_running()
        || !crate::batch_catch_up::games_that_may_be_capturing().is_empty()
}

/// Whether a manifest still "planned" (its batch never reached an outcome)
/// captures into `session`.
pub(crate) fn planned_capture_into(session: &Path) -> bool {
    captures_into(planned_take_folders().iter().map(PathBuf::as_path), session)
}

/// The take folders of every manifest still "planned".
pub(crate) fn planned_take_folders() -> Vec<PathBuf> {
    crate::manifest_file::read_planned_in(&crate::manifest_file::manifests_dir())
        .into_iter()
        .flat_map(|m| m.blocks)
        .map(|b| b.take_folder)
        .collect()
}

/// Whether any of `take_folders` (the blocks of manifests whose batch never
/// reached an outcome) lies in `session`.
pub(crate) fn captures_into<'a>(
    take_folders: impl IntoIterator<Item = &'a Path>,
    session: &Path,
) -> bool {
    take_folders.into_iter().any(|take| {
        native::hlcr::take_record::block_folder_of(take)
            .and_then(Path::parent)
            .is_some_and(|s| native::hlcr::take_record::same_folder(s, session))
    })
}

/// `take_delete_progress` events: which step, and takes done of total. At most
/// one every ~33 ms, plus the first and the last.
struct Progress {
    app: AppHandle,
    step: &'static str,
    total: usize,
    last: Option<Instant>,
}

impl Progress {
    fn new(app: AppHandle, step: &'static str, total: usize) -> Self {
        Self {
            app,
            step,
            total,
            last: None,
        }
    }

    fn report(&mut self, done: usize) {
        let due = done == 0
            || done >= self.total
            || self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(33));
        if !due {
            return;
        }
        self.last = Some(Instant::now());
        let _ = self.app.emit(
            "take_delete_progress",
            serde_json::json!({ "step": self.step, "done": done, "total": self.total }),
        );
    }
}

fn check_listed_and_idle(render: &RenderManager, folders: &[String]) -> Result<(), String> {
    for folder in folders {
        let statuses = render.take_statuses(folder);
        let statuses: Vec<&str> = statuses.iter().map(String::as_str).collect();
        if let Some(refusal) = refusal(folder, &statuses) {
            return Err(refusal);
        }
    }
    Ok(())
}

/// Checks each take and measures what deleting it frees, whether its finished
/// video is there and whether another file goes with it, for the confirm.
#[tauri::command]
pub async fn measure_take_folders(
    app: AppHandle,
    render: tauri::State<'_, RenderManager>,
    settings: tauri::State<'_, SettingsManager>,
    take_folders: Vec<String>,
) -> Result<Vec<MeasuredTake>, String> {
    let folders = unique(take_folders);
    if folders.is_empty() {
        return Err(crate::messages::NO_TAKES_TO_DELETE.to_string());
    }
    check_listed_and_idle(&render, &folders)?;
    let dirs = capture_dirs(&settings);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let mut progress = Progress::new(app, "measuring", folders.len());
        let mut sizes = Vec::with_capacity(folders.len());
        let mut cloud = CloudCheck::new();
        for (i, folder) in folders.iter().enumerate() {
            progress.report(i);
            sizes.push(measured(folder, &dirs, &mut cloud)?);
        }
        progress.report(folders.len());
        Ok(sizes)
    }))
    .await
}

/// Checks every take again (the disk may have changed since the confirm),
/// takes their rows out of the list, then sends each folder to the Recycle
/// Bin. One take failing doesn't stop the others; the result lists both, and
/// the rows of one that is still whole go back into the list (#2273).
#[tauri::command]
pub async fn delete_take_folders(
    app: AppHandle,
    render: tauri::State<'_, RenderManager>,
    settings: tauri::State<'_, SettingsManager>,
    take_folders: Vec<String>,
) -> Result<DeleteTakesResult, String> {
    let folders = unique(take_folders);
    if folders.is_empty() {
        return Err(crate::messages::NO_TAKES_TO_DELETE.to_string());
    }
    check_listed_and_idle(&render, &folders)?;
    let dirs = capture_dirs(&settings);
    let plans: Vec<(String, TakeDeletion)> =
        crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking({
            let folders = folders.clone();
            move || {
                folders
                    .into_iter()
                    .map(|f| plan_take_deletion(Path::new(&f), &dirs).map(|p| (f, p)))
                    .collect::<Result<Vec<_>, String>>()
            }
        }))
        .await?;

    // Read before the rows go: whether each take's clip had rendered, for
    // the Last Batch panel (#2272).
    let rendered: Vec<bool> = plans
        .iter()
        .map(|(folder, _)| {
            crate::take_cleanup_manager::all_jobs_finished(&render.take_statuses(folder))
        })
        .collect();

    // Marked leaving before the rows go, so a scan in between doesn't list a
    // take again that is about to go (#2022); each comes off once its own
    // move returns.
    let (leaving, taken) =
        crate::take_leaving::leave_then(plans.iter().map(|(folder, _)| Path::new(folder)), || {
            render.remove_take_rows(&app, &folders)
        })?;

    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let mut progress = Progress::new(app.clone(), "recycling", plans.len());
        let mut result = DeleteTakesResult {
            deleted: Vec::new(),
            failed: Vec::new(),
        };
        let mut tidied = Tidied::default();
        let mut gone = Vec::new();
        let mut still_leaving = Vec::new();
        let mut whole = Vec::new();
        let readers = app.state::<TakeReaders>();
        for (i, (((folder, plan), leaving), rendered)) in
            plans.iter().zip(leaving).zip(rendered).enumerate()
        {
            progress.report(i);
            // The frontend pauses its passes first, but a cancel only asks:
            // this waits for FFmpeg to let go (#2013).
            readers.stop_in(&plan.take_folder, STOP_WAIT).log(
                |passes| {
                    crate::messages::take_delete::stopped_readers(
                        plan.take_folder.display(),
                        passes,
                    )
                },
                |passes| {
                    crate::messages::take_delete::readers_still_reading(
                        plan.take_folder.display(),
                        passes,
                        STOP_WAIT.as_secs(),
                    )
                },
            );
            match recycle_take(plan) {
                Ok(()) => {
                    log_markdown(&crate::messages::take_delete::moved_to_recycle_bin(
                        plan.take_folder.display(),
                        plan.size_bytes,
                    ));
                    result.deleted.push(TakeSize::of(folder, plan));
                    gone.push(DeletedTake::new(
                        folder,
                        &plan.take_key,
                        rendered,
                        block_is_done(plan),
                    ));
                    tidied.add(plan);
                    if remove_emptied_session(plan, |s| session_in_use(&app, s)) {
                        tidied.sessions_removed += 1;
                    }
                }
                Err(error) => {
                    log_markdown(&crate::messages::take_delete::delete_failed(&error));
                    result.failed.push(TakeDeleteFailure {
                        take_folder: folder.clone(),
                        error,
                        listed: false,
                    });
                    still_leaving.push(leaving);
                    if lost_nothing(plan) {
                        whole.push(folder.clone());
                    }
                }
            }
        }
        let back = app
            .state::<RenderManager>()
            .put_back_take_rows(&app, taken, &whole);
        note_listed(&mut result.failed, still_leaving, &back);
        progress.report(plans.len());
        send_takes_deleted(&app, gone);
        if tidied.folders_removed > 0 {
            log_markdown(&crate::messages::take_delete::folders_tidied(
                tidied.folders_removed,
                tidied.sessions_removed,
                tidied.records_kept,
            ));
        }
        result
    }))
    .await
}

/// Says which of the takes in `failed` are listed again: those in `back`. Called
/// once their rows are back: only then are they off the leaving list
/// (`leaving`, in the same order), so a scan in between adds no second row.
fn note_listed(failed: &mut [TakeDeleteFailure], leaving: Vec<Leaving>, back: &[String]) {
    for (failure, leaving) in failed.iter_mut().zip(leaving) {
        failure.listed = back.contains(&failure.take_folder);
        if failure.listed {
            leaving.stays();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take_leaving::{leaving, scan_window};
    use crate::test_support::Scratch;

    /// A scan that was open all along: the take whose row is back counts as
    /// one that never left, the other as one that did.
    #[test]
    fn only_a_take_whose_row_is_back_counts_as_staying() {
        let folders = ["dod_test_note_listed/a", "dod_test_note_listed/b"];
        let scan = scan_window();
        let marks = folders.map(|f| leaving(Path::new(f))).into();
        let mut failed = folders.map(|f| TakeDeleteFailure {
            take_folder: f.to_string(),
            error: "locked".to_string(),
            listed: false,
        });
        note_listed(&mut failed, marks, &[folders[0].to_string()]);
        assert_eq!(failed.map(|f| f.listed), [true, false]);
        assert_eq!(folders.map(|f| scan.leaves_out(f)), [false, true]);
    }

    #[test]
    fn a_take_is_refused_while_either_of_its_jobs_is_rendering() {
        let take = "D:/captures/session/chain_01_b0/take0000";
        assert!(refusal(take, &["Finished"]).is_none());
        assert!(refusal(take, &["Error", "Cancelled"]).is_none());
        // Deleting a queued take pulls its job from the queue instead.
        assert!(refusal(take, &["Queued"]).is_none());
        assert!(refusal(take, &["Finished", "Queued"]).is_none());
        // The HUD half still rendering refuses the whole take.
        assert!(
            refusal(take, &["Finished", "Rendering"])
                .unwrap()
                .contains("is rendering")
        );
    }

    #[test]
    fn a_take_not_in_the_list_is_refused() {
        assert!(
            refusal("D:/elsewhere", &[])
                .unwrap()
                .contains("isn't in the Render tab's list")
        );
    }

    #[test]
    fn a_planned_batch_s_session_is_in_use_and_another_is_not() {
        let blocks = [
            Path::new("D:/cap/session_1/dodstudio_chain_01_b0"),
            Path::new("D:/cap/session_1/dodstudio_chain_01_b1/take0000"),
        ];
        assert!(captures_into(blocks, Path::new("d:/CAP/session_1/")));
        assert!(!captures_into(blocks, Path::new("D:/cap/session_2")));
        assert!(!captures_into([], Path::new("D:/cap/session_1")));
    }

    /// The row still says its video is there; the question before the delete
    /// goes by the disk.
    #[test]
    fn a_take_whose_video_was_deleted_measures_as_having_none() {
        use native::hlcr::take_meta::{RenderAttempt, RenderOutcome};
        let capture = Scratch::new("take_delete_measured");
        let take = capture.join("session_1").join("b0").join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("all").join("00000.bmp"), b"bmp").unwrap();
        std::fs::write(take.join("sound.wav"), b"wavdata").unwrap();
        let video = capture.join("clip.mov");
        std::fs::write(&video, b"video").unwrap();
        let folder = take.to_string_lossy().into_owned();
        let dirs = [capture.path().to_path_buf()];
        let measure = || measured(&folder, &dirs, &mut CloudCheck::new()).unwrap();
        assert!(!measure().has_finished_video, "never rendered");

        let render = RenderAttempt {
            started_unix_ms: 1_000,
            stream: "all".to_string(),
            codec: "prores".to_string(),
            custom_codec_args: String::new(),
            fps: 120,
            outcome: RenderOutcome::Finished,
            output_path: video.to_string_lossy().into_owned(),
            output_size_bytes: Some(5),
            stops_short: None,
            may_stop_short: false,
            error: None,
            take: None,
            take_recorded_unix_ms: None,
        };
        native::hlcr::take_meta::record_render_start(&take, &render).unwrap();
        native::hlcr::take_meta::record_render_end(&take, &render).unwrap();
        let sent = serde_json::to_value(measure()).unwrap();
        assert_eq!(sent["has_finished_video"], true);
        assert_eq!(sent["take_folder"], folder.as_str());
        assert!(sent["size_bytes"].as_u64() > Some(9));

        std::fs::remove_file(&video).unwrap();
        assert!(!measure().has_finished_video);
    }

    /// A finished video inside the take goes to the Recycle Bin with it, so the
    /// question names it, as it does a file the user keeps there.
    #[test]
    fn a_take_that_holds_another_file_measures_as_holding_one() {
        let capture = Scratch::new("take_delete_other_file");
        let take = capture.join("session_1").join("b0").join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("all").join("00000.bmp"), b"bmp").unwrap();
        std::fs::write(take.join("sound.wav"), b"wavdata").unwrap();
        let folder = take.to_string_lossy().into_owned();
        let dirs = [capture.path().to_path_buf()];
        let sent = || {
            serde_json::to_value(measured(&folder, &dirs, &mut CloudCheck::new()).unwrap()).unwrap()
        };
        assert_eq!(sent()["holds_other_file"], false);
        std::fs::write(take.join("clip.mov"), b"video").unwrap();
        assert_eq!(sent()["holds_other_file"], true);
    }

    /// #2272: the Last Batch panel reads these names.
    #[test]
    fn a_deleted_take_names_its_folder_key_and_whether_it_rendered() {
        let take = DeletedTake::new("D:/cap/s1/b0/take0000", "b0", false, true);
        assert_eq!(
            serde_json::to_value(&take).unwrap(),
            serde_json::json!({
                "take_folder": "D:/cap/s1/b0/take0000",
                "block_folder": "D:/cap/s1/b0",
                "take_key": "b0",
                "rendered": false,
            })
        );
    }

    /// #2272: a take with no `take0000` level is its own block folder.
    #[test]
    fn a_take_without_a_take_number_folder_is_its_own_block() {
        let take = DeletedTake::new("D:/cap/s1/b0", "b0", true, true);
        assert_eq!(take.block_folder.as_deref(), Some("D:/cap/s1/b0"));
    }

    /// Two takes of one block deleted together: the block is done with the
    /// second, though neither plan takes the folder.
    #[test]
    fn a_block_is_done_once_its_last_take_went() {
        let scratch = Scratch::new("block_done");
        let block = scratch.join("clip_b0");
        let other = block.join("take0001");
        std::fs::create_dir_all(other.join("all")).unwrap();
        std::fs::write(other.join("all").join("00000.bmp"), b"bmp").unwrap();
        std::fs::write(other.join("sound.wav"), b"wav").unwrap();
        std::fs::write(block.join("notes.txt"), b"kept").unwrap();
        let plan = TakeDeletion {
            take_folder: block.join("take0000"),
            take_key: "s1/clip_b0".to_string(),
            recycle: Vec::new(),
            size_bytes: 0,
            preview_bytes: 0,
            removes_block: false,
            record: None,
            session_folder: None,
        };
        assert!(!block_is_done(&plan));
        std::fs::remove_dir_all(&other).unwrap();
        assert!(block_is_done(&plan));
    }

    /// #2272: a block that keeps another take is still on disk, so the take
    /// that went is named by its own folder alone.
    #[test]
    fn a_take_whose_block_stays_sends_no_block_folder() {
        let take = DeletedTake::new("D:/cap/s1/b0/take0000", "b0", false, false);
        assert_eq!(take.block_folder, None);
        assert!(
            serde_json::to_value(&take)
                .unwrap()
                .get("block_folder")
                .is_none()
        );
    }

    /// Two takes of one clip, only one of them rendered: the clip's video is
    /// out whichever take goes last. A clip with no rendered take isn't.
    #[test]
    fn a_clip_is_rendered_when_any_take_that_went_with_it_was() {
        let marked = |takes: Vec<DeletedTake>| -> Vec<bool> {
            mark_rendered_clips(takes)
                .iter()
                .map(|t| t.rendered)
                .collect()
        };
        let take = |folder: &str, rendered, last| DeletedTake::new(folder, "b", rendered, last);
        assert_eq!(
            marked(vec![
                take("D:/cap/s1/b0/take0000", true, false),
                take("D:/cap/s1/b0/take0001", false, true),
                take("D:/cap/s1/b1/take0000", false, false),
                take("D:/cap/s1/b1/take0001", false, true),
            ]),
            [true, true, false, false]
        );
        assert_eq!(
            marked(vec![
                take("D:/cap/s1/b0/take0000", false, false),
                take("D:/cap/s1/b0/take0001", true, true),
            ]),
            [false, true]
        );
    }

    #[test]
    fn a_hud_pair_is_one_take() {
        let picked = vec!["a".to_string(), "b".to_string(), "a".to_string()];
        assert_eq!(unique(picked), vec!["a".to_string(), "b".to_string()]);
    }
}
