//! The HD Textures page's backend (#372): what is built, finding (or
//! fetching) the upscaler and a Python, running the build, the user's own
//! styles, the style preview, and the misses the game logged.
//! The work itself is in `native::hd`; this is the Tauri surface.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::download_cancel::CancelledJob;
use native::hd::build::{BuildOutcome, BuildRequest};
use native::hd::my_styles::{self, StyleDef};
use native::hd::{
    self, HdStatus, map_keys_cache, map_list, map_textures, misses, python, setup::SetupOutcome,
    upscaler,
};
use tauri::{AppHandle, Emitter, Manager, State};

/// One download or build at a time: they share `running`, since a build
/// must not start while its Python is still being fetched. Either is stopped
/// by its job id ([`CANCELLED`]). The style preview only reads, so it has its
/// own flag.
#[derive(Default)]
pub struct HdManager {
    running: Arc<AtomicBool>,
    previewing: Arc<AtomicBool>,
    /// The map coverage scan (#426): it only reads, so it has its own flag.
    covering: Arc<AtomicBool>,
}

/// How far the map coverage scan is, for the page's progress bar.
#[derive(Clone, serde::Serialize)]
struct CoverageProgress {
    done: usize,
    total: usize,
}

/// The `hl.exe` path from the Configuration page, or the "set it first"
/// error.
fn game_exe(game_path: &str) -> Result<PathBuf, String> {
    let game_path = game_path.trim();
    if game_path.is_empty() {
        return Err(crate::messages::HD_NEEDS_GAME_PATH.to_string());
    }
    Ok(PathBuf::from(game_path))
}

/// The build scripts: the copy bundled with the app, else (in a dev build)
/// the repo's.
fn scripts_dir(app: &AppHandle) -> Option<PathBuf> {
    let bundled = app
        .path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join("hd-scripts"));
    hd::build::scripts_dir(bundled.as_deref())
}

/// What is built under `<game>\dod_addon\dodstudio_hd` (or `dod\` from before #415), which upscaler folder and
/// Python a build would use, and what each is missing. `game_path` is the
/// `hl.exe` the Configuration page holds, `init_commands` the Initial Commands
/// in effect, an open project's own (#1085); without them, the saved ones.
#[tauri::command]
pub async fn hd_status(
    app: AppHandle,
    game_path: String,
    init_commands: Option<Vec<String>>,
) -> Result<HdStatus, String> {
    let exe = game_exe(&game_path)?;
    let root = hd::hd_root(&exe).ok_or_else(|| crate::messages::HD_NEEDS_GAME_PATH.to_string())?;
    let scripts = scripts_dir(&app);
    // Initial Commands run after every config, so they have the last word on
    // gl_max_size (#680).
    let init_commands = init_commands.unwrap_or_else(|| {
        let settings = app.state::<crate::settings_manager::SettingsManager>();
        lock_or_recover(&settings.inner).init_commands.clone()
    });
    // A big HD folder is tens of thousands of files, and finding Python runs
    // a few processes: neither belongs on the async runtime's own threads.
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let hd_tools = hd::setup::hd_tools_dir();
        let (source, realesrgan) = upscaler::resolve_or_app(&hd_tools, scripts.as_deref());
        let mut status = hd::scan(&root, &realesrgan);
        status.tools.source = source;
        status.tools.chosen =
            upscaler::chosen(&hd_tools).map(|dir| dir.to_string_lossy().to_string());
        status.python = Some(python::resolve(&hd_tools));
        status.my_styles = Some(my_styles::read(&root, scripts.as_deref()));
        status.maps = hd::preview::map_choices(&exe, &root, scripts.as_deref());
        status.map_list = Some(map_list::read(&exe, &root, scripts.as_deref()));
        status.outdated = hd::outdated::check(&root, scripts.as_deref());
        status.scripts = scripts.map(|dir| dir.to_string_lossy().to_string());
        status.large_address_aware = native::sys::pe::is_large_address_aware(&exe).ok();
        // Read fresh, not scan_cached: the user may have just edited movie.cfg.
        if let Some(game) = exe.parent() {
            let configs =
                native::game_config::cfg_scan::scan(&native::shared::paths::mod_dir(game));
            status.gl_max_size = Some(hd::gl_max_size::effective(&configs, &init_commands));
        }
        status
    }))
    .await
}

