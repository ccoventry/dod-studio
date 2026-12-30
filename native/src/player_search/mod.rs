//! Find by Player (#2061): every demo under some folders that a player is
//! in, as the POV recorder, in an HLTV demo, or in someone else's POV demo.
//!
//! A search runs in three steps, each reported as progress:
//!
//! 1. **Listing**: the folders are walked for demos (`sys::folder_walk`,
//!    system folders skipped, junctions never entered). A folder that isn't
//!    there (an unplugged drive) is named in the outcome, not walked.
//! 2. **Keying**: each demo's key (size and the hash of its first 64 KB) and
//!    how it ends (`DemoEnd`), from the cache when the file is unchanged, else
//!    two 64 KB reads, or more of a file that ends in zeros. Copies of one
//!    demo share both and are read once; the search says how many it skipped.
//!    A copy damaged after its start has another end, so it is a demo of its
//!    own (#1972). A demo whose data is only in the cloud (`sys::cloud_file`)
//!    is left out unless the request allows reading those, since reading one
//!    downloads it.
//! 3. **Reading**: each key the cache has no roster for is read once
//!    ([`roster::read_roster`]), a few demos at a time, its bytes counted,
//!    from a copy on this PC when there is one; a demo whose every copy is
//!    only in the cloud is left out as in step 2.
//!
//! Then each roster is matched ([`matching::find_match`]), the matches of one
//! recording at other lengths become one ([`other_lengths`], #2075), the
//! rows of one match are put next to each other ([`same_match`], #2119), and
//! the cache is saved ([`roster_cache`]). Nothing here writes outside the cache file, and
//! the Demo Auditor can reuse it all if it becomes the demo-library home.

pub mod matching;
pub mod other_lengths;
pub mod recording;
pub mod roster;
pub mod roster_cache;
pub mod same_match;

use lock_recover::lock_or_recover;
use matching::{MatchKind, PlayerQuery};
use roster::{DemoType, Roster};
use roster_cache::{FileEnd, RosterCache, key_and_end, roster_key};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Instant;

use crate::sys::folder_walk::{Step, Walker};
use crate::utils::demo_hasher::{DemoEnd, demo_key_text};
use hl_demo_auditor::test_demos::TestDemoFilter;

/// Progress reports at most this often, as CLAUDE.md asks of every
/// background job.
const REPORT_EVERY_MS: u32 = 33;
/// Demos read at once. Reading is mostly waiting on the disk; a few at a time
/// keep an SSD busy without thrashing a hard disk much.
const READ_WORKERS: usize = 4;
/// Unreadable demos named in the outcome; the rest are only counted.
const UNREADABLE_NAMED: usize = 5;

/// What to search for, where.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub folders: Vec<PathBuf>,
    pub query: PlayerQuery,
    /// The kinds of match to list.
    pub kinds: Vec<MatchKind>,
    /// Read demos whose data is only in the cloud (downloads each).
    #[serde(default)]
    pub read_cloud_only: bool,
}

/// The step a search is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchStep {
    #[default]
    Listing,
    Keying,
    Reading,
}

/// A progress report. `done` of `total` count demos in Keying and Reading;
/// Reading also counts bytes, which is what its bar shows.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchProgress {
    pub step: SearchStep,
    /// Demos the listing has found so far.
    pub demos_found: usize,
    pub done: usize,
    pub total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

