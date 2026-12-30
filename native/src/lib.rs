pub const VERSION: &str = env!("CARGO_PKG_VERSION");

use analysis::Analysis;
use lock_recover::lock_or_recover;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

use analysed_checksums::{AnalysedDemo, BeforeRead};

/// The checksums of the demos it analyses, for comparing backups (#1331).
mod analysed_checksums;
mod cache_root;
pub mod patch;

/// Clearing decals out of a demo before it is recorded (#604).
pub mod decals;

/// What the game's configs and the init commands say about a capture (#604).
pub mod game_config;

/// The game's map files: the BSP reader, the map check and map downloads (#604).
pub mod maps;

/// What a highlight's clip name can say beyond the streak itself (#441).
pub mod clip_facts;

pub mod hlcr;

pub mod shared;
pub mod sys;
pub mod utils;

/// The app's text; public only so the command-line binaries can print from it
/// (#237).
#[doc(hidden)]
pub mod messages;

pub mod capture_engine;

pub mod game_handoff;

/// Maps a session crashed on with a known cause, for the next batch's warning
/// (#207).
pub mod crash_maps;

/// Help > Report a problem: the files, versions and zip a report holds
/// (#934).
pub mod problem_report;

/// Caching many demos ahead of time (#569).
pub mod demo_cache;

/// Backing demos up to a folder, and which ones are (#1331).
pub mod demo_backup;

/// Which demos in a folder recorded more than one map (#624).
pub mod demo_maps_scan;
/// Splitting a demo that recorded more than one map (#624).
pub mod demo_split;
mod demo_split_pieces;
/// Running a split: writing and checking each map, with its progress (#876).
pub mod demo_split_run;
/// Whether a demo's maps were already split next to it.
pub mod demo_split_status;

/// The Demo Auditor's renamer: facts, renames and the undo log (#469).
pub mod demo_rename;

/// Which match and half each demo of a list is (#685).
pub mod match_groups;

/// Launch Preview without patching (#434, step 2).
pub mod preview_in_place;

/// The demo player bar's layout with the loading progress controls, written
/// into `dod_addon` at every launch (#465).
pub mod demo_bar_res;

/// The louder headshot sounds, written into `dod_addon` at every launch
/// from the game's own (#1353).
pub mod headshot_louder;

/// The HD texture files: what is built, and fetching the upscaler (#372).
pub mod hd;

/// Rebuilding a recorded highlight in Blender from an HLAE `.agr` (#403).
pub mod blender;

/// Installing the VEGAS Pro nameplate script into its script menu (#429).
pub mod vegas;

/// Which HLAE and game build a launch used, for the activity log (#1492).
pub mod tool_versions;

/// The daily look for a newer HLAE, for the Setup page (#1492).
pub mod hlae_release;

/// Driving OBS Studio as an alternate capture path (#65).
pub mod obs;

/// A map's overview image and its placement, for the Demo Analyzer (#448).
pub mod map_overview;

/// Map overviews made from the BSP, for the Overviews page (#371).
pub mod overview;

/// Players tab, "Add a crosshair file…": a made crosshair into the addon
/// folder's sprites (#842).
pub mod crosshair_import;
/// Copies on this PC of demos that are on Google Drive, where the game reads
/// them slowly (#1993).
pub mod local_copies;
/// Configuration › Paths: the Anniversary menus at the pre-Anniversary size,
/// through a scheme copy in the addon folder (#985).
pub mod menu_scale;
/// Where a project's demos went when they are not at their saved path (#21).
pub mod moved_demos;
/// Who is in a demo, from a small index beside the analyzer cache (#437).
pub mod player_index;
/// Configuration > Players and the file the hook DLL reads it from (#428).
pub mod player_overrides;
/// Find by Player: every demo a player is in, read fast (#2061).
pub mod player_search;

/// The demos Studio has opened, for telling a demo of a better copy (#1584).
pub mod known_demos;
/// The other demos of a demo's match on this PC, HLTV beside POV (#1584).
pub mod match_demos;
/// The review mode's queue and answers (#623).
pub mod review_queue;
/// Leaving the demos DoD Studio's own tests made out of folder scans (#2135).
pub mod test_demos;
/// Whether two demos are the same all through, not just at both ends (#1584).
pub mod whole_files;

/// Helpers this crate's own tests share. See `Scratch` on why a temporary
/// directory needs a guard rather than a trailing `remove_dir_all` (#253).
#[cfg(test)]
mod test_support;

/// The demo file an analysis came from; defined beside the cache it is
/// saved in, which the hook DLL reads too.
pub use analysis::cache::FileInfo;

pub fn run_analyzer(demo_path: &PathBuf) -> Result<(FileInfo, Analysis), String> {
    run_analyzer_with_progress(demo_path, |_, _| {})
}

pub fn run_analyzer_with_progress<F>(
    demo_path: &PathBuf,
    progress_cb: F,
) -> Result<(FileInfo, Analysis), String>
where
    F: FnMut(usize, usize),
{
    run_analyzer_decoding(demo_path, analysis::Sounds::Skip, progress_cb)
}

/// `run_analyzer_with_progress`, decoding the demo's sounds or not
/// (`analysis::Sounds`: the same analysis either way).
fn run_analyzer_decoding<F>(
    demo_path: &PathBuf,
    sounds: analysis::Sounds,
    progress_cb: F,
) -> Result<(FileInfo, Analysis), String>
where
    F: FnMut(usize, usize),
{
    let bytes = read_demo(demo_path)?;
    analyse(demo_path, &bytes, sounds, progress_cb)
}

fn read_demo(demo_path: &PathBuf) -> Result<Vec<u8>, String> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .open(demo_path)
        .map_err(|e| messages::demo_files::analysis_could_not_open(demo_path.display(), e))?;

    let mut bytes: Vec<u8> = vec![];

    file.read_to_end(&mut bytes)
        .map_err(|e| messages::demo_files::analysis_could_not_read(demo_path.display(), e))?;
    Ok(bytes)
}

