//! Finding a project's demos that are no longer at their saved path (#21):
//! the same file somewhere else, told by its key (size and first 64 KB) and
//! how it ends, so a renamed file is found, and another file of the same name
//! or a copy damaged after its start (#1972) is not taken.
//!
//! Suggests, never applies: the page asks before it points a row at a file.
//!
//! What is read: folder listings, the size of each `.dem`, the first 64 KB of
//! only those whose size is a missing demo's, and of only those that start as
//! one the last 64 KB (more of a file that ends in zeros), or the directory for
//! a row that says just that its file was cut off (#2059). A file in the cloud
//! ([`CloudCheck`]: online only on OneDrive or Dropbox, or on Google Drive's
//! streaming drive) is never opened, since reading any of it may download all
//! of it; the answer says one was left out instead.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use hl_demo_auditor::repair::lost_directory_in;
use serde::{Deserialize, Serialize};

use crate::log_markdown;
use crate::messages::moved_demos::{
    LocateEnd, cache_followed_line, ends_differ_line, locate_reads_line, locate_search_line,
    same_place_line,
};
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_presence::FilePresence;
use crate::sys::folder_walk::{Found, Kind, Step, Walker};
use crate::utils::demo_hasher::{
    DemoEnd, FileKey, RecordingKeys, demo_key_text, ends_as, is_same_recording, recording_keys,
};

/// A demo in the queue: where its row says it is, and the key (size and
/// first 64 KB, as text) it was scanned with; empty from a project saved
/// before keys were (#456).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnownDemo {
    pub path: String,
    pub file_key: String,
    /// How the file it was scanned from ends ([`DemoEnd::text`]). `None` from
    /// a project saved before ends were (#1972): then `cut_off`, or the key
    /// alone, decides.
    #[serde(default)]
    pub file_tail: Option<String>,
    /// That file had lost its directory: cut off before its end. With no end
    /// saved, this still tells a whole copy of the same key from it (#2059).
    #[serde(default)]
    pub cut_off: bool,
}

impl KnownDemo {
    /// What tells this demo's file from others with its key.
    fn end(&self) -> SavedEnd<'_> {
        match self.file_tail.as_deref() {
            Some(tail) => SavedEnd::Tail(tail),
            None if self.cut_off => SavedEnd::CutOff,
            None => SavedEnd::Unknown,
        }
    }

    /// Whether the file at `path`, which starts as this demo's did, also ends
    /// as it did, as far as the row says. `None` when it can't be read. Reads
    /// the last 64 KB for a saved end (more of a file that ends in zeros), the
    /// directory for a cut-off file with none, and nothing for a row that says
    /// neither.
    pub fn ends_as(&self, path: &Path) -> Option<bool> {
        match self.end() {
            SavedEnd::Tail(tail) => ends_as(path, Some(tail)),
            SavedEnd::CutOff => lost_directory_in(path).ok(),
            SavedEnd::Unknown => Some(true),
        }
    }

    /// Whether the file at `path` is the one this demo was scanned from, in
    /// either protocol (#1553). Reads its first 64 KB, and when the start fits
    /// what [`KnownDemo::ends_as`] needs.
    pub fn compare(&self, path: &Path) -> FileMatch {
        match is_same_recording(path, &self.file_key) {
            None => FileMatch::Unreadable,
            Some(false) => FileMatch::Different,
            Some(true) => match self.ends_as(path) {
                None => FileMatch::Unreadable,
                Some(false) => FileMatch::DifferentEnd,
                Some(true) => FileMatch::Same,
            },
        }
    }
}

/// What a row says about how its demo's file ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SavedEnd<'a> {
    /// The end itself ([`DemoEnd::text`]).
    Tail(&'a str),
    /// Only that it was cut off before its end.
    CutOff,
    /// Nothing: the key alone decides.
    Unknown,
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
    /// No `candidate`, but a file in the cloud has this demo's size: it may
    /// be the one, and was not read to find out.
    #[serde(default)]
    pub online_only: bool,
    /// No `candidate`, but a file with this demo's size and start that ends
    /// differently was found: most likely a damaged copy (#1972).
    #[serde(default)]
    pub ends_differ: bool,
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
    /// Its size and first 64 KB are the demo's, but it ends differently: most
    /// likely a damaged copy of it (#1972).
    #[serde(rename = "different_end")]
    DifferentEnd,
    /// It isn't there, or can't be read.
    Unreadable,
}

