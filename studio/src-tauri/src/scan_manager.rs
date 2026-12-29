// scan_manager.rs
// Scanning folders for demos: listing them, skipping the ones a project
// already knows, and parsing the rest for highlights. Demos that differ from
// what the project saw are found in changed_demos.rs, moved ones in
// native::moved_demos.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::capture_manager::SerializedStreak;
use crate::known_demos_cmd::{remember_scanned, scanned_as};
use crate::scan_copies::DifferingDemos;
use crate::scan_known::{EndBeforeParse, QueuedDemo, QueuedFile, modified_unix_secs};
use hl_demo_auditor::repair::lost_directory_in;
use hl_demo_auditor::test_demos::TestDemoFilter;
use native::known_demos::{KnownDemos, Opened};
use native::log_markdown;
use native::maps::wall_check::WallMaps;
use native::moved_demos::{KnownDemo, same_path_key};
use native::patch::CaptureStreak;
use native::sys::folder_walk::{Kind, Step, Walker};
use native::whole_files::WholeFiles;
use serde::{Deserialize, Serialize};

/// Same shape as `capture_manager`'s `PATCH_CONCURRENCY`, for
/// `scan_directory_impl`'s Phase 2 --
/// each file's parse is independent (no shared mutable state between demos;
/// the analyzer cache is a file per demo path, not a single shared one, so
/// concurrent writes for different demos don't collide), so it is bounded
/// with a fixed worker pool the same way. See #195.
///
/// Two, not four, and deliberately lower than `PATCH_CONCURRENCY`: a parse
/// holds a whole `Analysis` in memory, which measures roughly 14x the demo's
/// own size, so concurrency here multiplies something already large. Measured
/// over a 45-demo corpus (3.2GB, 72MB mean, 105MB largest) with
/// `native/examples/scan_mem_probe.rs`:
///
/// | workers | wall time | peak working set |
/// | ------- | --------- | ---------------- |
/// | 1       | 56.2s     | 1529 MB          |
/// | 2       | 40.8s     | 2414 MB          |
/// | 4       | 36.0s     | 4574 MB          |
/// | 8       | 49.7s     | 9157 MB          |
///
/// Four buys 1.56x the speed for 3x the memory; two gets 1.38x for 1.6x.
/// Eight is slower *and* uses 9GB, which is what says the ceiling here is
/// memory pressure rather than CPU. This is a desktop app that may be running
/// alongside the game, so the last 4.8 seconds is not worth 2.2GB. Patching
/// stays at 4 because it streams frames rather than holding a full analysis.
///
/// This is the default for the user's own setting (`AppSettings::scan_workers`,
/// #246): the right number depends on the machine's RAM.
pub const SCAN_CONCURRENCY: usize = 2;

/// The range the scan worker box accepts (#246), the same as Max Concurrent
/// Renders. Only the range: nothing clamps to the machine's RAM.
pub const SCAN_WORKERS_MAX: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SerializedDemo {
    pub path: String,
    pub name: String,
    pub tickrate: f32,
    pub is_pov: bool,
    pub local_player_index: Option<usize>,
    pub playback_frames: i32,
    pub streaks: Vec<SerializedStreak>,
    /// `<size>-<hash>` of the file when it was scanned (see `demo_file_key`).
    /// A later scan skips this demo while path and key still match. `None`
    /// for demos from a project saved before the key existed, which are
    /// simply scanned again.
    #[serde(default)]
    pub file_key: Option<String>,
    /// How the file ended when it was scanned (`DemoEnd::text`, #1972), which
    /// tells a copy damaged after its start from the demo. `None` for demos
    /// from a project saved before it existed: the key alone decides, until a
    /// scan fills it in (`ScanOutcome::file_tails`).
    #[serde(default)]
    pub file_tail: Option<String>,
    /// The map, from the demo header, for the clip name's `{map}` and the
    /// Master Queue's search (#441).
    #[serde(default)]
    pub map_name: Option<String>,
    /// The file's modified time, for the clip name's `{date}` (#441).
    #[serde(default)]
    pub modified_unix_secs: Option<u64>,
    /// The most entities in one snapshot (#207): over the engine's
    /// `MAX_PACKET_ENTITIES` the game closes to the desktop. `None` for a
    /// demo from a project saved before it was counted.
    #[serde(default)]
    pub peak_packet_entities: Option<u32>,
    /// No playback frame carries a view (#920): a capture of it is a frozen
    /// camera. `None` for a demo from a project saved before it was checked.
    #[serde(default)]
    pub no_camera_data: Option<bool>,
    /// Who recorded this POV demo (#174): the analyzer's global id (a
    /// SteamID64 when the demo has one) and name. `None` for an HLTV demo,
    /// and for demos from a project saved before this existed, which the
    /// Master Queue looks up through the player index instead.
    #[serde(default)]
    pub recorder_id: Option<String>,
    #[serde(default)]
    pub recorder_name: Option<String>,
    /// Each playing side and the clan tag its players' names share (#445),
    /// feeding the project's Teams list. Missing from demos in a project
    /// saved before it existed; the frontend scans those again.
    #[serde(default)]
    pub teams: Vec<analysis::TeamTag>,
    /// The map of every signon (#217): two or more is a demo the game's
    /// `viewdemo` can't play past the first level change, so the Master Queue
    /// offers to split it. Missing from demos in a project saved before it
    /// existed; the frontend scans those again.
    #[serde(default)]
    pub signon_maps: Vec<String>,
    /// Where the demo stops reading, when it is damaged partway (#811): the
    /// Master Queue offers to repair it (#15). `None` for a whole demo, and
    /// missing from demos in a project saved before it existed, which the
    /// frontend scans again.
    #[serde(default)]
    pub damage: Option<::analysis::DemoDamage>,
    /// Where a connection stall stops the demo outside DoD Studio (#2297), on the
    /// `viewdemo` clock: a batch and a preview offer to repair it first. `None` for
    /// nearly every demo, and for one saved in a project before it was looked for.
    #[serde(default)]
    pub stall_stop_secs: Option<f32>,
    /// Whether a damaged demo's file had lost its directory: cut off before its
    /// end, with or without a gap ahead of the cut. A whole demo can have the
    /// key of such a file (#2059), so the queue scan reads one that does. Missing
    /// from demos in a project saved before it existed; the frontend scans the
    /// damaged and the empty ones again (`scan_version.js`).
    #[serde(default)]
    pub lost_directory: bool,
    /// The `analysis::highlights::HIGHLIGHTS_VERSION` that listed this demo's
    /// highlights; 0 for a demo from a project saved before it was recorded.
    /// Opening a project offers to rescan demos below the current one.
    #[serde(default)]
    pub highlights_version: u32,
}