/// Runs `work` here with `extra` beside it on a thread of its own, so that
/// `extra` costs no time where the PC has a processor core to spare. `None` for it
/// when the system has no thread to give.
fn beside<T, E: Send>(
    work: impl FnOnce() -> T,
    extra: impl FnOnce() -> Option<E> + Send,
) -> (T, Option<E>) {
    std::thread::scope(|scope| {
        let extra = std::thread::Builder::new().spawn_scoped(scope, extra);
        let done = work();
        let extra = extra.ok().and_then(|extra| {
            let found = extra.join();
            found.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
        (done, extra)
    })
}

/// The analysis of the demo at `demo_path`, whose `bytes` are all of it.
fn analyse<F>(
    demo_path: &std::path::Path,
    bytes: &[u8],
    sounds: analysis::Sounds,
    progress_cb: F,
) -> Result<(FileInfo, Analysis), String>
where
    F: FnMut(usize, usize),
{
    let analysis = Analysis::try_from_bytes_decoding(bytes, sounds, progress_cb)?;
    let file_info = FileInfo::of(demo_path)?;

    Ok((file_info, analysis))
}

pub use cache_root::analyzer_cache_root;

/// The file `demo_path`'s analyzer cache entry lives in, or `None` when the
/// demo can't be found (the key is its canonical path).
pub(crate) fn analyzer_cache_path(demo_path: &std::path::Path) -> Option<PathBuf> {
    analysis::cache::entry_path(&analyzer_cache_root(), demo_path)
}

/// Same as `run_analyzer_with_progress`, but backed by an on-disk JSON cache
/// keyed on the demo's canonicalized path, size, and mtime. A cache hit skips
/// straight to a ~10-15ms file read + deserialize instead of the full ~1.3s
/// parse; `progress_cb` is not invoked on the cache-hit path. Returns whether
/// the result came from cache as the third tuple element.
pub fn run_analyzer_cached<F>(
    demo_path: &PathBuf,
    progress_cb: F,
) -> Result<(FileInfo, Analysis, bool), String>
where
    F: FnMut(usize, usize),
{
    run_analyzer_cached_decoding(demo_path, analysis::Sounds::Skip, progress_cb)
}

/// `run_analyzer_cached`, decoding the demo's sounds or not on a miss.
/// Every caller skips them (#37), the default; the entry is the same either
/// way, since no analyzer reads a sound.
pub fn run_analyzer_cached_decoding<F>(
    demo_path: &PathBuf,
    sounds: analysis::Sounds,
    progress_cb: F,
) -> Result<(FileInfo, Analysis, bool), String>
where
    F: FnMut(usize, usize),
{
    run_analyzer_cached_in(
        &analyzer_cache_root(),
        &patch::entity_counts::EntityCounts::studio(),
        &analysed_checksums::keep,
        demo_path,
        sounds,
        progress_cb,
    )
}

/// [`run_analyzer_cached_decoding`] with its cache at `root`. A miss reads the
/// whole demo, so its entity count is kept in `counts` too, and a review of
/// the demo needn't read it again (#1962). A hit keeps none: an entry's stamp
/// is too loose to vouch for one (`patch::entity_counts`). `keep_checksums` is
/// given those of what a miss read.
fn run_analyzer_cached_in<F>(
    root: &std::path::Path,
    counts: &patch::entity_counts::EntityCounts,
    keep_checksums: &dyn Fn(AnalysedDemo),
    demo_path: &PathBuf,
    sounds: analysis::Sounds,
    progress_cb: F,
) -> Result<(FileInfo, Analysis, bool), String>
where
    F: FnMut(usize, usize),
{
    sweep_old_schemas_once(root);
    if let Some((file_info, analysis)) = analysis::cache::load(root, demo_path)
        && !cached_before_cut_off_was_noted(&analysis, demo_path)
        && !cached_cut_off_while_copying(&analysis, demo_path)
    {
        return Ok((file_info, analysis, true));
    }
    let before_read = BeforeRead::of(demo_path);
    // Taken before the read, so a file finished meanwhile isn't cached with
    // the analysis of its first part (#1971).
    let read_stamp = analysis::cache::read_stamp(demo_path);
    let bytes = read_demo(demo_path)?;
    let checksums = || AnalysedDemo::of(demo_path, &before_read, &bytes);
    let (analysed, checksums) = beside(
        || analyse(demo_path, &bytes, sounds, progress_cb),
        checksums,
    );
    let (file_info, analysis) = analysed?;
    counts.keep_analysed(demo_path, before_read.id.as_ref(), &analysis.demo_info);
    if let Some(demo) = checksums {
        keep_checksums(demo);
    }
    drop(bytes);
    if let Some(before) = read_stamp {
        let read = analysis::cache::DemoRead {
            before,
            file_info: &file_info,
        };
        store_in_analyzer_cache(root, demo_path, &read, &analysis);
    }
    Ok((file_info, analysis, false))
}

/// Whether a cached `analysis` of the demo at `path` has no damage although
/// the file has lost its directory: a file cut off right on a frame edge
/// reads to its end, and was cached as whole before #1983 noted it as
/// damaged. Such an entry is read again, so the queue offers its Repair. Only
/// the header and the directory are read, a few hundred bytes; no schema bump
/// is needed, which would parse every cached demo again for about 1 file in
/// 100. A file that can't be read keeps its entry.
///
/// Nor is one with damage before the first frame: a copy that stopped at full
/// size has zeros for a directory, which read as an empty demo before #2059.
/// Only a file that is nothing but a header reads as empty now, and reading
/// that again takes no time.
fn cached_before_cut_off_was_noted(analysis: &Analysis, path: &std::path::Path) -> bool {
    match &analysis.demo_info.damage {
        None => matches!(hl_demo_auditor::repair::lost_directory_in(path), Ok(true)),
        Some(damage) => damage.frame_index == 0,
    }
}

/// Whether a cached `analysis` of the demo at `path` says the file was cut
/// off although the file now has its directory: the inverse of
/// [`cached_before_cut_off_was_noted`]. Before #1971 a demo finished copying
/// while it was read could be cached with its first part's analysis under the
/// finished file's stamp; its first part had no directory yet. Such an entry
/// is read again. A file that is still cut off keeps its entry, so this
/// costs a few hundred bytes only for entries already marked cut off.
fn cached_cut_off_while_copying(analysis: &Analysis, path: &std::path::Path) -> bool {
    analysis
        .demo_info
        .damage
        .as_ref()
        .is_some_and(|d| d.is_cut_off())
        && matches!(hl_demo_auditor::repair::lost_directory_in(path), Ok(false))
}

/// Starts [`sweep_stale_analyzer_caches`] on a thread, once per run for each
/// cache `root`. Every cached read passes here, hits too, so a run whose
/// demos are all cached still clears the folders an older schema left.
fn sweep_old_schemas_once(root: &std::path::Path) {
    static SWEPT: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let mut swept = lock_or_recover(&SWEPT);
    if swept.iter().any(|r| r == root) {
        return;
    }
    swept.push(root.to_path_buf());
    let sweep_root = root.to_path_buf();
    std::thread::spawn(move || {
        sweep_stale_analyzer_caches(&sweep_root, analysis::cache::SCHEMA_VERSION)
    });
}

/// Deletes the `v<N>` folders under the analyzer cache that an older schema
/// left: `N` below `current`, and nothing written there for a week. A schema
/// bump makes every old entry a miss forever, so the folder is dead weight
/// (359 MB of it on one machine, 2026-09). The week spares an older build
/// still in use beside this one (an installed release next to a dev build),
/// whose cache would otherwise be deleted under it every run. Leaves anything
/// that isn't a `v<N>` folder alone, and a folder whose entries can still be
/// upgraded to the current schema (`analysis::cache::migrations`): its
/// demos would need a full parse again without it. Best-effort.
fn sweep_stale_analyzer_caches(cache_root: &std::path::Path, current: u32) -> usize {
    sweep_stale_analyzer_caches_older_than(
        cache_root,
        current,
        STALE_CACHE_AGE,
        analysis::cache::migrations::upgrades_from,
    )
}

const STALE_CACHE_AGE: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);

fn sweep_stale_analyzer_caches_older_than(
    cache_root: &std::path::Path,
    current: u32,
    min_age: std::time::Duration,
    upgradable: impl Fn(u32) -> bool,
) -> usize {
    let Ok(entries) = fs::read_dir(cache_root) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(version) = name
            .to_str()
            .and_then(|n| n.strip_prefix('v'))
            .and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        let idle_long_enough = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= min_age);
        if version < current
            && !upgradable(version)
            && idle_long_enough
            && entry.file_type().is_ok_and(|t| t.is_dir())
            && fs::remove_dir_all(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Saves an analysis to the cache. `read`: `analysis::cache::store`'s.
fn store_in_analyzer_cache(
    root: &std::path::Path,
    demo_path: &std::path::Path,
    read: &analysis::cache::DemoRead,
    analysis: &Analysis,
) {
    // Best-effort: a cache write failure must never fail the caller.
    let _ = analysis::cache::store(root, demo_path, read, analysis);
}

/// Moves a renamed demo's analyzer cache entry from `old_cache` (the entry's
/// path before the rename, since the key is the demo's canonical path) to
/// the key of `new_demo`, and points its recorded file name and path at the
/// new name. Without it the renamed demo is parsed again on its next open,
/// and the old entry is never read again. Best-effort and silent: a miss
/// only costs that parse.
pub fn move_analyzer_cache_entry(old_cache: &std::path::Path, new_demo: &std::path::Path) {
    let Some(new_cache) = analyzer_cache_path(new_demo) else {
        return;
    };
    if new_cache == old_cache {
        return;
    }
    let Ok(bytes) = fs::read(old_cache) else {
        return;
    };
    let Ok(mut entry) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return;
    };
    if let Some(info) = entry.get_mut("file_info").and_then(|i| i.as_object_mut()) {
        let name = new_demo
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        info.insert("name".into(), name.into());
        info.insert("path".into(), new_demo.to_string_lossy().to_string().into());
    }
    if let Ok(json) = serde_json::to_vec(&entry)
        && fs::write(&new_cache, json).is_ok()
    {
        let _ = fs::remove_file(old_cache);
    }
}

static SESSION_HEADER_WRITTEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Date string (`YYYYMMDD`) `log_markdown` last wrote to, so a session
/// running past midnight can be detected and cross-referenced between the
/// two days' files instead of just silently stopping mid-file.
static LAST_LOG_DATE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// How many days' worth of activity logs to keep on disk — older files are
/// pruned the first time a given app launch logs anything.
const MAX_RETAINED_ACTIVITY_LOG_DAYS: usize = 30;

/// Directory `log_markdown` writes into.
pub fn activity_log_dir() -> std::path::PathBuf {
    redirected_log_dir().unwrap_or_else(|| crate::shared::paths::get_appdata_dir().join("logs"))
}

/// Where the activity log goes when it must not go to the user's own.
///
/// The activity log is this project's primary record of what a capture did —
/// the decal flush work was reconstructed from it repeatedly. Test runs
/// exercise real pipeline code that logs, so without this they append fixture
/// names like `no_such_demo_should_ever_be_read.dem` into
/// `%APPDATA%/dod-studio/logs` under their own session headers, indistinguishable
/// from a genuine capture that failed. It also means `cargo test` silently
/// mutates a user file outside the repo. See issue #64.
///
/// Three ways in. `DOD_STUDIO_LOG_DIR` redirects it for anyone who needs it —
/// a packaging check, someone reproducing a bug without stamping on their
/// real record — a `cfg(test)` build redirects itself, and so does a build with
/// the `test-log-redirect` feature, which `native`'s own and
/// `studio/src-tauri`'s `[dev-dependencies]` switch on. That covers
/// integration tests, doctests, examples, `--release` test runs and other
/// crates' tests that link this one without `cfg(test)` (#1867, #1883). A
/// normal build, `cargo run`, `npm run tauri dev` and `tauri build` never get
/// the feature. The env var is checked first so any of them can be pointed
/// somewhere more specific. Only a crate that links `native` without the
/// dev-dependency is not covered. An exe that a test or `--all-targets` build
/// left in `target/debug` carries the feature until a plain build replaces it;
/// it says so in the first line of its log ([`redirect_notice`]).
fn redirected_log_dir() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("DOD_STUDIO_LOG_DIR") {
        return Some(std::path::PathBuf::from(dir));
    }
    if redirects_by_build() {
        return Some(std::env::temp_dir().join("dod_studio_test_logs"));
    }
    None
}

