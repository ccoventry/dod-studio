//! Take pictures (#1069): the Render tab's thumbnail on each take row, and
//! the contact sheet a click on it opens.
//!
//! The frames themselves are `native::hlcr::take_frames`: picked across the
//! stream, cached beside the take, made once. This layer adds what only the
//! Render tab knows: a take must be one of its rows (so a call can't write a
//! cache folder anywhere else), which FFmpeg to use, the progress events, and
//! the cancel that Delete Take (#644) uses so FFmpeg isn't holding a take's
//! files open while it moves to the Recycle Bin.

use crate::render_live_ffmpeg::{resolve_ffmpeg, resolve_off_worker};
use crate::render_manager::RenderManager;
use crate::settings_manager::SettingsManager;
use crate::take_readers::{ReadKind, TakeReaders};
use lock_recover::lock_or_recover;
use native::hlcr::take_frames::{self, Sheet};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The cancel flag of the background pass running now. Each pass gets a new
/// one, so a cancel only ever stops the pass it was meant for. What a delete
/// stops is `TakeReaders`' (#2013).
#[derive(Default)]
pub struct TakePreviewManager {
    cancel: std::sync::Mutex<Arc<AtomicBool>>,
}

impl TakePreviewManager {
    fn start(&self) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        *lock_or_recover(&self.cancel) = flag.clone();
        flag
    }
}

/// The row's thumbnail: the middle frame.
#[derive(Serialize)]
pub struct TakeThumb {
    pub uri: String,
    /// Whether the frames were already made.
    pub cached: bool,
}

#[derive(Serialize)]
pub struct SheetFrameView {
    pub uri: String,
    pub frame: Option<u64>,
    pub secs: Option<f64>,
}

/// The contact sheet: every cached frame, in clip order.
#[derive(Serialize)]
pub struct TakeSheetView {
    pub kind: String,
    pub duration_secs: Option<f64>,
    pub fps: Option<f64>,
    pub frames: Vec<SheetFrameView>,
}

pub(crate) fn check_listed(render: &RenderManager, take_folder: &str) -> Result<(), String> {
    if render.take_statuses(take_folder).is_empty() {
        return Err(crate::messages::take_not_listed_for_preview(take_folder));
    }
    Ok(())
}

/// The FFmpeg for a take's pictures or checks: `look` is `resolve_ffmpeg`.
pub(crate) async fn ffmpeg_path(
    settings: &SettingsManager,
    look: fn(Option<&String>) -> PathBuf,
) -> PathBuf {
    let picked = lock_or_recover(&settings.inner).ffmpeg_path.clone();
    resolve_off_worker(picked, look).await
}

/// The take's frames for `stream`, made when they aren't cached yet, with
/// `take_preview_progress` events (frames done of total, at most one every
/// ~33 ms plus the last). The caller has listed the pass and checked the take
/// is a row (`TakeReaders::start_listed`).
async fn sheet_for(
    app: AppHandle,
    settings: &SettingsManager,
    cancel: Arc<AtomicBool>,
    take_folder: String,
    stream: String,
    fps: Option<f64>,
) -> Result<(Sheet, bool), String> {
    let ffmpeg = ffmpeg_path(settings, resolve_ffmpeg).await;
    let mut last: Option<Instant> = None;
    let key = take_folder.clone();
    take_frames::make_sheet(
        &ffmpeg,
        Path::new(&take_folder),
        &stream,
        fps,
        cancel,
        move |done, total| {
            let due =
                done >= total || last.is_none_or(|t| t.elapsed() >= Duration::from_millis(33));
            if !due {
                return;
            }
            last = Some(Instant::now());
            let _ = app.emit(
                "take_preview_progress",
                serde_json::json!({ "take_folder": key, "done": done, "total": total }),
            );
        },
    )
    .await
}

