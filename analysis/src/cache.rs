//! The analyzer cache every reader of a demo shares: Studio's Demo Analyzer,
//! its Master Queue scan and highlight scanner, and the in-game hook DLL's
//! Highlights tab (#565). One JSON file per demo,
//! `<root>/v<SCHEMA_VERSION>/<fnv1a of the canonical path>.json`, valid while
//! the demo's size and modified time match what it records. `<root>` is
//! `%APPDATA%\dod-studio\analyzer_cache`; callers pass it in, so this crate
//! needs no app-data lookup of its own.
//!
//! Beside each entry, `<hash>.players.json` holds its [`DemoPlayers`](crate::cache::DemoPlayers): who is
//! in the demo and who recorded it, a few hundred bytes, so a list of
//! hundreds of demos can be filtered by player without loading whole analyses
//! (#437, #174).
//!
//! Studio and the DLL can be built from different commits. A schema bump puts
//! each in its own `v<N>` folder, so a mismatch costs a re-analysis, never a
//! misread.
//!
//! A miss in the current folder looks in the older ones: an entry there for
//! the demo as it is now is upgraded ([`migrations`]), saved in the current
//! folder and used, instead of parsing the demo again. The older folder is
//! left as it is, for an older build still reading it.

use crate::Analysis;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub mod migrations;
#[cfg(test)]
mod shape_tests;

/// Bump whenever `AnalyzerState`/`Player`/related computed fields change, so
/// caches written by an older schema are treated as a miss instead of
/// silently deserializing with new fields missing/defaulted. When the new
/// fields can be worked out from an old entry, add a step to
/// [`migrations::MIGRATIONS`] too, and old entries are upgraded instead.
/// `cache/shape_tests.rs` fails on a change to the cached field paths until
/// this is bumped and `cache/cached_shape.txt` is written again (#2160). A
/// change to what a cached field holds (#1091, #1541, #1555, #1591) needs
/// the bump too, and no test catches it.
pub const SCHEMA_VERSION: u32 = 23;

/// The demo file an analysis came from.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct FileInfo {
    /// The file's last modification time (the name is historical).
    pub created_at: SystemTime,
    /// The demo's file name.
    pub name: String,
    /// The demo's full path.
    pub path: String,
    /// The demo's size in bytes.
    pub size_bytes: u64,
}

impl Default for FileInfo {
    fn default() -> Self {
        Self {
            created_at: SystemTime::UNIX_EPOCH,
            name: String::new(),
            path: String::new(),
            size_bytes: 0,
        }
    }
}

impl FileInfo {
    /// Reads the size, name and modification time of the demo at `demo_path`.
    ///
    /// Returns the error text when the file's metadata cannot be read.
    pub fn of(demo_path: &Path) -> Result<Self, String> {
        let metadata =
            std::fs::metadata(demo_path).map_err(|e| format!("Could not read metadata: {}", e))?;
        Ok(Self {
            created_at: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            name: demo_path
                .file_name()
                .and_then(|s| s.to_str())
                .map(String::from)
                .unwrap_or_default(),
            path: demo_path.to_str().map(String::from).unwrap_or_default(),
            size_bytes: metadata.len(),
        })
    }
}

/// A demo's size and modified time (whole seconds since the epoch): what an
/// entry stays valid for. The coarse form of its [`read_stamp`].
pub fn stamp(demo_path: &Path) -> Option<(u64, u64)> {
    read_stamp(demo_path).map(ReadStamp::coarse)
}

/// A demo's size and modified time as precisely as the file system keeps
/// them, taken before a read, so [`store`] can tell the file changed while it
/// was read (#1971). An entry keeps only its coarse [`stamp`]: whole seconds
/// would miss a writer that pre-sizes the file and lands its last bytes
/// within the second the read started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadStamp {
    size_bytes: u64,
    modified: Option<SystemTime>,
}

impl ReadStamp {
    /// The entry's form of it: the size, and the modified time in whole
    /// seconds since the epoch (0 when there is none, or it is earlier).
    fn coarse(self) -> (u64, u64) {
        let secs = self
            .modified
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        (self.size_bytes, secs)
    }
}

/// `demo_path`'s [`ReadStamp`] now.
pub fn read_stamp(demo_path: &Path) -> Option<ReadStamp> {
    let metadata = std::fs::metadata(demo_path).ok()?;
    Some(ReadStamp {
        size_bytes: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// What a read of a demo found, for [`store`]: its stamp from before the
/// bytes were read, and its file info.
#[derive(Clone, Copy, Debug)]
pub struct DemoRead<'a> {
    /// [`read_stamp`] taken before the read.
    pub before: ReadStamp,
    /// The demo's file info.
    pub file_info: &'a FileInfo,
}

impl<'a> DemoRead<'a> {
    /// A read of `demo_path` stamped now: for a file nothing is writing, such
    /// as one Studio wrote whole and renamed into place.
    pub fn now(demo_path: &Path, file_info: &'a FileInfo) -> Option<Self> {
        Some(Self {
            before: read_stamp(demo_path)?,
            file_info,
        })
    }
}

/// Where `demo_path`'s entry lives under `root`.
pub fn entry_path(root: &Path, demo_path: &Path) -> Option<PathBuf> {
    Some(version_dir(root, SCHEMA_VERSION).join(entry_name(demo_path)?))
}

/// The folder schema `version`'s entries live in.
fn version_dir(root: &Path, version: u32) -> PathBuf {
    root.join(format!("v{version}"))
}

/// The file name of `demo_path`'s entry, the same in every `v<N>` folder.
fn entry_name(demo_path: &Path) -> Option<String> {
    Some(name_of_canonical(&std::fs::canonicalize(demo_path).ok()?))
}

/// The entry file name of a demo whose canonical path is `canonical`.
fn name_of_canonical(canonical: &Path) -> String {
    // The same hash `hl_demo_auditor` named every entry with before this
    // module existed (`native` tests that the names stay).
    let hash = crate::fnv1a::fnv1a_hash(canonical.to_string_lossy().as_bytes());
    format!("{hash:016x}.json")
}

/// One entry: the demo file's stamp when it was analysed, and the analysis.
#[derive(serde::Deserialize)]
pub struct Entry {
    /// Size of the demo file when it was analysed.
    pub size_bytes: u64,
    /// Modification time of the demo file when it was analysed, in Unix seconds.
    pub modified_unix_secs: u64,
    /// The demo file the analysis came from.
    pub file_info: FileInfo,
    /// The analysis itself.
    pub analysis: Analysis,
}

#[derive(serde::Serialize)]
struct EntryRef<'a> {
    size_bytes: u64,
    modified_unix_secs: u64,
    file_info: &'a FileInfo,
    analysis: &'a Analysis,
}

/// `demo_path`'s cached analysis, if there is one for the file as it is now:
/// in the current folder, or else upgraded from an older one ([`upgrade`]).
pub fn load(root: &Path, demo_path: &Path) -> Option<(FileInfo, Analysis)> {
    let stamp = stamp(demo_path)?;
    let name = entry_name(demo_path)?;
    let current = std::fs::read(version_dir(root, SCHEMA_VERSION).join(&name))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Entry>(&bytes).ok())
        .filter(|entry| (entry.size_bytes, entry.modified_unix_secs) == stamp);
    match current {
        Some(entry) => Some((entry.file_info, entry.analysis)),
        None => upgrade_named(root, &name, stamp).ok(),
    }
}

/// How an entry starts: its stamp is its first two keys.
fn stamp_prefix((size_bytes, modified_unix_secs): (u64, u64)) -> String {
    format!("{{\"size_bytes\":{size_bytes},\"modified_unix_secs\":{modified_unix_secs},")
}

/// Whether the entry at `path` is for a file with this stamp, from its first
/// few hundred bytes rather than the whole entry (megabytes).
fn starts_with_stamp(path: &Path, stamp: (u64, u64)) -> bool {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::with_capacity(200);
    if file.take(200).read_to_end(&mut head).is_err() {
        return false;
    }
    head.starts_with(stamp_prefix(stamp).as_bytes())
}

/// Whether `demo_path` has an entry for the file as it is now, without
/// reading the whole entry. For ordering work, e.g. listing the cached demos
/// of a folder before the ones that need a parse. Only the current folder
/// counts: an older entry still needs its upgrade ([`has_older_entry`]).
pub fn is_fresh(root: &Path, demo_path: &Path) -> bool {
    let (Some(stamp), Some(path)) = (stamp(demo_path), entry_path(root, demo_path)) else {
        return false;
    };
    starts_with_stamp(&path, stamp)
}

/// Why a demo's entry was not upgraded from an older schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotUpgraded {
    /// No folder a step upgrades from holds an entry for the file as it is.
    NoOlderEntry,
    /// There is one, but a step can't upgrade it ([`migrations::Upgrade`]).
    NeedsReparse(&'static str),
}

/// The older schemas an entry can be upgraded from, newest first.
fn upgradable_versions() -> impl Iterator<Item = u32> {
    (1..SCHEMA_VERSION)
        .rev()
        .filter(|v| migrations::upgrades_from(*v))
}