/// The line a redirected log starts with, when the build (not the env var)
/// did the redirecting, so a redirected exe says where its log went.
fn redirect_notice() -> Option<String> {
    if std::env::var_os("DOD_STUDIO_LOG_DIR").is_some() || !redirects_by_build() {
        return None;
    }
    Some(messages::activity_log_redirected_by_build(
        activity_log_dir().display(),
    ))
}

/// Whether this build keeps what it writes out of the user's own files by
/// itself: the activity log, the analyzer cache (`analyzer_cache_root`) and the
/// entity counts (`EntityCounts::studio`) go to temp folders. A unit-test
/// build does, and so does one with the `test-log-redirect` feature.
pub(crate) const fn redirects_by_build() -> bool {
    cfg!(any(test, feature = "test-log-redirect"))
}

/// Path `log_markdown` is currently writing to — one file per calendar day
/// (shared across every app launch that day), so this is recomputed from
/// the current date on every call rather than cached, and just starts
/// pointing at tomorrow's file on its own if a session runs past midnight.
/// Exposed so the frontend can offer a "View Logs" affordance without
/// duplicating the path logic.
pub fn activity_log_path() -> std::path::PathBuf {
    activity_log_dir().join(format!("activity_{}.md", activity_log_day()))
}

/// Deletes `activity_*.md` files beyond `MAX_RETAINED_ACTIVITY_LOG_DAYS` —
/// filenames are zero-padded `YYYYMMDD` dates, so lexical sort order is
/// chronological order.
fn prune_old_activity_logs(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("activity_") && n.ends_with(".md"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    if files.len() > MAX_RETAINED_ACTIVITY_LOG_DAYS {
        for old in &files[..files.len() - MAX_RETAINED_ACTIVITY_LOG_DAYS] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// The local date (`yyyymmdd`) of the activity log file a line written now
/// goes to. Private: state that must restart with each day's file (#1886)
/// takes the day from [`log_markdown_on_day`], since a day read here and a
/// line logged after it can fall either side of midnight (#2000).
fn activity_log_day() -> String {
    log_day(chrono::Local::now())
}

/// The activity log day file a line written at `at` goes to.
fn log_day(at: chrono::DateTime<chrono::Local>) -> String {
    at.format("%Y%m%d").to_string()
}

/// Held while a line is written, so two threads' lines never interleave and
/// the session header and midnight pointers are written once.
static LOG_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Appends `msg` to today's activity log as one timestamped line.
pub fn log_markdown(msg: &str) {
    log_markdown_on_day(|_| Some(msg));
}

/// [`log_markdown`] for a line that depends on the day file it goes to:
/// `line` gets that file's day (`yyyymmdd`, as in its name) and returns the
/// line, or `None` to write nothing. The day is read once, under the log's
/// lock, so once-per-day state and the file it is about agree across
/// midnight (#2000). `line` must not log.
pub fn log_markdown_on_day<S: std::fmt::Display>(line: impl FnOnce(&str) -> Option<S>) {
    log_line_at(chrono::Local::now, line);
}

/// [`log_markdown_on_day`] with the clock passed in, for tests.
fn log_line_at<S: std::fmt::Display>(
    now: impl FnOnce() -> chrono::DateTime<chrono::Local>,
    line: impl FnOnce(&str) -> Option<S>,
) {
    let _guard = lock_or_recover(&LOG_MUTEX);
    write_log_line(now, line);
}

/// [`log_markdown`] for a panic hook, which can run on a thread that is
/// already inside `log_markdown` holding its lock: waiting there would hang
/// the process instead of letting it end. When the lock is free (the usual
/// case) the line goes through the normal path; when it is held, by this
/// thread or another, the line is appended on its own, with no session
/// header or midnight pointer, since a line that may interleave is better
/// than none.
pub fn log_markdown_from_panic(msg: &str) {
    match LOG_MUTEX.try_lock() {
        Ok(_guard) => write_log_line(chrono::Local::now, |_| Some(msg)),
        // A thread that panicked while writing earlier left it poisoned; the
        // log itself is still fine to append to.
        Err(std::sync::TryLockError::Poisoned(poisoned)) => {
            let _guard = poisoned.into_inner();
            write_log_line(chrono::Local::now, |_| Some(msg));
        }
        Err(std::sync::TryLockError::WouldBlock) => append_bare_line(msg),
    }
}

/// `msg` as one activity-log line, `* [HH:MM:SS] msg`, with its newline.
fn timestamped_line(msg: &str) -> String {
    format!("* [{}] {}\n", chrono::Local::now().format("%H:%M:%S"), msg)
}

/// One timestamped line appended to today's file, nothing else.
fn append_bare_line(msg: &str) {
    use std::io::Write;
    // Best effort throughout: this runs as the process ends, with nowhere
    // left to report a folder or a write that failed.
    let _ = std::fs::create_dir_all(activity_log_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(activity_log_path())
    {
        let _ = f.write_all(timestamped_line(msg).as_bytes());
        let _ = f.sync_all();
    }
}

/// The body of [`log_line_at`]; the caller holds [`LOG_MUTEX`].
fn write_log_line<S: std::fmt::Display>(
    now: impl FnOnce() -> chrono::DateTime<chrono::Local>,
    line: impl FnOnce(&str) -> Option<S>,
) {
    {
        use chrono::Local;
        use std::io::Write;

        let dir = activity_log_dir();
        let _ = std::fs::create_dir_all(&dir);
        let today = log_day(now());
        let Some(msg) = line(&today) else {
            return;
        };
        let log_path_md = dir.join(format!("activity_{}.md", today));
        let is_first_write =
            !SESSION_HEADER_WRITTEN.swap(true, std::sync::atomic::Ordering::SeqCst);

        let mut last_date = lock_or_recover(&LAST_LOG_DATE);
        if is_first_write {
            prune_old_activity_logs(&dir);
        } else if last_date.as_deref().is_some_and(|prev| prev != today) {
            // Same session, but the date rolled over since the last log line —
            // leave a pointer in both files so this doesn't just look like the
            // session stopped mid-file to someone reading yesterday's log.
            #[expect(
                clippy::unwrap_used,
                reason = "the else-if condition just checked that last_date is Some"
            )]
            let prev_path = dir.join(format!("activity_{}.md", last_date.as_deref().unwrap()));
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(&prev_path)
            {
                let _ = writeln!(
                    f,
                    "\n{}\n",
                    messages::activity_log::continues_past_midnight(&today)
                );
                let _ = f.sync_all();
            }
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(&log_path_md)
            {
                #[expect(
                    clippy::unwrap_used,
                    reason = "last_date is Some on this path (the same check as above)"
                )]
                let _ = writeln!(
                    f,
                    "{}\n",
                    messages::activity_log::continued_from(last_date.as_deref().unwrap())
                );
                let _ = f.sync_all();
            }
        }
        *last_date = Some(today);
        drop(last_date);

        if let Ok(mut f) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&log_path_md)
        {
            if is_first_write {
                let time_str = Local::now().format("%Y-%m-%d @ %H:%M %Z").to_string();
                let _ = writeln!(
                    f,
                    "\n\n========== New Session: {} ====================\n",
                    time_str
                );
                if let Some(notice) = redirect_notice() {
                    let _ = writeln!(f, "* {}", notice);
                }
            }
            let _ = f.write_all(timestamped_line(&msg.to_string()).as_bytes());
            let _ = f.sync_all();
        }
    }
}