/// One demo the player is in.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoMatch {
    /// The copy shown: the first by path.
    pub path: String,
    /// The other copies of the same demo found under the folders.
    pub copies: Vec<String>,
    /// The demo key's text, as projects save it (`file_key`).
    pub key: String,
    /// How the file ends, as projects save it (`file_tail`), when known.
    pub end: Option<String>,
    pub kind: MatchKind,
    pub demo_type: DemoType,
    pub map: String,
    /// Every map the demo signs on to, in order.
    pub maps: Vec<String>,
    pub length_secs: Option<f32>,
    /// The POV demo's recorder, by their last name in it.
    pub recorder_name: Option<String>,
    /// The recorder's SteamID64, when the demo has one: how the queue's
    /// `recorder_id` reads for a Steam player.
    pub recorder_id: Option<String>,
    /// Every name the recorder had in the demo; a Split Maps piece carries
    /// the one they had in its own map.
    pub recorder_names: Vec<String>,
    /// The HLTV demo's proxy name.
    pub hltv_name: Option<String>,
    /// The name the player searched for last had in the demo.
    pub player_name: String,
    /// Other files of the same recording at another length (a trim, a cut, a
    /// repaired copy, a Split Maps first piece), longest first (#2075).
    pub other_lengths: Vec<OtherLength>,
    /// The number of the match this row is a recording of, shared by every
    /// row of that match and counted from 1 in the order shown; `None` when
    /// no other row is of its match ([`same_match`], #2119).
    pub same_match: Option<usize>,
}

/// A file of a listed recording at another length than the one shown.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherLength {
    pub path: String,
    /// Its own exact copies.
    pub copies: Vec<String>,
    /// Its demo key's text, as projects save it (`file_key`).
    pub key: String,
    /// How it ends, as [`DemoMatch::end`].
    pub end: Option<String>,
    pub length_secs: Option<f32>,
}

/// How a search went.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOutcome {
    pub matches: Vec<DemoMatch>,
    /// Demo files the listing found.
    pub demos_found: usize,
    /// Test-made demos the listing left out (`hl_demo_auditor::test_demos`).
    pub test_demos: usize,
    /// Files skipped as copies of another found demo (same key and end).
    pub copies_skipped: usize,
    /// Demos whose roster came from the cache.
    pub from_cache: usize,
    /// Demos read in this search.
    pub read_now: usize,
    /// Demos whose cached roster (from an older version) had only its start
    /// read in this search, for its recording key (#2075) and server (#2119); also counted in
    /// `from_cache`.
    pub starts_read: usize,
    /// Demos whose recording key could not be read in this search (a drive
    /// gone, a file locked): their start is tried again next search.
    pub starts_unread: usize,
    /// The first of those, its path and the error.
    pub first_start_error: Option<String>,
    /// Demo files left out because their data is only in the cloud. Files,
    /// not demos: copies of a cloud file nobody keyed can't be told apart
    /// without downloading them.
    pub in_cloud: usize,
    /// Demos that could not be read, and the first few of them.
    pub unreadable: usize,
    pub unreadable_examples: Vec<String>,
    /// Search folders that were not there (an unplugged drive, a renamed
    /// folder) or could not be opened (access denied): not searched, and
    /// their cache entries kept.
    pub folders_not_found: Vec<String>,
    pub cancelled: bool,
    pub elapsed_ms: u64,
}

/// Runs a search; see the module doc. `on_progress` is called from several
/// threads, at most every [`REPORT_EVERY_MS`], at each step's start and at
/// its end. `cancel` stops it between demos (and between a big demo's
/// chunks); the outcome then lists what was matched so far. Reads and writes
/// `cache_file`; logs the streaming cloud drives whose demos it met.
pub fn search(
    request: &SearchRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(&SearchProgress) + Sync),
) -> SearchOutcome {
    let cloud = Mutex::new(crate::sys::cloud_file::CloudCheck::new());
    let online_only = |path: &Path| lock_or_recover(&cloud).is_online_only(path);
    let outcome = search_with(request, cache_file, cancel, on_progress, &online_only);
    lock_or_recover(&cloud).log_drives_met();
    outcome
}