/// Whether an older folder a step upgrades from holds an entry for
/// `demo_path` as it is now, from each candidate's first few hundred bytes.
pub fn has_older_entry(root: &Path, demo_path: &Path) -> bool {
    let (Some(stamp), Some(name)) = (stamp(demo_path), entry_name(demo_path)) else {
        return false;
    };
    upgradable_versions().any(|v| starts_with_stamp(&version_dir(root, v).join(&name), stamp))
}

/// Whether `demo_path`'s older entry is one a step can't upgrade, so the
/// rescan estimate prices it as a full parse, not a quick upgrade (#1539,
/// #1619). It takes the entry the upgrade itself takes
/// ([`newest_older_entry`]) and runs the steps on it in memory without writing
/// anything ([`upgrade_entry_bytes`]), because the v19 and v20 steps decide
/// from fields deep in the entry (a v19 entry's kills and mortality), so no
/// peek at its start is enough. Entries average about 240 KB (852,653 bytes
/// the largest of 1,350 v19 entries, measured 2026-12 on one machine's
/// cache); the estimate reads them on several threads ([`estimate_workers`]).
fn older_entry_needs_parse(root: &Path, demo_path: &Path) -> bool {
    let (Some(stamp), Some(name)) = (stamp(demo_path), entry_name(demo_path)) else {
        return false;
    };
    newest_older_entry(root, &name, stamp)
        .is_some_and(|(version, bytes)| upgrade_entry_bytes(version, &bytes).is_err())
}

/// The entry an upgrade of the file named `name` starts from: the newest
/// older folder a step upgrades from that holds a readable entry for the file
/// as it is now (`stamp`), with its schema. The one place that choice is made,
/// so the estimate and the real upgrade can't disagree: an unreadable entry is
/// skipped for the next older folder in both, and an entry that then fails to
/// upgrade does not fall back to an older one.
fn newest_older_entry(root: &Path, name: &str, stamp: (u64, u64)) -> Option<(u32, Vec<u8>)> {
    let prefix = stamp_prefix(stamp);
    upgradable_versions().find_map(|v| {
        let bytes = std::fs::read(version_dir(root, v).join(name)).ok()?;
        bytes.starts_with(prefix.as_bytes()).then_some((v, bytes))
    })
}

/// Upgrades `demo_path`'s entry from the newest older folder that has one for
/// the file as it is now, saves it in the current folder (best-effort, like
/// [`store`]) and returns it. The older entry stays where it is.
pub fn upgrade(root: &Path, demo_path: &Path) -> Result<(FileInfo, Analysis), NotUpgraded> {
    let (Some(stamp), Some(name)) = (stamp(demo_path), entry_name(demo_path)) else {
        return Err(NotUpgraded::NoOlderEntry);
    };
    upgrade_named(root, &name, stamp)
}

fn upgrade_named(
    root: &Path,
    name: &str,
    stamp: (u64, u64),
) -> Result<(FileInfo, Analysis), NotUpgraded> {
    let (version, bytes) =
        newest_older_entry(root, name, stamp).ok_or(NotUpgraded::NoOlderEntry)?;
    let entry = upgrade_entry_bytes(version, &bytes).map_err(NotUpgraded::NeedsReparse)?;
    if (entry.size_bytes, entry.modified_unix_secs) != stamp {
        return Err(NotUpgraded::NoOlderEntry);
    }
    let _ = write_entry(
        &version_dir(root, SCHEMA_VERSION).join(name),
        stamp,
        &entry.file_info,
        &entry.analysis,
    );
    Ok((entry.file_info, entry.analysis))
}

/// Removes `demo_path`'s entry, its players file and every older entry an
/// upgrade could start from, so the next [`load`] misses. For a demo whose
/// file was replaced by another the stamp can't tell from it: a damaged copy
/// has the same size, and copying keeps the modified time (#1972). Best-effort,
/// like [`store`]; a demo that is gone has nothing removed.
pub fn forget(root: &Path, demo_path: &Path) {
    let Some(name) = entry_name(demo_path) else {
        return;
    };
    for version in std::iter::once(SCHEMA_VERSION).chain(upgradable_versions()) {
        let entry = version_dir(root, version).join(&name);
        // Best-effort: most of these were never there.
        let _ = std::fs::remove_file(players_path_of(&entry));
        let _ = std::fs::remove_file(&entry);
    }
}

/// Gives `new_demo` the current entry of `old_demo`, the same recording at a
/// new path: a demo moved or renamed outside Studio and pointed at its new
/// file, or an identical copy put in a row's place (#1973). Entries are kept
/// by path, so without it the new path is a miss until the demo is parsed
/// again, and the match grouping, which reads the cache alone, places it
/// nowhere. The caller has checked that `new_demo` is the file the entry was
/// made from (its file key); the entry's size is checked again here.
///
/// The entry is written for `new_demo` with its own stamp and file info. The
/// old entry and its players file are removed once `old_demo` is gone, and
/// kept while a file is still there. Returns whether `new_demo` has an entry
/// for the file as it is now, which it may have had already. Best-effort,
/// like [`store`].
pub fn follow_moved_demo(root: &Path, old_demo: &Path, new_demo: &Path) -> bool {
    if is_fresh(root, new_demo) {
        return true;
    }
    let (Some(stamp), Some(to)) = (stamp(new_demo), entry_path(root, new_demo)) else {
        return false;
    };
    let Some((from, entry)) =
        name_even_if_gone(old_demo).and_then(|name| entry_of_size(root, &name, stamp.0))
    else {
        return false;
    };
    let Ok(info) = FileInfo::of(new_demo) else {
        return false;
    };
    if write_entry(&to, stamp, &info, &entry.analysis).is_none() {
        return false;
    }
    if from != to && !old_demo.exists() {
        // Best-effort cleanup of the cache's own files: a leftover is only
        // dead weight, never read for another file.
        let _ = std::fs::remove_file(players_path_of(&from));
        let _ = std::fs::remove_file(&from);
    }
    true
}

/// The entry named `name` for a file of `size_bytes`, and the file it is in:
/// the current folder's, or else the newest older folder's that a step
/// upgrades from, upgraded in memory as [`upgrade`] would (an entry that then
/// fails to upgrade does not fall back to an older one). A demo that was gone
/// when Studio last changed the schema was never loaded, so its entry was
/// never upgraded (#1973). Only the size is matched: a copy's modified time
/// may differ.
fn entry_of_size(root: &Path, name: &str, size_bytes: u64) -> Option<(PathBuf, Entry)> {
    let current = version_dir(root, SCHEMA_VERSION).join(name);
    if let Some(entry) = std::fs::read(&current)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Entry>(&bytes).ok())
    {
        return (entry.size_bytes == size_bytes).then_some((current, entry));
    }
    let prefix = format!("{{\"size_bytes\":{size_bytes},");
    let (version, path, bytes) = upgradable_versions().find_map(|v| {
        let path = version_dir(root, v).join(name);
        let bytes = std::fs::read(&path).ok()?;
        bytes
            .starts_with(prefix.as_bytes())
            .then_some((v, path, bytes))
    })?;
    let entry = upgrade_entry_bytes(version, &bytes).ok()?;
    Some((path, entry))
}

/// The entry name `demo_path` has, or had while its file was there: a file
/// that is gone can't be canonicalized, so its nearest folder that is left is,
/// and the rest of its path goes on that. With no folder left (the whole
/// drive or share is gone, or its letter changed), the name is worked out
/// from the path alone ([`verbatim_of_gone`]).
fn name_even_if_gone(demo_path: &Path) -> Option<String> {
    if demo_path.exists() {
        return entry_name(demo_path);
    }
    let mut rest = Vec::new();
    let mut at = demo_path;
    let canonical = loop {
        // A drive's or share's root has no file name: nothing above it is left.
        let Some(part) = at.file_name() else {
            break verbatim_of_gone(demo_path)?;
        };
        rest.push(part);
        at = at.parent()?;
        if let Ok(folder) = std::fs::canonicalize(at) {
            break rest.iter().rev().fold(folder, |path, part| path.join(part));
        }
    };
    Some(name_of_canonical(&canonical))
}

/// What Windows' canonicalize gave `path` while its drive or share was there:
/// the verbatim form, `\\?\C:\...` for a drive and `\\?\UNC\server\share\...`
/// for a share, so a demo whose drive letter changed or whose drive is
/// unplugged keeps the entry name it had (#1973). `None` for a path with no
/// drive or share, which never comes here off Windows: there the root is
/// always left to canonicalize.
fn verbatim_of_gone(path: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let mut out =
        match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => PathBuf::from(format!(
                r"\\?\{}:\",
                char::from(letter.to_ascii_uppercase())
            )),
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => PathBuf::from(
                format!(r"\\?\UNC\{}\{}\", server.to_str()?, share.to_str()?),
            ),
            _ => return None,
        };
    for part in parts {
        match part {
            Component::Normal(name) => out.push(name),
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    Some(out)
}

/// `bytes`, an entry schema `from` wrote, upgraded to the current schema in
/// memory. Writes nothing, so a dry run can try it on a real cache. `Err` is
/// why it needs a re-parse instead.
pub fn upgrade_entry_bytes(from: u32, bytes: &[u8]) -> Result<Entry, &'static str> {
    let mut entry: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "the entry is not valid JSON")?;
    let Some(analysis) = entry.get_mut("analysis") else {
        return Err("the entry has no analysis");
    };
    if let migrations::Upgrade::NeedsReparse(why) = migrations::upgrade(from, analysis) {
        return Err(why);
    }
    serde_json::from_value(entry).map_err(|_| "the upgraded entry does not load")
}