/// Whether each file is the demo with the key and end beside it
/// ([`KnownDemo::compare`]). Reads every one, in the cloud or not: the user
/// picked these.
pub fn match_files(files: &[KnownDemo]) -> Vec<FileMatch> {
    let mut presence = FilePresence::new();
    files
        .iter()
        .map(|f| {
            let path = Path::new(&f.path);
            if presence.is_file(path) {
                f.compare(path)
            } else {
                FileMatch::Unreadable
            }
        })
        .collect()
}

/// A row the queue now reads from another file of the same recording: the
/// path it had, the one it has now, and the key and end it was scanned with
/// (#1973).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelocatedDemo {
    pub from: String,
    pub to: String,
    pub file_key: String,
    #[serde(default)]
    pub file_tail: Option<String>,
    #[serde(default)]
    pub cut_off: bool,
}

impl RelocatedDemo {
    /// Whether the file it is read from now is the very one it was scanned
    /// from, not that recording in the other protocol.
    fn is_same_file(&self) -> bool {
        let row = KnownDemo {
            path: self.to.clone(),
            file_key: self.file_key.clone(),
            file_tail: self.file_tail.clone(),
            cut_off: self.cut_off,
        };
        let to = Path::new(&self.to);
        !row.file_key.is_empty()
            && demo_key_text(to).as_deref() == Some(row.file_key.as_str())
            && row.ends_as(to) == Some(true)
    }
}

/// Moves each relocated demo's analyzer cache entry to its new path, so the
/// match grouping, which reads the cache by path, places it without a parse
/// (#1973). Only for a demo whose new file has the very key it was scanned
/// with, and its end: the entry describes that file, a key that matches only
/// in the other protocol (#1553) is a different file, and so is a damaged copy
/// picked by hand all the same (#1972). Logs one line with the counts.
/// Returns how many demos have an entry at their new path now.
pub fn follow_cache_entries(demos: &[RelocatedDemo]) -> usize {
    let started = Instant::now();
    let followed = follow_cache_entries_in(&crate::analyzer_cache_root(), demos);
    log_markdown(&cache_followed_line(
        followed,
        demos.len(),
        started.elapsed().as_millis(),
    ));
    followed
}

fn follow_cache_entries_in(root: &Path, demos: &[RelocatedDemo]) -> usize {
    // A loop, not a filter: following writes and removes cache files.
    let mut followed = 0;
    for d in demos {
        if d.is_same_file()
            && analysis::cache::follow_moved_demo(root, Path::new(&d.from), Path::new(&d.to))
        {
            followed += 1;
        }
    }
    followed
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

/// How far a search has got, for the page's progress line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocateProgress {
    /// Some demos are missing: the search for the `missing` ones that have a
    /// key starts. Sent once, and not at all when nothing needs looking for
    /// (#958).
    Searching { missing: usize },
    /// `done` of the `total` missing demos have been looked for at the same
    /// place under the folder one was located in. Sent for every demo; the
    /// caller throttles.
    SamePlace { done: usize, total: usize },
}

/// For every demo of the request whose file is gone, looks for a `.dem` that
/// is the same demo (key and end): at the same place under the folder one was
/// located in (`moved`), then through `search_dirs`, recursively and bounded.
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
/// Tells `on_progress` how far it is. Writes the activity log.
pub fn locate_missing_demos(
    request: &LocateRequest,
    on_progress: &mut dyn FnMut(LocateProgress),
) -> Vec<MissingDemo> {
    let mut started = None;
    let mut cloud = CloudCheck::new();
    let located = locate_within(
        request,
        LOCATE_LIMITS,
        &mut Surroundings {
            elapsed: &mut || started.get_or_insert_with(Instant::now).elapsed(),
            in_cloud: &mut |path| cloud.is_online_only(path),
        },
        on_progress,
    );
    if located.files_read + located.files_left_unread > 0 {
        log_markdown(&locate_reads_line(
            located.files_read,
            located.files_left_unread,
        ));
    }
    if located.ends_differ > 0 {
        log_markdown(&ends_differ_line(located.ends_differ));
    }
    cloud.log_drives_met();
    located.missing
}

/// The clock and the cloud as a search sees them; a test passes its own.
struct Surroundings<'s> {
    /// The time since its first call, which is when the folder search begins.
    elapsed: &'s mut dyn FnMut() -> Duration,
    /// Whether reading a file may download it.
    in_cloud: &'s mut dyn FnMut(&Path) -> bool,
}

