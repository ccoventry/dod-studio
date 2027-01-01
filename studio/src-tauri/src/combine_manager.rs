//! Combine Clips (#107): Tauri commands over `native::hlcr::combine`, which
//! joins rendered clips into one video.

use crate::render_live_ffmpeg::{resolve_ffmpeg, resolve_off_worker};
use native::hlcr::combine::{self, CombinePlan, CombineProgress};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

#[derive(Default)]
pub struct CombineManager {
    cancel: Arc<AtomicBool>,
}

fn paths(clips: &[String]) -> Vec<PathBuf> {
    clips.iter().map(PathBuf::from).collect()
}

/// How `clips` would be joined: without re-encoding, or not.
#[tauri::command]
pub async fn combine_plan(
    clips: Vec<String>,
    ffmpeg_path: Option<String>,
) -> Result<CombinePlan, String> {
    let ffmpeg = resolve_off_worker(ffmpeg_path, resolve_ffmpeg).await;
    combine::plan(&ffmpeg, &paths(&clips)).await
}

/// Joins `clips`, in order, into `output`. Emits `combine_progress`: a
/// `checking` event per clip while they are re-read, then `joining` ones
/// (as FFmpeg reports, twice a second) while it writes (#955), then `checking` ones again
/// when the video may lack a clip.
#[tauri::command]
pub async fn combine_clips(
    app_handle: AppHandle,
    state: tauri::State<'_, CombineManager>,
    clips: Vec<String>,
    output: String,
    ffmpeg_path: Option<String>,
) -> Result<(), String> {
    let cancel = Arc::clone(&state.cancel);
    cancel.store(false, Ordering::SeqCst);
    let ffmpeg = resolve_off_worker(ffmpeg_path, resolve_ffmpeg).await;
    let emit = |p: CombineProgress| {
        let _ = app_handle.emit("combine_progress", p);
    };
    let started = std::time::Instant::now();
    native::log_markdown(&crate::messages::combine::combine_started(clips.len()));
    let result = async {
        let checked = |done, total| emit(CombineProgress::Checking { done, total });
        let plan = combine::plan_with_progress(&ffmpeg, &paths(&clips), &cancel, checked).await?;
        let output = PathBuf::from(&output);
        combine::combine(&ffmpeg, &plan, &output, cancel, emit).await
    }
    .await;
    // Stopped by Studio's own way out: the exit's line says so, as for a
    // render (#1496), so no "failed" line here.
    if result.is_ok() || !native::hlcr::renderer::is_exiting() {
        native::log_markdown(&crate::messages::combine::combine_ended(
            &result,
            &output,
            started.elapsed().as_secs_f64(),
        ));
    }
    result
}

#[tauri::command]
pub fn combine_cancel(state: tauri::State<'_, CombineManager>) {
    state.cancel.store(true, Ordering::SeqCst);
}
