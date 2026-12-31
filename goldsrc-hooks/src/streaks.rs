//! The DoD Studio window's Highlights tab (#565): every kill streak in the
//! demo that is playing, found by the same analysis Studio runs.
//!
//! ## Where the analysis comes from
//!
//! The analyzer cache Studio shares (`analysis::cache`, under
//! `analyzer_cache` in the data folder, `data_folder`): a demo Studio's Demo Analyzer or
//! Master Queue scan already read, or one shown here before, is there and
//! takes a few milliseconds. Anything else is analysed by DoD Studio itself
//! when it is running (its analysis pipe, `studio_pipe`), else here, on a thread of its own at
//! below-normal priority; either way it is saved there, for Studio and the
//! next time.
//!
//! Only on request (the tab asks while it is showing), never because a demo
//! started: captures play demos too, and an analysis would take CPU from the
//! recording.
//!
//! ## Times
//!
//! A streak's time is its first kill's on the `viewdemo` bar, the units
//! `ds_demo_seek_to` takes (`analysis`' `viewdemo_offset`).

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the window is 32-bit only")
)]

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::plural::counted;

/// Every life with a kill is listed: one kill is a highlight too.
pub const MIN_KILLS: usize = 1;
/// Go jumps this long before a streak's first kill.
pub const LEAD_IN_SECS: f32 = 5.0;

/// One row of the Highlights tab.
#[derive(Debug, Clone, PartialEq)]
pub struct Streak {
    pub player: String,
    pub kills: usize,
    /// The weapons used, each once, in the order first used.
    pub weapons: String,
    /// The first kill's time on the `viewdemo` bar, in seconds.
    pub first_kill: f32,
    /// The last kill's, the same way.
    pub last_kill: f32,
    /// Each kill's weapon, and from the second on the time since the one
    /// before: "K98, (+0:04) K98, (+0:12) Grenade", the weapon line of
    /// the Highlights page's card (`CaptureStreak::update_visuals`).
    pub details: String,
    /// The player's number (entity index, what `ds_spec_target`
    /// takes) when they scored these kills.
    pub player_number: Option<u8>,
}