#[cfg(test)]
mod activity_log_tests {
    use super::*;

    /// `DOD_STUDIO_LOG_DIR` is process-global, not thread-local, but `cargo
    /// test` runs every test in this file on its own thread of the same
    /// process by default. Without this, `the_env_override_outranks_everything`
    /// temporarily overriding the var could interleave with
    /// `writing_a_line_lands_in_the_redirected_directory`'s write-then-read
    /// (both go through `redirected_log_dir()`), so the write landed under
    /// one directory and the read checked another — reproduced reliably in CI
    /// (2/2 runs) once these tests started running in the same binary as
    /// enough others to make the interleaving likely. Any test that reads or
    /// writes through `redirected_log_dir()` must hold this for its full
    /// touch-env-through-assert span, not just the `set_var` call.
    pub(crate) static ENV_VAR_TEST_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The invariant: a test run must not write outside the repo and its
    /// scratch. This is the one that matters — everything else here just
    /// explains how it is held.
    #[test]
    fn a_test_run_never_logs_into_the_users_own_activity_log() {
        let real = crate::shared::paths::get_appdata_dir().join("logs");
        assert_ne!(
            activity_log_dir(),
            real,
            "cargo test is appending fixture sessions to the real capture record"
        );
        assert!(
            !activity_log_path().starts_with(&real),
            "the log file landed inside the user's own log directory"
        );
    }