/// Which maps each style has map textures for (#426): every map in
/// `<game>\dod\maps` against every style folder under `world`. Each map's
/// keys come from the app's cache while its files are unchanged, so only
/// the first scan, or one after a map or wad changed, reads the maps.
/// Emits `hd_coverage_progress` at most ~30 times a second.
#[tauri::command]
pub async fn hd_world_coverage(
    app: AppHandle,
    state: State<'_, HdManager>,
    game_path: String,
) -> Result<map_textures::WorldCoverage, String> {
    let exe = game_exe(&game_path)?;
    let root = hd::hd_root(&exe).ok_or_else(|| crate::messages::HD_NEEDS_GAME_PATH.to_string())?;
    let game = exe
        .parent()
        .ok_or_else(|| crate::messages::HD_NEEDS_GAME_PATH.to_string())?
        .to_path_buf();
    if state.covering.swap(true, Ordering::SeqCst) {
        return Err(crate::messages::HD_COVERAGE_RUNNING.to_string());
    }
    let covering = Arc::clone(&state.covering);
    let result = crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let maps: Vec<String> = map_list::available_maps(&exe)
            .into_iter()
            .map(|m| m.name)
            .collect();
        let cache_path = map_keys_cache::default_path();
        let mut cache = map_keys_cache::KeysCache::load(&cache_path);
        let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let coverage = map_textures::world_coverage_with(
            &game,
            &root,
            &maps,
            &mut cache,
            &mut |done, total| {
                let now = std::time::Instant::now();
                if done == total
                    || now.duration_since(last_emit) >= std::time::Duration::from_millis(33)
                {
                    last_emit = now;
                    let _ = app.emit("hd_coverage_progress", CoverageProgress { done, total });
                }
            },
        );
        // A cache that can't be written costs the next scan its speed, not
        // this one its result.
        let _ = cache.save(&cache_path);
        coverage
    }))
    .await;
    covering.store(false, Ordering::SeqCst);
    result
}

/// The tool download or build job a Cancel was last pressed on (#1712). A
/// job id from the page rather than a flag that `start` clears, so a Cancel
/// that reaches the backend before the job does still stops it, and one
/// pressed after a job ended never stops the next (`download_cancel`).
static CANCELLED: CancelledJob = CancelledJob::new();

/// Marks a download or build as running, or says one already is.
fn start(state: &HdManager) -> Result<Arc<AtomicBool>, String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err(crate::messages::HD_ALREADY_RUNNING.to_string());
    }
    Ok(Arc::clone(&state.running))
}

/// Downloads the upscaler and style models into the app's own folder when
/// no complete upscaler folder is found elsewhere, plus the app's own Python
/// when the PC has none the build can use, skipping what is already there.
/// Emits `hd_setup_progress` at most ~30 times a second. `job` (the page's
/// `downloadJobId`) is what [`hd_cancel`] stops it by.
#[tauri::command]
pub async fn hd_setup_tools(
    app: AppHandle,
    state: State<'_, HdManager>,
    job: u64,
) -> Result<SetupOutcome, String> {
    let scripts = scripts_dir(&app);
    let running = start(&state)?;
    native::log_markdown(crate::messages::hd::HD_TOOL_DOWNLOAD_STARTED);

    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let hd_tools = hd::setup::hd_tools_dir();
        let need_upscaler = !upscaler::resolve(&hd_tools, scripts.as_deref())
            .is_some_and(|(_, dir)| upscaler::complete(&dir));
        let need_python = python::resolve(&hd_tools).using.is_none();
        // Throttled to ~30fps per CLAUDE.md's telemetry-throttling guardrail:
        // `run` reports every 64 KiB chunk, thousands of times a download.
        let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut last_item = String::new();
        hd::setup::run(
            &hd_tools,
            need_upscaler,
            need_python,
            &|| CANCELLED.is_cancelled(job),
            &mut |progress| {
                let now = std::time::Instant::now();
                // Always pass on a new file or the unpack step, so the line never
                // shows a finished file while the next one is under way.
                let changed = progress.item != last_item || progress.unpacking;
                if changed || now.duration_since(last_emit) >= std::time::Duration::from_millis(33)
                {
                    last_emit = now;
                    last_item.clone_from(&progress.item);
                    let _ = app.emit("hd_setup_progress", progress);
                }
            },
        )
    }))
    .await;

    running.store(false, Ordering::SeqCst);
    native::log_markdown(&setup_end_log(&result));
    result
}

/// The activity log's line when the tool download ends.
fn setup_end_log(result: &Result<SetupOutcome, String>) -> String {
    match result {
        Ok(o) if o.already_there => crate::messages::hd::HD_TOOLS_ALREADY_THERE.to_string(),
        Ok(o) => crate::messages::hd::hd_tool_download_done(o.fetched.len()),
        Err(e) => crate::messages::hd::hd_tool_download_stopped(e),
    }
}

/// The activity log's line when a build starts.
fn build_start_log(request: &BuildRequest) -> String {
    crate::messages::hd::hd_build_started(
        &request.styles.join(", "),
        &request.types.join(", "),
        request.cap,
    )
}

