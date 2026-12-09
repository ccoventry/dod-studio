//! Finding a project's demos that are no longer at their saved path (#21):
//! the same file somewhere else, told by its key (size and first 64 KB), so a
//! renamed file is found and another file of the same name is not taken.
//!
//! Suggests, never applies: the page asks before it points a row at a file.
//!
//! What is read: folder listings, the size of each `.dem`, and the first
//! 64 KB of only those whose size is a missing demo's. A file that is online
//! only (OneDrive, Dropbox) is never opened, since reading any of it
//! downloads all of it; the answer says one was left out instead. Google
//! Drive's streaming drive marks no file that way and fetches what is read,
//! so its files are told apart like local ones.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::log_markdown;
use crate::messages::moved_demos::{
    LocateEnd, locate_reads_line, locate_search_line, same_place_line,
};
use crate::sys::cloud_file::is_placeholder;
use crate::sys::file_presence::FilePresence;
use crate::sys::folder_walk::{Found, Kind, Step, Walker};
use crate::utils::demo_hasher::{FileKey, demo_key_text};

/// A demo in the queue: where its row says it is, and the key (size and
/// first 64 KB, as text) it was scanned with; empty from a project saved
/// before keys were (#456).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnownDemo {
    pub path: String,
    pub file_key: String,
}

/// A project demo that is no longer at its saved path, and the file that
/// looks like it moved there, if one was found (#21).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MissingDemo {
    pub path: String,
    pub candidate: Option<String>,
    /// The search ended on its time or entry limit before it had looked
    /// everywhere, so a demo with no `candidate` may still be in a folder it
    /// did not reach.
    #[serde(default)]
    pub search_stopped_early: bool,
    /// No `candidate`, but an online-only file has this demo's size: it may
    /// be the one, and was not downloaded to find out.
    #[serde(default)]
    pub online_only: bool,
}

/// A demo that was just located by hand: its old path and its new one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovedFile {
    pub from: String,
    pub to: String,
}

/// One search: the demos to check, and where to look for the missing ones.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LocateRequest {
    pub demos: Vec<KnownDemo>,
    /// Folders to search, the likeliest first.
    pub search_dirs: Vec<PathBuf>,
    /// Files the queue's rows use: never a candidate. Two rows on one file
    /// would share its take records.
    #[serde(default)]
    pub taken: Vec<String>,
    /// Set after one demo was located by hand: the others are first looked
    /// for at the same place under its new folder.
    #[serde(default)]
    pub moved: Option<MovedFile>,
}

/// Whether a file is the demo a row was scanned from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileMatch {
    Same,
    Different,
    /// It isn't there, or can't be read.
    Unreadable,
}

/// Whether each file has the key beside it. Reads the first 64 KB of every
/// one, online-only or not: the user picked these.
pub fn match_files(files: &[KnownDemo]) -> Vec<FileMatch> {
    let mut presence = FilePresence::new();
    files
        .iter()
        .map(|f| {
            let path = Path::new(&f.path);
            match presence
                .is_file(path)
                .then(|| demo_key_text(path))
                .flatten()
            {
                None => FileMatch::Unreadable,
                Some(key) if key == f.file_key => FileMatch::Same,
                Some(_) => FileMatch::Different,
            }
        })
        .collect()
}

/// The most folder entries one search for moved demos reads.
pub const LOCATE_MAX_ENTRIES: usize = 50_000;

/// How far the search for a moved demo goes, so pointing it at a drive root
/// cannot turn a project load into a hang. Fixed, with no setting (#1376):
/// folder levels below each search folder, the time it may take whatever the
/// depth, and a cap on entries read.
const LOCATE_LIMITS: LocateLimits = LocateLimits {
    max_depth: 3,
    max_entries: LOCATE_MAX_ENTRIES,
    budget: Duration::from_secs(2),
};

/// The three limits of one search.
#[derive(Clone, Copy)]
struct LocateLimits {
    max_depth: usize,
    max_entries: usize,
    budget: Duration,
}