/// The order to read a list of demos in, by index: the ones with a fresh
/// entry first (milliseconds each, so a count jumps to "cached of total" at
/// once), in list order; then the rest, largest file first, so the last
/// parses running on several workers are small ones and no worker sits idle
/// behind one big demo at the end. Results go back in list order; only the
/// work order changes.
pub fn work_order(fresh: &[bool], sizes: &[u64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..fresh.len()).collect();
    order.sort_by_key(|&i| {
        let size = sizes.get(i).copied().unwrap_or(0);
        if fresh[i] {
            (0, 0)
        } else {
            (1, u64::MAX - size)
        }
    });
    order
}

/// How a scan reads a list of demos: which ones the cache has, each file's
/// size, and the [`work_order`]. List Demos, Cache all and the Master Queue
/// scan all build it here so their order can't drift apart (#687).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkPlan {
    /// Per demo, in list order: [`is_fresh`].
    pub fresh: Vec<bool>,
    /// Per demo, in list order: the file's size, 0 when it can't be read.
    pub sizes: Vec<u64>,
    /// Indices into the list, in the order to read them.
    pub order: Vec<usize>,
}

impl WorkPlan {
    /// Checks each demo against the cache under `root`: 200 bytes of entry
    /// per demo, so a whole folder takes a fraction of a second.
    pub fn new<P: AsRef<Path>>(root: &Path, demos: &[P]) -> Self {
        let fresh = demos.iter().map(|d| is_fresh(root, d.as_ref())).collect();
        let sizes = demos
            .iter()
            .map(|d| std::fs::metadata(d).map_or(0, |m| m.len()))
            .collect();
        Self::from_parts(fresh, sizes)
    }

    /// Builds a plan from per-demo flags saying whether each is cached (`fresh`) and per-demo file `sizes`, both in the order of the demos.
    pub fn from_parts(fresh: Vec<bool>, sizes: Vec<u64>) -> Self {
        let order = work_order(&fresh, &sizes);
        Self {
            fresh,
            sizes,
            order,
        }
    }

    /// Demos the cache has.
    pub fn cached(&self) -> usize {
        self.fresh.iter().filter(|f| **f).count()
    }

    /// The bytes of the demos that need a parse. Progress divides the parse
    /// time so far by the bytes parsed for its time left: demo sizes vary too
    /// much (5 MB tests, 90 MB matches) for a time per demo.
    pub fn bytes_to_parse(&self) -> u64 {
        self.fresh
            .iter()
            .zip(&self.sizes)
            .filter(|(fresh, _)| !**fresh)
            .map(|(_, size)| size)
            .sum()
    }
}

/// What reading `demo_path` through the cache will take, from the stat and
/// the candidate entries (an older one read whole, since only its content
/// shows whether its upgrade re-parses, #1619); the demo itself is never
/// opened. `None` when the demo can't be read at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheState {
    /// A current entry for the file as it is now ([`is_fresh`]).
    Current,
    /// An older entry a step upgrades ([`has_older_entry`]) without asking for
    /// a re-parse: the estimate runs the steps on the whole entry, writing
    /// nothing (`older_entry_needs_parse`), so one that would re-parse is
    /// `NeedsParse`.
    Upgradable,
    /// Neither, or the demo changed since: a full parse of this many bytes.
    NeedsParse(u64),
}

/// How the cache stands for `demo_path` under `root`.
///
/// Returns `None` when the demo file cannot be read.
pub fn cache_state(root: &Path, demo_path: &Path) -> Option<CacheState> {
    let size = std::fs::metadata(demo_path).ok()?.len();
    Some(if is_fresh(root, demo_path) {
        CacheState::Current
    } else if has_older_entry(root, demo_path) && !older_entry_needs_parse(root, demo_path) {
        CacheState::Upgradable
    } else {
        CacheState::NeedsParse(size)
    })
}

/// Whether a scan will parse `demo_path` in full: no current entry, and no
/// older one that upgrades (#1619). What the scan counts as a full read, so
/// the read rate Studio learns from it is bytes parsed over time spent
/// parsing, upgrades that ended in a re-parse included.
pub fn is_full_read(root: &Path, demo_path: &Path) -> bool {
    matches!(
        cache_state(root, demo_path),
        Some(CacheState::NeedsParse(_))
    )
}

/// What a rescan of a list of demos has to do (#937): how many the cache has,
/// how many it upgrades, and how many need a full parse, and their bytes. A
/// demo that can't be read is in none of them: the scan skips it at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct RescanEstimate {
    /// Demos with a current entry.
    pub cached: u32,
    /// Demos whose older entry a migration step upgrades.
    pub upgradable: u32,
    /// Demos that need a full parse.
    pub to_parse: u32,
    /// Total size in bytes of the demos that need a full parse.
    pub bytes_to_parse: u64,
}

impl RescanEstimate {
    /// What a rescan of `demos` has to do, read against the cache at `root`
    /// (see [`Self::new_while`] for how it reads).
    pub fn new<P: AsRef<Path> + Sync>(root: &Path, demos: &[P]) -> Self {
        Self::new_while(root, demos, || true).unwrap_or_default()
    }

    /// As [`Self::new`], asking `keep_going` before each demo and giving up
    /// with `None` once it says no: the estimate reads older entries whole
    /// now (#1619), so one nobody waits for any more should stop.
    ///
    /// Reads on [`estimate_workers`] threads at once (#1714): an older entry
    /// is ~240 KB of JSON, and one at a time each waits on the disk and then
    /// the parse in turn (seconds for a few hundred on a cold disk). So
    /// `keep_going` is called from several threads in no set order, and up to
    /// `workers - 1` more times after its first no; the result is `None`
    /// either way.
    pub fn new_while<P: AsRef<Path> + Sync>(
        root: &Path,
        demos: &[P],
        keep_going: impl Fn() -> bool + Sync,
    ) -> Option<Self> {
        Self::new_while_on(root, demos, keep_going, estimate_workers(demos.len()))
    }

    /// As [`Self::new_while`], on exactly `workers` threads (at least one):
    /// for tests and for timing one worker count against another.
    pub fn new_while_on<P: AsRef<Path> + Sync>(
        root: &Path,
        demos: &[P],
        keep_going: impl Fn() -> bool + Sync,
        workers: usize,
    ) -> Option<Self> {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let next = AtomicUsize::new(0);
        let stopped = AtomicBool::new(false);
        // A test's replaced steps are per thread: the workers take them on.
        #[cfg(test)]
        let steps = migrations::this_threads_steps();
        // A worker that panics stops the others (in a debug or test build;
        // a release build aborts at once).
        struct StopOnPanic<'a>(&'a AtomicBool);
        impl Drop for StopOnPanic<'_> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    self.0.store(true, Ordering::Relaxed);
                }
            }
        }
        let work = || {
            #[cfg(test)]
            let _steps = migrations::use_steps(steps);
            let _stop_on_panic = StopOnPanic(&stopped);
            let mut part = Self::default();
            while !stopped.load(Ordering::Relaxed) {
                let Some(demo) = demos.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                if !keep_going() {
                    stopped.store(true, Ordering::Relaxed);
                    break;
                }
                part.count(cache_state(root, demo.as_ref()));
            }
            part
        };
        let parts: Vec<Self> = std::thread::scope(|scope| {
            // A thread the OS refuses is one fewer worker, never a panic.
            let threads: Vec<_> = (1..workers.max(1))
                .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, work).ok())
                .collect();
            // This thread is one of the workers.
            let mut parts = vec![work()];
            for thread in threads {
                parts.push(
                    thread
                        .join()
                        .unwrap_or_else(|p| std::panic::resume_unwind(p)),
                );
            }
            parts
        });
        if stopped.into_inner() {
            return None;
        }
        Some(parts.into_iter().fold(Self::default(), |a, b| Self {
            cached: a.cached + b.cached,
            upgradable: a.upgradable + b.upgradable,
            to_parse: a.to_parse + b.to_parse,
            bytes_to_parse: a.bytes_to_parse + b.bytes_to_parse,
        }))
    }

    fn count(&mut self, state: Option<CacheState>) {
        match state {
            Some(CacheState::Current) => self.cached += 1,
            Some(CacheState::Upgradable) => self.upgradable += 1,
            Some(CacheState::NeedsParse(bytes)) => {
                self.to_parse += 1;
                self.bytes_to_parse += bytes;
            }
            None => {}
        }
    }
}

/// The most threads one rescan estimate reads on (#1714). Measured
/// 2026-12-04 with `native/examples/estimate_timing.rs` on a 16-thread PC,
/// 609 demos whose cache had only older entries, on a SATA SSD copied
/// unbuffered (cold): 1 thread 7.1 s, 2 3.5 s, 4 1.8 s, 8 1.1 s, 16 0.7 s.
/// Past 8 the gain is a few hundred ms.
pub const MAX_ESTIMATE_WORKERS: usize = 8;