/// [`search`] with the "is this file only in the cloud" check given.
fn search_with(
    request: &SearchRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(&SearchProgress) + Sync),
    online_only: &(dyn Fn(&Path) -> bool + Sync),
) -> SearchOutcome {
    let started = Instant::now();
    let mut run = SearchRun {
        cache: RosterCache::load(cache_file),
        cancel,
        reporter: Reporter::new(on_progress),
        outcome: SearchOutcome::default(),
        read_cloud_only: request.read_cloud_only,
        online_only,
    };

    let listing = run.list_demos(&request.folders);
    let mut keyed = run.key_demos(&listing.demos);
    run.settle_unknown_ends(&mut keyed);
    let groups = group_by_key(&keyed);
    run.outcome.copies_skipped = keyed.len() - groups.len();
    run.read_missing_rosters(&groups);
    run.outcome.matches = match_groups(&groups, &run.cache, request, cancel);
    run.forget_moved_demos(&listing);

    // Only a cache: a failed save costs the next search time, nothing else.
    if let Err(e) = run.cache.save(cache_file) {
        crate::log_markdown(&crate::messages::player_search::cache_not_saved(
            &cache_file.display(),
            &e,
        ));
    }
    let mut outcome = run.outcome;
    outcome.cancelled = cancel.load(Ordering::Acquire);
    outcome.elapsed_ms = started.elapsed().as_millis() as u64;
    outcome
}

/// What a search's stages share: the cache they read and fill, the cancel
/// flag, the progress, the outcome they add to, and the cloud rule.
struct SearchRun<'a> {
    cache: RosterCache,
    cancel: &'a AtomicBool,
    reporter: Reporter<'a>,
    outcome: SearchOutcome,
    read_cloud_only: bool,
    online_only: &'a (dyn Fn(&Path) -> bool + Sync),
}

/// What the listing found.
struct Listing {
    /// Every demo, each path once, sorted.
    demos: Vec<PathBuf>,
    /// The search folders that were there and were walked.
    listed_roots: Vec<PathBuf>,
    /// Whether the walk finished (not cancelled).
    complete: bool,
}

/// A demo and its key.
struct Keyed {
    path: PathBuf,
    /// Its [`roster_key`]: the demo key, and its end when known.
    key: String,
    size: u64,
    /// Where the zeros it ends in begin (`DemoEnd::zeros_from`).
    zeros_from: Option<u64>,
}

impl Keyed {
    /// The demo at `path`, `size` bytes, with `key`, that ends as `end`.
    fn new(path: PathBuf, size: u64, key: &str, end: Option<&FileEnd>) -> Self {
        Self {
            path,
            key: roster_key(key, end.map(|end| end.text.as_str())),
            size,
            zeros_from: end.and_then(|end| end.zeros_from),
        }
    }
}