/// What a scan returns: the demos it parsed, how many it skipped because
/// they were already in the queue, unchanged on disk, and the identical
/// copies it skipped without parsing (#21).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanOutcome {
    pub demos: Vec<SerializedDemo>,
    pub unchanged: u32,
    #[serde(default)]
    pub copies: Vec<ScanCopy>,
    /// Of the demos parsed, those with the key and end of a queued demo or of
    /// another file of the scan that aren't copies of it: read whole, the two
    /// differ (#1584). The page has only keys and ends to go by.
    #[serde(default)]
    pub differing: Vec<DifferingDemos>,
    /// Of the unchanged demos, those whose row has no `file_tail` yet, each
    /// with it (`scan_known::QueuedDemo::look_at`, #1972).
    #[serde(default)]
    pub file_tails: Vec<KnownDemo>,
    /// Cancel stopped the scan; `demos` holds what was parsed before it,
    /// none when it stopped while listing folders (#843) or while checking
    /// which demos are queued (#1992).
    #[serde(default)]
    pub cancelled: bool,
    /// How many of the demos read had a current analyzer cache entry, how
    /// many didn't (read in full, or an older entry upgraded), and how long
    /// those took, from the first starting to the scan's end: for the
    /// activity log's timing line (#926, #937).
    #[serde(default)]
    pub cached: u32,
    #[serde(default)]
    pub not_cached: u32,
    #[serde(default)]
    pub not_cached_ms: u64,
    /// Of the `not_cached` demos, the ones parsed in full, and their bytes:
    /// no older entry, or one whose upgrade asks for a re-parse (#1619).
    /// Studio learns this PC's read rate from them for the rescan prompt's
    /// estimate (#937). The upgrades that succeed take milliseconds, so
    /// `not_cached_ms` is the full reads' time near enough.
    #[serde(default)]
    pub full_reads: u32,
    #[serde(default)]
    pub full_read_bytes: u64,
    /// How many demos could not be read. The end line takes it from here,
    /// not from the final `scan_progress` event, which can trail the reply
    /// (#1737).
    #[serde(default)]
    pub skipped: u32,
    /// Test-made demos the folder walk left out (#2135).
    #[serde(default)]
    pub test_demos: u32,
    /// The folder walk's depth or entry bound stopped it short (#531).
    #[serde(default)]
    pub cap: ScanCap,
}

/// A scanned file that is a queued demo at another path, or another file in
/// the same scan, under another name (`scan_copies`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanCopy {
    pub path: String,
    pub same_as: String,
    /// `same_as` is a queued demo, its file unchanged; otherwise it's the copy
    /// this scan kept to scan, which can be a queued demo's changed file.
    pub queued: bool,
    /// `path` is the protocol-47 original an in-place convert kept beside
    /// `same_as` (#1553): the same recording, not an identical file, so the
    /// page never offers to point a row at it, and says why it was not added.
    #[serde(default)]
    pub kept_original: bool,
}

/// What `scan_demo_for_highlights_with_analysis` lists for one demo, before
/// its analysis.
type ScannedHighlights = (
    f32,
    Vec<CaptureStreak>,
    bool,
    Option<usize>,
    i32,
    Option<i32>,
    std::sync::Arc<Vec<f32>>,
);

/// What tells a scanned file from another: its key and its end, read before
/// the demo is parsed. `None` for one that couldn't be read.
struct FileIdentity {
    key: Option<String>,
    tail: Option<String>,
}

/// One scanned demo as the queue holds it, stamped with the version of
/// highlight detection that listed its highlights.
fn serialized_demo(
    file: &std::path::Path,
    file_name: String,
    identity: FileIdentity,
    highlights: ScannedHighlights,
    analysis: &::analysis::Analysis,
    maps: &WallMaps,
) -> SerializedDemo {
    let (
        tickrate,
        streaks,
        is_pov,
        local_player_index,
        playback_frames,
        match_start_tick,
        frame_times_arc,
    ) = highlights;
    let recorder = native::player_index::players_in(analysis)
        .players
        .into_iter()
        .find(|p| p.recorder);

    let map = maps.of(file, analysis);

    let serialized_streaks: Vec<SerializedStreak> = streaks
        .into_iter()
        .map(|mut s| {
            s.match_start_tick = match_start_tick;
            s.frame_times = frame_times_arc.clone();
            let facts = native::clip_facts::streak_facts(
                analysis,
                map.as_deref(),
                s.player_index,
                s.kills.first().map_or(s.start_tick, |k| k.0),
            )
            .unwrap_or_default();
            let mut serialized = SerializedStreak::from(s);
            serialized.faction = Some(facts.faction).filter(|f| !f.is_empty());
            serialized.victims = facts.victims;
            serialized.victim_factions = facts.victim_factions;
            serialized.headshots = facts.headshots;
            serialized.flag_tags = facts.flag_tags;
            serialized.shots = facts.shots;
            serialized.through = facts.through;
            serialized
        })
        .collect();

    SerializedDemo {
        path: file.to_string_lossy().to_string(),
        name: file_name,
        tickrate,
        is_pov,
        local_player_index,
        playback_frames,
        streaks: serialized_streaks,
        file_key: identity.key,
        file_tail: identity.tail,
        map_name: Some(analysis.demo_info.map_name.clone()).filter(|m| !m.is_empty()),
        modified_unix_secs: modified_unix_secs(file),
        peak_packet_entities: analysis.demo_info.peak_packet_entities,
        no_camera_data: Some(analysis.demo_info.no_camera_data),
        recorder_id: recorder.as_ref().map(|p| p.id.clone()),
        recorder_name: recorder.map(|p| p.name),
        teams: ::analysis::team_tags(&analysis.state),
        signon_maps: analysis.state.signon_maps.clone(),
        damage: analysis.demo_info.damage.clone(),
        stall_stop_secs: analysis.demo_info.stall_stop_secs,
        lost_directory: analysis.demo_info.damage.is_some()
            && lost_directory_in(file).unwrap_or(false),
        highlights_version: ::analysis::highlights::HIGHLIGHTS_VERSION,
    }
}