/// How many threads the rescan estimate reads on on this PC (#1714).
pub fn estimate_workers(demos: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    estimate_workers_for(cores, demos)
}

/// One per core but one, so a core stays free for the app (and a capture
/// running beside it), at most [`MAX_ESTIMATE_WORKERS`], never more than
/// there are demos, and at least one.
fn estimate_workers_for(cores: usize, demos: usize) -> usize {
    cores
        .saturating_sub(1)
        .min(MAX_ESTIMATE_WORKERS)
        .min(demos)
        .max(1)
}

/// Saves `analysis` as `demo_path`'s entry, and returns where. `read` holds
/// the demo's [`ReadStamp`] from before the bytes the analysis came from were
/// read. Best-effort: `None` on any failure, which must never fail the
/// caller, and when the file no longer has that stamp.
///
/// A demo still being copied, downloaded or recorded can be finished while it
/// is read: stamped after the read, the analysis of its first part would be
/// kept as the finished file's, damaged or with highlights missing, until the
/// file changed again (#1971). So the entry carries the stamp from before the
/// read, and is only saved while the file still has it, to the file system's
/// precision.
///
/// The file is written beside its final name and then renamed over it, so
/// Studio and the game writing the same demo at once, or one reading while
/// the other writes, never meet a half-written file.
pub fn store(
    root: &Path,
    demo_path: &Path,
    read: &DemoRead,
    analysis: &Analysis,
) -> Option<PathBuf> {
    if read_stamp(demo_path)? != read.before {
        return None;
    }
    let path = entry_path(root, demo_path)?;
    write_entry(&path, read.before.coarse(), read.file_info, analysis)?;
    Some(path)
}

/// Writes an entry and its players file at `path`.
fn write_entry(
    path: &Path,
    (size_bytes, modified_unix_secs): (u64, u64),
    file_info: &FileInfo,
    analysis: &Analysis,
) -> Option<()> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let json = serde_json::to_vec(&EntryRef {
        size_bytes,
        modified_unix_secs,
        file_info,
        analysis,
    })
    .ok()?;
    write_whole(path, &json)?;
    let _ = write_players(path, size_bytes, modified_unix_secs, analysis);
    Some(())
}

/// Writes `bytes` beside `path` and renames it over, so no reader meets a
/// half-written file.
fn write_whole(path: &Path, bytes: &[u8]) -> Option<()> {
    let name = path.file_name()?.to_string_lossy();
    let partial = path.with_file_name(format!("{name}.{}.part", std::process::id()));
    std::fs::write(&partial, bytes).ok()?;
    if std::fs::rename(&partial, path).is_err() {
        let _ = std::fs::remove_file(&partial);
        return None;
    }
    Some(())
}

/// One player seen in a demo.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DemoPlayer {
    /// The analyzer's global id: a SteamID64 when the demo has `*sid`,
    /// otherwise `PLAYER_<fid>` or a per-demo `CONNECTION_<n>`.
    pub id: String,
    /// The SteamID64, when `id` is one.
    pub steam_id: Option<String>,
    /// The last name the player had in this demo.
    pub name: String,
    /// The player who recorded this POV demo. Never set in an HLTV demo.
    pub recorder: bool,
}

/// A demo's players and type, as the index stores them.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DemoPlayers {
    /// "POV" or "HLTV".
    pub demo_type: String,
    /// The players seen in the demo.
    pub players: Vec<DemoPlayer>,
}

/// The players file's layout. The same file and layout as PR #486's
/// `native::player_index` (Studio's Demo Analyzer and Master Queue player
/// filters), so the game and Studio share one index.
#[derive(serde::Serialize, serde::Deserialize)]
struct PlayersEntry {
    size_bytes: u64,
    modified_unix_secs: u64,
    demo: DemoPlayers,
}

use crate::player::steam_id_of;

/// The players an analysis saw, recorder first, then by name.
pub fn players_in(analysis: &Analysis) -> DemoPlayers {
    let demo_type = analysis.demo_info.demo_type.clone();
    let pov = demo_type == "POV";
    let recorder_slot = analysis.state.pov_player_index;
    let mut players: Vec<DemoPlayer> = analysis
        .state
        .players
        .iter()
        .map(|p| {
            let id = p.id.to_string();
            let recorder = pov
                && matches!(p.connection, crate::Connection::Connected { client_id }
                    if Some(client_id) == recorder_slot);
            DemoPlayer {
                steam_id: steam_id_of(&id),
                id,
                name: p.name.clone(),
                recorder,
            }
        })
        .collect();
    players.sort_by(|a, b| {
        b.recorder
            .cmp(&a.recorder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    DemoPlayers { demo_type, players }
}

/// Where `entry`'s players file lives: beside it.
fn players_path_of(entry: &Path) -> PathBuf {
    entry.with_extension("players.json")
}

fn write_players(
    entry: &Path,
    size_bytes: u64,
    modified_unix_secs: u64,
    analysis: &Analysis,
) -> Option<()> {
    let players = PlayersEntry {
        size_bytes,
        modified_unix_secs,
        demo: players_in(analysis),
    };
    write_whole(&players_path_of(entry), &serde_json::to_vec(&players).ok()?)
}

/// `demo_path`'s players, if its players file is current.
pub fn load_players(root: &Path, demo_path: &Path) -> Option<DemoPlayers> {
    let (size_bytes, modified_unix_secs) = stamp(demo_path)?;
    let bytes = std::fs::read(players_path_of(&entry_path(root, demo_path)?)).ok()?;
    let entry: PlayersEntry = serde_json::from_slice(&bytes).ok()?;
    (entry.size_bytes == size_bytes && entry.modified_unix_secs == modified_unix_secs)
        .then_some(entry.demo)
}

/// The demo files with an entry in the current schema's folder (each entry's
/// `file_info.path`, sorted), for a list of everything Studio has analysed.
/// Read from each entry's first bytes: an entry can be megabytes, and the
/// file info sits right after the stamp.
pub fn cached_demo_paths(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(version_dir(root, SCHEMA_VERSION)) else {
        return Vec::new();
    };
    let mut paths: Vec<String> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".json") && n.matches('.').count() == 1)
        })
        .filter_map(|path| head_file_info(&path).map(|info| info.path))
        .filter(|path| !path.is_empty())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// The file info of `demo_path`'s entry, if it has one for the file as it is
/// now, from the entry's first bytes. A copy Studio plays in place of a demo
/// keeps the original's file info (`native::patch::copy_cache`'s
/// `seed_analysis`), so this names the demo a copy was made from. Only the
/// current folder counts, as for [`is_fresh`].
pub fn fresh_file_info(root: &Path, demo_path: &Path) -> Option<FileInfo> {
    let (stamp, entry) = (stamp(demo_path)?, entry_path(root, demo_path)?);
    starts_with_stamp(&entry, stamp)
        .then(|| head_file_info(&entry))
        .flatten()
}

/// How much of an entry [`head_file_info`] reads: the stamp and the file
/// info are within it.
const HEAD_BYTES: u64 = 4096;