impl SearchRun<'_> {
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    /// Walks the folders that can be listed for demos; one that isn't there
    /// or can't be opened is named in the outcome and not walked.
    fn list_demos(&mut self, folders: &[PathBuf]) -> Listing {
        self.reporter.begin(SearchStep::Listing, 0, 0);
        let (listed_roots, missing) = usable_roots(folders, |f| std::fs::read_dir(f).is_ok());
        self.outcome.folders_not_found = missing.iter().map(|f| f.display().to_string()).collect();
        let mut seen = HashSet::new();
        let mut demos = Vec::new();
        let test_filter = TestDemoFilter::saved(&listed_roots);
        let mut test_demos = HashSet::new();
        let (cancel, reporter) = (self.cancel, &self.reporter);
        let walk = Walker::new()
            .skip_system_folders()
            .walk_roots(&listed_roots, &mut |found| {
                if cancel.load(Ordering::Acquire) {
                    return Step::Stop;
                }
                if !found.is_demo() {
                    return Step::Enter;
                }
                let key = hl_demo_auditor::comparable_path(&found.path);
                if test_filter.hides(&found.path) {
                    test_demos.insert(key);
                } else if seen.insert(key) {
                    demos.push(found.path.clone());
                    reporter.update(|s| s.demos_found += 1);
                }
                Step::Enter
            });
        demos.sort();
        // A protocol-47 original kept beside its converted demo is the same
        // recording under the converted name (#1553).
        let (demos, _kept) = crate::patch::protocol47_files::kept::without_kept_originals(demos);
        self.outcome.demos_found = demos.len();
        // Not one listed after all, through a test folder that was picked.
        self.outcome.test_demos = test_demos.difference(&seen).count();
        self.reporter.end_step();
        Listing {
            demos,
            listed_roots,
            complete: walk.complete,
        }
    }

    /// Each demo's key and end: from the cache when unchanged, else read (and
    /// cached). Cloud-only demos are counted and left out unless
    /// `read_cloud_only`; unreadable ones are counted. A demo an older cache
    /// has a key but no end for is read for its end, or goes by its key alone
    /// when it can't be read or is only in the cloud: an end isn't worth the
    /// download.
    fn key_demos(&mut self, demos: &[PathBuf]) -> Vec<Keyed> {
        self.reporter.begin(SearchStep::Keying, demos.len(), 0);
        let mut keyed = Vec::with_capacity(demos.len());
        let mut to_read = Vec::new();
        for path in demos {
            let Some(stamp) = hl_demo_auditor::stamp(path) else {
                self.note_unreadable(path);
                self.reporter.update(|s| s.done += 1);
                continue;
            };
            let cached = self.cache.key_of(path, stamp);
            let known = cached.map(|(key, end)| Keyed::new(path.clone(), stamp.size, key, end));
            let has_end = cached.is_some_and(|(_, end)| end.is_some());
            let may_download = self.read_cloud_only && known.is_none();
            if !has_end && (may_download || !(self.online_only)(path)) {
                to_read.push((path.clone(), stamp, known));
                continue;
            }
            match known {
                Some(known) => {
                    keyed.push(known);
                    self.cache.note_spelling(path);
                }
                None => self.outcome.in_cloud += 1,
            }
            self.reporter.update(|s| s.done += 1);
        }
        let reporter = &self.reporter;
        let read = for_each_parallel(&to_read, self.cancel, |(path, ..)| {
            let key = demo_key_text(path).map(|key| (key, DemoEnd::of(path)));
            reporter.update(|s| s.done += 1);
            key
        });
        for ((path, stamp, known), key) in to_read.into_iter().zip(read) {
            match (key, known) {
                (Some(Some((key, end))), _) => {
                    let end = end.as_ref().map(FileEnd::from);
                    self.cache.put_key(&path, stamp, &key, end.clone());
                    keyed.push(Keyed::new(path, stamp.size, &key, end.as_ref()));
                }
                (_, Some(known)) => keyed.push(known),
                (Some(None), None) => self.note_unreadable(&path),
                (None, None) => {} // cancelled before it was read
            }
        }
        self.reporter.end_step();
        keyed
    }

    /// Settles what isn't known of an end: a file without one (only in the
    /// cloud, say) counts as a copy of the first demo with its key, and a
    /// roster an older cache has under a key alone is kept for the demo it is
    /// surely of ([`RosterCache::carry_rosters`]). Any other demo is read
    /// again.
    fn settle_unknown_ends(&mut self, keyed: &mut [Keyed]) {
        let mut known: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for demo in keyed.iter() {
            if let (key, Some(_)) = key_and_end(&demo.key) {
                let demos = known.entry(key.to_owned()).or_default();
                demos.insert(demo.key.clone());
            }
        }
        for demo in keyed.iter_mut() {
            if let Some(first) = known.get(&demo.key).and_then(BTreeSet::first) {
                demo.key.clone_from(first);
            }
        }
        self.cache.carry_rosters();
    }

    fn note_unreadable(&mut self, path: &Path) {
        self.outcome.unreadable += 1;
        if self.outcome.unreadable_examples.len() < UNREADABLE_NAMED {
            self.outcome
                .unreadable_examples
                .push(path.display().to_string());
        }
    }

    /// Reads the roster of each demo the cache lacks, from its first copy that
    /// reads ([`copies_to_read`]: local copies first), and caches it; a key
    /// whose roster lacks only what its start gives (a version 2 or 3 cache) has just
    /// its start read for it ([`recording`]). A key whose every copy is only
    /// in the cloud is counted in `in_cloud` and not read, unless
    /// `read_cloud_only`.
    fn read_missing_rosters(&mut self, groups: &BTreeMap<&str, Vec<&Keyed>>) {
        let missing: Vec<(&str, &Vec<&Keyed>, Read)> = groups
            .iter()
            .filter_map(|(key, copies)| {
                let read = if self.cache.needs_read(key) {
                    Read::Whole
                } else if self.cache.needs_recording(key) {
                    Read::Start
                } else {
                    return None;
                };
                Some((*key, copies, read))
            })
            .collect();
        self.outcome.from_cache = groups.len() - missing.len();
        let mut to_read: Vec<(&str, Vec<&Keyed>, Read)> = Vec::with_capacity(missing.len());
        for (key, copies, read) in missing {
            let readable = copies_to_read(copies, self.read_cloud_only, self.online_only);
            if readable.is_empty() {
                if self.cache.roster(key).is_some() {
                    // An older roster with every copy in the cloud: kept as
                    // it was, without what it lacks.
                    self.outcome.from_cache += 1;
                } else {
                    self.outcome.in_cloud += copies.len();
                }
            } else {
                to_read.push((key, readable, read));
            }
        }
        let bytes_total = to_read
            .iter()
            .map(|(_, c, read)| read.bytes(c[0].size))
            .sum();
        self.reporter
            .begin(SearchStep::Reading, to_read.len(), bytes_total);
        let (cancel, reporter) = (self.cancel, &self.reporter);
        let results = for_each_parallel(&to_read, cancel, |(_, copies, read)| {
            let result = match read {
                Read::Whole => ReadResult::Whole(read_first_readable(copies, cancel)),
                Read::Start => ReadResult::Start(read_first_start(copies)),
            };
            reporter.update(|s| {
                s.done += 1;
                s.bytes_done += read.bytes(copies[0].size);
            });
            result
        });
        for ((key, copies, _), result) in to_read.into_iter().zip(results) {
            match result {
                Some(ReadResult::Whole(Ok(roster))) => {
                    if !roster.recording_read {
                        self.outcome.starts_unread += 1;
                    }
                    self.cache.put_roster(key, roster);
                    self.outcome.read_now += 1;
                }
                Some(ReadResult::Whole(Err(roster::RosterError::Cancelled))) | None => {}
                // An older roster stays in place when its re-read fails (a
                // copy locked or cut off since): the demo is still listed, as
                // before, so it counts as known, not unreadable.
                Some(ReadResult::Whole(Err(_))) if self.cache.roster(key).is_some() => {
                    self.outcome.from_cache += 1
                }
                Some(ReadResult::Whole(Err(_))) => self.note_unreadable(&copies[0].path),
                Some(ReadResult::Start(Ok(start))) => {
                    self.cache.put_start(key, start);
                    self.outcome.from_cache += 1;
                    self.outcome.starts_read += 1;
                }
                // No copy's start read: the roster stays as it was, without
                // a recording key, and its start is tried again next search.
                Some(ReadResult::Start(Err(error))) => {
                    self.outcome.from_cache += 1;
                    self.outcome.starts_unread += 1;
                    self.outcome.first_start_error.get_or_insert(error);
                }
            }
        }
        self.reporter.end_step();
    }

    /// Forgets cached files that are gone from the folders this search
    /// walked. Only after a whole, uncancelled walk, only under the folders
    /// that were there, and only files that no longer exist: a folder that
    /// could not be listed (unplugged, access denied) loses nothing.
    fn forget_moved_demos(&mut self, listing: &Listing) {
        if !listing.complete || self.is_cancelled() {
            return;
        }
        let seen: HashSet<String> = listing
            .demos
            .iter()
            .map(|p| hl_demo_auditor::comparable_path(p))
            .collect();
        self.cache
            .forget_unseen_under(&listing.listed_roots, &seen, Path::exists);
    }
}