impl Streak {
    /// A streak from its player and kills (bar time, weapon), or `None` when
    /// it is too short to list.
    pub fn new(player: &str, kills: &[(f32, String)]) -> Option<Self> {
        if kills.len() < MIN_KILLS {
            return None;
        }
        let mut weapons: Vec<&str> = Vec::new();
        for (_, weapon) in kills {
            let weapon = analysis::weapon_label(weapon);
            if !weapons.contains(&weapon) {
                weapons.push(weapon);
            }
        }
        let mut in_order: Vec<&(f32, String)> = kills.iter().collect();
        in_order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let details = in_order
            .iter()
            .enumerate()
            .map(|(i, (time, weapon))| match i {
                0 => analysis::weapon_label(weapon).to_string(),
                _ => format!(
                    "(+{}) {}",
                    gap_text(*time - in_order[i - 1].0),
                    analysis::weapon_label(weapon)
                ),
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(Self {
            player: player.to_string(),
            kills: kills.len(),
            weapons: weapons.join(", "),
            first_kill: in_order[0].0,
            last_kill: in_order[in_order.len() - 1].0,
            details,
            player_number: None,
        })
    }

    /// From the first kill to the last, as the Highlights page's card shows
    /// it.
    pub fn duration_text(&self) -> String {
        gap_text(self.last_kill - self.first_kill)
    }

    /// Where Go jumps to: a little before the first kill.
    pub fn seek_secs(&self) -> f32 {
        (self.first_kill - LEAD_IN_SECS).max(0.0)
    }
}

/// A demo's streaks, and what kind of demo it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub streaks: Vec<Streak>,
    /// An HLTV demo: every player's streaks, and Go puts the camera on the
    /// player.
    pub hltv: bool,
    /// A POV demo's recording player, whose streaks alone are listed.
    pub recorder: Option<String>,
    /// For a demo damaged partway, where it stopped being read (#811):
    /// "Damaged demo: read up to 2:05, ...", or "Damaged demo: cut off at
    /// 2:05 ..." for a file cut off before its end (#1983). The streaks are
    /// those before it.
    pub damage: Option<String>,
}

/// The streaks to list, earliest first: the highlights
/// `analysis::highlights` keeps (#573, D18: a POV demo's recorder's, an HLTV
/// demo's everyone's), the same ones the Highlights page lists. Each carries the
/// number its player had when the kills happened, so a player who left
/// before the demo ended still has one for Go to spectate (#706). Weapon
/// names are `analysis`' own, the Highlights page's: built-in English when the
/// game's folder has no `localizations`.
pub fn streaks_of(analysis: &analysis::Analysis) -> Found {
    let found = analysis::highlights::highlights(analysis);
    let mut streaks: Vec<Streak> = found
        .shown()
        .filter_map(|highlight| {
            let kills: Vec<(f32, String)> = highlight
                .kills
                .iter()
                .map(|kill| {
                    (
                        kill.viewdemo_secs,
                        analysis::weapon_display_name(&kill.weapon),
                    )
                })
                .collect();
            Streak::new(&highlight.player, &kills).map(|s| Streak {
                player_number: highlight.number(),
                ..s
            })
        })
        .collect();
    streaks.sort_by(|a, b| a.first_kill.total_cmp(&b.first_kill));
    Found {
        streaks,
        hltv: found.hltv,
        recorder: found.recorder,
        damage: analysis.demo_info.damage.as_ref().map(|d| d.summary()),
    }
}

/// The tab's line once the streaks are found: `text`, then for a damaged
/// demo where it stopped being read (#811).
pub fn with_damage(text: String, found: &Found) -> String {
    match &found.damage {
        Some(damage) => format!("{damage} {text}"),
        None => text,
    }
}

/// A span of time as `m:ss`, rounded to the second, as the Highlights page
/// shows its gaps and durations.
fn gap_text(secs: f32) -> String {
    let secs = secs.max(0.0).round() as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// A highlight's row number as the tab shows it: right-aligned, so it sorts
/// as text in number order.
pub fn row_text(row: usize) -> String {
    format!("{row:>4}")
}

/// A bar time as the tab shows it, `mm:ss`: sorts as text in time order for
/// any demo under 100 minutes.
pub fn time_text(secs: f32) -> String {
    let secs = secs.max(0.0) as u64;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// A kill count as the tab shows it: right-aligned, so it sorts as text in
/// number order.
pub fn kills_text(kills: usize) -> String {
    format!("{kills:>3}")
}

/// Where the game finds a demo it was given by name: relative to the game
/// folder, `.dem` added when missing.
pub fn demo_path(game_dir: &Path, name: &str) -> PathBuf {
    let name = name.trim().trim_matches('"');
    let has_extension = Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dem"));
    if has_extension {
        game_dir.join(name)
    } else {
        game_dir.join(format!("{name}.dem"))
    }
}

/// What the tab shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Being read; how far is [`progress`].
    Loading,
    Ready(Found),
    Failed(String),
}

struct Job {
    path: PathBuf,
    generation: u64,
    status: Status,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// Bumped for every new demo, so a slower analysis of an older one never
/// replaces a newer one's result.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The current analysis' progress, 0 to 100.
static PERCENT: AtomicU32 = AtomicU32::new(0);

/// Starts finding `path`'s streaks, unless they are being found or were
/// found already.
pub fn request(path: &Path) {
    let mut job = lock_or_recover(&JOB);
    if job.as_ref().is_some_and(|j| j.path == path) {
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    PERCENT.store(0, Ordering::Release);
    *job = Some(Job {
        path: path.to_path_buf(),
        generation,
        status: Status::Loading,
    });
    let path = path.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("dodstudio-streaks".into())
        .spawn(move || {
            lower_priority();
            let started = std::time::Instant::now();
            let status = match find(&path, generation) {
                Ok((found, how)) => {
                    log(&format!(
                        "{} in {} ({how}, {:.1} s)",
                        counted(found.streaks.len(), "streak", "streaks"),
                        path.display(),
                        started.elapsed().as_secs_f32()
                    ));
                    Status::Ready(found)
                }
                Err(why) => {
                    log(&format!("{}: {why}", path.display()));
                    Status::Failed(why)
                }
            };
            let mut job = lock_or_recover(&JOB);
            if let Some(job) = job.as_mut().filter(|j| j.generation == generation) {
                job.status = status;
            }
        });
    if let Err(why) = spawned
        && let Some(job) = job.as_mut()
    {
        job.status = Status::Failed(format!("could not start the analysis: {why}"));
    }
}

/// The current request's generation, status and progress (0 to 100), or
/// `None` with nothing requested or while the worker is saving its result
/// (never waits: this runs every frame).
pub fn status() -> Option<(u64, Status, u32)> {
    let job = JOB.try_lock().ok()?;
    let job = job.as_ref()?;
    Some((
        job.generation,
        job.status.clone(),
        PERCENT.load(Ordering::Acquire),
    ))
}

/// The current analysis' progress (0 to 100) while it runs, `Some(None)`
/// when none runs, or `None` while the worker is saving its result. Cheaper
/// than [`status`] for the loading strip (#797), which asks every frame: it
/// never copies the streaks found.
pub fn loading_percent() -> Option<Option<u32>> {
    let job = JOB.try_lock().ok()?;
    Some(
        job.as_ref()
            .filter(|j| matches!(j.status, Status::Loading))
            .map(|_| PERCENT.load(Ordering::Acquire)),
    )
}

/// The streaks, and where they came from (for the log).
fn find(path: &Path, generation: u64) -> Result<(Found, &'static str), String> {
    let root = cache_root();
    if let Some((_, analysis)) = root
        .as_deref()
        .and_then(|root| analysis::cache::load(root, path))
    {
        return Ok((streaks_of(&analysis), "from the analyzer cache"));
    }
    // DoD Studio, when it runs, analyses it in its own (64-bit) process.
    let answer = ask_studio(path, generation);
    let load_studios = || {
        root.as_deref()
            .and_then(|root| analysis::cache::load(root, path))
            .map(|(_, analysis)| streaks_of(&analysis))
    };
    let mismatch = match after_asking(answer, load_studios, root.as_deref()) {
        AfterAsking::Use(found) => return Ok((found, "analysed by DoD Studio")),
        AfterAsking::Fail(why) => return Err(why),
        AfterAsking::AnalyseInGame(why) => {
            if let Some(why) = &why {
                log(&format!(
                    "{}: {why} Analysing in the game instead.",
                    path.display()
                ));
            }
            why
        }
    };
    let size = std::fs::metadata(path)
        .map_err(|e| format!("could not read the demo: {e}"))?
        .len();
    let need = memory_needed(size);
    let block = block_needed(size);
    if let Some((free, largest)) = free_address_space()
        && (free < need || largest < block)
    {
        log(&format!(
            "{}: not analysed in the game -- it needs about {} MB with one {} MB block, the game has {} MB free, {} MB at most in one block",
            path.display(),
            need >> 20,
            block >> 20,
            free >> 20,
            largest >> 20
        ));
        // With the versions apart, or Studio's cache not this game's,
        // opening it in Studio wouldn't help: say why instead.
        return Err(mismatch.unwrap_or_else(|| {
            "too big to read inside the game. Open it once in DoD Studio's Demo Analyzer, and it shows here"
                .to_string()
        }));
    }
    log(&format!("analysing {}", path.display()));
    // Taken before the read: a demo finished meanwhile is not cached with the
    // analysis of its first part (#1971, `analysis::cache::store`).
    let before = analysis::cache::read_stamp(path);
    let bytes = std::fs::read(path).map_err(|e| format!("could not read the demo: {e}"))?;
    let analysis = analysis::Analysis::try_from_bytes_with_progress(&bytes, |done, total| {
        if total > 0 && GENERATION.load(Ordering::Acquire) == generation {
            // u64: `done * 100` passes 2^32 on this 32-bit build.
            let percent = (done as u64 * 100 / total as u64).min(100);
            PERCENT.store(percent as u32, Ordering::Release);
        }
    })?;
    drop(bytes);
    let saved = root.as_deref().and_then(|root| {
        let file_info = analysis::cache::FileInfo::of(path).ok()?;
        let read = analysis::cache::DemoRead {
            before: before?,
            file_info: &file_info,
        };
        analysis::cache::store(root, path, &read, &analysis)
    });
    Ok((
        streaks_of(&analysis),
        if saved.is_some() {
            "analysed, saved to the analyzer cache"
        } else {
            "analysed, not saved"
        },
    ))
}

/// One line of DoD Studio's answer (`native::sys::analysis_server`'s
/// protocol).
#[derive(Debug, PartialEq)]
enum Reply {
    Progress(u32),
    /// The analyzer cache version Studio saved the result in.
    Cache(u32),
    Done,
    Failed(String),
    /// Anything else, ignored, so a later Studio can add lines.
    Other,
}

fn parse_reply(line: &str) -> Reply {
    let line = line.trim_end_matches('\r');
    if let Some(percent) = line.strip_prefix("progress ") {
        percent
            .trim()
            .parse::<u32>()
            .map_or(Reply::Other, |p| Reply::Progress(p.min(100)))
    } else if let Some(version) = line.strip_prefix("cache v") {
        version.trim().parse().map_or(Reply::Other, Reply::Cache)
    } else if line == "done" {
        Reply::Done
    } else if let Some(why) = line.strip_prefix("failed ") {
        Reply::Failed(why.to_string())
    } else {
        Reply::Other
    }
}

/// What [`find`] does after asking DoD Studio.
#[derive(Debug, PartialEq, Eq)]
enum AfterAsking<T> {
    /// Studio's result, read from this game's analyzer cache.
    Use(T),
    /// Analyse in the game; the reason Studio's result can't be used, when
    /// there is one, which is also the error if the demo is too big.
    AnalyseInGame(Option<String>),
    /// Give up with this error.
    Fail(String),
}

/// Decides from Studio's `answer` ([`ask_studio`]'s) what [`find`] does,
/// calling `load` for Studio's result only when Studio says it saved one
/// for the cache version this DLL reads. `cache` is this game's cache
/// folder, for the message.
///
/// Studio saves into its own data folder's cache, which is this game's only
/// when the game asks the Studio that started it. A game started by
/// `game_probe.py` with `DOD_STUDIO_DATA_DIR` set, or one whose Studio has
/// closed, asks whichever Studio serves the plain pipe (#1923): its result
/// is then not in this game's cache, so the demo is analysed in the game, as
/// when Studio saved it for another cache version (#684).
fn after_asking<T>(
    answer: Option<Result<Option<u32>, String>>,
    load: impl FnOnce() -> Option<T>,
    cache: Option<&Path>,
) -> AfterAsking<T> {
    match answer {
        None => AfterAsking::AnalyseInGame(None),
        Some(Ok(Some(theirs))) if theirs != analysis::cache::SCHEMA_VERSION => {
            AfterAsking::AnalyseInGame(Some(version_mismatch(
                theirs,
                analysis::cache::SCHEMA_VERSION,
            )))
        }
        Some(Ok(_)) => match load() {
            Some(found) => AfterAsking::Use(found),
            None => AfterAsking::AnalyseInGame(Some(saved_elsewhere(cache))),
        },
        // An older Studio sends the parse error with its byte dump; the
        // Highlights tab has one line for it.
        Some(Err(why)) => AfterAsking::Fail(format!(
            "DoD Studio could not read it: {}",
            analysis::integrity::parse_error_reason(&why)
        )),
    }
}

/// Why Studio's result can't be used when it isn't in this game's cache.
/// Another data folder is the usual cause (#1923), but a result Studio could
/// not save lands nowhere either, so the line names both.
fn saved_elsewhere(cache: Option<&Path>) -> String {
    match cache {
        Some(cache) => format!(
            "DoD Studio read it, but its result is not in this game's analyzer cache ({}): the Studio that answered keeps another data folder, or could not save it.",
            cache.display()
        ),
        None => "DoD Studio read it, but this game has no analyzer cache folder to read its result from (APPDATA is not set).".to_string(),
    }
}

/// What the Highlights tab says when DoD Studio saved a demo for another
/// analyzer cache version than this DLL reads.
fn version_mismatch(studio: u32, ours: u32) -> String {
    format!(
        "DoD Studio saved it for analyzer cache v{studio}, but this hook DLL reads v{ours}: use a hook DLL built from the same version as DoD Studio."
    )
}

/// Asks DoD Studio to analyse `path` into the analyzer cache, following its
/// progress. `None` when Studio isn't running (nothing serves the pipe);
/// otherwise the cache version Studio saved it for, when it says (a Studio
/// from before #684 doesn't).
fn ask_studio(path: &Path, generation: u64) -> Option<Result<Option<u32>, String>> {
    use std::io::{BufRead, BufReader, Write};
    let mut pipe = crate::studio_pipe::connect().ok()?;
    log(&format!("asking DoD Studio to analyse {}", path.display()));
    let request = format!("analyze {}\n", path.to_string_lossy());
    if let Err(e) = pipe.write_all(request.as_bytes()) {
        return Some(Err(format!("could not ask: {e}")));
    }
    let mut cache = None;
    for line in BufReader::new(pipe).lines() {
        let Ok(line) = line else { break };
        match parse_reply(&line) {
            Reply::Progress(percent) => {
                if GENERATION.load(Ordering::Acquire) == generation {
                    PERCENT.store(percent, Ordering::Release);
                }
            }
            Reply::Cache(version) => cache = Some(version),
            Reply::Done => return Some(Ok(cache)),
            Reply::Failed(why) => return Some(Err(why)),
            Reply::Other => {}
        }
    }
    Some(Err("DoD Studio stopped answering".to_string()))
}

/// What analysing a demo of `size` bytes takes at its peak: measured 831 MB
/// for a 72 MB demo in a 32-bit process (11.5 times), plus room for the
/// game's own allocations meanwhile. The game is a 32-bit process with 2 GB
/// of address space (pre-Anniversary `hl.exe` is not large-address-aware) and
/// uses over 1 GB of it, so running out kills it outright (an allocation
/// failure aborts): a demo that does not fit is refused, not tried.
fn memory_needed(size: u64) -> u64 {
    size.saturating_mul(12).saturating_add(256 << 20)
}

/// The largest single allocation analysing a demo of `size` bytes makes,
/// with room to spare: the whole file is read into one buffer, and the
/// parser's own buffers grow by doubling. Measured live: the pre-Anniversary
/// game had 587 MB free but no block over 102 MB, too fragmented for a 117 MB
/// demo whatever the total.
fn block_needed(size: u64) -> u64 {
    size.saturating_mul(2).saturating_add(32 << 20)
}

/// The address space this process has left, and its largest free block.
fn free_address_space() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::Memory::{MEM_FREE, MEMORY_BASIC_INFORMATION, VirtualQuery};
    use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
    let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    unsafe { GetSystemInfo(&mut info) };
    let (mut address, end) = (
        info.lpMinimumApplicationAddress as usize,
        info.lpMaximumApplicationAddress as usize,
    );
    let (mut free, mut largest) = (0u64, 0u64);
    while address < end {
        let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let got = unsafe {
            VirtualQuery(
                address as *const _,
                &mut region,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if got == 0 || region.RegionSize == 0 {
            break;
        }
        if region.State == MEM_FREE {
            free += region.RegionSize as u64;
            largest = largest.max(region.RegionSize as u64);
        }
        address = (region.BaseAddress as usize).saturating_add(region.RegionSize);
    }
    (free > 0).then_some((free, largest))
}

fn log(message: &str) {
    unsafe { crate::debug::report(&format!("streaks: {message}")) };
}

/// `analyzer_cache` in the data folder Studio passed (`data_folder`, #1923),
/// where Studio keeps it (`native::shared::paths::get_appdata_dir`).
pub fn cache_root() -> Option<PathBuf> {
    crate::data_folder::data_dir().map(|dir| dir.join("analyzer_cache"))
}

/// The analysis must not take frames from the game.
fn lower_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kills(list: &[(f32, &str)]) -> Vec<(f32, String)> {
        list.iter().map(|(t, w)| (*t, w.to_string())).collect()
    }

    /// #1923: Studio answered "done" but saved into another data folder's
    /// cache, so the demo is analysed in the game, not failed.
    #[test]
    fn a_result_studio_saved_elsewhere_is_analysed_in_the_game() {
        let cache = Path::new(r"G:\live\dod-studio\analyzer_cache");
        let ours = Some(analysis::cache::SCHEMA_VERSION);
        let got = after_asking::<u8>(Some(Ok(ours)), || None, Some(cache));
        let AfterAsking::AnalyseInGame(Some(why)) = got else {
            panic!("expected analyse in the game, got {got:?}");
        };
        assert!(why.contains(r"G:\live\dod-studio\analyzer_cache"), "{why}");
        assert!(why.contains("or could not save it"), "{why}");
        // No cache folder at all (APPDATA unset): said as such, not as a path.
        let got = after_asking::<u8>(Some(Ok(ours)), || None, None);
        assert!(
            matches!(&got, AfterAsking::AnalyseInGame(Some(why)) if why.contains("no analyzer cache folder")),
            "{got:?}"
        );
        // A Studio from before #684 says no version: same outcome.
        assert!(matches!(
            after_asking::<u8>(Some(Ok(None)), || None, Some(cache)),
            AfterAsking::AnalyseInGame(Some(_))
        ));
    }

    #[test]
    fn a_result_in_this_games_cache_is_used() {
        let ours = Some(analysis::cache::SCHEMA_VERSION);
        assert_eq!(
            after_asking(Some(Ok(ours)), || Some(7u8), None),
            AfterAsking::Use(7)
        );
    }

    #[test]
    fn another_cache_version_is_analysed_in_the_game_without_loading() {
        let theirs = Some(analysis::cache::SCHEMA_VERSION + 1);
        let got = after_asking::<u8>(
            Some(Ok(theirs)),
            || panic!("must not load another version's result"),
            None,
        );
        assert!(
            matches!(got, AfterAsking::AnalyseInGame(Some(why)) if why.contains("analyzer cache v"))
        );
    }

    #[test]
    fn no_studio_is_analysed_in_the_game_and_studios_error_fails() {
        assert_eq!(
            after_asking::<u8>(None, || None, None),
            AfterAsking::AnalyseInGame(None)
        );
        assert!(matches!(
            after_asking::<u8>(Some(Err("bad demo".into())), || None, None),
            AfterAsking::Fail(why) if why.starts_with("DoD Studio could not read it")
        ));
    }

    /// #811: a demo cut short lists the highlights before the cut, and the
    /// tab's line says where it stopped; an intact one's line is unchanged.
    #[test]
    fn a_damaged_demo_says_where_it_stopped() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let intact = streaks_of(&analysis::Analysis::try_from_bytes(&bytes).unwrap());
        assert_eq!(intact.damage, None);
        assert_eq!(
            with_damage("3 highlights.".into(), &intact),
            "3 highlights."
        );

        let cut = analysis::Analysis::try_from_bytes(&bytes[..bytes.len() / 2]).unwrap();
        let found = streaks_of(&cut);
        assert!(found.streaks.len() <= intact.streaks.len());
        let line = with_damage("3 highlights.".into(), &found);
        assert!(
            // Cut off at half, it has lost its directory too (#1983).
            line.starts_with("Damaged demo: cut off at ") && line.ends_with(" 3 highlights."),
            "{line}"
        );
    }

    /// Whose highlights are listed is `analysis::highlights`' rule, tested
    /// there; here, that the tab lists exactly those, earliest first, with
    /// each player's number and Studio's weapon names.
    #[test]
    fn the_tab_lists_the_highlights_analysis_keeps() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let analysis = analysis::Analysis::try_from_bytes(&bytes).unwrap();
        let highlights = analysis::highlights::highlights(&analysis);
        let found = streaks_of(&analysis);

        assert!(!found.hltv);
        assert_eq!(found.recorder, highlights.recorder);
        assert!(!found.streaks.is_empty());
        assert_eq!(found.streaks.len(), highlights.shown().count());
        for streak in &found.streaks {
            assert_eq!(Some(&streak.player), found.recorder.as_ref());
            assert!(streak.player_number.is_some());
            assert!(!streak.weapons.is_empty());
        }
        assert!(
            found
                .streaks
                .windows(2)
                .all(|w| w[0].first_kill <= w[1].first_kill)
        );
    }

    #[test]
    fn a_streak_lists_each_weapon_once_and_starts_at_its_first_kill() {
        let streak = Streak::new(
            "milo",
            &kills(&[(75.0, "K98"), (71.5, "Grenade"), (80.0, "K98")]),
        )
        .unwrap();
        assert_eq!(streak.kills, 3);
        assert_eq!(streak.weapons, "K98, Grenade");
        assert_eq!(streak.details, "Grenade, (+0:04) K98, (+0:05) K98");
        assert_eq!(streak.duration_text(), "0:09");
        assert_eq!(streak.first_kill, 71.5);
        assert_eq!(streak.seek_secs(), 66.5);
        assert_eq!(
            Streak::new("milo", &kills(&[(3.0, "K98")])).unwrap().kills,
            1
        );
        assert_eq!(Streak::new("milo", &[]), None);
        // Never before the demo's start.
        assert_eq!(
            Streak::new("a", &kills(&[(2.0, "K98"), (3.0, "K98")]))
                .unwrap()
                .seek_secs(),
            0.0
        );
    }

    /// The in-game tab's Details and Dur. columns match the Highlights page's
    /// card on the table Studio and `CaptureStreak::update_visuals` are tested on
    /// (#2203). Each case's kills are chosen by its indexes as
    /// `update_visuals` chooses them. The tab lists a streak's kills by time
    /// and the page keeps them as given, so a case with kills out of time
    /// order is not the tab's to match.
    #[test]
    fn details_match_the_highlights_pages_table() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../test-fixtures/streak_visuals.json")).unwrap();
        let mut checked = Vec::new();
        let mut skipped = Vec::new();
        for case in table.as_array().unwrap() {
            let name = case["case"].as_str().unwrap();
            let all: Vec<(i32, f32, String)> =
                serde_json::from_value(case["kills"].clone()).unwrap();
            let index = |key: &str| case[key].as_u64().unwrap() as usize;
            let end = index("end_index").min(all.len() - 1);
            let start = index("start_index").min(end);
            let chosen: Vec<(f32, String)> = all[start..=end]
                .iter()
                .map(|(_, time, weapon)| (*time, weapon.clone()))
                .collect();
            if chosen.windows(2).any(|w| w[1].0 < w[0].0) {
                skipped.push(name);
                continue;
            }
            let streak = Streak::new("milo", &chosen).unwrap();
            assert_eq!(streak.kills, index("kill_count"), "{name}");
            assert_eq!(
                streak.details,
                case["timeline_string"].as_str().unwrap(),
                "{name}"
            );
            assert_eq!(
                streak.duration_text(),
                case["duration_string"].as_str().unwrap(),
                "{name}"
            );
            checked.push(name);
        }
        assert!(
            checked.iter().any(|name| name.contains("no weapon name")),
            "{checked:?}"
        );
        // Only the one known out-of-order case is skipped, so a second one
        // can't quietly drop out of this check.
        assert_eq!(
            skipped,
            ["a kill timed before the one before it counts as no gap"]
        );
    }

    #[test]
    fn the_weapons_list_names_a_kill_with_no_weapon_unknown() {
        // The weapons column names a kill with no weapon the same way.
        let streak = Streak::new("milo", &kills(&[(1.0, ""), (2.0, "K98"), (3.0, " ")])).unwrap();
        assert_eq!(streak.weapons, "Unknown, K98");
    }

    #[test]
    fn free_address_space_is_measured() {
        let (free, largest) = free_address_space().unwrap();
        assert!(largest > 0 && largest <= free);
        assert_eq!(block_needed(100 << 20), 232 << 20);
    }

    #[test]
    fn weapons_have_studios_names() {
        assert_eq!(
            analysis::weapon_display_name(&analysis::Weapon::StickGrenade),
            "Stick"
        );
        assert_eq!(
            analysis::weapon_display_name(&analysis::Weapon::Mp40),
            "MP40"
        );
        assert_eq!(analysis::weapon_display_name(&analysis::Weapon::K98), "K98");
    }

    #[test]
    fn times_and_counts_sort_as_text_in_order() {
        assert_eq!(time_text(754.9), "12:34");
        assert_eq!(time_text(-1.0), "00:00");
        assert!(time_text(65.0) < time_text(600.0));
        assert!(kills_text(9) < kills_text(10));
        assert_eq!(kills_text(4), "  4");
    }

    #[test]
    fn a_demo_name_is_found_where_the_game_finds_it() {
        let game = Path::new(r"C:\hl\dod");
        assert_eq!(demo_path(game, "match1"), game.join("match1.dem"));
        assert_eq!(demo_path(game, "match1.DEM"), game.join("match1.DEM"));
        assert_eq!(
            demo_path(game, "\"../other/x.dem\""),
            game.join("../other/x.dem")
        );
    }

    /// A real demo, analysed the way the game does it, its first highlights
    /// printed: run with `DODSTUDIO_STREAKS_DEMO=<path> cargo test -p
    /// goldsrc-hooks --target i686-pc-windows-msvc -- --ignored --nocapture`
    /// to see a long one fits a 32-bit process. Without the variable it reads
    /// the CI fixture, so a run of every ignored test passes (#2159); the
    /// fixture's highlights are checked by
    /// `the_tab_lists_the_highlights_analysis_keeps`.
    #[test]
    #[ignore = "prints a demo's highlights for a person to read: DODSTUDIO_STREAKS_DEMO, else the CI fixture"]
    fn a_real_demo_is_analysed() {
        let path = std::env::var_os("DODSTUDIO_STREAKS_DEMO")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../test-fixtures/ci_fixture.dem"
                )
                .into()
            });
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let analysis = analysis::Analysis::try_from_bytes(&bytes).unwrap();
        let streaks = streaks_of(&analysis);
        println!(
            "{} streaks, hltv {}, recorder {:?}",
            streaks.streaks.len(),
            streaks.hltv,
            streaks.recorder
        );
        for streak in streaks.streaks.iter().take(5) {
            println!("{streak:?}");
        }
    }

    #[test]
    fn studio_replies_parse_line_by_line() {
        assert_eq!(parse_reply("progress 42"), Reply::Progress(42));
        assert_eq!(parse_reply("progress 250\r"), Reply::Progress(100));
        assert_eq!(parse_reply("cache v7"), Reply::Cache(7));
        assert_eq!(parse_reply("done"), Reply::Done);
        assert_eq!(parse_reply("done\r"), Reply::Done);
        assert_eq!(
            parse_reply("failed no such demo"),
            Reply::Failed("no such demo".to_string())
        );
        // Unknown or garbled lines are skipped, so either side can add lines.
        assert_eq!(parse_reply("cache vX"), Reply::Other);
        assert_eq!(parse_reply("progress"), Reply::Other);
        assert_eq!(parse_reply("hello v2"), Reply::Other);
    }

    #[test]
    fn a_version_mismatch_names_both_versions_and_the_fix() {
        let text = version_mismatch(7, 6);
        assert!(text.contains("analyzer cache v7"), "{text}");
        assert!(text.contains("reads v6"), "{text}");
        assert!(
            text.contains("hook DLL built from the same version"),
            "{text}"
        );
    }
}