    #[test]
    fn a_cfg_test_build_redirects_without_the_env_var() {
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        assert!(redirects_by_build());
        let previous = std::env::var_os("DOD_STUDIO_LOG_DIR");
        unsafe { std::env::remove_var("DOD_STUDIO_LOG_DIR") };
        let got = redirected_log_dir();
        if let Some(p) = previous {
            unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", p) };
        }
        let got = got.expect("a test build redirects the activity log");
        assert!(got.ends_with("dod_studio_test_logs"));
    }

    #[test]
    fn a_redirected_build_says_where_its_log_went() {
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        let previous = std::env::var_os("DOD_STUDIO_LOG_DIR");
        unsafe { std::env::remove_var("DOD_STUDIO_LOG_DIR") };
        let notice = redirect_notice();
        unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", "somewhere") };
        let with_env = redirect_notice();
        match previous {
            Some(p) => unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", p) },
            None => unsafe { std::env::remove_var("DOD_STUDIO_LOG_DIR") },
        }
        let notice = notice.expect("a test build says its log was redirected");
        assert!(notice.contains("dod_studio_test_logs"));
        assert_eq!(with_env, None, "the env var is the user's own choice");
    }

    #[test]
    fn the_env_override_outranks_everything() {
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        // The override exists for the case cfg(test) cannot reach: a binary or
        // integration test that links this crate as an ordinary dependency, so
        // it is compiled without cfg(test) and would otherwise write to the
        // user's real log.
        let want = std::env::temp_dir().join("dod_studio_override_probe");
        let previous = std::env::var_os("DOD_STUDIO_LOG_DIR");
        unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", &want) };
        let got = redirected_log_dir();
        match previous {
            Some(p) => unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", p) },
            None => unsafe { std::env::remove_var("DOD_STUDIO_LOG_DIR") },
        }
        assert_eq!(got, Some(want));
    }

    #[test]
    fn writing_a_line_lands_in_the_redirected_directory() {
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        // Not just the path calculation — the whole write path, since
        // `log_markdown` computes the directory itself rather than taking one.
        log_markdown("activity log redirect probe");
        let path = activity_log_path();
        assert!(path.exists(), "nothing was written to {}", path.display());
        let body = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(body.contains("activity log redirect probe"));
    }