/// What one search answers, and what it read to get there.
struct Located {
    missing: Vec<MissingDemo>,
    /// Files whose first 64 KB were read.
    files_read: usize,
    /// Files in the cloud left unread.
    files_left_unread: usize,
    /// Files that start as a missing demo but end differently, not offered.
    ends_differ: usize,
}

/// `dir` as a folder that means the same whatever the current folder is: a
/// bare drive (`H:`, what is left of `H:\a.dem` without its name) is to
/// Windows the current folder on that drive, and is made its top folder.
fn rooted(dir: &Path) -> PathBuf {
    let mut parts = dir.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Prefix(_)), None) if !dir.has_root() => {
            dir.join(std::path::MAIN_SEPARATOR_STR)
        }
        _ => dir.to_path_buf(),
    }
}

/// The request's folders to search, without those on a drive that is gone.
fn search_folders(request: &LocateRequest, presence: &mut FilePresence) -> Vec<PathBuf> {
    request
        .search_dirs
        .iter()
        .map(|d| rooted(d))
        .filter(|d| presence.drive_answers(d))
        .collect()
}

fn locate_within(
    request: &LocateRequest,
    limits: LocateLimits,
    around: &mut Surroundings,
    on_progress: &mut dyn FnMut(LocateProgress),
) -> Located {
    let mut presence = FilePresence::new();
    let gone: Vec<&KnownDemo> = request
        .demos
        .iter()
        .filter(|d| !presence.is_file(Path::new(&d.path)))
        .collect();
    let mut search = Search::new(&gone, &request.taken);
    if !search.wanted.is_empty() {
        on_progress(LocateProgress::Searching {
            missing: search.wanted.len(),
        });
        if let Some(moved) = &request.moved {
            search.look_at_same_place(moved, &mut presence, around, on_progress);
        }
        let dirs = search_folders(request, &mut presence);
        search.look_through(&dirs, limits, around);
    }
    Located {
        files_read: search.files_read,
        files_left_unread: search.files_left_unread,
        ends_differ: search.ends_differ.len(),
        missing: search.into_answer(&gone),
    }
}

/// A missing demo with a saved key: what the search looks for.
struct Wanted<'a> {
    /// Its place in the list of missing demos.
    index: usize,
    path: &'a str,
    key: &'a str,
    /// Its row, asked how it ends.
    demo: &'a KnownDemo,
    size: u64,
    /// The file at the same place under the new folder.
    at_same_place: Option<PathBuf>,
}

/// A file the folder search found that is some missing demo.
struct FoundFile {
    path: PathBuf,
    /// Read only when a demo it may be has its end saved.
    end: Option<DemoEnd>,
    /// Read only when a demo it may be is known just to have been cut off.
    cut_off: Option<bool>,
}

impl FoundFile {
    /// The file at `path`, read for what tells demos with these `ends` apart.
    fn read(path: &Path, ends: &[SavedEnd]) -> Self {
        let any_tail = ends.iter().any(|end| matches!(end, SavedEnd::Tail(_)));
        Self {
            path: path.to_path_buf(),
            end: any_tail.then(|| DemoEnd::of(path)).flatten(),
            cut_off: ends
                .contains(&SavedEnd::CutOff)
                .then(|| lost_directory_in(path).ok())
                .flatten(),
        }
    }

    /// Whether it ends as a demo saved with `end` does.
    fn ends_as(&self, end: SavedEnd) -> bool {
        match end {
            SavedEnd::Tail(tail) => self.end.as_ref().is_some_and(|end| end.is(tail)),
            SavedEnd::CutOff => self.cut_off == Some(true),
            SavedEnd::Unknown => true,
        }
    }
}