impl From<CaptureStreak> for SerializedStreak {
    fn from(c: CaptureStreak) -> Self {
        Self {
            start_tick: c.start_tick,
            end_tick: c.end_tick,
            source_demo: c.source_demo,
            target_player: c.target_player,
            kill_count: c.kill_count,
            timeline_string: c.timeline_string,
            duration_string: c.duration_string,
            player_index: c.player_index,
            kills: c.kills,
            start_index: c.start_index,
            end_index: c.end_index,
            total_demo_frames: c.total_demo_frames,
            demo_fps: c.demo_fps,
            viewdemo_times: c.viewdemo_times,
            // Flatten Arc<Vec<f32>> → Vec<f32> for JSON transport.
            // The inbound From<SerializedStreak> impl re-wraps it in Arc::new().
            frame_times: (*c.frame_times).clone(),
            match_start_tick: c.match_start_tick,
            faction: None,
            victims: Vec::new(),
            victim_factions: Vec::new(),
            headshots: Vec::new(),
            flag_tags: Vec::new(),
            shots: Vec::new(),
            through: Vec::new(),
            source_key: c.source_key,
            spectated: c.spectated,
            steam_id: c.steam_id,
            recorded_this_demo: Some(c.recorded_this_demo),
        }
    }
}

/// Threads for a scan of `total` demos: the user's setting, kept to
/// 1..=`SCAN_WORKERS_MAX`, and never more than there are demos.
fn scan_worker_count(workers: usize, total: usize) -> usize {
    workers.clamp(1, SCAN_WORKERS_MAX).min(total).max(1)
}

/// The scan status line: how many demos are done out of how many, how many
/// of them the analyzer cache has (they go first, #687), and one demo still
/// being parsed, when there is one. With several scan workers, "the current
/// file" is one of the current files. Studio adds the time left, and shows
/// the line as the Reading step of the queue's bar (#951).
fn scan_status_line(done: u32, total: u32, cached: u32, current: Option<&str>) -> String {
    let mut line = format!("Reading demos: {done} of {total}");
    if cached > 0 {
        line += &format!(" ({cached} from the analyzer cache)");
    }
    if let Some(name) = current {
        line += &format!(", {name}");
    }
    line
}

/// The scan's step line while it lists folders, before any demo is parsed.
fn listing_status_line(folders: u32, demos: u32) -> String {
    format!(
        "Looking for demos: {} read, {} found",
        native::utils::plural::counted(folders, "folder", "folders"),
        native::utils::plural::counted(demos, "demo", "demos")
    )
}

/// The scan's step line while it reads each listed demo's first 64 KB, to
/// skip the ones already queued and identical copies before any parse.
fn keying_status_line(done: u32, total: u32) -> String {
    format!("Checking which demos are new: {done} of {total}")
}

/// [`keying_status_line`] while the demo at `path` is read whole, which takes
/// seconds on a slow drive.
fn whole_read_status_line(done: u32, total: u32, path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let checking = keying_status_line(done, total);
    format!("{checking}, reading all of {name} to tell it from a copy")
}

/// How deep, and how many entries, a folder scan with "Include subfolders"
/// walks (#531): so a folder with a deep or huge tree under it cannot turn a
/// scan into a hang. Hitting either is reported, never silent. The moved-demo
/// search (#21) has its own limits (`native::moved_demos`, #1376).
const SCAN_MAX_DEPTH: usize = 6;
const SCAN_MAX_ENTRIES: usize = native::moved_demos::LOCATE_MAX_ENTRIES;

/// Which of the folder scan's bounds stopped it short (#531).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanCap {
    /// Folders deeper than [`SCAN_MAX_DEPTH`] levels were not read.
    pub depth: bool,
    /// The walk read [`SCAN_MAX_ENTRIES`] entries and stopped there.
    pub entries: bool,
    /// The two bounds, for the frontend's toast.
    pub max_depth: u32,
    pub max_entries: u32,
}

impl ScanCap {
    pub fn hit(&self) -> bool {
        self.depth || self.entries
    }
}

/// A folder's key for "already walked": lower case, `/` separators, no
/// trailing separator. Windows paths are case-insensitive.
fn folder_key(path: &Path) -> String {
    let mut key = path.to_string_lossy().replace('\\', "/").to_lowercase();
    while key.len() > 1 && key.ends_with('/') {
        key.pop();
    }
    key
}

/// The folders one scan has entered (#531), so none is walked twice: the
/// same folder picked twice, under two spellings, or once directly and once
/// through a junction to it. Each root is keyed by where it really is
/// (`canonicalize`); a folder under it by the root's key plus its own path
/// below the root. The walk enters no link, so that path below the root is
/// real too.
struct VisitedFolders {
    /// Each root as the walk spells it, and its key.
    roots: Vec<(PathBuf, String)>,
    seen: std::collections::HashSet<String>,
}