    /// #2000: a line decided on its day file (a Custom render's definition
    /// line, once per file) is written once in each day's file across
    /// midnight, since the day it is decided for is the file it goes to.
    #[test]
    fn a_once_per_day_line_at_midnight_is_written_once_in_each_days_file() {
        use chrono::TimeZone;
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        let at = |day, h, m, s| {
            chrono::Local
                .with_ymd_and_hms(2000, 1, day, h, m, s)
                .earliest()
                .expect("a local time on 1-2 January 2000")
        };
        let probe = "midnight probe";
        let mut seen = std::collections::HashSet::new();
        let days = with_scratch_log_dir("midnight_log", |dir| {
            for clock in [at(1, 23, 59, 59), at(2, 0, 0, 0), at(2, 0, 0, 1)] {
                log_line_at(
                    || clock,
                    |day: &str| seen.insert(day.to_string()).then_some(probe),
                );
            }
            ["20000101", "20000102"].map(|day| {
                let path = dir.join(format!("activity_{day}.md"));
                std::fs::read_to_string(&path).unwrap_or_default()
            })
        });
        for (day, body) in ["20000101", "20000102"].iter().zip(days) {
            assert_eq!(body.matches(probe).count(), 1, "{day}: {body}");
        }
    }

    /// A line decided as `None` writes nothing: no day file is made.
    #[test]
    fn a_line_decided_as_none_writes_no_file() {
        use chrono::TimeZone;
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        let clock = chrono::Local
            .with_ymd_and_hms(2000, 1, 3, 12, 0, 0)
            .earliest()
            .expect("a local time on 3 January 2000");
        let written = with_scratch_log_dir("none_log", |dir| {
            log_line_at(|| clock, |_: &str| None::<&str>);
            dir.join(format!("activity_{}.md", log_day(clock))).exists()
        });
        assert!(!written, "a None line made a day file");
    }

    /// Runs `body` with the activity log in its own scratch folder, then puts
    /// `DOD_STUDIO_LOG_DIR`, the last line's day and the session header flag
    /// back, so the year-2000 files stay out of the kept test log folder and
    /// today's test log gets no "continued from" pointer to them. Hold
    /// `ENV_VAR_TEST_MUTEX`.
    fn with_scratch_log_dir<T>(tag: &str, body: impl FnOnce(&std::path::Path) -> T) -> T {
        let scratch = crate::test_support::Scratch::new(tag);
        let previous_dir = std::env::var_os("DOD_STUDIO_LOG_DIR");
        let previous_day = lock_or_recover(&LAST_LOG_DATE).clone();
        let header_written = SESSION_HEADER_WRITTEN.load(std::sync::atomic::Ordering::SeqCst);
        unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", scratch.path()) };
        let out = body(scratch.path());
        match previous_dir {
            Some(p) => unsafe { std::env::set_var("DOD_STUDIO_LOG_DIR", p) },
            None => unsafe { std::env::remove_var("DOD_STUDIO_LOG_DIR") },
        }
        *lock_or_recover(&LAST_LOG_DATE) = previous_day;
        SESSION_HEADER_WRITTEN.store(header_written, std::sync::atomic::Ordering::SeqCst);
        out
    }

    /// A panic hook that runs while its own thread holds the log's lock (a
    /// panic inside `log_markdown`) must still write, not wait forever.
    #[test]
    fn a_panic_line_is_written_while_the_log_lock_is_held() {
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        let held = lock_or_recover(&LOG_MUTEX);
        log_markdown_from_panic("panic probe while the lock is held");
        drop(held);
        let body = std::fs::read_to_string(activity_log_path()).unwrap_or_default();
        assert!(body.contains("panic probe while the lock is held"));
    }

    #[test]
    fn a_panic_line_is_written_when_the_log_lock_is_free() {
        let _guard = lock_or_recover(&ENV_VAR_TEST_MUTEX);
        log_markdown_from_panic("panic probe with the lock free");
        let body = std::fs::read_to_string(activity_log_path()).unwrap_or_default();
        assert!(body.contains("panic probe with the lock free"));
    }

    /// No logger backend is registered, so a `log::` macro in the desktop
    /// app's code writes nowhere (#873). Its lines go through `log_markdown`.
    #[test]
    fn the_app_has_no_log_macros_that_write_nowhere() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let roots = [
            manifest.join("src"),
            manifest.join("../studio/src-tauri/src"),
        ];
        for root in &roots {
            assert!(root.is_dir(), "{} is missing", root.display());
        }
        let mut found = Vec::new();
        let mut stack: Vec<std::path::PathBuf> = roots.to_vec();
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for (n, line) in text.lines().enumerate() {
                    let code = line.trim_start();
                    if code.starts_with("//") {
                        continue;
                    }
                    let macro_call = ["trace", "debug", "info", "warn", "error"]
                        .iter()
                        .any(|level| code.contains(&format!("log::{level}!(")));
                    if macro_call {
                        found.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "log:: macros write nowhere in this app; use log_markdown: {found:?}"
        );
    }
}

#[cfg(test)]
mod analyzer_cache_tests {
    use super::*;
    use crate::test_support::Scratch;

    /// Analyses `demo` with its cache and counts under `dir`, running `during`
    /// while it is parsed, and returns the count kept for it as it is then.
    fn analysed_count(dir: &std::path::Path, demo: &PathBuf, during: impl Fn()) -> Option<u32> {
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let ran = std::cell::Cell::new(false);
        run_analyzer_cached_in(
            &dir.join("cache"),
            &counts,
            &|_| (),
            demo,
            analysis::Sounds::Skip,
            |_, _| {
                if !ran.replace(true) {
                    during();
                }
            },
        )
        .unwrap();
        counts.find(&patch::entity_counts::FileId::of(demo)?)
    }

    /// #1962: so a demo just scanned isn't read again by its first review.
    #[test]
    fn an_analysis_that_reads_the_demo_keeps_its_entity_count_and_a_cached_one_does_not() {
        let dir = Scratch::new("analysis_keeps_count");
        let demo = dir.join("a.dem");
        fs::write(&demo, test_support::ci_fixture()).unwrap();
        assert_eq!(analysed_count(&dir, &demo, || ()), Some(94));
        fs::remove_dir_all(dir.join("counts")).unwrap();
        assert_eq!(analysed_count(&dir, &demo, || ()), None, "from the cache");
    }