fn head_file_info(entry: &Path) -> Option<FileInfo> {
    use std::io::Read;
    let mut head = Vec::with_capacity(HEAD_BYTES as usize);
    std::fs::File::open(entry)
        .ok()?
        .take(HEAD_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    file_info_in(&head)
}

/// The `file_info` object in an entry's first bytes; `None` when it is cut
/// off or not there.
fn file_info_in(head: &[u8]) -> Option<FileInfo> {
    let key = b"\"file_info\":";
    let at = head.windows(key.len()).position(|w| w == key)? + key.len();
    let mut de = serde_json::Deserializer::from_slice(&head[at..]);
    let info: FileInfo = serde::Deserialize::deserialize(&mut de).ok()?;
    Some(info)
}

#[cfg(test)]
mod cached_paths_tests {
    use super::*;

    #[test]
    fn the_file_info_comes_out_of_an_entrys_first_bytes() {
        let head = br#"{"size_bytes":12,"modified_unix_secs":34,"file_info":{"created_at":{"secs_since_epoch":5,"nanos_since_epoch":0},"name":"x.dem","path":"D:\\demos\\x.dem","size_bytes":12},"analysis":{"cut off"#;
        assert_eq!(
            file_info_in(head).map(|info| info.path).as_deref(),
            Some("D:\\demos\\x.dem")
        );
        assert!(
            file_info_in(&head[..80]).is_none(),
            "cut off inside the file info"
        );
        assert!(file_info_in(b"{}").is_none());
    }
}

/// Writes the players file of every entry under `root` that has none yet
/// (entries saved before players files existed), and returns how many it
/// wrote. Reads each such entry whole, once.
pub fn fill_missing_players(root: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(root.join(format!("v{SCHEMA_VERSION}"))) else {
        return 0;
    };
    let mut written = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_entry = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".json") && n.matches('.').count() == 1);
        // Skip one already current; rewrite one in an older layout.
        let current = std::fs::read(players_path_of(&path))
            .ok()
            .is_some_and(|bytes| serde_json::from_slice::<PlayersEntry>(&bytes).is_ok());
        if !is_entry || current {
            continue;
        }
        let Some(cached) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Entry>(&bytes).ok())
        else {
            continue;
        };
        if write_players(
            &path,
            cached.size_bytes,
            cached.modified_unix_secs,
            &cached.analysis,
        )
        .is_some()
        {
            written += 1;
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("analysis_cache_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_entry_is_read_back_while_the_demo_is_unchanged() {
        let dir = scratch("roundtrip");
        let demo = dir.join("x.dem");
        std::fs::write(&demo, b"not really a demo").unwrap();
        let root = dir.join("cache");
        let info = FileInfo::of(&demo).unwrap();
        let written = store(
            &root,
            &demo,
            &DemoRead::now(&demo, &info).unwrap(),
            &Analysis::default(),
        )
        .unwrap();
        assert!(written.starts_with(root.join(format!("v{SCHEMA_VERSION}"))));
        let (read, _) = load(&root, &demo).unwrap();
        assert_eq!(read.size_bytes, 17);
        assert_eq!(read.name, "x.dem");
        // Its players file beside it, and no partial file.
        assert_eq!(
            std::fs::read_dir(written.parent().unwrap())
                .unwrap()
                .count(),
            2
        );
        let players = load_players(&root, &demo).unwrap();
        assert!(players.players.is_empty());

        // An entry saved before players files existed gets one.
        std::fs::remove_file(written.with_extension("players.json")).unwrap();
        assert!(load_players(&root, &demo).is_none());
        assert_eq!(fill_missing_players(&root), 1);
        assert!(load_players(&root, &demo).is_some());
        assert_eq!(fill_missing_players(&root), 0);

        // A different size: the entry no longer describes the file.
        assert!(is_fresh(&root, &demo));
        std::fs::write(&demo, b"a longer demo than before").unwrap();
        assert!(load(&root, &demo).is_none());
        assert!(!is_fresh(&root, &demo));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1971: the stamp from before the read no longer fits the file.
    #[test]
    fn an_analysis_of_a_file_that_changed_while_it_was_read_is_not_stored() {
        let dir = scratch("changed_while_read");
        let demo = dir.join("copying.dem");
        std::fs::write(&demo, b"half a demo").unwrap();
        let root = dir.join("cache");
        let before = read_stamp(&demo).unwrap();
        std::fs::write(&demo, b"half a demo, and the rest of it").unwrap();
        let info = FileInfo::of(&demo).unwrap();
        let read = DemoRead {
            before,
            file_info: &info,
        };
        assert!(store(&root, &demo, &read, &Analysis::default()).is_none());
        assert!(load(&root, &demo).is_none());
        assert!(!is_fresh(&root, &demo));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1971: a writer that sizes the file up front and lands its last bytes
    /// within the second the read started leaves the size and the whole
    /// seconds as they were; the refusal still sees the change.
    #[test]
    fn a_same_size_change_within_the_second_is_not_stored() {
        let dir = scratch("same_size_change");
        let demo = dir.join("presized.dem");
        std::fs::write(&demo, b"first piece.....").unwrap();
        let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_700_000_000_100);
        let set_modified = |t| {
            let file = std::fs::File::options().write(true).open(&demo).unwrap();
            file.set_modified(t).unwrap();
        };
        set_modified(at);
        let before = read_stamp(&demo).unwrap();
        std::fs::write(&demo, b"every last piece").unwrap();
        set_modified(at + std::time::Duration::from_millis(1));
        assert_eq!(stamp(&demo), Some(before.coarse()), "the same coarse stamp");
        let root = dir.join("cache");
        let info = FileInfo::of(&demo).unwrap();
        let read = DemoRead {
            before,
            file_info: &info,
        };
        assert!(store(&root, &demo, &read, &Analysis::default()).is_none());
        assert!(load(&root, &demo).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A demo at `name` in `dir` with an entry under `root`.
    fn cached_demo(dir: &Path, root: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let demo = dir.join(name);
        std::fs::write(&demo, bytes).unwrap();
        store(
            root,
            &demo,
            &DemoRead::now(&demo, &FileInfo::of(&demo).unwrap()).unwrap(),
            &Analysis::default(),
        )
        .unwrap();
        demo
    }

    #[test]
    fn a_moved_demos_entry_follows_it_to_its_new_path() {
        let dir = scratch("follow_moved");
        let root = dir.join("cache");
        let old = cached_demo(&dir, &root, "x.dem", b"not really a demo");
        let old_entry = entry_path(&root, &old).unwrap();
        std::fs::create_dir_all(dir.join("moved")).unwrap();
        let new = dir.join("moved").join("renamed.dem");
        std::fs::rename(&old, &new).unwrap();
        assert!(!is_fresh(&root, &new));

        assert!(follow_moved_demo(&root, &old, &new));
        let (info, _) = load(&root, &new).unwrap();
        assert_eq!(info.name, "renamed.dem");
        assert_eq!(info.path, new.to_string_lossy());
        assert!(load_players(&root, &new).is_some());
        // The old file is gone, so its entry and players file go too.
        assert!(!old_entry.exists());
        assert!(!old_entry.with_extension("players.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The older entry too: [`load`] would upgrade it again.
    #[test]
    fn a_forgotten_demo_has_no_entry_in_any_schema_folder() {
        let dir = scratch("forget");
        let root = dir.join("cache");
        let demo = cached_demo(&dir, &root, "x.dem", b"not really a demo");
        let other = cached_demo(&dir, &root, "y.dem", b"another demo");
        let current = entry_path(&root, &demo).unwrap();
        for version in upgradable_versions() {
            let older = version_dir(&root, version).join(current.file_name().unwrap());
            std::fs::create_dir_all(older.parent().unwrap()).unwrap();
            std::fs::copy(&current, &older).unwrap();
        }
        assert!(has_older_entry(&root, &demo));

        forget(&root, &demo);
        assert!(!is_fresh(&root, &demo));
        assert!(!has_older_entry(&root, &demo));
        assert!(load(&root, &demo).is_none());
        assert!(load_players(&root, &demo).is_none());
        assert!(is_fresh(&root, &other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_entry_followed_to_a_copy_stays_for_the_file_still_there() {
        let dir = scratch("follow_copy");
        let root = dir.join("cache");
        let original = cached_demo(&dir, &root, "x.dem", b"not really a demo");
        let copy = dir.join("x copy.dem");
        std::fs::copy(&original, &copy).unwrap();

        assert!(follow_moved_demo(&root, &original, &copy));
        assert!(is_fresh(&root, &copy));
        assert!(is_fresh(&root, &original));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_entry_is_not_given_to_a_file_of_another_size() {
        let dir = scratch("follow_other");
        let root = dir.join("cache");
        let old = cached_demo(&dir, &root, "x.dem", b"not really a demo");
        let other = dir.join("y.dem");
        std::fs::write(&other, b"another demo, longer").unwrap();
        std::fs::remove_file(&old).unwrap();

        assert!(!follow_moved_demo(&root, &old, &other));
        assert!(!is_fresh(&root, &other));
        // Kept: it was not used.
        let kept = version_dir(&root, SCHEMA_VERSION).join(name_even_if_gone(&old).unwrap());
        assert!(kept.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_demo_gone_from_disk_keeps_the_entry_name_it_had() {
        let dir = scratch("gone_name");
        let demo = dir.join("x.dem");
        std::fs::write(&demo, b"not really a demo").unwrap();
        let name = entry_name(&demo).unwrap();
        std::fs::remove_file(&demo).unwrap();
        assert_eq!(name_even_if_gone(&demo).as_deref(), Some(name.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_demo_whose_folder_was_renamed_keeps_the_entry_name_it_had() {
        let dir = scratch("gone_folder_name");
        std::fs::create_dir_all(dir.join("before").join("inner")).unwrap();
        let demo = dir.join("before").join("inner").join("x.dem");
        std::fs::write(&demo, b"not really a demo").unwrap();
        let name = entry_name(&demo).unwrap();
        std::fs::rename(dir.join("before"), dir.join("after")).unwrap();
        assert!(!demo.exists());
        assert_eq!(name_even_if_gone(&demo).as_deref(), Some(name.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_moved_demos_entry_follows_it_when_its_folder_was_renamed() {
        let dir = scratch("follow_renamed_folder");
        let root = dir.join("cache");
        std::fs::create_dir_all(dir.join("before")).unwrap();
        let old = cached_demo(&dir.join("before"), &root, "x.dem", b"not really a demo");
        let old_entry = entry_path(&root, &old).unwrap();
        std::fs::rename(dir.join("before"), dir.join("after")).unwrap();
        let new = dir.join("after").join("x.dem");
        assert!(!is_fresh(&root, &new));

        assert!(follow_moved_demo(&root, &old, &new));
        assert!(is_fresh(&root, &new));
        assert!(!old_entry.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_older_schema_entry_follows_a_moved_demo() {
        let _steps = migrations::use_steps(migrations::V7_UPGRADES);
        let dir = scratch("follow_older");
        let root = dir.join("cache");
        let old = dir.join("x.dem");
        std::fs::write(&old, b"not really a demo").unwrap();
        write_old(&root, 7, &old, stamp(&old).unwrap(), &empty_v7());
        let old_entry = version_dir(&root, 7).join(entry_name(&old).unwrap());
        std::fs::create_dir_all(dir.join("moved")).unwrap();
        let new = dir.join("moved").join("x.dem");
        std::fs::rename(&old, &new).unwrap();

        assert!(follow_moved_demo(&root, &old, &new));
        assert!(is_fresh(&root, &new));
        let (info, _) = load(&root, &new).unwrap();
        assert_eq!(info.path, new.to_string_lossy());
        // The old file is gone, so its older entry goes too.
        assert!(!old_entry.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A drive letter no drive has on this PC, for a demo whose drive is gone.
    #[cfg(windows)]
    fn free_drive_letter() -> Option<char> {
        (b'D'..=b'Z')
            .rev()
            .map(char::from)
            .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
    }

    #[cfg(windows)]
    #[test]
    fn a_demo_on_a_drive_that_is_gone_keeps_the_entry_name_it_had() {
        let Some(letter) = free_drive_letter() else {
            return;
        };
        let canonical = format!(r"\\?\{letter}:\demos\x.dem");
        let expected = name_of_canonical(Path::new(&canonical));
        let demo = PathBuf::from(format!(r"{letter}:\demos\x.dem"));
        assert_eq!(name_even_if_gone(&demo), Some(expected.clone()));
        // A lower-case letter names the same drive.
        let lower = PathBuf::from(format!(r"{}:\demos\x.dem", letter.to_ascii_lowercase()));
        assert_eq!(name_even_if_gone(&lower), Some(expected));
    }

    #[cfg(windows)]
    #[test]
    fn a_demo_whose_drive_is_gone_follows_to_its_new_drive() {
        let Some(letter) = free_drive_letter() else {
            return;
        };
        let dir = scratch("follow_gone_drive");
        let root = dir.join("cache");
        // The entry as it was written while the demo was on the gone drive.
        let new = cached_demo(&dir, &root, "x.dem", b"not really a demo");
        let old = PathBuf::from(format!(r"{letter}:\demos\x.dem"));
        let from = version_dir(&root, SCHEMA_VERSION).join(name_even_if_gone(&old).unwrap());
        let written = entry_path(&root, &new).unwrap();
        std::fs::rename(&written, &from).unwrap();
        std::fs::rename(players_path_of(&written), players_path_of(&from)).unwrap();
        assert!(!is_fresh(&root, &new));

        assert!(follow_moved_demo(&root, &old, &new));
        assert!(is_fresh(&root, &new));
        assert!(load_players(&root, &new).is_some());
        assert!(!from.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writes `analysis` (JSON) as `demo`'s entry in schema `version`'s
    /// folder, stamped `stamp`.
    fn write_old(root: &Path, version: u32, demo: &Path, stamp: (u64, u64), analysis: &str) {
        let info = serde_json::to_string(&FileInfo::of(demo).unwrap()).unwrap();
        let dir = version_dir(root, version);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(entry_name(demo).unwrap()),
            format!(
                "{}\"file_info\":{info},\"analysis\":{analysis}}}",
                stamp_prefix(stamp)
            ),
        )
        .unwrap();
    }

    /// An empty analysis as v7 wrote it: without #743's objective totals.
    fn empty_v7() -> String {
        let mut value = serde_json::to_value(Analysis::default()).unwrap();
        let objectives = value["state"]["objectives"].as_object_mut().unwrap();
        objectives.remove("blocks_unattributed");
        objectives.remove("attempts_abandoned");
        value.to_string()
    }

    #[test]
    fn a_miss_upgrades_an_older_entry_and_leaves_the_old_one() {
        let _steps = migrations::use_steps(migrations::V7_UPGRADES);
        let dir = scratch("upgrade");
        let demo = dir.join("x.dem");
        std::fs::write(&demo, b"not really a demo").unwrap();
        let root = dir.join("cache");
        let now = stamp(&demo).unwrap();
        assert!(!has_older_entry(&root, &demo));
        assert_eq!(upgrade(&root, &demo).err(), Some(NotUpgraded::NoOlderEntry));

        write_old(&root, 7, &demo, now, &empty_v7());
        assert!(has_older_entry(&root, &demo));
        assert!(!is_fresh(&root, &demo));
        let (info, _) = load(&root, &demo).unwrap();
        assert_eq!(info.name, "x.dem");
        // Saved in the current folder, players file and all; v7 untouched.
        assert!(is_fresh(&root, &demo));
        assert!(load_players(&root, &demo).is_some());
        assert!(
            version_dir(&root, 7)
                .join(entry_name(&demo).unwrap())
                .exists()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_older_entry_that_cannot_be_upgraded_is_a_miss() {
        let _steps = migrations::use_steps(migrations::V7_UPGRADES);
        let dir = scratch("no_upgrade");
        let demo = dir.join("x.dem");
        std::fs::write(&demo, b"not really a demo").unwrap();
        let root = dir.join("cache");
        let now = stamp(&demo).unwrap();

        // v8 never shipped, so no step starts there.
        write_old(&root, 8, &demo, now, &empty_v7());
        assert!(!has_older_entry(&root, &demo));
        assert!(load(&root, &demo).is_none());

        // An entry for the file as it was before it changed.
        write_old(&root, 7, &demo, (now.0 + 1, now.1), &empty_v7());
        assert!(!has_older_entry(&root, &demo));
        assert_eq!(upgrade(&root, &demo).err(), Some(NotUpgraded::NoOlderEntry));

        // Current, but not what v7 writes.
        write_old(&root, 7, &demo, now, r#"{"state":{"players":"nobody"}}"#);
        assert!(has_older_entry(&root, &demo));
        assert!(matches!(
            upgrade(&root, &demo),
            Err(NotUpgraded::NeedsReparse(_))
        ));
        // Truncated mid-write by something else.
        write_old(&root, 7, &demo, now, r#"{"state":{"#);
        assert!(matches!(
            upgrade(&root, &demo),
            Err(NotUpgraded::NeedsReparse(_))
        ));
        assert!(load(&root, &demo).is_none());
        assert!(!is_fresh(&root, &demo));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn work_order_reads_cached_demos_first_then_the_largest_parse() {
        // 0: 5 MB uncached, 1: cached, 2: 90 MB uncached, 3: cached, 4: 40 MB uncached.
        let fresh = [false, true, false, true, false];
        let sizes = [5, 80, 90, 10, 40];
        assert_eq!(work_order(&fresh, &sizes), [1, 3, 2, 4, 0]);
        // Same-size parses keep list order.
        assert_eq!(work_order(&[false, false], &[7, 7]), [0, 1]);
        assert!(work_order(&[], &[]).is_empty());
    }

    #[test]
    fn a_work_plan_counts_the_cached_demos_and_the_bytes_to_parse() {
        let plan = WorkPlan::from_parts(vec![false, true, false], vec![5, 80, 90]);
        assert_eq!(plan.order, [1, 2, 0]);
        assert_eq!(plan.cached(), 1);
        assert_eq!(plan.bytes_to_parse(), 95);

        let dir = scratch("plan");
        let root = dir.join("cache");
        let (cached, uncached) = (dir.join("a.dem"), dir.join("b.dem"));
        std::fs::write(&cached, b"cached demo").unwrap();
        std::fs::write(&uncached, b"a demo never analysed").unwrap();
        store(
            &root,
            &cached,
            &DemoRead::now(&cached, &FileInfo::of(&cached).unwrap()).unwrap(),
            &Analysis::default(),
        )
        .unwrap();
        let plan = WorkPlan::new(&root, &[&uncached, &cached]);
        assert_eq!(plan.fresh, [false, true]);
        assert_eq!(plan.sizes, [21, 11]);
        assert_eq!(plan.order, [1, 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The CI fixture's analysis as JSON, `change`d: a whole entry every
    /// step can run on and the current schema can load, which the estimate
    /// needs now that it reads entries whole (#1619).
    fn fixture_entry(change: impl FnOnce(&mut serde_json::Value)) -> String {
        let mut value = serde_json::to_value(crate::tests_fixture::analysis()).unwrap();
        change(&mut value);
        value.to_string()
    }

    /// Writes `analysis` as `version`'s entry for a demo named `name` holding
    /// `bytes`, and prices it.
    fn price_old_entry(
        dir: &Path,
        name: &str,
        bytes: &[u8],
        version: u32,
        analysis: &str,
    ) -> CacheState {
        let demo = dir.join(format!("{name}.dem"));
        std::fs::write(&demo, bytes).unwrap();
        write_old(
            &dir.join("cache"),
            version,
            &demo,
            stamp(&demo).unwrap(),
            analysis,
        );
        cache_state(&dir.join("cache"), &demo).unwrap()
    }

    #[test]
    fn a_v16_hltv_entry_is_priced_as_a_parse_and_a_pov_one_as_an_upgrade() {
        // #1539: v16 to v17 re-parses a demo whose header has no map checksum.
        let dir = scratch("v16_estimate");
        let checksum = |n: u64| fixture_entry(|v| v["demo_info"]["map_checksum"] = n.into());
        assert_eq!(
            price_old_entry(&dir, "pov", b"a pov demo", 16, &checksum(7)),
            CacheState::Upgradable
        );
        assert_eq!(
            price_old_entry(&dir, "hltv", b"an hltv demo", 16, &checksum(0)),
            CacheState::NeedsParse(12)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_v17_entry_with_no_playback_time_is_priced_as_a_parse() {
        // #1541: v17 to v18 re-parses a demo whose directory gave no length.
        let dir = scratch("v17_estimate");
        let timed = |t: f64| fixture_entry(|v| v["demo_info"]["playback_time"] = t.into());
        assert_eq!(
            price_old_entry(&dir, "timed", b"a timed demo", 17, &fixture_entry(|_| {})),
            CacheState::Upgradable
        );
        assert_eq!(
            price_old_entry(&dir, "untimed", b"an untimed demo", 17, &timed(0.0)),
            CacheState::NeedsParse(15)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_v18_entry_with_a_doubled_playback_time_is_priced_as_a_parse() {
        // #1555 (recovered_m3_h2_v10.dem): 2680.7 s over a 1345 s span.
        // #1619: the estimate used to call every v18 entry a quick upgrade.
        let dir = scratch("v18_estimate");
        let span = |time: f64, secs: u64| {
            fixture_entry(|v| {
                v["demo_info"]["playback_time"] = time.into();
                v["state"]["current_time"]["real_offset"] =
                    serde_json::json!({"secs": secs, "nanos": 0});
            })
        };
        assert_eq!(
            price_old_entry(&dir, "doubled", b"doubled", 18, &span(2680.7, 1345)),
            CacheState::NeedsParse(7)
        );
        assert_eq!(
            price_old_entry(&dir, "honest", b"honest!", 18, &span(1350.0, 1345)),
            CacheState::Upgradable
        );
        // The untouched fixture is no re-parse either.
        assert_eq!(
            price_old_entry(&dir, "plain", b"plain", 18, &fixture_entry(|_| {})),
            CacheState::Upgradable
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_v19_entry_with_a_projectile_kill_at_a_respawn_is_priced_as_a_parse() {
        // #1591 / #1619: the kills and mortality that decide it sit deep in
        // the entry, past the head the estimate peeks at first.
        let dir = scratch("v19_estimate");
        let at_respawn = fixture_entry(|v| {
            let time = |s: u64| {
                serde_json::json!({"real_offset": {"secs": s, "nanos": 0},
                    "viewdemo_offset": {"secs": s, "nanos": 0}, "frame_index": 0})
            };
            let player = &mut v["state"]["players"][0];
            player["mortality"] = serde_json::json!([
                [time(100), "Alive"],
                [time(137), "Dead"],
                [time(139), "Alive"],
            ]);
            player["kill_streaks"] = serde_json::json!([
                {"kills": [[time(139), "StickGrenade", "victim"]]}
            ]);
        });
        assert_eq!(
            price_old_entry(&dir, "respawn", b"at respawn", 19, &at_respawn),
            CacheState::NeedsParse(10)
        );
        assert_eq!(
            price_old_entry(&dir, "fixture", b"a fixture", 19, &fixture_entry(|_| {})),
            CacheState::Upgradable
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_older_entry_does_not_decide_when_a_newer_one_upgrades() {
        // The upgrade takes the newest older folder's entry, so the estimate
        // must too: the v17 one here would re-parse, the v19 one does not.
        let dir = scratch("newest_estimate");
        let root = dir.join("cache");
        let demo = dir.join("both.dem");
        std::fs::write(&demo, b"both").unwrap();
        let untimed = fixture_entry(|v| v["demo_info"]["playback_time"] = 0.0.into());
        write_old(&root, 17, &demo, stamp(&demo).unwrap(), &untimed);
        write_old(
            &root,
            19,
            &demo,
            stamp(&demo).unwrap(),
            &fixture_entry(|_| {}),
        );
        assert_eq!(cache_state(&root, &demo), Some(CacheState::Upgradable));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newest_entry_that_reparses_is_a_parse_though_an_older_one_would_upgrade() {
        // The mirror of the test above: the upgrade stops at the newest entry
        // (v18, a doubled time) and re-parses, never falling back to the v17 one that would upgrade.
        let dir = scratch("newest_reparses");
        let root = dir.join("cache");
        let demo = dir.join("both.dem");
        std::fs::write(&demo, b"both").unwrap();
        let stamp = stamp(&demo).unwrap();
        write_old(&root, 17, &demo, stamp, &fixture_entry(|_| {}));
        write_old(
            &root,
            18,
            &demo,
            stamp,
            &fixture_entry(|v| v["demo_info"]["playback_time"] = 9000.0.into()),
        );
        assert_eq!(cache_state(&root, &demo), Some(CacheState::NeedsParse(4)));
        assert!(is_full_read(&root, &demo));
        assert!(matches!(
            upgrade(&root, &demo),
            Err(NotUpgraded::NeedsReparse(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_newest_entry_is_skipped_by_the_estimate_as_by_the_upgrade() {
        // A directory where the v19 entry should be can't be read: both fall
        // through to the v18 entry that upgrades.
        let dir = scratch("unreadable_newest");
        let root = dir.join("cache");
        let demo = dir.join("d.dem");
        std::fs::write(&demo, b"demo").unwrap();
        let stamp = stamp(&demo).unwrap();
        write_old(&root, 18, &demo, stamp, &fixture_entry(|_| {}));
        std::fs::create_dir_all(version_dir(&root, 19).join(entry_name(&demo).unwrap())).unwrap();
        assert_eq!(cache_state(&root, &demo), Some(CacheState::Upgradable));
        assert!(upgrade(&root, &demo).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every file under `dir` with its bytes, in path order.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(at) = todo.pop() {
            for entry in std::fs::read_dir(at).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                } else {
                    files.push((path.clone(), std::fs::read(&path).unwrap()));
                }
            }
        }
        files.sort();
        files
    }

    #[test]
    fn the_estimate_writes_nothing_into_the_cache() {
        let dir = scratch("estimate_writes_nothing");
        let root = dir.join("cache");
        for (version, name) in [(16, "a"), (17, "b"), (18, "c"), (19, "d")] {
            let demo = dir.join(format!("{name}.dem"));
            std::fs::write(&demo, name).unwrap();
            write_old(
                &root,
                version,
                &demo,
                stamp(&demo).unwrap(),
                &fixture_entry(|_| {}),
            );
        }
        let before = snapshot(&root);
        let demos: Vec<_> = ["a", "b", "c", "d"]
            .iter()
            .map(|n| dir.join(format!("{n}.dem")))
            .collect();
        let estimate = RescanEstimate::new(&root, &demos);
        assert_eq!(estimate.upgradable, 4);
        assert_eq!(snapshot(&root), before);
        assert!(!root.join(format!("v{SCHEMA_VERSION}")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_older_entry_is_a_parse_and_the_upgrade_agrees() {
        let dir = scratch("damaged_entries");
        let root = dir.join("cache");
        let good = fixture_entry(|_| {});
        let nested = "[".repeat(100_000);
        let cases: [(&str, String); 5] = [
            ("empty", String::new()),
            ("null", "null".into()),
            ("array", "[]".into()),
            ("nested", nested),
            ("truncated", good[..good.len() / 2].to_string()),
        ];
        for version in [16, 17, 18, 19] {
            for (name, analysis) in &cases {
                let demo = dir.join(format!("{name}{version}.dem"));
                std::fs::write(&demo, b"x").unwrap();
                write_old(&root, version, &demo, stamp(&demo).unwrap(), analysis);
                assert_eq!(
                    cache_state(&root, &demo),
                    Some(CacheState::NeedsParse(1)),
                    "{name} v{version}"
                );
                assert!(upgrade(&root, &demo).is_err(), "{name} v{version}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_estimate_stops_before_the_last_demo() {
        let dir = scratch("cancelled_estimate");
        let root = dir.join("cache");
        let demos: Vec<_> = (0..5).map(|i| dir.join(format!("{i}.dem"))).collect();
        for demo in &demos {
            std::fs::write(demo, b"demo").unwrap();
        }
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = AtomicUsize::new(0);
        let keep_going = || asked.fetch_add(1, Ordering::SeqCst) < 2;
        let cancelled = RescanEstimate::new_while_on(&root, &demos, keep_going, 1);
        assert_eq!(cancelled, None);
        assert_eq!(
            asked.load(Ordering::SeqCst),
            3,
            "asked before each demo, stopped at the third"
        );
        let all = RescanEstimate::new_while(&root, &demos, || true).unwrap();
        assert_eq!(all.to_parse, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_estimate_on_several_threads_matches_one_thread() {
        // #1714: the threads split the demos; the totals must not change.
        let dir = scratch("estimate_threads");
        let root = dir.join("cache");
        let mut demos = Vec::new();
        for i in 0..24 {
            let demo = dir.join(format!("{i}.dem"));
            std::fs::write(&demo, vec![b'x'; i + 1]).unwrap();
            match i % 3 {
                // An older entry that upgrades.
                0 => write_old(
                    &root,
                    19,
                    &demo,
                    stamp(&demo).unwrap(),
                    &fixture_entry(|_| {}),
                ),
                // An older entry too damaged to upgrade: a parse.
                1 => write_old(&root, 19, &demo, stamp(&demo).unwrap(), "{"),
                // No entry: a parse.
                _ => {}
            }
            demos.push(demo);
        }
        demos.push(dir.join("missing.dem"));
        let one = RescanEstimate::new_while_on(&root, &demos, || true, 1).unwrap();
        assert_eq!(one.upgradable, 8);
        assert_eq!(one.to_parse, 16);
        for workers in [2, 4, 8, 40] {
            assert_eq!(
                RescanEstimate::new_while_on(&root, &demos, || true, workers),
                Some(one),
                "{workers} workers"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_estimate_leaves_a_core_free_and_reads_on_at_most_eight_threads() {
        assert_eq!(estimate_workers_for(1, 1000), 1);
        assert_eq!(estimate_workers_for(2, 1000), 1);
        assert_eq!(estimate_workers_for(4, 1000), 3);
        assert_eq!(estimate_workers_for(16, 1000), MAX_ESTIMATE_WORKERS);
        assert_eq!(estimate_workers_for(16, 2), 2);
        assert_eq!(estimate_workers_for(16, 0), 1);
        assert!((1..=MAX_ESTIMATE_WORKERS).contains(&estimate_workers(1000)));
    }

    /// `n` demos with no entry, for the thread tests.
    fn plain_demos(dir: &Path, n: usize) -> Vec<PathBuf> {
        (0..n)
            .map(|i| {
                let demo = dir.join(format!("{i}.dem"));
                std::fs::write(&demo, b"demo").unwrap();
                demo
            })
            .collect()
    }

    #[test]
    fn the_estimate_really_reads_on_several_threads() {
        // #1714: without this, an estimate that quietly ran on one thread
        // would pass every other test.
        let dir = scratch("estimate_thread_ids");
        let demos = plain_demos(&dir, 40);
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());
        let all_started = std::sync::Condvar::new();
        let keep_going = || {
            let mut ids = seen.lock().unwrap();
            ids.insert(std::thread::current().id());
            all_started.notify_all();
            // Each worker holds its demo until four workers have one, so a
            // busy machine can't let one worker read every demo before the
            // others are scheduled (#1951). When fewer than four start, the
            // workers that did start fail at their first timeout, not after
            // one 10 s wait per demo. The lock is let go first, so the others
            // fail with this message too, not on a poisoned lock.
            let (ids, timeout) = all_started
                .wait_timeout_while(ids, std::time::Duration::from_secs(10), |ids| ids.len() < 4)
                .unwrap();
            let started = ids.len();
            drop(ids);
            assert!(!timeout.timed_out(), "only {started} of 4 workers started");
            true
        };
        RescanEstimate::new_while_on(&dir.join("cache"), &demos, keep_going, 4).unwrap();
        assert_eq!(seen.lock().unwrap().len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_estimate_stops_every_thread() {
        // One no, on whichever thread asks first, stops them all: the others
        // finish the demo in hand and read no more, though `keep_going`
        // would say yes to them.
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = scratch("estimate_stops_all");
        let demos = plain_demos(&dir, 200);
        let asked = AtomicUsize::new(0);
        let cancelled = RescanEstimate::new_while_on(
            &dir.join("cache"),
            &demos,
            || {
                std::thread::sleep(std::time::Duration::from_millis(1));
                asked.fetch_add(1, Ordering::SeqCst) != 0
            },
            4,
        );
        assert_eq!(cancelled, None);
        assert!(asked.load(Ordering::SeqCst) <= 8, "{asked:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_estimate_thread_uses_the_steps_a_test_set() {
        // The steps are per thread in a test: with only the calling thread's
        // V7_UPGRADES, the workers' v7 entries would price as parses.
        let _steps = migrations::use_steps(migrations::V7_UPGRADES);
        let dir = scratch("estimate_thread_steps");
        let root = dir.join("cache");
        let demos = plain_demos(&dir, 8);
        for demo in &demos {
            write_old(&root, 7, demo, stamp(demo).unwrap(), &empty_v7());
        }
        // Slow enough that every worker takes some of the demos.
        let keep_going = || {
            std::thread::sleep(std::time::Duration::from_millis(10));
            true
        };
        let estimate = RescanEstimate::new_while_on(&root, &demos, keep_going, 4).unwrap();
        assert_eq!(estimate.upgradable, 8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_demo_whose_older_entry_reparses_counts_as_a_full_read() {
        // #1619: the scan's learned read rate must count the demos it
        // actually parsed, upgrades that ended in a re-parse included.
        let dir = scratch("full_read");
        let root = dir.join("cache");
        let [upgrades, reparses, none, fresh] =
            ["up", "re", "none", "fresh"].map(|n| dir.join(format!("{n}.dem")));
        for demo in [&upgrades, &reparses, &none, &fresh] {
            std::fs::write(demo, b"demo").unwrap();
        }
        write_old(
            &root,
            19,
            &upgrades,
            stamp(&upgrades).unwrap(),
            &fixture_entry(|_| {}),
        );
        write_old(
            &root,
            18,
            &reparses,
            stamp(&reparses).unwrap(),
            &fixture_entry(|v| v["demo_info"]["playback_time"] = 9000.0.into()),
        );
        store(
            &root,
            &fresh,
            &DemoRead::now(&fresh, &FileInfo::of(&fresh).unwrap()).unwrap(),
            &Analysis::default(),
        )
        .unwrap();
        assert!(!is_full_read(&root, &upgrades));
        assert!(is_full_read(&root, &reparses));
        assert!(is_full_read(&root, &none));
        assert!(!is_full_read(&root, &fresh));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rescan_estimate_sorts_demos_by_what_the_cache_holds() {
        let _steps = migrations::use_steps(migrations::V7_UPGRADES);
        let dir = scratch("estimate");
        let root = dir.join("cache");
        let [current, older, changed, never, unreadable_upgrade] =
            ["current", "older", "changed", "never", "eight"].map(|n| dir.join(format!("{n}.dem")));
        std::fs::write(&current, b"cached demo").unwrap();
        std::fs::write(&older, b"cached by v7").unwrap();
        std::fs::write(&changed, b"changed since").unwrap();
        std::fs::write(&never, b"a demo never analysed").unwrap();
        std::fs::write(&unreadable_upgrade, b"v8 never shipped").unwrap();
        store(
            &root,
            &current,
            &DemoRead::now(&current, &FileInfo::of(&current).unwrap()).unwrap(),
            &Analysis::default(),
        )
        .unwrap();
        write_old(&root, 7, &older, stamp(&older).unwrap(), &empty_v7());
        // An entry for the file as it was: both folders miss it.
        let was = stamp(&changed).unwrap();
        write_old(&root, 7, &changed, (was.0 + 1, was.1), &empty_v7());
        write_old(&root, SCHEMA_VERSION, &changed, (was.0 + 1, was.1), "{}");
        // No step starts at v8, so its entry is a parse.
        write_old(
            &root,
            8,
            &unreadable_upgrade,
            stamp(&unreadable_upgrade).unwrap(),
            &empty_v7(),
        );

        assert_eq!(cache_state(&root, &current), Some(CacheState::Current));
        assert_eq!(cache_state(&root, &older), Some(CacheState::Upgradable));
        assert_eq!(
            cache_state(&root, &changed),
            Some(CacheState::NeedsParse(13))
        );
        assert_eq!(cache_state(&root, &dir.join("gone.dem")), None);

        let estimate = RescanEstimate::new(
            &root,
            &[
                &current,
                &older,
                &changed,
                &never,
                &unreadable_upgrade,
                &dir.join("gone.dem"),
            ],
        );
        assert_eq!(
            estimate,
            RescanEstimate {
                cached: 1,
                upgradable: 1,
                to_parse: 3,
                bytes_to_parse: 13 + 21 + 16,
            }
        );
        assert_eq!(
            RescanEstimate::new::<&Path>(&root, &[]),
            RescanEstimate::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_demo_with_no_entry_is_not_fresh() {
        let dir = scratch("fresh");
        let demo = dir.join("y.dem");
        std::fs::write(&demo, b"never analysed").unwrap();
        assert!(!is_fresh(&dir.join("cache"), &demo));
        assert!(!is_fresh(&dir.join("cache"), &dir.join("missing.dem")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_17_digit_id_is_a_steam_id() {
        assert_eq!(
            steam_id_of("76561197975574370"),
            Some("76561197975574370".to_string())
        );
        assert_eq!(steam_id_of("PLAYER_2761379"), None);
        assert_eq!(steam_id_of("CONNECTION_4"), None);
    }

    /// The layout PR #486's `native::player_index` reads and writes.
    #[test]
    fn the_players_file_is_486s_layout() {
        let json = r#"{"size_bytes":1,"modified_unix_secs":2,"demo":{"demo_type":"POV","players":[{"id":"76561197975574370","steam_id":"76561197975574370","name":"chris","recorder":true}]}}"#;
        let entry: PlayersEntry = serde_json::from_str(json).unwrap();
        assert!(entry.demo.players[0].recorder);
        assert_eq!(serde_json::to_string(&entry).unwrap(), json);
    }
}