impl VisitedFolders {
    /// Keys `roots` by where they really are and drops a root already
    /// listed; returns the roots left to walk.
    fn new(roots: &[PathBuf]) -> (Self, Vec<PathBuf>) {
        let keyed = roots
            .iter()
            .map(|r| {
                let real = std::fs::canonicalize(r).unwrap_or_else(|_| r.clone());
                (r.clone(), folder_key(&real))
            })
            .collect();
        Self::with_keys(keyed)
    }

    fn with_keys(keyed: Vec<(PathBuf, String)>) -> (Self, Vec<PathBuf>) {
        let mut visited = Self {
            roots: Vec::new(),
            seen: std::collections::HashSet::new(),
        };
        let mut walk = Vec::new();
        for (root, key) in keyed {
            if visited.seen.insert(key.clone()) {
                walk.push(root.clone());
                visited.roots.push((root, key));
            }
        }
        (visited, walk)
    }

    /// True the first time the walk reaches `dir`. A folder that is one of
    /// the roots is false: it is walked as a root of its own.
    fn first_visit(&mut self, dir: &Path) -> bool {
        let under = self
            .roots
            .iter()
            .filter_map(|(root, key)| Some((dir.strip_prefix(root).ok()?, key)))
            .max_by_key(|(rest, _)| std::cmp::Reverse(rest.components().count()));
        let key = match under {
            Some((rest, root_key)) => {
                let rest = folder_key(rest);
                if rest.is_empty() {
                    root_key.clone()
                } else {
                    format!("{root_key}/{rest}")
                }
            }
            None => folder_key(dir),
        };
        self.seen.insert(key)
    }
}

/// How Phase 1's folder listing ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Listing {
    /// False when cancelled.
    listed: bool,
    /// Test-made demos left out ([`TestDemoFilter`]).
    test_demos: u32,
    cap: ScanCap,
}

/// Phase 1 of a queue scan: every `.dem` under `dirs` goes into `list`, kept
/// in file-name order. A picked folder is read through even when it is a
/// link; links inside it are not, so a junction back up the tree cannot
/// loop, and no folder is read twice ([`VisitedFolders`]). The Recycle Bin
/// and System Volume Information are skipped (#843), and test-made demos are
/// left out and counted (#2135). Without
/// `include_subfolders` only each folder's own demos are listed (#531);
/// with it, the walk stops at [`SCAN_MAX_DEPTH`] / [`SCAN_MAX_ENTRIES`] and
/// says so in the result's `cap`.
/// `progress(folders, demos)` is called as the counts grow (the caller
/// throttles); `cancelled()` is checked at every entry.
fn list_scan_demos(
    dirs: &[PathBuf],
    include_subfolders: bool,
    list: &mut Vec<PathBuf>,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(u32, u32),
) -> Listing {
    let (mut visited, dirs) = VisitedFolders::new(dirs);
    let max_depth = if include_subfolders {
        SCAN_MAX_DEPTH
    } else {
        1
    };
    let mut cap = ScanCap {
        max_depth: SCAN_MAX_DEPTH as u32,
        max_entries: SCAN_MAX_ENTRIES as u32,
        ..ScanCap::default()
    };
    let test_filter = TestDemoFilter::saved(&dirs);
    let mut test_demos = 0;
    let mut folders = dirs.len() as u32;
    progress(folders, list.len() as u32);
    let outcome = Walker::new()
        .skip_system_folders()
        .max_depth(max_depth)
        .max_entries(SCAN_MAX_ENTRIES)
        .walk_roots(&dirs, &mut |found| {
            if cancelled() {
                return Step::Stop;
            }
            match found.kind {
                // Without subfolders, a folder is neither counted nor read.
                Kind::Dir if !include_subfolders => return Step::Skip,
                Kind::Dir => {
                    if !visited.first_visit(&found.path) {
                        return Step::Skip;
                    }
                    if found.depth >= max_depth {
                        // The walker does not enter a folder this deep.
                        cap.depth = true;
                        return Step::Skip;
                    }
                    folders += 1;
                }
                Kind::File if found.is_demo() && test_filter.hides(&found.path) => {
                    // One also picked as a file is in the list already.
                    if !list.contains(&found.path) {
                        test_demos += 1;
                    }
                    return Step::Enter;
                }
                Kind::File if found.is_demo() => {
                    let insert_idx = list
                        .binary_search_by(|p: &PathBuf| {
                            p.file_name()
                                .unwrap_or_default()
                                .cmp(found.path.file_name().unwrap_or_default())
                        })
                        .unwrap_or_else(|pos| pos);
                    list.insert(insert_idx, found.path.clone());
                }
                _ => return Step::Enter,
            }
            progress(folders, list.len() as u32);
            Step::Enter
        });
    let was_cancelled = cancelled();
    cap.entries = !outcome.complete && !was_cancelled;
    Listing {
        listed: outcome.complete || !was_cancelled,
        test_demos,
        cap,
    }
}