    /// #1971: a demo still being copied when it is analysed, and finished
    /// while it is parsed, is not cached with the half's damage under the
    /// whole file's stamp; the next open reads the whole file.
    #[test]
    fn an_analysis_of_a_file_that_changed_while_it_was_read_is_not_cached() {
        let dir = Scratch::new("analysis_changed_while_read");
        let whole = test_support::ci_fixture();
        let demo = dir.join("copying.dem");
        fs::write(&demo, &whole[..whole.len() / 2]).unwrap();
        let finish = || fs::write(&demo, &whole).unwrap();
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let ran = std::cell::Cell::new(false);
        let root = dir.join("cache");
        let (_, half, from_cache) = run_analyzer_cached_in(
            &root,
            &counts,
            &|_| (),
            &demo,
            analysis::Sounds::Skip,
            |_, _| {
                if !ran.replace(true) {
                    finish();
                }
            },
        )
        .unwrap();
        assert!(!from_cache);
        assert!(half.demo_info.damage.is_some(), "the half was read");
        assert!(analysis::cache::load(&root, &demo).is_none());
        let (_, read_again, from_cache) = run_analyzer_cached_in(
            &root,
            &counts,
            &|_| (),
            &demo,
            analysis::Sounds::Skip,
            |_, _| (),
        )
        .unwrap();
        assert!(!from_cache);
        assert!(read_again.demo_info.damage.is_none());
    }

    /// One after the other, the scan of a big demo folder took a fifth longer.
    #[test]
    fn what_runs_beside_the_analysis_does_not_wait_for_it() {
        let (tell, told) = std::sync::mpsc::channel();
        let wait = std::time::Duration::from_secs(60);
        let extra = || {
            tell.send(()).unwrap();
            Some(1)
        };
        let done = beside(move || told.recv_timeout(wait).is_ok(), extra);
        assert_eq!(done, (true, Some(1)));
        assert_eq!(beside(|| 2, || None::<u8>), (2, None));
    }

    /// #1331: a compare with the demo's backups needn't read it again.
    #[test]
    fn an_analysis_that_reads_the_demo_gives_its_checksums_and_a_cached_one_none() {
        let dir = Scratch::new("analysis_gives_checksums");
        let demo = dir.join("a.dem");
        fs::write(&demo, test_support::ci_fixture()).unwrap();
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let kept = std::cell::RefCell::new(Vec::new());
        let run = |root: &str| {
            let keep = |demo| kept.borrow_mut().push(demo);
            let skip = analysis::Sounds::Skip;
            run_analyzer_cached_in(&dir.join(root), &counts, &keep, &demo, skip, |_, _| ()).unwrap()
        };
        run("cache");
        run("cache");
        assert_eq!(kept.borrow().len(), 1);
        run("another cache");
        assert_eq!(kept.borrow().len(), 2);
    }

    #[test]
    fn a_damaged_or_half_written_demos_analysis_keeps_no_count() {
        let dir = Scratch::new("analysis_damaged_count");
        let whole = test_support::ci_fixture();
        let half = whole.len() / 2;
        let damaged = dir.join("damaged.dem");
        fs::write(&damaged, &whole[..half]).unwrap();
        assert_eq!(analysed_count(&dir, &damaged, || ()), None);
        let half_written = dir.join("half_written.dem");
        let mut bytes = whole.to_vec();
        bytes[half..].fill(0);
        fs::write(&half_written, bytes).unwrap();
        assert_eq!(analysed_count(&dir, &half_written, || ()), None);
        assert!(!dir.join("counts").exists());
    }

    /// A file cut off right on a frame edge, cached with no damage as it was
    /// before #1983: the entry is read again, so the damage (and the queue's
    /// Repair) comes back.
    #[test]
    fn a_cut_off_demo_cached_as_whole_is_analysed_again() {
        let dir = Scratch::new("analysis_cut_off_cached");
        let whole = test_support::ci_fixture();
        let edge = analysis::repair::find_first_hole(&whole[..whole.len() / 2])
            .unwrap()
            .byte_offset as usize;
        let demo = dir.join("cut.dem");
        fs::write(&demo, &whole[..edge]).unwrap();
        let root = dir.join("cache");
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let run = || {
            run_analyzer_cached_in(
                &root,
                &counts,
                &|_| (),
                &demo,
                analysis::Sounds::Skip,
                |_, _| (),
            )
            .unwrap()
        };
        let (file_info, mut stale, _) = run();
        assert!(stale.demo_info.damage.is_some());
        stale.demo_info.damage = None;
        let read = analysis::cache::DemoRead::now(&demo, &file_info).unwrap();
        store_in_analyzer_cache(&root, &demo, &read, &stale);
        let (_, fresh, from_cache) = run();
        assert!(!from_cache);
        assert!(fresh.demo_info.damage.is_some_and(|d| d.is_cut_off()));
    }

    /// A copy that stopped at full size read as an empty demo before #2059,
    /// with no damage, or with its end for one once #1983 noted that. Either
    /// entry is read again, and the analysis has what was recorded.
    #[test]
    fn a_zero_padded_copy_cached_as_empty_is_analysed_again() {
        let dir = Scratch::new("analysis_padded_cached");
        let mut bytes = test_support::ci_fixture().to_vec();
        let stopped = bytes.len() * 2 / 3;
        bytes[stopped..].fill(0);
        let demo = dir.join("padded.dem");
        fs::write(&demo, &bytes).unwrap();
        let root = dir.join("cache");
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let run = || {
            run_analyzer_cached_in(
                &root,
                &counts,
                &|_| (),
                &demo,
                analysis::Sounds::Skip,
                |_, _| (),
            )
            .unwrap()
        };
        let (file_info, first, _) = run();
        let read = analysis::cache::DemoRead::now(&demo, &file_info).unwrap();
        let cut_off = first.demo_info.damage.expect("cut off");
        let read_nothing = analysis::DemoDamage {
            read_up_to_secs: 0.0,
            frame_index: 0,
            ..cut_off.clone()
        };
        for damage in [None, Some(read_nothing)] {
            let mut stale = Analysis::default();
            stale.demo_info.damage = damage.clone();
            store_in_analyzer_cache(&root, &demo, &read, &stale);
            let (_, fresh, from_cache) = run();
            assert!(!from_cache, "{damage:?}");
            assert_eq!(fresh.demo_info.damage.as_ref(), Some(&cut_off));
            assert!(!fresh.state.players.is_empty());
            assert!(run().2, "the new entry is kept: {damage:?}");
        }
    }