struct Search<'a> {
    wanted: Vec<Wanted<'a>>,
    /// Files that can't be a candidate: the rows' own, and those settled at
    /// the same place. As [`same_path_key`].
    used: HashSet<String>,
    /// The files the folder search found, nearest first, by recording: the
    /// name [`Search::recording`] gives each key.
    found: HashMap<String, Vec<FoundFile>>,
    /// How many files `found` holds.
    files_found: usize,
    /// Both keys of each recording read, to the one name they share.
    recordings: HashMap<String, String>,
    /// What each file of a wanted size turned out to be, `None` for one left
    /// unread or unreadable, so none is read or counted twice. By
    /// [`same_path_key`].
    read: HashMap<String, Option<RecordingKeys>>,
    /// Sizes of the files in the cloud left unread.
    online_only: HashSet<u64>,
    files_left_unread: usize,
    files_read: usize,
    /// Files that start as a demo looked for and end differently (#1972), by
    /// [`same_path_key`]: one can be met at the same place and in a folder.
    ends_differ: HashSet<String>,
    /// The demos they start as, by their place in the list of missing demos.
    ends_differ_from: HashSet<usize>,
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
                    demo: d,
                    size: FileKey::from_text(&d.file_key)?.size,
                    at_same_place: None,
                })
            })
            .collect();
        Self {
            wanted,
            used: taken.iter().map(|p| same_path_key(p)).collect(),
            found: HashMap::new(),
            files_found: 0,
            recordings: HashMap::new(),
            read: HashMap::new(),
            online_only: HashSet::new(),
            files_left_unread: 0,
            files_read: 0,
            ends_differ: HashSet::new(),
            ends_differ_from: HashSet::new(),
            stopped_early: false,
        }
    }

    /// Reads which recording `path` is, when its size is `wanted_size(size)`
    /// and it isn't in the cloud. Counts the file as read or left unread,
    /// remembers a cloud file's size for the answer's `online_only`, and
    /// remembers the result, so asking again costs no second read.
    fn read_keys(
        &mut self,
        path: &Path,
        in_cloud: &mut dyn FnMut(&Path) -> bool,
        wanted_size: impl Fn(u64) -> bool,
    ) -> Option<RecordingKeys> {
        let id = same_path_key(&path.to_string_lossy());
        if let Some(keys) = self.read.get(&id) {
            return keys.clone();
        }
        let size = std::fs::metadata(path).ok()?.len();
        if !wanted_size(size) {
            return None;
        }
        let keys = if in_cloud(path) {
            self.online_only.insert(size);
            self.files_left_unread += 1;
            None
        } else {
            self.files_read += 1;
            recording_keys(path)
        };
        self.read.insert(id, keys.clone());
        keys
    }

    /// The one name of the recording `key` is of: a demo's key in protocol 47
    /// and in 48 are two texts for one recording (#1553), and which two
    /// belong together is known once a file of it was read.
    fn recording<'k>(&'k self, key: &'k str) -> &'k str {
        self.recordings.get(key).map_or(key, String::as_str)
    }

    /// Looks for each demo where it would be had its whole folder moved with
    /// the one located by hand: exact paths, so no search.
    fn look_at_same_place(
        &mut self,
        moved: &MovedFile,
        presence: &mut FilePresence,
        around: &mut Surroundings,
        on_progress: &mut dyn FnMut(LocateProgress),
    ) {
        let started = Instant::now();
        let Some(roots) = MovedRoots::of(moved) else {
            return;
        };
        let total = self.wanted.len();
        for i in 0..total {
            on_progress(LocateProgress::SamePlace { done: i, total });
            let Wanted {
                key, demo, size, ..
            } = self.wanted[i];
            let Some(place) = roots.place_of(self.wanted[i].path) else {
                continue;
            };
            let id = same_path_key(&place.to_string_lossy());
            if self.used.contains(&id) || !presence.is_file(&place) {
                continue;
            }
            let keys = self.read_keys(&place, around.in_cloud, |s| s == size);
            if !keys.is_some_and(|k| k.are_of(key)) {
                continue;
            }
            match demo.ends_as(&place) {
                Some(true) => {
                    self.used.insert(id);
                    self.wanted[i].at_same_place = Some(place);
                }
                Some(false) => {
                    self.ends_differ.insert(id);
                    self.ends_differ_from.insert(self.wanted[i].index);
                }
                None => {}
            }
        }
        on_progress(LocateProgress::SamePlace { done: total, total });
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

    fn look_at_file(&mut self, found: &Found, in_cloud: &mut dyn FnMut(&Path) -> bool) {
        if !found.is_demo()
            || self
                .used
                .contains(&same_path_key(&found.path.to_string_lossy()))
        {
            return;
        }
        let sizes: HashSet<u64> = self.open().map(|w| w.size).collect();
        let Some(keys) = self.read_keys(&found.path, in_cloud, |s| sizes.contains(&s)) else {
            return;
        };
        let (starts_as, ends): (Vec<usize>, Vec<SavedEnd>) = self
            .open()
            .filter(|w| keys.are_of(w.key))
            .map(|w| (w.index, w.demo.end()))
            .unzip();
        if ends.is_empty() {
            return;
        }
        let file = FoundFile::read(&found.path, &ends);
        if !ends.iter().any(|end| file.ends_as(*end)) {
            // One whose end can't be read is no candidate either, but nothing
            // says that it is damaged.
            if file.end.is_some() || file.cut_off.is_some() {
                self.ends_differ
                    .insert(same_path_key(&found.path.to_string_lossy()));
                self.ends_differ_from.extend(starts_as);
            }
            return;
        }
        let recording = keys.shared_name().to_owned();
        for key in keys.texts() {
            self.recordings.insert(key.to_owned(), recording.clone());
        }
        self.found.entry(recording).or_default().push(file);
        self.files_found += 1;
    }

    /// Whether the files found are enough for all of the `looked_for` demos,
    /// each its own. Works the assignment out only once there are as many
    /// files as demos: a search for thousands of them asks this at every
    /// folder, within its time budget.
    fn has_all(&self, looked_for: usize) -> bool {
        self.files_found >= looked_for && self.assign().len() == looked_for
    }

    fn look_through(&mut self, dirs: &[PathBuf], limits: LocateLimits, around: &mut Surroundings) {
        let looked_for = self.open().count();
        if looked_for == 0 {
            return;
        }
        // Starts the clock.
        (around.elapsed)();
        // A search folder listed twice, or inside another, is read once.
        let mut visited = HashSet::new();
        let roots: Vec<&PathBuf> = dirs
            .iter()
            .filter(|d| visited.insert(same_path_key(&d.to_string_lossy())))
            .collect();
        let mut deepest = 0;
        let mut out_of_time = false;
        let mut has_all = false;
        // `files_found` when `has_all` was last asked.
        let mut asked_at = 0;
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
                    if self.files_found != asked_at {
                        asked_at = self.files_found;
                        has_all = self.has_all(looked_for);
                    }
                    if has_all {
                        return Step::Stop;
                    }
                    folder = parent.to_path_buf();
                }
                if (around.elapsed)() >= limits.budget {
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
                        self.look_at_file(found, around.in_cloud);
                        Step::Enter
                    }
                }
            });
        self.stopped_early = (out_of_time || !outcome.complete) && !self.has_all(looked_for);
        let end = match (self.stopped_early, out_of_time) {
            (false, _) => LocateEnd::Finished,
            (true, true) => LocateEnd::TimeCap,
            (true, false) => LocateEnd::EntryCap,
        };
        log_markdown(&locate_search_line(
            roots.len(),
            deepest,
            (around.elapsed)().as_millis(),
            end,
            self.assign().len(),
            looked_for,
        ));
    }

    /// Which found file goes to which demo, by its place in the list of
    /// missing demos: one with the demo's own name first, then the nearest.
    /// Demos whose end is saved choose first: one without takes any file of
    /// its recording, and could take the only one another can use.
    fn assign(&self) -> HashMap<usize, &Path> {
        let mut left: HashMap<&str, Vec<&FoundFile>> = self
            .found
            .iter()
            .map(|(recording, files)| (recording.as_str(), files.iter().collect()))
            .collect();
        let mut given = HashMap::new();
        for (end_saved, by_name) in [(true, true), (true, false), (false, true), (false, false)] {
            for w in self
                .open()
                .filter(|w| (w.demo.end() != SavedEnd::Unknown) == end_saved)
            {
                if given.contains_key(&w.index) {
                    continue;
                }
                let Some(files) = left.get_mut(self.recording(w.key)) else {
                    continue;
                };
                let pick = files.iter().position(|f| {
                    f.ends_as(w.demo.end()) && (!by_name || same_name(&f.path, Path::new(w.path)))
                });
                if let Some(at) = pick {
                    given.insert(w.index, files.remove(at).path.as_path());
                }
            }
        }
        given
    }

    fn into_answer(self, gone: &[&KnownDemo]) -> Vec<MissingDemo> {
        let mut candidates: HashMap<usize, PathBuf> = self
            .assign()
            .into_iter()
            .map(|(index, path)| (index, path.to_path_buf()))
            .collect();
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
                    ends_differ: candidate.is_none() && self.ends_differ_from.contains(&i),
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