/// `folders` split into those `can_list` lists (walked) and the rest (named
/// as not searched): a folder that isn't there, can't be opened, or is a file.
fn usable_roots(
    folders: &[PathBuf],
    can_list: impl Fn(&Path) -> bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    folders.iter().cloned().partition(|f| can_list(f))
}

/// The copies of one demo worth reading, in the order to try them: the ones
/// whose data is on this PC first, then (only with `read_cloud_only`) the
/// cloud-only ones. Empty when every copy is cloud-only and those are not to
/// be read.
fn copies_to_read<'a>(
    copies: &[&'a Keyed],
    read_cloud_only: bool,
    online_only: &dyn Fn(&Path) -> bool,
) -> Vec<&'a Keyed> {
    let (cloud, local): (Vec<&Keyed>, Vec<&Keyed>) =
        copies.iter().copied().partition(|c| online_only(&c.path));
    if read_cloud_only {
        local.into_iter().chain(cloud).collect()
    } else {
        local
    }
}

/// Throttles progress reports shared by worker threads.
struct Reporter<'a> {
    started: Instant,
    last_ms: AtomicU32,
    on_progress: &'a (dyn Fn(&SearchProgress) + Sync),
    state: Mutex<SearchProgress>,
}

impl<'a> Reporter<'a> {
    fn new(on_progress: &'a (dyn Fn(&SearchProgress) + Sync)) -> Self {
        Self {
            started: Instant::now(),
            last_ms: AtomicU32::new(0),
            on_progress,
            state: Mutex::new(SearchProgress::default()),
        }
    }