    /// The inverse, for entries cached before #1971: a demo cached cut off as
    /// its first part read, under the finished file's stamp, is read again
    /// now that the file has its directory. One still cut off stays cached.
    #[test]
    fn a_demo_cached_cut_off_while_it_was_copied_is_analysed_again() {
        let dir = Scratch::new("analysis_cached_while_copying");
        let whole = test_support::ci_fixture();
        let edge = analysis::repair::find_first_hole(&whole[..whole.len() / 2])
            .unwrap()
            .byte_offset as usize;
        let demo = dir.join("copied.dem");
        fs::write(&demo, &whole[..edge]).unwrap();
        let root = dir.join("cache");
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let run = || {
            run_analyzer_cached_in(
                &root,
                &counts,
                &|_| (),
                &demo,
                analysis::Sounds::Skip,
                |_, _| (),
            )
            .unwrap()
        };
        let (_, first_part, _) = run();
        assert!(
            first_part
                .demo_info
                .damage
                .as_ref()
                .is_some_and(|d| d.is_cut_off())
        );
        let (_, _, from_cache) = run();
        assert!(from_cache, "a file still cut off keeps its entry");
        fs::write(&demo, &whole).unwrap();
        let file_info = FileInfo::of(&demo).unwrap();
        // As a build before #1971 saved it: the first part's analysis under
        // the finished file's stamp.
        let read = analysis::cache::DemoRead::now(&demo, &file_info).unwrap();
        store_in_analyzer_cache(&root, &demo, &read, &first_part);
        assert!(analysis::cache::load(&root, &demo).is_some());
        let (_, read_again, from_cache) = run();
        assert!(!from_cache);
        assert!(read_again.demo_info.damage.is_none());
        let (_, _, from_cache) = run();
        assert!(from_cache);
    }

    /// A run whose demos are all cached still clears the folder an older
    /// schema left: the sweep starts on a hit too.
    #[test]
    fn a_cache_hit_also_starts_the_old_schema_sweep() {
        let dir = Scratch::new("analysis_hit_sweeps");
        let demo = dir.join("a.dem");
        fs::write(&demo, test_support::ci_fixture()).unwrap();
        let root = dir.join("cache");
        let file_info = FileInfo::of(&demo).unwrap();
        let read = analysis::cache::DemoRead::now(&demo, &file_info).unwrap();
        analysis::cache::store(&root, &demo, &read, &Analysis::default()).unwrap();
        let old = root.join("v1");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("x.json"), b"{}").unwrap();
        let idle = std::time::SystemTime::now() - STALE_CACHE_AGE - STALE_CACHE_AGE;
        filetime::set_file_mtime(&old, filetime::FileTime::from_system_time(idle)).unwrap();
        let counts = patch::entity_counts::EntityCounts::at(&dir.join("counts"));
        let (_, _, from_cache) = run_analyzer_cached_in(
            &root,
            &counts,
            &|_| (),
            &demo,
            analysis::Sounds::Skip,
            |_, _| (),
        )
        .unwrap();
        assert!(from_cache);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while old.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!old.exists(), "the old schema's folder was swept");
    }

    #[test]
    fn a_demo_that_changes_while_it_is_analysed_keeps_no_count() {
        let dir = Scratch::new("analysis_changed_count");
        let demo = dir.join("a.dem");
        fs::write(&demo, test_support::ci_fixture()).unwrap();
        let later =
            fs::metadata(&demo).unwrap().modified().unwrap() + std::time::Duration::from_secs(5);
        let change = || {
            let file = fs::File::options().write(true).open(&demo).unwrap();
            file.set_modified(later).unwrap();
        };
        assert_eq!(analysed_count(&dir, &demo, change), None);
        assert!(!dir.join("counts").exists(), "under neither file's name");
    }

    /// Old schema folders idle for the grace period go; the current one, a
    /// newer one, a recently used one, one that can be upgraded, and anything
    /// that isn't a `v<N>` folder stay.
    #[test]
    fn stale_cache_versions_are_swept() {
        let root = Scratch::new("analyzer_cache_sweep");
        for dir in ["v0", "v1", "v2", "v3", "v4", "other"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("x.json"), b"{}").unwrap();
        }
        fs::write(root.join("v9"), b"a file, not a folder").unwrap();

        // Just written, so a week's grace keeps everything.
        assert_eq!(sweep_stale_analyzer_caches(&root, 3), 0);
        assert!(root.join("v1").is_dir());

        let swept =
            sweep_stale_analyzer_caches_older_than(&root, 3, std::time::Duration::ZERO, |v| v == 0);
        assert_eq!(swept, 2);
        // Its entries upgrade to the current schema instead of a parse.
        assert!(root.join("v0").is_dir());
        assert!(!root.join("v1").exists());
        assert!(!root.join("v2").exists());
        assert!(root.join("v3").join("x.json").is_file());
        // A newer build's cache is never this build's to delete.
        assert!(root.join("v4").is_dir());
        assert!(root.join("other").is_dir());
        assert!(root.join("v9").is_file());
    }

    /// Entries written before the cache moved to `analysis::cache` were named
    /// with `hl_demo_auditor`'s FNV-1a: the name must not change, or every
    /// cached demo is analysed again.
    #[test]
    fn cache_entries_keep_their_names() {
        let root = Scratch::new("analyzer_cache_names");
        let demo = root.join("named.dem");
        fs::write(&demo, b"demo").unwrap();
        let canonical = fs::canonicalize(&demo).unwrap();
        let hash = crate::utils::demo_hasher::fnv1a_hash(canonical.to_string_lossy().as_bytes());
        assert_eq!(
            analysis::cache::entry_path(&root, &demo).unwrap(),
            root.join(format!("v{}", analysis::cache::SCHEMA_VERSION))
                .join(format!("{hash:016x}.json"))
        );
    }
}