/// The activity log's line when a build ends.
fn build_end_log(result: &Result<BuildOutcome, String>) -> String {
    match result {
        Ok(o) => crate::messages::hd::hd_build_done(
            o.steps,
            o.elapsed_secs,
            Path::new(&o.log_path).display(),
        ),
        Err(e) => crate::messages::hd::hd_build_stopped(e),
    }
}

/// Stops the download or build `job`: a download at its next chunk (what was
/// complete stays), a build by ending its processes (what was built stays).
/// A Cancel that arrives before the job starts still stops it; a job that
/// already ended is not touched.
#[tauri::command]
pub fn hd_cancel(job: u64) {
    CANCELLED.cancel(job);
}

/// Builds the chosen styles and asset types with `build_all.py`, skipping
/// files that already exist. Emits `hd_build_progress` at each step and log
/// line. `job` (the page's `downloadJobId`) is what [`hd_cancel`] stops it
/// by.
#[tauri::command]
pub async fn hd_build(
    app: AppHandle,
    state: State<'_, HdManager>,
    game_path: String,
    request: BuildRequest,
    job: u64,
) -> Result<BuildOutcome, String> {
    let game = game_exe(&game_path)?;
    let scripts = scripts_dir(&app).ok_or_else(|| crate::messages::HD_NO_SCRIPTS.to_string())?;
    let running = start(&state)?;
    native::log_markdown(&build_start_log(&request));

    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let hd_tools = hd::setup::hd_tools_dir();
        let using = python::resolve(&hd_tools)
            .using
            .ok_or_else(|| crate::messages::HD_NO_PYTHON.to_string())?;
        let (_, realesrgan) = upscaler::resolve_or_app(&hd_tools, Some(&scripts));
        hd::build::run(
            &request,
            &using,
            &hd_tools,
            &realesrgan,
            &scripts,
            &game,
            &|| CANCELLED.is_cancelled(job),
            &mut |progress| {
                let _ = app.emit("hd_build_progress", progress);
            },
        )
    }))
    .await;

    running.store(false, Ordering::SeqCst);
    native::log_markdown(&build_end_log(&result));
    result
}

/// Uses `path` (a `python.exe` the user picked) for builds from now on, or
/// goes back to finding one with `None`. A file that doesn't run as Python is
/// refused; one missing a package is kept, and the page says what's missing.
#[tauri::command]
pub async fn hd_set_python(path: Option<String>) -> Result<(), String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let hd_tools = hd::setup::hd_tools_dir();
        match path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            Some(path) => {
                if python::probe(Path::new(path), &[]).is_none() {
                    return Err(crate::messages::hd_not_python(path));
                }
                python::set_chosen(&hd_tools, Some(Path::new(path))).inspect(|_| {
                    native::log_markdown(&crate::messages::hd::hd_python_set(
                        Path::new(path).display(),
                    ));
                })
            }
            None => python::set_chosen(&hd_tools, None)
                .inspect(|_| native::log_markdown(crate::messages::hd::HD_PYTHON_AUTOMATIC)),
        }
    }))
    .await
}

/// Uses `path` (a folder with `realesrgan-ncnn-vulkan.exe` in it) for builds
/// from now on, or goes back to finding one with `None`.
#[tauri::command]
pub async fn hd_set_upscaler(path: Option<String>) -> Result<(), String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let hd_tools = hd::setup::hd_tools_dir();
        let dir = path.as_deref().map(str::trim).filter(|p| !p.is_empty());
        upscaler::set_chosen(&hd_tools, dir.map(Path::new)).inspect(|_| match dir {
            Some(d) => native::log_markdown(&crate::messages::hd::hd_upscaler_set(
                Path::new(d).display(),
            )),
            None => native::log_markdown(crate::messages::hd::HD_UPSCALER_AUTOMATIC),
        })
    }))
    .await
}

/// The newest list `ds_debug_hd_misses` wrote to the hook log (none
/// when no log has one yet), and the command itself.
#[tauri::command]
pub async fn hd_misses() -> Result<misses::MissesView, String> {
    // A day's hook log can be tens of thousands of lines.
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(|| {
        misses::view(&native::activity_log_dir())
    }))
    .await
}

/// Adds `name` to the install's `my_styles.txt` as `def`, or changes it if
/// the file has it already.
#[tauri::command]
pub async fn hd_save_style(
    app: AppHandle,
    game_path: String,
    name: String,
    def: StyleDef,
) -> Result<(), String> {
    let root = hd::hd_root(&game_exe(&game_path)?)
        .ok_or_else(|| crate::messages::HD_NEEDS_GAME_PATH.to_string())?;
    let scripts = scripts_dir(&app);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        my_styles::save(&root, scripts.as_deref(), &name, &def).inspect(|_| {
            native::log_markdown(&crate::messages::hd::hd_style_saved(&name));
        })
    }))
    .await
}