/// For every demo of the request whose file is gone, looks for a `.dem` with
/// the same key: at the same place under the folder one was located in
/// (`moved`), then through `search_dirs`, recursively and bounded.
///
/// The search is breadth-first across all of `search_dirs` together, in the
/// order given: every folder's own files, then every first-level subfolder,
/// and so on. A demo moved one folder down is found before the entry budget
/// can be spent deep inside some large folder listed earlier (a whole `dod/`,
/// say), which is what a depth-first walk did.
///
/// A file is the candidate of one demo at most. Of several files that are
/// one demo, the one at the same place wins, then one with the demo's own
/// name, then the nearest. A demo with no saved key can only be reported
/// missing.
///
/// `on_search(n)` is called once, before anything is looked for, with the
/// number of missing demos that have a key, so the page can say so (#958);
/// not at all when nothing needs looking for. Writes the activity log.
pub fn locate_missing_demos(
    request: &LocateRequest,
    on_search: &mut dyn FnMut(usize),
) -> Vec<MissingDemo> {
    let mut started = None;
    locate_within(
        request,
        LOCATE_LIMITS,
        &mut || started.get_or_insert_with(Instant::now).elapsed(),
        on_search,
    )
}

/// `elapsed` is the time since its first call, which is when the folder
/// search begins (a test passes its own).
fn locate_within(
    request: &LocateRequest,
    limits: LocateLimits,
    elapsed: &mut dyn FnMut() -> Duration,
    on_search: &mut dyn FnMut(usize),
) -> Vec<MissingDemo> {
    let mut presence = FilePresence::new();
    let gone: Vec<&KnownDemo> = request
        .demos
        .iter()
        .filter(|d| !presence.is_file(Path::new(&d.path)))
        .collect();
    let mut search = Search::new(&gone, &request.taken);
    if !search.wanted.is_empty() {
        on_search(search.wanted.len());
        if let Some(moved) = &request.moved {
            search.look_at_same_place(moved, &mut presence);
        }
        let dirs: Vec<&PathBuf> = request
            .search_dirs
            .iter()
            .filter(|d| presence.drive_answers(d))
            .collect();
        search.look_through(&dirs, limits, elapsed);
    }
    search.into_answer(&gone)
}

/// A missing demo with a saved key: what the search looks for.
struct Wanted<'a> {
    /// Its place in the list of missing demos.
    index: usize,
    path: &'a str,
    key: &'a str,
    size: u64,
    /// The file at the same place under the new folder.
    at_same_place: Option<PathBuf>,
}

struct Search<'a> {
    wanted: Vec<Wanted<'a>>,
    /// Files that can't be a candidate: the rows' own, and those settled at
    /// the same place. As [`same_path_key`].
    used: HashSet<String>,
    /// The files the folder search found, by key, nearest first.
    found: HashMap<String, Vec<PathBuf>>,
    /// Sizes of the online-only files left unread.
    online_only: HashSet<u64>,
    online_only_files: usize,
    keys_read: usize,
    stopped_early: bool,
}