    /// Starts `step` over `total` demos and `bytes_total` bytes, and reports it.
    fn begin(&self, step: SearchStep, total: usize, bytes_total: u64) {
        let snapshot = {
            let mut s = lock_or_recover(&self.state);
            *s = SearchProgress {
                step,
                demos_found: s.demos_found,
                total,
                bytes_total,
                ..SearchProgress::default()
            };
            s.clone()
        };
        (self.on_progress)(&snapshot);
    }

    /// Reports the step as it ends, so its bar reaches where it got to
    /// whatever the throttle dropped.
    fn end_step(&self) {
        let snapshot = lock_or_recover(&self.state).clone();
        (self.on_progress)(&snapshot);
    }

    /// Changes the state with `change`, and reports it when one is due.
    fn update(&self, change: impl FnOnce(&mut SearchProgress)) {
        let snapshot = {
            let mut s = lock_or_recover(&self.state);
            change(&mut s);
            let now = self.started.elapsed().as_millis().min(u32::MAX as u128) as u32;
            let due = now.saturating_sub(self.last_ms.load(Ordering::Relaxed)) >= REPORT_EVERY_MS;
            if due {
                self.last_ms.store(now, Ordering::Relaxed);
            }
            due.then(|| s.clone())
        };
        if let Some(snapshot) = snapshot {
            (self.on_progress)(&snapshot);
        }
    }
}

/// The files by demo ([`Keyed::key`]), each demo's paths sorted.
fn group_by_key(keyed: &[Keyed]) -> BTreeMap<&str, Vec<&Keyed>> {
    let mut groups: BTreeMap<&str, Vec<&Keyed>> = BTreeMap::new();
    for k in keyed {
        groups.entry(k.key.as_str()).or_default().push(k);
    }
    for paths in groups.values_mut() {
        paths.sort_by(|a, b| a.path.cmp(&b.path));
    }
    groups
}

/// The roster of the first of `copies` that reads.
fn read_first_readable(
    copies: &[&Keyed],
    cancel: &AtomicBool,
) -> Result<Roster, roster::RosterError> {
    let mut last = Err(roster::RosterError::NotADemo);
    for copy in copies {
        last = roster::read_roster(&copy.path, cancel);
        if matches!(last, Ok(_) | Err(roster::RosterError::Cancelled)) {
            break;
        }
    }
    last
}

/// How much of a demo the Reading step reads.
#[derive(Clone, Copy)]
enum Read {
    /// The whole file: the roster.
    Whole,
    /// Only its start, for the recording key and server an older roster lacks.
    Start,
}

/// What a start read is counted as on the Reading bar: about where the key
/// ends in most demos (`recording`'s survey: median 65 KB), so a library
/// whose old rosters only need their start read shows a short bar.
const START_READ_BYTES: u64 = 128 * 1024;

impl Read {
    /// The bytes this read counts for a demo of `size` bytes.
    fn bytes(self, size: u64) -> u64 {
        match self {
            Self::Whole => size,
            Self::Start => size.min(START_READ_BYTES),
        }
    }
}

/// A Reading step result: the roster, or the recording key (`None` from a
/// start with none) of the first copy whose start reads, `None` when none
/// did (no copy opened, or each failed mid-read).
enum ReadResult {
    Whole(Result<Roster, roster::RosterError>),
    Start(Result<Option<recording::RecordingStart>, String>),
}