/// True when a progress line may go out at `now_ms`: at most one per ~33 ms
/// (CLAUDE.md's telemetry throttle). `last_ms` holds the last emit time, or
/// `u32::MAX` before the first one.
pub(crate) fn progress_emit_due(last_ms: &std::sync::atomic::AtomicU32, now_ms: u32) -> bool {
    use std::sync::atomic::Ordering;
    let last = last_ms.load(Ordering::Relaxed);
    if last != u32::MAX && now_ms.saturating_sub(last) < 33 {
        return false;
    }
    last_ms
        .compare_exchange(last, now_ms, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

/// True when the line for item `done` of `total` may go out: the last always
/// (so a count ends on "12 of 12"), the others as [`progress_emit_due`] says.
pub(crate) fn count_progress_due(
    last_ms: &std::sync::atomic::AtomicU32,
    now_ms: u32,
    done: usize,
    total: usize,
) -> bool {
    if done == total {
        last_ms.store(now_ms, std::sync::atomic::Ordering::Relaxed);
        return true;
    }
    progress_emit_due(last_ms, now_ms)
}

/// A demo file's identity for "has this changed since it was scanned": its
/// size plus an FNV-1a hash of its first 64 KB -- the same key the Demo
/// Auditor finds duplicates with (`native::utils::demo_hasher`), and the same
/// `<size>-<hash>` text form #196's `source_key` uses. Reads 64 KB, not the
/// whole demo, so checking a folder of 50 costs milliseconds. How the file
/// ends (`DemoEnd`) is asked beside it, of the files whose key fits (#1972:
/// `scan_known`, `scan_copies`).
fn demo_file_key(path: &Path) -> Option<String> {
    native::utils::demo_hasher::demo_key_text(path)
}

/// What [`skip_known`] made of a scan's files.
#[derive(Default)]
struct SortedFiles {
    /// The files still to scan, in order, and their keys.
    to_scan: Vec<PathBuf>,
    keys: Vec<Option<String>>,
    /// How many queued demos were skipped, their files unchanged.
    unchanged: u32,
    /// Those of them whose rows have no end yet, with it.
    file_tails: Vec<KnownDemo>,
    copies: Vec<ScanCopy>,
    /// Of `to_scan`, those that only look like copies.
    differing: Vec<DifferingDemos>,
    /// Of `to_scan`, the queued demos whose file is another of the same size
    /// now, which the analyzer cache may not tell from the one it read.
    replaced: Vec<PathBuf>,
}

/// Sorts `list` into the files still to scan, those skipped because `known` has
/// the same path with the same key and end (`scan_known`), and the identical
/// copies skipped: files at a path `known` doesn't have that are a queued demo,
/// or another file in this scan (`scan_copies`). A whole demo over or beside a
/// copy of it cut off before its end is neither (#2059). Only a file's key
/// (size and first 64 KB) is read and, where it fits, the last 64 KB, and where
/// that fits too the demo, once (`whole`). That still takes seconds over a
/// folder of hundreds of demos on a cold disk, so `on_key(done, total)` reports
/// each file once all of it was read. `cancelled` is asked before each file is
/// looked at (#1992): a stop ends the step after the file being read and
/// returns `None`, so a Cancel Scan click never waits for the whole folder.
fn skip_known(
    list: Vec<PathBuf>,
    known: &[QueuedDemo],
    whole: &mut WholeFiles<'_>,
    cancelled: &dyn Fn() -> bool,
    on_key: &mut dyn FnMut(u32, u32),
) -> Option<SortedFiles> {
    let known_by_path: std::collections::HashMap<String, &QueuedDemo> = known
        .iter()
        .map(|k| (same_path_key(&k.demo.path), k))
        .collect();
    let queued_at = |path: &Path| {
        known_by_path
            .get(&same_path_key(&path.to_string_lossy()))
            .copied()
    };

    let total = list.len() as u32;
    let mut entries: Vec<(PathBuf, Option<String>, Option<QueuedFile>)> =
        Vec::with_capacity(list.len());
    // A row an older Studio scanned, whose end nothing says, may be of a file
    // it misread (`scan_version.js`): one with its key is read, and the page
    // tells whether it is a copy (demo_copies.js).
    let rows = known
        .iter()
        .map(|k| (&k.demo, k.outdated && k.demo.file_tail.is_none()));
    let mut files = crate::scan_copies::ScannedFiles::beside(rows, whole);
    for (i, path) in list.into_iter().enumerate() {
        if cancelled() {
            return None;
        }
        let key = demo_file_key(&path);
        // A queued path that changed on disk is a rescan, never a copy.
        let row = queued_at(&path);
        let queued = row.map(|row| row.look_at(&path, key.as_deref()));
        if let Some(key) = &key {
            match (row, &queued) {
                (Some(row), Some(now)) => {
                    let unchanged = matches!(now, QueuedFile::Unchanged { .. });
                    files.add_row(&row.demo, &path, key, unchanged);
                }
                _ => files.add_new(&path, key),
            }
        }
        on_key(i as u32 + 1, total);
        entries.push((path, key, queued));
    }
    // Stopped in the last file, which then tells nothing.
    if cancelled() {
        return None;
    }
    let found = files.into_copies();
    let mut identical = found.of;

    let mut sorted = SortedFiles {
        differing: found.differing,
        ..SortedFiles::default()
    };
    for (path, key, queued) in entries {
        match queued {
            Some(QueuedFile::Unchanged { end_to_save }) => {
                sorted.unchanged += 1;
                if let (Some(end), Some(queued)) = (end_to_save, queued_at(&path)) {
                    sorted.file_tails.push(KnownDemo {
                        file_tail: Some(end),
                        ..queued.demo.clone()
                    });
                }
                continue;
            }
            Some(QueuedFile::Scan { past_cache }) => {
                if past_cache {
                    sorted.replaced.push(path.clone());
                }
                sorted.to_scan.push(path);
                sorted.keys.push(key);
                continue;
            }
            None => {}
        }
        let path_text = path.to_string_lossy().into_owned();
        // The original an in-place convert kept beside its converted demo
        // (#1553) is that recording again: a copy, never a second demo.
        if let Some(p) = native::patch::protocol47_files::kept::converted_partner(&path) {
            let same_as = p.to_string_lossy().into_owned();
            let partner_queued = known_by_path.contains_key(&same_path_key(&same_as));
            sorted.copies.push(ScanCopy {
                path: path_text,
                same_as,
                queued: partner_queued,
                kept_original: true,
            });
            continue;
        }
        if let Some(copy) = identical.remove(path.as_path()) {
            sorted.copies.push(ScanCopy {
                path: path_text,
                same_as: copy.same_as,
                queued: copy.queued,
                kept_original: false,
            });
            continue;
        }
        sorted.to_scan.push(path);
        sorted.keys.push(key);
    }
    Some(sorted)
}

/// Ends a scan stopped before any demo was parsed: sends the scan's last
/// `Cancelled` progress event and returns the empty outcome (nothing added).
fn end_cancelled_before_parse(
    events: &crate::scan_events::ScanEvents,
    cap: ScanCap,
) -> ScanOutcome {
    events.emit(serde_json::json!({
        "scanned": 0,
        "found": 0,
        "status": "Cancelled",
        "cancelled": true,
        "unchanged": 0,
        "skipped": [],
    }));
    ScanOutcome {
        demos: Vec::new(),
        unchanged: 0,
        copies: Vec::new(),
        differing: Vec::new(),
        file_tails: Vec::new(),
        cancelled: true,
        cached: 0,
        not_cached: 0,
        not_cached_ms: 0,
        full_reads: 0,
        full_read_bytes: 0,
        skipped: 0,
        test_demos: 0,
        cap,
    }
}

/// The paths in `paths` that do not exist on disk, in the order given.
fn missing_scan_paths(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| !std::path::Path::new(p).exists())
        .cloned()
        .collect()
}

/// Why the scan could not use `path`, in plain words, from the file itself
/// rather than the scanner's error text: shorter than a demo header, a header
/// that isn't `HLDEMO`, or a good header on a demo that fails to parse later.
/// A failure to open or read the file at all (`Failed to read file: ...`,
/// e.g. access denied) is already readable and passes through as `reason`.
fn plain_scan_failure(path: &Path, reason: &str) -> String {
    // Already readable: the file could not be opened at all, or the (never
    // firing, #247) HLTV guard refused it.
    if reason.starts_with("Failed to read file") || reason.starts_with("Unsupported HLTV") {
        return reason.to_string();
    }
    let mut head = [0u8; 8];
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if len < native::patch::DEMO_HEADER_SIZE as u64 {
        return crate::messages::SCAN_FAIL_TOO_SHORT.to_string();
    }
    let read_ok = std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
        .is_ok();
    if !read_ok {
        return reason.to_string();
    }
    if &head != b"HLDEMO\0\0" {
        return crate::messages::SCAN_FAIL_NOT_A_DEMO.to_string();
    }
    crate::messages::SCAN_FAIL_CORRUPT.to_string()
}

/// The final `scan_progress` event's `skipped` list: `{name, reason}` per demo
/// the scan could not read, in file-name order (workers finish out of order).
fn skipped_demo_rows(mut skipped: Vec<(usize, String, String)>) -> Vec<serde_json::Value> {
    skipped.sort_by_key(|(idx, _, _)| *idx);
    skipped
        .into_iter()
        .map(|(_, name, reason)| serde_json::json!({ "name": name, "reason": reason }))
        .collect()
}

/// How a scan reads its demos.
pub struct ScanOptions {
    /// Demos read at once.
    pub workers: usize,
    /// Off reads only each folder's own demos (#531).
    pub include_subfolders: bool,
    /// The game's maps, which tell a wallshot from a corner shot (#621).
    pub maps: WallMaps,
}

pub async fn scan_directory_impl(
    events: crate::scan_events::ScanEvents,
    is_scanning: Arc<std::sync::atomic::AtomicBool>,
    stop_requested: Arc<std::sync::atomic::AtomicU64>,
    paths: Vec<String>,
    known: Vec<QueuedDemo>,
    options: ScanOptions,
) -> Result<ScanOutcome, String> {
    let ScanOptions {
        workers,
        include_subfolders,
        maps,
    } = options;
    // ── Reset state flags ─────────────────────────────────────────────────────
    // Cancel names a scan by id (#1737): this scan stops when its own id was
    // asked to, so a click meant for another scan cannot stop it.
    let scan_id = events.scan_id();
    let cancel_token = move || crate::scan_cmd::stop_asked(&stop_requested, scan_id);
    is_scanning.store(true, std::sync::atomic::Ordering::SeqCst);

    let is_scanning_end = Arc::clone(&is_scanning);

    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        use native::patch::scan_demo_for_highlights_with_analysis;

        let mut list = Vec::new();
        let mut dir_stack = Vec::new();

        // A picked folder deleted since the picker last saw it used to scan to
        // "0 demos found" with no reason given (#432).
        let missing = missing_scan_paths(&paths);
        if !missing.is_empty() {
            if missing.len() == paths.len() {
                return Err(crate::messages::scan_path_not_found(&missing[0]));
            }
            log_markdown(&crate::messages::scan::skipped_missing_paths(
                missing.join(", "),
            ));
        }

        // ── Phase 1: collect all .dem file paths ─────────────────────────────
        for path_str in paths {
            let path_buf = PathBuf::from(path_str);
            if path_buf.is_dir() {
                dir_stack.push(path_buf);
            } else if path_buf.is_file()
                && path_buf
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dem"))
            {
                let insert_idx = list
                    .binary_search_by(|p: &PathBuf| {
                        p.file_name()
                            .unwrap_or_default()
                            .cmp(path_buf.file_name().unwrap_or_default())
                    })
                    .unwrap_or_else(|pos| pos);
                list.insert(insert_idx, path_buf);
            }
        }

        // A whole drive takes a minute or more to list (#843): say how far
        // it got, at most one line per ~33 ms, the first at once.
        let listing_started = std::time::Instant::now();
        let last_listing_emit = std::sync::atomic::AtomicU32::new(u32::MAX);
        let listing = list_scan_demos(
            &dir_stack,
            include_subfolders,
            &mut list,
            &cancel_token,
            &mut |folders, demos| {
                let now_ms = listing_started
                    .elapsed()
                    .as_millis()
                    .min(u32::MAX as u128 - 1) as u32;
                if !progress_emit_due(&last_listing_emit, now_ms) {
                    return;
                }
                events.emit(serde_json::json!({
                    "scanned": 0,
                    "found": 0,
                    "status": listing_status_line(folders, demos),
                    "cancelled": false,
                    "listing": true,
                    "folders": folders,
                    "demos": demos,
                }));
            },
        );
        let cap = listing.cap;
        if cap.hit() {
            log_markdown(&crate::messages::scan::stopped_short(&cap));
        }
        if listing.test_demos > 0 {
            log_markdown(&native::messages::test_demos::left_out(
                listing.test_demos as usize,
                "the scan",
            ));
        }
        if !listing.listed {
            // Cancelled while listing: nothing is parsed, nothing added.
            log_markdown(crate::messages::scan::CANCELLED_WHILE_LISTING);
            return Ok(end_cancelled_before_parse(&events, cap));
        }

        // Demos already in the queue and unchanged on disk are not parsed
        // again: re-adding a folder to pick up one new demo used to re-parse
        // every demo in it, 5-10 s each.
        let keying_started = std::time::Instant::now();
        let last_keying_emit = std::sync::atomic::AtomicU32::new(u32::MAX);
        let total = list.len() as u32;
        let keyed = std::cell::Cell::new(0);
        let emit_keying = |status: String| {
            events.emit(serde_json::json!({
                "scanned": 0,
                "found": 0,
                "status": status,
                "cancelled": false,
                "keying": true,
                "keyed": keyed.get(),
                "total": total,
            }));
        };
        // Not throttled: one line for each demo read whole.
        let mut whole = WholeFiles::new(crate::audit_manager::key_cache_file(), &cancel_token)
            .telling(Box::new(|path| {
                emit_keying(whole_read_status_line(keyed.get(), total, path));
            }));
        let sorted = skip_known(
            list,
            &known,
            &mut whole,
            &cancel_token,
            &mut |done, total| {
                keyed.set(done);
                let now_ms = keying_started
                    .elapsed()
                    .as_millis()
                    .min(u32::MAX as u128 - 1) as u32;
                if done < total && !progress_emit_due(&last_keying_emit, now_ms) {
                    return;
                }
                emit_keying(keying_status_line(done, total));
            },
        );
        whole.finish();
        let Some(sorted) = sorted else {
            // Cancelled while checking which demos are queued (#1992).
            log_markdown(crate::messages::scan::CANCELLED_WHILE_CHECKING_NEW);
            return Ok(end_cancelled_before_parse(&events, cap));
        };
        let SortedFiles {
            to_scan: list,
            keys: file_keys,
            unchanged,
            file_tails,
            copies,
            differing,
            replaced,
        } = sorted;
        let cache_root = native::analyzer_cache_root();
        // The cache tells files apart by size and modified time, which a copy
        // put over a demo can share with it (#1972): read these in full.
        for path in &replaced {
            ::analysis::cache::forget(&cache_root, path);
        }
        if !replaced.is_empty() {
            log_markdown(&crate::messages::scan::replaced_demos(replaced.len()));
        }

        let total_files = list.len() as u32;

        // ── Phase 2: parse each .dem file, up to `workers` at once ───
        // `list` is already sorted by filename (Phase 1's binary-search
        // insert), so each worker writes its result into a pre-sized slot at
        // its own original index -- the output comes out in sorted order for
        // free, with no re-sort needed once concurrent workers finish out of
        // order.
        //
        // The work goes in another order (#687): the demos the analyzer cache
        // has first, so the count jumps to "cached of total" at once, then
        // the parses largest first, so no worker idles behind one big demo at
        // the end.
        let total = list.len();
        let plan = ::analysis::cache::WorkPlan::new(&cache_root, &list);
        let cached = plan.cached() as u32;
        let bytes_to_parse = plan.bytes_to_parse();
        let parsed = std::sync::atomic::AtomicU32::new(0);
        let bytes_parsed = std::sync::atomic::AtomicU64::new(0);
        let full_reads = std::sync::atomic::AtomicU32::new(0);
        let full_read_bytes = std::sync::atomic::AtomicU64::new(0);
        // When the first demo without a current cache entry started.
        let first_parse: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let slots: Mutex<Vec<Option<SerializedDemo>>> =
            Mutex::new((0..total).map(|_| None).collect());
        let next_index = std::sync::atomic::AtomicUsize::new(0);
        // Completed-count progress rather than positional index -- same
        // reason the patch loop's `capture_status` event uses one: files
        // finish out of order once scanned concurrently.
        let completed = std::sync::atomic::AtomicU32::new(0);
        let found = std::sync::atomic::AtomicU32::new(0);
        // Demos that could not be read, as (index, file name, reason). They
        // used to vanish from the queue with no explanation (#23).
        let skipped: Mutex<Vec<(usize, String, String)>> = Mutex::new(Vec::new());
        // The demos read, for the memory of the ones Studio has opened (#1584).
        let known_before = KnownDemos::load(&native::known_demos::store_file());
        let opened: Mutex<Vec<Opened>> = Mutex::new(Vec::new());
        // Indices being parsed right now, so every progress line names a demo
        // still in flight rather than one that just finished (#433).
        let in_flight: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        // ~33 ms telemetry throttle (CLAUDE.md), as ms since the scan began.
        // Starts at u32::MAX so the first line always goes out. `force` skips
        // it for the lines a count must not wait on: the end of the cached
        // batch and each parse's end.
        let scan_started = std::time::Instant::now();
        let last_emit_ms = std::sync::atomic::AtomicU32::new(u32::MAX);
        let emit_progress = |done: u32, current: Option<&str>, force: bool| {
            let now_ms = scan_started.elapsed().as_millis().min(u32::MAX as u128 - 1) as u32;
            if force {
                last_emit_ms.store(now_ms, std::sync::atomic::Ordering::Relaxed);
            } else if !progress_emit_due(&last_emit_ms, now_ms) {
                return;
            }
            events.emit(serde_json::json!({
                "scanned": done,
                "found": found.load(std::sync::atomic::Ordering::Relaxed),
                "status": scan_status_line(done, total_files, cached, current),
                "cancelled": false,
                "total": total_files,
                "cached": cached,
                "parsed": parsed.load(std::sync::atomic::Ordering::Relaxed),
                "bytes_to_parse": bytes_to_parse,
                "bytes_parsed": bytes_parsed.load(std::sync::atomic::Ordering::Relaxed),
            }));
        };
        std::thread::scope(|scope| {
            let worker_count = scan_worker_count(workers, total);
            for _ in 0..worker_count {
                let cancel_token = &cancel_token;
                let list = &list;
                let file_keys = &file_keys;
                let slots = &slots;
                let next_index = &next_index;
                let completed = &completed;
                let found = &found;
                let skipped = &skipped;
                let (known_before, opened) = (&known_before, &opened);
                let in_flight = &in_flight;
                let emit_progress = &emit_progress;
                let plan = &plan;
                let cache_root = &cache_root;
                let maps = &maps;
                let parsed = &parsed;
                let bytes_parsed = &bytes_parsed;
                let full_reads = &full_reads;
                let full_read_bytes = &full_read_bytes;
                let first_parse = &first_parse;
                let file_name_at = move |i: usize| {
                    list[i]
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()
                };
                scope.spawn(move || {
                    loop {
                        // Honour cancellation before starting the next parse
                        // (I/O can be slow) -- a parse already in flight is not
                        // interrupted, same blind spot the patch loop's
                        // decal-flush pass has (#193).
                        if cancel_token() {
                            break;
                        }
                        let Some(&idx) = plan
                            .order
                            .get(next_index.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                        else {
                            break;
                        };
                        let file = &list[idx];
                        let file_name = file
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        // Sent when a demo starts too, not only when one finishes:
                        // before #433 a one-demo folder showed a bare "Scanning..."
                        // for the whole parse, since its first finish was its last.
                        // The first of these also carries the total (`0 / N`).
                        lock_or_recover(in_flight).push(idx);
                        emit_progress(
                            completed.load(std::sync::atomic::Ordering::Relaxed),
                            Some(&file_name),
                            false,
                        );

                        if !plan.fresh[idx] {
                            first_parse.get_or_init(std::time::Instant::now);
                            if ::analysis::cache::is_full_read(cache_root, file) {
                                full_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                full_read_bytes.fetch_add(
                                    plan.sizes[idx],
                                    std::sync::atomic::Ordering::Relaxed,
                                );
                            }
                        }
                        let end = EndBeforeParse::read(file);
                        let scanned = scan_demo_for_highlights_with_analysis(file);
                        if let Err(reason) = &scanned {
                            log_markdown(&crate::messages::scan::skipped_demo(
                                file.display(),
                                reason,
                            ));
                            lock_or_recover(skipped).push((
                                idx,
                                file_name.clone(),
                                plain_scan_failure(file, reason),
                            ));
                        }
                        // The scan's analysis is already cached:
                        // `scan_demo_for_highlights_with_analysis` reads it
                        // through `run_analyzer_cached`, which saves a parse
                        // under the stamp the file had before it was read
                        // (#1971).
                        let serialized = scanned.ok().map(|(highlights, analysis)| {
                            serialized_demo(
                                file,
                                file_name.clone(),
                                FileIdentity {
                                    key: file_keys[idx].clone(),
                                    tail: end.after_parse(file),
                                },
                                highlights,
                                &analysis,
                                maps,
                            )
                        });

                        if let Some(demo) = &serialized {
                            // Read before the lock: the workers share it.
                            let read = known_before.opened(file, scanned_as(demo));
                            lock_or_recover(opened).extend(read);
                            found.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        lock_or_recover(slots)[idx] = serialized;

                        let was_cached = plan.fresh[idx];
                        if !was_cached {
                            parsed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            bytes_parsed
                                .fetch_add(plan.sizes[idx], std::sync::atomic::Ordering::Relaxed);
                        }
                        let done = completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                        let still_running = {
                            let mut running = lock_or_recover(in_flight);
                            running.retain(|&i| i != idx);
                            running.first().copied()
                        };
                        let current = still_running.map(file_name_at);
                        // A parse takes seconds, so each one reports; so does
                        // the last cached demo, which the throttle could
                        // otherwise hold back until the first parse ends.
                        emit_progress(done, current.as_deref(), !was_cached || done == cached);
                    }
                });
            }
        });

        remember_scanned(opened.into_inner().unwrap_or_else(|p| p.into_inner()));
        let results: Vec<SerializedDemo> = slots
            .into_inner()
            .unwrap_or_else(|p| p.into_inner())
            .into_iter()
            .flatten()
            .collect();
        let was_cancelled = cancel_token();
        let skipped = skipped_demo_rows(skipped.into_inner().unwrap_or_else(|p| p.into_inner()));
        let skipped_count = skipped.len() as u32;

        // ── Final progress event (complete or cancelled) ────────────────────
        events.emit(serde_json::json!({
            "scanned": completed.load(std::sync::atomic::Ordering::Relaxed),
            "found": results.len() as u32,
            "status": if was_cancelled { "Cancelled" } else { "Complete" },
            "cancelled": was_cancelled,
            "unchanged": unchanged,
            "skipped": skipped
        }));

        Ok(ScanOutcome {
            demos: results,
            unchanged,
            copies,
            differing,
            file_tails,
            cancelled: was_cancelled,
            cached,
            not_cached: parsed.load(std::sync::atomic::Ordering::Relaxed),
            not_cached_ms: first_parse
                .get()
                .map_or(0, |t| t.elapsed().as_millis() as u64),
            full_reads: full_reads.load(std::sync::atomic::Ordering::Relaxed),
            full_read_bytes: full_read_bytes.load(std::sync::atomic::Ordering::Relaxed),
            skipped: skipped_count,
            test_demos: listing.test_demos,
            cap,
        })
    }))
    .await;

    is_scanning_end.store(false, std::sync::atomic::Ordering::SeqCst);
    result
}

#[cfg(test)]
#[path = "scan_manager_tests.rs"]
mod tests;