impl<'a> Search<'a> {
    fn new(gone: &[&'a KnownDemo], taken: &[String]) -> Self {
        let wanted = gone
            .iter()
            .enumerate()
            .filter_map(|(index, d)| {
                Some(Wanted {
                    index,
                    path: &d.path,
                    key: &d.file_key,
                    size: FileKey::from_text(&d.file_key)?.size,
                    at_same_place: None,
                })
            })
            .collect();
        Self {
            wanted,
            used: taken.iter().map(|p| same_path_key(p)).collect(),
            found: HashMap::new(),
            online_only: HashSet::new(),
            online_only_files: 0,
            keys_read: 0,
            stopped_early: false,
        }
    }

    /// `path`'s key, when its size is `wanted_size(size)` and reading it
    /// downloads nothing.
    fn key_of(&mut self, path: &Path, wanted_size: impl Fn(u64) -> bool) -> Option<String> {
        let size = std::fs::metadata(path).ok()?.len();
        if !wanted_size(size) {
            return None;
        }
        if is_placeholder(path) {
            self.online_only.insert(size);
            self.online_only_files += 1;
            return None;
        }
        self.keys_read += 1;
        demo_key_text(path)
    }

    /// Looks for each demo where it would be had its whole folder moved with
    /// the one located by hand: exact paths, so no search.
    fn look_at_same_place(&mut self, moved: &MovedFile, presence: &mut FilePresence) {
        let started = Instant::now();
        let Some(roots) = MovedRoots::of(moved) else {
            return;
        };
        for i in 0..self.wanted.len() {
            let (key, size) = (self.wanted[i].key, self.wanted[i].size);
            let Some(place) = roots.place_of(self.wanted[i].path) else {
                continue;
            };
            let id = same_path_key(&place.to_string_lossy());
            if self.used.contains(&id) || !presence.is_file(&place) {
                continue;
            }
            if self.key_of(&place, |s| s == size).as_deref() == Some(key) {
                self.used.insert(id);
                self.wanted[i].at_same_place = Some(place);
            }
        }
        log_markdown(&same_place_line(
            self.wanted
                .iter()
                .filter(|w| w.at_same_place.is_some())
                .count(),
            self.wanted.len(),
            started.elapsed().as_millis(),
        ));
    }

    /// The demos the folder search still looks for.
    fn open(&self) -> impl Iterator<Item = &Wanted<'a>> {
        self.wanted.iter().filter(|w| w.at_same_place.is_none())
    }

    /// Whether the files found are enough for every demo looked for, each
    /// its own.
    fn has_all(&self) -> bool {
        let mut needed: HashMap<&str, usize> = HashMap::new();
        for w in self.open() {
            *needed.entry(w.key).or_default() += 1;
        }
        needed
            .iter()
            .all(|(key, n)| self.found.get(*key).is_some_and(|files| files.len() >= *n))
    }

    fn look_at_file(&mut self, found: &Found) {
        if !found.is_demo()
            || self
                .used
                .contains(&same_path_key(&found.path.to_string_lossy()))
        {
            return;
        }
        let sizes: HashSet<u64> = self.open().map(|w| w.size).collect();
        if let Some(key) = self.key_of(&found.path, |s| sizes.contains(&s))
            && self.open().any(|w| w.key == key)
        {
            self.found.entry(key).or_default().push(found.path.clone());
        }
    }

    fn look_through(
        &mut self,
        dirs: &[&PathBuf],
        limits: LocateLimits,
        elapsed: &mut dyn FnMut() -> Duration,
    ) {
        let looked_for = self.open().count();
        if looked_for == 0 {
            return;
        }
        // Starts the clock.
        elapsed();
        // A search folder listed twice, or inside another, is read once.
        let mut visited = HashSet::new();
        let roots: Vec<&PathBuf> = dirs
            .iter()
            .copied()
            .filter(|d| visited.insert(same_path_key(&d.to_string_lossy())))
            .collect();
        let mut deepest = 0;
        let mut out_of_time = false;
        let mut folder = PathBuf::new();
        let outcome = Walker::new()
            .breadth_first()
            // A deleted copy in the Recycle Bin has the same key (#843).
            .skip_system_folders()
            // Folders max_depth below a search folder are still read.
            .max_depth(limits.max_depth + 1)
            .max_entries(limits.max_entries)
            .walk_roots(&roots, &mut |found| {
                // Enough is only called between folders: "match - Copy.dem"
                // is listed before "match.dem", which is the better answer.
                let parent = found.path.parent().unwrap_or(&found.path);
                if parent != folder {
                    if self.has_all() {
                        return Step::Stop;
                    }
                    folder = parent.to_path_buf();
                }
                if elapsed() >= limits.budget {
                    out_of_time = true;
                    return Step::Stop;
                }
                deepest = deepest.max(found.depth - 1);
                match found.kind {
                    Kind::Dir => visited
                        .insert(same_path_key(&found.path.to_string_lossy()))
                        .into(),
                    Kind::Link => Step::Skip,
                    Kind::File => {
                        self.look_at_file(found);
                        Step::Enter
                    }
                }
            });
        self.stopped_early = !self.has_all() && (out_of_time || !outcome.complete);
        let end = match (self.stopped_early, out_of_time) {
            (false, _) => LocateEnd::Finished,
            (true, true) => LocateEnd::TimeCap,
            (true, false) => LocateEnd::EntryCap,
        };
        log_markdown(&locate_search_line(
            roots.len(),
            deepest,
            elapsed().as_millis(),
            end,
            self.assign().len(),
            looked_for,
        ));
        if self.keys_read + self.online_only_files > 0 {
            log_markdown(&locate_reads_line(self.keys_read, self.online_only_files));
        }
    }