/// What the start of the first of `copies` whose start reads gives (its
/// recording key and server), or the first copy's path and error when none
/// does.
fn read_first_start(copies: &[&Keyed]) -> Result<Option<recording::RecordingStart>, String> {
    let mut first_error = None;
    for copy in copies {
        let read =
            std::fs::File::open(&copy.path).and_then(|mut file| recording::read_start(&mut file));
        match read {
            Ok(start) => return Ok(start),
            Err(e) => {
                first_error.get_or_insert_with(|| format!("{}: {e}", copy.path.display()));
            }
        }
    }
    Err(first_error.unwrap_or_default())
}

/// Each key whose roster holds the player in one of the request's kinds,
/// one recording's files at other lengths folded into its longest match:
/// every file of that recording counts, the player in it or not; the rows
/// of one match next to each other unless `cancel` is set ([`same_match`]).
fn match_groups(
    groups: &BTreeMap<&str, Vec<&Keyed>>,
    cache: &RosterCache,
    request: &SearchRequest,
    cancel: &AtomicBool,
) -> Vec<DemoMatch> {
    let candidates: Vec<other_lengths::Candidate> = groups
        .iter()
        .filter_map(|(key, copies)| {
            let roster = cache.roster(key)?;
            let (file_key, end) = key_and_end(key);
            let found = matching::find_match(roster, &request.query)
                .filter(|(kind, _)| request.kinds.contains(kind))
                .map(|(kind, player)| DemoMatch {
                    path: copies[0].path.display().to_string(),
                    copies: copies[1..]
                        .iter()
                        .map(|c| c.path.display().to_string())
                        .collect(),
                    key: file_key.to_string(),
                    end: end.map(str::to_owned),
                    kind,
                    demo_type: roster.demo_type,
                    map: roster.map.clone(),
                    maps: roster.maps.clone(),
                    length_secs: roster.length_secs,
                    recorder_name: roster.recorder().and_then(|r| r.names.last().cloned()),
                    recorder_id: roster.recorder().and_then(|r| r.steam_id.clone()),
                    recorder_names: roster
                        .recorder()
                        .map(|r| r.names.clone())
                        .unwrap_or_default(),
                    hltv_name: roster.hltv_name.clone(),
                    player_name: player.names.last().cloned().unwrap_or_default(),
                    other_lengths: Vec::new(),
                    same_match: None,
                });
            // A demo the player is not in still counts as another length
            // of a recording they are in (a trim cut before they joined).
            Some(other_lengths::Candidate {
                recording: roster.recording.clone(),
                file: OtherLength {
                    path: copies[0].path.display().to_string(),
                    copies: copies[1..]
                        .iter()
                        .map(|c| c.path.display().to_string())
                        .collect(),
                    key: file_key.to_string(),
                    end: end.map(str::to_owned),
                    length_secs: roster.length_secs,
                },
                // A copy whose end isn't known counts as the others do.
                data_bytes: copies
                    .iter()
                    .find_map(|c| c.zeros_from)
                    .unwrap_or(copies[0].size),
                found,
            })
        })
        .collect();
    let mut matches = other_lengths::fold(candidates);
    matches.sort_by(|a, b| a.path.cmp(&b.path));
    let roster_of = |row: &DemoMatch| cache.roster(&roster_key(&row.key, row.end.as_deref()));
    same_match::group(matches, roster_of, cancel)
}

/// `work` over `items`, [`READ_WORKERS`] at a time, results in `items`' order;
/// `None` for an item `cancel` stopped before it started.
fn for_each_parallel<T: Sync, R: Send>(
    items: &[T],
    cancel: &AtomicBool,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<Option<R>> {
    let results: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..READ_WORKERS.min(items.len()) {
            scope.spawn(|| {
                while !cancel.load(Ordering::Acquire) {
                    let i = next.fetch_add(1, Ordering::AcqRel);
                    let Some(item) = items.get(i) else { break };
                    let result = work(item);
                    *lock_or_recover(&results[i]) = Some(result);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect()
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