/// Makes (or reads back) a take's frames and returns the middle one.
#[tauri::command]
pub async fn take_preview_thumb(
    app: AppHandle,
    render: tauri::State<'_, RenderManager>,
    settings: tauri::State<'_, SettingsManager>,
    previews: tauri::State<'_, TakePreviewManager>,
    take_folder: String,
    stream: String,
    fps: Option<f64>,
) -> Result<TakeThumb, String> {
    let cancel = previews.start();
    let _reading = app.state::<TakeReaders>().start_listed(
        &take_folder,
        ReadKind::Thumbnail,
        cancel.clone(),
        |take| check_listed(&render, take),
    )?;
    let (sheet, cached) = sheet_for(
        app,
        &settings,
        cancel,
        take_folder.clone(),
        stream.clone(),
        fps,
    )
    .await?;
    let middle = sheet
        .middle()
        .ok_or_else(|| crate::messages::take_preview_empty(&take_folder))?;
    let dir = take_frames::cache_dir(Path::new(&take_folder), &stream);
    Ok(TakeThumb {
        uri: take_frames::frame_data_uri(&dir.join(&middle.file))?,
        cached,
    })
}

/// Every frame of a take's contact sheet, made first when it isn't cached.
/// The Render tab opens one only once its thumbnail is made, so it is read
/// back, not made beside the background pass.
#[tauri::command]
pub async fn take_preview_sheet(
    app: AppHandle,
    render: tauri::State<'_, RenderManager>,
    settings: tauri::State<'_, SettingsManager>,
    take_folder: String,
    stream: String,
    fps: Option<f64>,
) -> Result<TakeSheetView, String> {
    // Not the background pass's flag: opening a sheet must not take over
    // what pausing that pass cancels. A delete still stops it (#2013).
    let cancel = Arc::new(AtomicBool::new(false));
    let _reading = app.state::<TakeReaders>().start_listed(
        &take_folder,
        ReadKind::ContactSheet,
        cancel.clone(),
        |take| check_listed(&render, take),
    )?;
    let (sheet, _) = sheet_for(
        app,
        &settings,
        cancel,
        take_folder.clone(),
        stream.clone(),
        fps,
    )
    .await?;
    let dir = take_frames::cache_dir(Path::new(&take_folder), &stream);
    let frames = sheet
        .frames
        .iter()
        .map(|f| {
            Ok(SheetFrameView {
                uri: take_frames::frame_data_uri(&dir.join(&f.file))?,
                frame: f.frame,
                secs: f.secs,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(TakeSheetView {
        kind: sheet.kind,
        duration_secs: sheet.duration_secs,
        fps: sheet.fps,
        frames,
    })
}

/// Stops the pass running now, if any: its call returns the cancelled error.
#[tauri::command]
pub fn cancel_take_previews(previews: tauri::State<'_, TakePreviewManager>) {
    lock_or_recover(&previews.cancel).store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_manager::AppSettings;

    /// A picked FFmpeg on an address that doesn't answer: Settings can still
    /// be read and saved, and the async worker (there is one here) is free, or
    /// the look never sees the other task's word.
    #[tokio::test]
    async fn settings_are_free_during_a_slow_look_for_the_ffmpeg() {
        static SETTINGS_READ: AtomicBool = AtomicBool::new(false);
        let slow = |picked: Option<&String>| {
            let read = (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                SETTINGS_READ.load(Ordering::SeqCst)
            });
            let picked = picked.map(String::as_str).unwrap_or_default();
            PathBuf::from(if read { picked } else { "held" })
        };
        let picked = "Z:/no-such-drive/ffmpeg.exe";
        let settings = SettingsManager {
            inner: Arc::new(std::sync::Mutex::new(AppSettings {
                ffmpeg_path: Some(picked.to_string()),
                ..AppSettings::default()
            })),
        };
        let others = async {
            SETTINGS_READ.store(settings.inner.try_lock().is_ok(), Ordering::SeqCst);
        };
        let (path, ()) = tokio::join!(ffmpeg_path(&settings, slow), others);
        assert_eq!(path, PathBuf::from(picked));
    }

    #[test]
    fn a_new_pass_gets_its_own_cancel_flag() {
        let previews = TakePreviewManager::default();
        let first = previews.start();
        previews
            .cancel
            .lock()
            .unwrap()
            .store(true, Ordering::Relaxed);
        let second = previews.start();
        assert!(first.load(Ordering::Relaxed));
        assert!(!second.load(Ordering::Relaxed));
    }
}