/// Puts `text` in effect as the install's `hd_maps.txt`, or with `None`
/// builds every map again (the list is set aside, not deleted).
#[tauri::command]
pub async fn hd_save_map_list(
    app: AppHandle,
    game_path: String,
    text: Option<String>,
) -> Result<(), String> {
    let root = hd::hd_root(&game_exe(&game_path)?)
        .ok_or_else(|| crate::messages::HD_NEEDS_GAME_PATH.to_string())?;
    let scripts = scripts_dir(&app);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let what = if text.is_some() {
            crate::messages::hd::HD_MAP_LIST_SAVED
        } else {
            crate::messages::hd::HD_MAP_LIST_CLEARED
        };
        match text {
            Some(text) => map_list::save(&root, &text),
            None => map_list::use_every_map(&root, scripts.as_deref()),
        }
        .inspect(|_| native::log_markdown(what))
    }))
    .await
}

/// Takes `name` out of the install's `my_styles.txt`. What it built stays.
#[tauri::command]
pub async fn hd_remove_style(
    app: AppHandle,
    game_path: String,
    name: String,
) -> Result<(), String> {
    let root = hd::hd_root(&game_exe(&game_path)?)
        .ok_or_else(|| crate::messages::HD_NEEDS_GAME_PATH.to_string())?;
    let scripts = scripts_dir(&app);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        my_styles::remove(&root, scripts.as_deref(), &name).inspect(|_| {
            native::log_markdown(&crate::messages::hd::hd_style_removed(&name));
        })
    }))
    .await
}

/// Makes the style comparison sheet with `compare.py`: the chosen maps (or a
/// few picked for you) in the chosen styles (or all of them).
#[tauri::command]
pub async fn hd_preview(
    app: AppHandle,
    state: State<'_, HdManager>,
    game_path: String,
    request: hd::preview::PreviewRequest,
) -> Result<hd::preview::Preview, String> {
    let game = game_exe(&game_path)?;
    let scripts = scripts_dir(&app).ok_or_else(|| crate::messages::HD_NO_SCRIPTS.to_string())?;
    if state.previewing.swap(true, Ordering::SeqCst) {
        return Err(crate::messages::HD_ALREADY_RUNNING.to_string());
    }
    let previewing = Arc::clone(&state.previewing);
    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let hd_tools = hd::setup::hd_tools_dir();
        let using = python::resolve(&hd_tools)
            .using
            .ok_or_else(|| crate::messages::HD_NO_PYTHON.to_string())?;
        // Nothing stops a preview but its own timeout: it takes seconds.
        hd::preview::run(
            &request,
            &using,
            &hd_tools,
            &scripts,
            &game,
            &AtomicBool::new(false),
        )
    }))
    .await;
    previewing.store(false, Ordering::SeqCst);
    result
}

#[cfg(test)]
mod log_tests {
    use super::*;

    #[test]
    fn the_hd_log_lines_say_what_ran_and_how_it_ended() {
        let req = BuildRequest {
            styles: vec!["ultrasharp".into(), "soft".into()],
            types: vec!["world".into()],
            cap: 2048,
        };
        assert_eq!(
            build_start_log(&req),
            "[hd] build started: styles ultrasharp, soft, types world, up to 2048 px"
        );
        let done = Ok(BuildOutcome {
            steps: 3,
            elapsed_secs: 90,
            log_path: "hd/build_all.log".into(),
        });
        assert!(build_end_log(&done).starts_with("[hd] build done: 3 step(s) in 90 s"));
        assert_eq!(
            build_end_log(&Err("cancelled".into())),
            "[hd] build stopped: cancelled"
        );
        let fetched = Ok(SetupOutcome {
            dir: "x".into(),
            fetched: vec!["a".into(), "b".into()],
            already_there: false,
        });
        assert_eq!(
            setup_end_log(&fetched),
            "[hd] tool download done: 2 file(s)"
        );
    }
}

#[cfg(test)]
mod cancel_tests {
    use super::*;

    /// #1712: the page's Cancel can reach the backend before the download or
    /// build it is for has started; starting it must not forget that Cancel.
    /// The only test that writes `CANCELLED`, so no other can overwrite it
    /// mid-test.
    #[test]
    fn a_cancel_that_arrives_before_the_job_starts_still_stops_it() {
        let state = HdManager::default();
        hd_cancel(1_712_001);
        let _running = start(&state).unwrap();
        assert!(CANCELLED.is_cancelled(1_712_001));
    }
}