    /// Which found file goes to which demo, by its place in the list of
    /// missing demos: one with the demo's own name first, then the nearest.
    fn assign(&self) -> HashMap<usize, PathBuf> {
        let mut left = self.found.clone();
        let mut given = HashMap::new();
        for by_name in [true, false] {
            for w in self.open() {
                if given.contains_key(&w.index) {
                    continue;
                }
                let Some(files) = left.get_mut(w.key) else {
                    continue;
                };
                let pick = files
                    .iter()
                    .position(|f| !by_name || same_name(f, Path::new(w.path)));
                if let Some(at) = pick {
                    given.insert(w.index, files.remove(at));
                }
            }
        }
        given
    }

    fn into_answer(self, gone: &[&KnownDemo]) -> Vec<MissingDemo> {
        let mut candidates = self.assign();
        let mut sizes = HashMap::new();
        for w in self.wanted {
            sizes.insert(w.index, w.size);
            if let Some(place) = w.at_same_place {
                candidates.insert(w.index, place);
            }
        }
        gone.iter()
            .enumerate()
            .map(|(i, d)| {
                let candidate = candidates
                    .remove(&i)
                    .map(|p| p.to_string_lossy().into_owned());
                MissingDemo {
                    path: d.path.clone(),
                    search_stopped_early: self.stopped_early && candidate.is_none(),
                    online_only: candidate.is_none()
                        && sizes.get(&i).is_some_and(|s| self.online_only.contains(s)),
                    candidate,
                }
            })
            .collect()
    }
}

/// The folder a located demo's tree moved from and to: its old and new
/// folders without the folders they both end in, so `G:\demos\2025` →
/// `H:\x\demos\2025` is `G:` → `H:\x`, and `G:\demos\2024` follows too.
struct MovedRoots {
    from: Vec<String>,
    to: Vec<String>,
}

impl MovedRoots {
    /// `None` when the demo was only renamed: nothing else moved with it.
    fn of(moved: &MovedFile) -> Option<Self> {
        let mut from = path_parts(&moved.from);
        let mut to = path_parts(&moved.to);
        from.pop()?;
        to.pop()?;
        // The drive itself is never taken off.
        while from.len() > 1
            && to.len() > 1
            && let (Some(a), Some(b)) = (from.last(), to.last())
            && same_text(a, b)
        {
            from.pop();
            to.pop();
        }
        let same = from.len() == to.len() && from.iter().zip(&to).all(|(a, b)| same_text(a, b));
        (!same).then_some(Self { from, to })
    }

    /// Where the demo at `path` would be now; `None` when it was elsewhere.
    fn place_of(&self, path: &str) -> Option<PathBuf> {
        let parts = path_parts(path);
        let inside = parts.len() > self.from.len()
            && self.from.iter().zip(&parts).all(|(a, b)| same_text(a, b));
        inside.then(|| {
            let moved: Vec<&str> = self
                .to
                .iter()
                .chain(&parts[self.from.len()..])
                .map(String::as_str)
                .collect();
            PathBuf::from(moved.join(std::path::MAIN_SEPARATOR_STR))
        })
    }
}

fn path_parts(path: &str) -> Vec<String> {
    path.split(['/', '\\']).map(str::to_owned).collect()
}

/// Names compare the way Windows compares them.
fn same_text(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn same_name(a: &Path, b: &Path) -> bool {
    match (a.file_name(), b.file_name()) {
        (Some(a), Some(b)) => same_text(&a.to_string_lossy(), &b.to_string_lossy()),
        _ => false,
    }
}

/// Paths compare the way Windows does: case-insensitive, either slash.
pub fn same_path_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

#[cfg(test)]
#[path = "moved_demos_tests.rs"]
mod tests;
