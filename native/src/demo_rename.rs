//! The Demo Auditor's renamer (#469): what each demo's name can be built
//! from, renaming in place, and a log that undoes a batch.
//!
//! The names themselves are built in the frontend (`studio/src/demo_rename.js`,
//! on #441's template engine). This side reads the facts, does the renames
//! and keeps the log, and refuses anything that isn't a plain rename within
//! the demo's own folder or that would replace a file.
//!
//! A rename keeps the demo's size and modified time, so a project that
//! pointed at the old name finds it again by its key (#21). The analyzer
//! cache is keyed on the path, so its entry moves with the demo.
//!
//! A demo converted in place from protocol 47 (#1553) is one of a pair: its
//! original is kept beside it as `<stem>_p47.dem`, tied to it by that name.
//! Renaming the demo renames its kept original with it (to
//! `<newstem>_p47.dem`, or `_p47-2` and on when that is taken), and the
//! convert record follows both, so the pair stays a pair and its Undo still
//! finds them.

use std::path::{Path, PathBuf};

use analysis::Team;
use analysis::{Analysis, TeamTag};
use serde::{Deserialize, Serialize};

use crate::shared::paths::REFUSED_IN_FILE_NAMES;
use crate::sys::file_presence::FilePresence;

/// Where the logs go under the app's data folder.
pub const LOG_FOLDER: &str = "demo_rename_logs";

/// What a demo's new name can be built from.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct DemoFacts {
    pub path: String,
    /// With `.dem`.
    pub file_name: String,
    pub map: Option<String>,
    pub modified_unix_secs: Option<u64>,
    /// With the date, what tells it from another recording put in its place
    /// before Rename is pressed ([`ListedRename`]).
    pub size_bytes: Option<u64>,
    /// `"pov"` or `"hltv"`.
    pub demo_type: String,
    /// The recording player, in a POV demo whose recorder was found.
    pub name: Option<String>,
    /// The recording player's SteamID64, for the Players tab's Use as name
    /// (#686). `None` when the demo carries none (a bot, a LAN server).
    pub steam_id: Option<String>,
    pub kills: Option<i32>,
    pub deaths: Option<i32>,
    /// The recording player had a score when the recording started, which
    /// `kills` and `deaths` hold too.
    pub score_from_before: bool,
    /// The recording player's side: "Allies", "British" or "Axis".
    pub side: Option<String>,
    /// Each playing side's clan tag (#445).
    pub teams: Vec<TeamTag>,
    /// Which half of its match this demo records, 1 or 2 (#685): decided
    /// over every demo listed together, by `crate::match_groups`. `None`
    /// when nothing decided it, which `{half}` shows as its fallback.
    pub half: Option<u8>,
    /// The match's number among the demos listed together, by date (#685).
    pub match_number: Option<u32>,
    /// Why the demo couldn't be read. Its other facts are then empty.
    pub error: Option<String>,
}

/// The facts for one demo, with its analysis kept (trimmed to what the
/// grouping reads) for the match and half pass over the whole list
/// (`crate::match_groups::group_demos`).
pub fn facts_for_grouping(path: &Path) -> (DemoFacts, Option<Analysis>) {
    // From before the read: a demo recorded over meanwhile is another one
    // when it is to be renamed.
    let (size_bytes, modified_unix_secs) = size_and_date(path);
    match crate::run_analyzer_cached(&path.to_path_buf(), |_, _| {}) {
        Ok((_, mut analysis, _)) => {
            let facts = DemoFacts {
                size_bytes,
                modified_unix_secs,
                ..facts_from(path, &analysis)
            };
            analysis::trim_for_grouping(&mut analysis);
            (facts, Some(analysis))
        }
        Err(error) => (
            DemoFacts {
                path: path.to_string_lossy().to_string(),
                file_name: file_name(path),
                size_bytes,
                modified_unix_secs,
                error: Some(error),
                ..DemoFacts::default()
            },
            None,
        ),
    }
}

/// Fills every fact's `half` and `match_number` from a grouping of the
/// demos listed together (`facts[i]` was read with `analyses[i]`).
pub fn apply_grouping(facts: &mut [DemoFacts], analyses: &[Option<Analysis>]) {
    let demos: Vec<(String, &Analysis, Option<u64>)> = facts
        .iter()
        .zip(analyses)
        .filter_map(|(f, a)| Some((f.path.clone(), a.as_ref()?, f.modified_unix_secs)))
        .collect();
    let grouping = crate::match_groups::group_demos(&demos);
    let by_path: std::collections::HashMap<&str, &crate::match_groups::DemoMatch> = grouping
        .demos
        .iter()
        .map(|d| (d.path.as_str(), d))
        .collect();
    for f in facts.iter_mut() {
        if let Some(d) = by_path.get(f.path.as_str()) {
            f.half = d.half;
            f.match_number = Some(d.match_number);
        }
    }
}

/// One player, as much of them as the facts need.
#[derive(Debug, Clone, PartialEq)]
struct PlayerFacts<'a> {
    client_id: Option<u8>,
    name: &'a str,
    steam_id: Option<String>,
    team: Option<Team>,
    kills: i32,
    deaths: i32,
    score_from_before: bool,
}

/// The recording player: the one in the POV slot. `None` in an HLTV demo,
/// or when nobody connected holds that slot.
fn recorder<'a, 'b>(
    pov_index: Option<u8>,
    players: &'b [PlayerFacts<'a>],
) -> Option<&'b PlayerFacts<'a>> {
    let slot = pov_index?;
    players.iter().find(|p| p.client_id == Some(slot))
}

fn side_name(team: &Team, allies_are_british: bool) -> Option<&'static str> {
    match team {
        Team::Allies if allies_are_british => Some("British"),
        Team::Allies => Some("Allies"),
        Team::British => Some("British"),
        Team::Axis => Some("Axis"),
        Team::Spectators | Team::Unassigned => None,
    }
}

/// The facts from a demo's analysis.
pub fn facts_from(path: &Path, analysis: &Analysis) -> DemoFacts {
    let state = &analysis.state;
    let players: Vec<PlayerFacts> = state
        .players
        .iter()
        .map(|p| PlayerFacts {
            client_id: match p.connection {
                analysis::Connection::Connected { client_id } => Some(client_id),
                analysis::Connection::Disconnected => None,
            },
            name: &p.name,
            steam_id: analysis::steam_id_of(&p.id.to_string()),
            team: analysis::side_played(state, p).cloned(),
            kills: p.stats.1,
            deaths: p.stats.2,
            score_from_before: p.has_pre_demo_activity,
        })
        .collect();
    let hltv = analysis.demo_info.demo_type.eq_ignore_ascii_case("HLTV");
    let own = if hltv {
        None
    } else {
        recorder(state.pov_player_index, &players)
    };
    let map = Some(analysis.demo_info.map_name.clone()).filter(|m| !m.is_empty());
    let (size_bytes, modified_unix_secs) = size_and_date(path);
    DemoFacts {
        path: path.to_string_lossy().to_string(),
        file_name: file_name(path),
        map,
        modified_unix_secs,
        size_bytes,
        demo_type: if hltv { "hltv" } else { "pov" }.to_string(),
        name: own.map(|p| p.name.to_string()).filter(|n| !n.is_empty()),
        steam_id: own.and_then(|p| p.steam_id.clone()),
        kills: own.map(|p| p.kills),
        deaths: own.map(|p| p.deaths),
        score_from_before: own.is_some_and(|p| p.score_from_before),
        side: own
            .and_then(|p| p.team.as_ref())
            .and_then(|t| side_name(t, state.allies_are_british))
            .map(str::to_string),
        teams: analysis::team_tags(state),
        half: None,
        match_number: None,
        error: None,
    }
}

/// The facts for one demo, from the analyzer cache or a parse.
pub fn facts(path: &Path) -> DemoFacts {
    facts_for_grouping(path).0
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Every `.dem` under `folder`, subfolders too, sorted by path. Never the
/// Recycle Bin's: renaming a deleted demo there would be wrong (#843). Never
/// the original an in-place convert kept beside its converted demo
/// (`protocol47_files::kept`, #1553): it is that recording again, and its
/// `_p47` name is what ties it to the converted one, so it is renamed with
/// that one instead. Nor one Studio writes for a batch: the batch still plays
/// it, and the clean-up knows it by its name.
pub fn demos_in(folder: &Path) -> Vec<PathBuf> {
    let mut demos = crate::sys::folder_walk::Walker::new()
        .skip_system_folders()
        .demos(folder);
    demos.retain(|demo| {
        let name = file_name(demo);
        !crate::shared::paths::is_studio_demo_filename(&name)
            && !crate::patch::source_copies::is_copy_file_name(&name)
    });
    crate::patch::protocol47_files::kept::without_kept_originals(demos).0
}

/// One rename: full paths.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RenamePair {
    pub from: String,
    pub to: String,
}

/// A rename that didn't happen, and why.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RenameFailure {
    pub from: String,
    pub to: String,
    pub error: String,
}

/// What a batch (or its undo) did.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct RenameOutcome {
    pub renamed: Vec<RenamePair>,
    pub failed: Vec<RenameFailure>,
    /// The log that undoes this batch, when anything was renamed.
    pub log: Option<String>,
    /// How many of `renamed` no log holds (the drive was full), so that no
    /// Undo can put them back.
    pub without_undo: usize,
    /// Undo only: renames it gave up putting back (refused twice for a
    /// cause not known to clear), whose demos keep their new names.
    pub given_up: Vec<RenamePair>,
}

/// A batch's log file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct RenameLog {
    created_unix_secs: u64,
    renames: Vec<LoggedRename>,
    #[serde(default)]
    undone: bool,
    /// An older log's: every rename left was tried before, as
    /// [`LoggedRename::tried`] says for each now.
    #[serde(default)]
    retrying: bool,
    /// The journal files (by file name) whose renames this log already
    /// holds, so one whose removal failed is never added twice (#1945).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folded: Vec<String>,
}

/// The batch the Undo button would reverse.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UndoableBatch {
    pub log: String,
    pub count: usize,
    pub created_unix_secs: u64,
    /// The folders its demos are in, in the order it renamed them.
    pub folders: Vec<String>,
}

/// Why `pair` can't be done, or `None` when it can.
fn refusal(pair: &RenamePair) -> Option<String> {
    let from = Path::new(&pair.from);
    let to = Path::new(&pair.to);
    let new_name = to.file_name()?.to_string_lossy().to_string();
    if from.parent() != to.parent() {
        return Some(crate::messages::RENAME_NOT_IN_PLACE.to_string());
    }
    if new_name
        .chars()
        .any(|c| REFUSED_IN_FILE_NAMES.contains(&c) || c.is_control())
        || new_name.trim_end_matches(['.', ' ']) != new_name
        || !new_name.to_ascii_lowercase().ends_with(".dem")
        || new_name.len() <= ".dem".len()
        || crate::shared::paths::is_reserved_name(&new_name)
    {
        return Some(crate::messages::rename_bad_name(&new_name));
    }
    if !from.is_file() {
        return Some(crate::messages::RENAME_SOURCE_GONE.to_string());
    }
    // A change of case alone names the same file on Windows, so "exists" is
    // true for it; that one is allowed.
    if to.exists() && !only_case_differs(from, to) {
        return Some(crate::messages::RENAME_TARGET_EXISTS.to_string());
    }
    None
}

/// Whether a rename that was not done can be tried again later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Retry {
    /// Never as asked: a bad name, the file gone, the name taken by a file
    /// or by another converted demo's record. Only the user can change it. An
    /// Undo whose old name is taken gets one more try ([`logged::undo_retry`]).
    Never,
    /// A cause that clears on its own: a protocol-47 convert or Undo holds
    /// the record, or another program has the file open.
    WhenItEnds,
    /// Anything else (access denied, a record that could not be written):
    /// tried once more, then given up.
    Unknown,
}

/// Why one rename was not done, and whether it can be tried again.
#[derive(Debug)]
struct NotDone {
    why: String,
    retry: Retry,
}

/// How long a file error lasts: a sharing or lock violation (another
/// program has the file open) ends when that program lets go.
fn retry_of(e: &std::io::Error) -> Retry {
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
    match e.raw_os_error() {
        Some(32 | 33) => Retry::WhenItEnds,
        _ => Retry::Unknown,
    }
}

/// Renames one demo, moving its analyzer cache entry with it, and its kept
/// original with it when it is a converted demo (see the module doc).
/// `convert_records` is the protocol-47 convert record folder.
fn rename_one(pair: &RenamePair, convert_records: &Path) -> Result<(), NotDone> {
    use crate::messages::protocol47 as m;
    use crate::patch::protocol47_files::{follow, kept, lock, record};
    if let Some(why) = refusal(pair) {
        return Err(NotDone {
            why,
            retry: Retry::Never,
        });
    }
    let from = PathBuf::from(&pair.from);
    let to = PathBuf::from(&pair.to);
    // The record is rewritten below whenever it names this demo: no convert
    // or Undo, in this Studio or another, may write it meanwhile (two
    // writers' temporary files and snapshots would clash). Every rename
    // takes the lock, before the record and the kept originals are read: a
    // convert that is about to swap a demo no record names yet would
    // otherwise see it renamed away right after, and one that records it
    // between that read and the lock would see its record rewritten
    // unlocked (#1945).
    let _lock = lock::try_hold(convert_records).map_err(|e| NotDone {
        retry: match e {
            lock::LockError::Held => Retry::WhenItEnds,
            lock::LockError::Io(_) => Retry::Unknown,
        },
        why: e.to_string(),
    })?;
    let kept = kept::kept_originals_of(&from);
    let on_record = !kept.is_empty() || record::names(convert_records, &from);
    // Where each file goes, worked out first: the record is written for
    // those names before the first file moves, so a Studio cut off anywhere
    // in between leaves what recovery needs to finish or drop it (#1561).
    let mut planned: Vec<(PathBuf, PathBuf)> = vec![(from.clone(), to.clone())];
    for k in &kept {
        match plan_kept(k, &to, &planned) {
            Ok(name) => planned.push((k.clone(), name)),
            Err(e) => {
                return Err(NotDone {
                    retry: retry_of(&e),
                    why: m::kept_not_renamed(e),
                });
            }
        }
    }
    // The volume the renamed files are on: another stick's entries for the
    // same path stay where they are (#1561).
    let volume = to.parent().and_then(crate::sys::volume::serial_of);
    let prepared = match on_record {
        true => Some(
            follow::prepare_follow(convert_records, &planned, volume).map_err(|e| NotDone {
                // A record naming the old name is cleared only by that demo's
                // own Undo or Forget, and it may have no row to do that from
                // (its files deleted by hand), so a rename it blocks is never
                // tried again.
                retry: follow_retry(&e),
                why: m::record_not_followed(e),
            })?,
        ),
        false => None,
    };
    let cancel = || {
        if let Some(p) = &prepared {
            p.cancel();
        }
    };
    if let Err(e) = move_with_cache(&from, &to) {
        // Nothing moved, so nothing is half done.
        cancel();
        return Err(not_moved(&e));
    }
    // Every file moved, demo first, so a failure puts them all back: a pair
    // is renamed whole, with its record, or not at all.
    let mut moved: Vec<(PathBuf, PathBuf)> = vec![(from.clone(), to.clone())];
    for (k, name) in &planned[1..] {
        match move_with_cache(k, name) {
            Ok(()) => moved.push((k.clone(), name.clone())),
            Err(e) => {
                let retry = retry_of(&e);
                let why = give_up(prepared.as_ref(), &moved, m::kept_not_renamed(e));
                return Err(NotDone { retry, why });
            }
        }
    }
    if let Some(p) = &prepared
        && let Err(e) = p.commit()
    {
        let retry = follow_retry(&e);
        let why = give_up(prepared.as_ref(), &moved, m::record_not_followed(e));
        return Err(NotDone { retry, why });
    }
    for (old, new) in &moved[1..] {
        crate::log_markdown(&m::kept_renamed_with(old.display(), new.display()));
    }
    Ok(())
}

/// Puts the moved files back (see [`put_back`]) and then removes the
/// half-done rename's temporary records: a file that could not go back
/// leaves them for the next recovery, which judges them by where the files
/// are, so a cut-off or stuck put-back never loses the Undo.
fn give_up(
    prepared: Option<&crate::patch::protocol47_files::follow::Prepared>,
    moved: &[(PathBuf, PathBuf)],
    why: String,
) -> String {
    let (text, all_back) = put_back(moved, why);
    if all_back && let Some(p) = prepared {
        p.cancel();
    }
    text
}

/// Moves every file in `moved` (`(from, to)`, in the order they moved)
/// back, last first, and says why the rename was not done (`why`) and,
/// when a file could not go back, where it is now; that is logged too.
fn put_back(moved: &[(PathBuf, PathBuf)], why: String) -> (String, bool) {
    use crate::messages::protocol47 as m;
    let stuck: Vec<String> = moved
        .iter()
        .rev()
        .filter_map(|(old, new)| {
            move_with_cache(new, old)
                .err()
                .map(|e| m::rename_stuck(new.display(), old.display(), e))
        })
        .collect();
    if stuck.is_empty() {
        return (m::rename_put_back(why), true);
    }
    let text = m::rename_not_put_back(why, &stuck);
    crate::log_markdown(&text);
    (text, false)
}

/// The first free `_p47` name of the renamed demo `demo` for the kept
/// original `kept` (its own name again when only the case changed), none
/// already planned for another file in `planned`. Replaces nothing.
fn plan_kept(kept: &Path, demo: &Path, planned: &[(PathBuf, PathBuf)]) -> std::io::Result<PathBuf> {
    use crate::patch::protocol47_files::{record::same_path, swap::kept_name};
    for n in 1..=1000 {
        let Some(name) = kept_name(demo, n) else {
            break;
        };
        if planned.iter().any(|(_, to)| same_path(to, &name)) {
            continue;
        }
        if name.exists() && !same_file(kept, &name) {
            continue;
        }
        return Ok(name);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// How long a refused record follow lasts.
fn follow_retry(e: &crate::patch::protocol47_files::follow::FollowError) -> Retry {
    use crate::patch::protocol47_files::follow::FollowError;
    match e {
        FollowError::Taken(_) => Retry::Never,
        FollowError::Unreadable(_) => Retry::WhenItEnds,
        FollowError::Io(_) => Retry::Unknown,
    }
}

/// Renames each pair in order. Never replaces a file, never moves one to
/// another folder. A failure is reported and the rest carry on. What was
/// renamed is logged in `log_dir`, newest batch last. `convert_records` is
/// the protocol-47 convert record folder a converted demo's rename updates.
pub fn apply(pairs: &[RenamePair], log_dir: &Path, convert_records: &Path) -> RenameOutcome {
    apply_reporting(pairs, log_dir, convert_records, &mut |_, _| {})
}

/// [`apply`], calling `on_done(done, total)` after each file, renamed or
/// not, for the page's count (#958): a cloud or USB folder can take a while.
pub fn apply_reporting(
    pairs: &[RenamePair],
    log_dir: &Path,
    convert_records: &Path,
    on_done: &mut dyn FnMut(usize, usize),
) -> RenameOutcome {
    let renames: Vec<ListedRename> = pairs.iter().cloned().map(ListedRename::from).collect();
    apply_listed(&renames, log_dir, convert_records, on_done)
}

/// A running batch's Undo log (#1945). The log file is written after the
/// first rename; each rename after it is added as one line to the log's
/// journal (`rename_<time>_<n>.journal` beside it) as soon as it is done,
/// and at the end the log is written whole and the journal goes, unless
/// another program holds the journal, when the rest are added to it as lines
/// (or, if it can't be written either, go in a log of their own). So a batch
/// cut off (Studio closed, a crash) keeps the Undo for every rename it
/// added, while a big batch does not rewrite the whole log after every demo.
/// [`read_log`] reads a log with its journal's lines added. A rename the
/// batch was cut off in the middle of, between the file's move and its line,
/// is the one it can miss.
struct BatchLog<'a> {
    dir: &'a Path,
    log: RenameLog,
    /// The batch's log file, once it has one.
    path: Option<PathBuf>,
    /// How many of `log.renames` the file at `path` and its journal hold;
    /// the rest wait to be added on the next rename or at the end.
    saved: usize,
    /// The log file could not be written: the rest wait for the end.
    failed: bool,
    /// A journal line could not be added; said once, and tried again at
    /// each rename after it, so a file held for a moment costs nothing.
    journal_warned: bool,
}

impl<'a> BatchLog<'a> {
    fn new(dir: &'a Path) -> Self {
        Self {
            dir,
            log: RenameLog {
                created_unix_secs: now_unix_secs(),
                renames: Vec::new(),
                undone: false,
                retrying: false,
                folded: Vec::new(),
            },
            path: None,
            saved: 0,
            failed: false,
            journal_warned: false,
        }
    }

    /// Adds a rename just done: the log file for the first, then a line in
    /// its journal for it and any whose line could not be added before.
    fn renamed(&mut self, rename: LoggedRename) {
        self.log.renames.push(rename);
        if self.failed {
            return;
        }
        match &self.path {
            None => {
                self.path = write_log(self.dir, &self.log);
                if self.path.is_some() {
                    self.saved = self.log.renames.len();
                } else {
                    self.failed = true;
                }
            }
            Some(path) => {
                let journal = journal_of(path);
                match append_to_journal(&journal, &self.log.renames[self.saved..]) {
                    Ok(()) => self.saved = self.log.renames.len(),
                    Err(e) if !self.journal_warned => {
                        self.journal_warned = true;
                        crate::log_markdown(&crate::messages::rename_log_not_saved(
                            journal.display(),
                            e,
                        ));
                    }
                    Err(_) => {}
                }
            }
        }
    }

    /// Writes the log whole and lets its journal go, unless another program
    /// holds the journal, when the rest are added to it as lines (or, if it
    /// can't be written either, go in a log of their own); the batch's newest
    /// log, if any. An Undo in another Studio (this one's is off while the batch
    /// runs) may have reached the log meanwhile: saving over it would bring
    /// back the renames it put back. That Undo takes the journal aside first
    /// ([`take_journal`]), so the lines added after it are in a new journal:
    /// those, and any rename not added yet, go to a new log, and the old file
    /// keeps what that Undo left. Answers too how many renames are in no log.
    fn finish(mut self) -> (Option<PathBuf>, usize) {
        let unsaved = self.log.renames.len() - self.saved;
        let Some(path) = self.path.clone() else {
            if !self.log.renames.is_empty() {
                self.path = write_log(self.dir, &self.log);
            }
            let without_undo = if self.path.is_some() { 0 } else { unsaved };
            return (self.path, without_undo);
        };
        if still_as_saved(&path, &self.log.renames[..self.saved]) {
            // The journal is taken aside and named in the log before the log
            // is written whole, so neither a cut nor a failed removal adds
            // its lines twice.
            let taken = match take_journal(&path) {
                Ok(taken) => taken,
                Err(e) => {
                    // Another program holds the journal. The log and its
                    // journal already hold every rename saved, so the rest go
                    // in as lines: the log written whole would hold the
                    // journal's lines a second time.
                    let journal = journal_of(&path);
                    crate::log_markdown(&crate::messages::rename_log_not_saved(
                        journal.display(),
                        e,
                    ));
                    if let Err(e) = append_to_journal(&journal, &self.log.renames[self.saved..]) {
                        crate::log_markdown(&crate::messages::rename_log_not_saved(
                            journal.display(),
                            e,
                        ));
                        // Neither moved nor written: the rest go in a log of
                        // their own, so their Undo is kept.
                        let rest = RenameLog {
                            renames: self.log.renames.split_off(self.saved),
                            folded: Vec::new(),
                            ..self.log
                        };
                        return match write_log(self.dir, &rest) {
                            Some(own) => (Some(own), 0),
                            None => (Some(path), unsaved),
                        };
                    }
                    return (Some(path), 0);
                }
            };
            self.log
                .folded
                .extend(taken.iter().map(|t| file_name(t.as_path())));
            match save_log(&path, &self.log) {
                Ok(()) => {
                    remove_taken(taken.iter());
                    return (Some(path), 0);
                }
                Err(e) => {
                    crate::log_markdown(&crate::messages::rename_log_not_saved(path.display(), e));
                    return (Some(path), unsaved);
                }
            }
        }
        let journal = journal_of(&path);
        let mut since = read_journal(&journal);
        since.extend(self.log.renames.drain(self.saved..));
        if since.is_empty() {
            return (Some(path), 0);
        }
        self.log.renames = since;
        // The new log first: the journal goes only once its lines are in it.
        match write_log(self.dir, &self.log) {
            Some(new) => {
                remove_taken(std::iter::once(&journal));
                (Some(new), 0)
            }
            None => {
                // No Undo reads the journal of a log that is undone.
                let read = read_log(&path).is_some_and(|log| !log.undone);
                let lost = if read {
                    unsaved
                } else {
                    self.log.renames.len()
                };
                (Some(path), lost)
            }
        }
    }
}

/// Which of a log's journals [`read_log_with_journals`] adds.
enum Journals {
    /// Only those taken aside: what an Undo puts back, which leaves the
    /// journal a batch adds to now for that batch's end.
    TakenOnly,
    /// Those taken aside, then the journal a batch adds to now.
    TakenAndLive,
}

/// The log at `path` with the renames of its journals added (see
/// [`read_log_with_journals`]).
fn read_log(path: &Path) -> Option<RenameLog> {
    read_log_with_journals(path, Journals::TakenAndLive, &taken_journals(path))
}

/// The log at `path` with the renames of the journals taken aside added,
/// not those of the journal a batch adds to now; what an Undo reads once it
/// has taken that journal aside (#1945).
fn read_log_without_live_journal(path: &Path) -> Option<RenameLog> {
    read_log_with_journals(path, Journals::TakenOnly, &taken_journals(path))
}

/// The log at `path` with the renames of its journals added: those in
/// `taken` (its journals taken aside) not named in `folded` (a batch's end
/// or an Undo cut off before it saved), then, with
/// [`Journals::TakenAndLive`], the journal a batch adds to now. An undone
/// log gets none: an Undo took them in. `None` when the log can't be read.
fn read_log_with_journals(path: &Path, journals: Journals, taken: &[PathBuf]) -> Option<RenameLog> {
    let mut log: RenameLog = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if !log.undone {
        for taken in taken {
            if !log.folded.contains(&file_name(taken)) {
                log.renames.extend(read_journal(taken));
            }
        }
        if matches!(journals, Journals::TakenAndLive) {
            log.renames.extend(read_journal(&journal_of(path)));
        }
    }
    Some(log)
}

/// Whether the log at `path` (with its journals) still holds just
/// `renames`, not undone. One that can't be read is taken as unchanged: the
/// save then writes it again.
fn still_as_saved(path: &Path, renames: &[LoggedRename]) -> bool {
    let Some(on_disk) = read_log(path) else {
        return true;
    };
    !on_disk.undone && on_disk.renames == renames
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_log(log_dir: &Path, log: &RenameLog) -> Option<PathBuf> {
    if let Err(e) = std::fs::create_dir_all(log_dir) {
        crate::log_markdown(&crate::messages::rename_log_not_saved(log_dir.display(), e));
        return None;
    }
    // Seconds plus a counter, so two batches in one second keep both logs.
    let mut n = 0;
    let path = loop {
        let candidate = log_dir.join(format!("rename_{}_{n:03}.json", log.created_unix_secs));
        if !candidate.exists() {
            break candidate;
        }
        n += 1;
    };
    match save_log(&path, log) {
        Ok(()) => Some(path),
        Err(e) => {
            crate::log_markdown(&crate::messages::rename_log_not_saved(path.display(), e));
            None
        }
    }
}

/// Writes `log` to `path` through a temporary file, flushed to disk and
/// then renamed in, so a crash mid-write leaves the old log whole, never
/// half a file. The temporary file is this process's own (two Studios never
/// share one), and its `.tmp` extension keeps [`logs`] from reading it.
fn save_log(path: &Path, log: &RenameLog) -> std::io::Result<()> {
    use std::io::Write;
    let json = serde_json::to_vec_pretty(log)?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(&json)?;
        f.sync_all()
    });
    written
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

/// The logs in `log_dir`, newest first (their names sort by time), each
/// with its journals' renames added ([`read_log`]). The folder is listed
/// once for them all, not once per log: it is never pruned.
fn logs(log_dir: &Path) -> Vec<(PathBuf, RenameLog)> {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return Vec::new();
    };
    let files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    let taken: Vec<PathBuf> = files
        .iter()
        .filter(|p| is_taken_journal(p))
        .cloned()
        .collect();
    let mut paths: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("rename_"))
                && p.extension().is_some_and(|e| e == "json")
        })
        .collect();
    paths.sort();
    paths.reverse();
    paths
        .into_iter()
        .filter_map(|p| {
            let own = taken_journals_among(&p, &taken);
            let log = read_log_with_journals(&p, Journals::TakenAndLive, &own)?;
            Some((p, log))
        })
        .collect()
}

/// The newest batch not undone yet.
pub fn undoable(log_dir: &Path) -> Option<UndoableBatch> {
    logs(log_dir)
        .into_iter()
        .find(|(_, log)| !log.undone)
        .map(|(path, log)| UndoableBatch {
            log: path.to_string_lossy().to_string(),
            count: log.renames.len(),
            created_unix_secs: log.created_unix_secs,
            folders: folders_of(&log.renames),
        })
}

/// The folders the demos of `renames` are in, each once.
fn folders_of(renames: &[LoggedRename]) -> Vec<String> {
    let mut folders: Vec<String> = Vec::new();
    for renamed in renames {
        let Some(folder) = Path::new(&renamed.pair.to).parent() else {
            continue;
        };
        let folder = folder.to_string_lossy();
        if !folders.iter().any(|f| f.eq_ignore_ascii_case(&folder)) {
            folders.push(folder.into_owned());
        }
    }
    folders
}

/// Puts the newest batch not undone yet back, last rename first. A demo that
/// has since moved or been renamed again is reported and left alone, and so
/// is another demo that has its name now ([`LoggedRename::undo_refusal`]).
/// The log then keeps only the renames refused for now (a convert holding the
/// record, a file in use), so the next Undo tries them again (#1561). Once
/// none is left, all of them back or given up ([`keep_for_next_undo`]), it is
/// marked undone, so the Undo after reaches the batch before it.
pub fn undo_last(log_dir: &Path, convert_records: &Path) -> RenameOutcome {
    undo_last_reporting(log_dir, convert_records, &mut |_, _| {})
}

/// [`undo_last`], calling `on_done(done, total)` after each file (#958).
pub fn undo_last_reporting(
    log_dir: &Path,
    convert_records: &Path,
    on_done: &mut dyn FnMut(usize, usize),
) -> RenameOutcome {
    let Some((path, listed)) = logs(log_dir).into_iter().find(|(_, log)| !log.undone) else {
        return RenameOutcome::default();
    };
    // The batch's journal is taken aside first, so a batch still running in
    // another Studio adds its later renames to a new journal, which its end
    // keeps, never to the lines this Undo reads (#1945).
    if let Err(e) = take_journal(&path) {
        crate::log_markdown(&crate::messages::rename_undo_journal_busy(
            path.display(),
            e,
        ));
        // Another program holds the journal. Each rename is reported, so the
        // page says why nothing went back; the log is left as it was, so the
        // Undo stays offered.
        return RenameOutcome {
            failed: listed
                .renames
                .iter()
                .rev()
                .map(|LoggedRename { pair, .. }| RenameFailure {
                    from: pair.to.clone(),
                    to: pair.from.clone(),
                    error: crate::messages::RENAME_UNDO_LOG_BUSY.to_string(),
                })
                .collect(),
            ..RenameOutcome::default()
        };
    }
    let taken = taken_journals(&path);
    let Some(mut log) = read_log_without_live_journal(&path) else {
        return RenameOutcome::default();
    };
    let mut outcome = RenameOutcome::default();
    let total = log.renames.len();
    let mut again: Vec<(LoggedRename, Retry)> = Vec::new();
    // One for the pass, so a drive that is gone is asked once.
    let mut drives = FilePresence::new();
    let missing_drive = logged::missing_drive_retry(log.created_unix_secs, now_unix_secs());
    for (i, logged) in log.renames.iter().rev().enumerate() {
        let pair = &logged.pair;
        let back = RenamePair {
            from: pair.to.clone(),
            to: pair.from.clone(),
        };
        match logged
            .undo_refusal(&mut drives, missing_drive)
            .map_or_else(|| rename_one(&back, convert_records), Err)
        {
            Ok(()) => outcome.renamed.push(back),
            Err(not_done) => {
                let waits = retry_with_later_rename(&again, pair, &back, not_done.retry);
                let (retry, why) = logged::undo_retry(waits, not_done.why, &back);
                if retry != Retry::Never {
                    again.push((logged.clone(), retry));
                }
                outcome.failed.push(RenameFailure {
                    from: back.from,
                    to: back.to,
                    error: why,
                });
            }
        }
        on_done(i + 1, total);
    }
    outcome.given_up = keep_for_next_undo(&mut log, again, outcome.renamed.is_empty(), &path);
    logged::say_given_up(&mut outcome);
    // The log now holds what the journals added: it names them, so one
    // that can't be removed is not read again, and they go (#1945).
    for name in taken.iter().map(|t| file_name(t.as_path())) {
        if !log.folded.contains(&name) {
            log.folded.push(name);
        }
    }
    match save_log(&path, &log) {
        Ok(()) => remove_taken(taken.iter()),
        Err(e) => crate::log_markdown(&crate::messages::rename_log_not_saved(path.display(), e)),
    }
    outcome.log = Some(path.to_string_lossy().to_string());
    outcome
}

/// The retry for an undo of `pair` (`back` is its reverse) that was refused
/// for good: when the refusal is only because an undo that waits in `again`
/// has not happened yet, that undo's retry, so the two come back together.
/// Two shapes in one batch: a chain (A to B, then B to C), where the file
/// is not at B until C goes back; and its mirror (B to C, then A to B),
/// where B is still taken by the file that goes back to A. Else `retry`
/// (#1561).
fn retry_with_later_rename(
    again: &[(LoggedRename, Retry)],
    pair: &RenamePair,
    back: &RenamePair,
    retry: Retry,
) -> Retry {
    use crate::patch::protocol47_files::record::same_path;
    if retry != Retry::Never {
        return retry;
    }
    let source_missing = !Path::new(&back.from).exists();
    let target_taken = Path::new(&back.to).exists();
    again
        .iter()
        .find(|(LoggedRename { pair: later, .. }, _)| {
            (source_missing && same_path(Path::new(&later.from), Path::new(&pair.to)))
                || (target_taken && same_path(Path::new(&later.to), Path::new(&pair.from)))
        })
        .map_or(retry, |(_, later_retry)| *later_retry)
}

/// What an Undo pass leaves in `log` (at `path`): every rename refused for
/// now (`again`, each with its [`Retry`], in the order they were undone) to
/// try again. One refused for a cause that clears on its own waits for as
/// many Undos as it takes. One refused for an unknown cause gets one more
/// try: when this pass was that try and put none back (`none_back`), it is
/// given up, and returned (as renamed) so the page says its demo keeps its
/// new name, and a cause that never clears (a write-protected stick) can't
/// hold the older batches for ever (#1561). Says in the activity log how many
/// wait or were given up.
fn keep_for_next_undo(
    log: &mut RenameLog,
    again: Vec<(LoggedRename, Retry)>,
    none_back: bool,
    path: &Path,
) -> Vec<RenamePair> {
    use crate::messages as m;
    let retrying = std::mem::take(&mut log.retrying);
    let (given_up, mut waiting): (Vec<_>, Vec<_>) = again
        .into_iter()
        .partition(|(l, retry)| none_back && (l.tried || retrying) && *retry == Retry::Unknown);
    let given_up: Vec<RenamePair> = given_up.into_iter().map(|(l, _)| l.pair).collect();
    if !given_up.is_empty() {
        crate::log_markdown(&m::rename_undo::given_up(given_up.len(), path.display()));
    }
    if waiting.is_empty() {
        log.undone = true;
    } else {
        crate::log_markdown(&m::rename_undo_waiting(waiting.len(), path.display()));
        // Back in the order they were renamed, for the next Undo's reverse.
        waiting.reverse();
        let tried = |(l, retry): (LoggedRename, Retry)| LoggedRename {
            tried: l.tried || retrying || retry == Retry::Unknown,
            ..l
        };
        log.renames = waiting.into_iter().map(tried).collect();
    }
    given_up
}

#[path = "demo_rename_listed.rs"]
mod listed;
use listed::size_and_date;
pub use listed::{ListedRename, apply_listed};

#[path = "demo_rename_move.rs"]
mod moving;
use moving::{move_with_cache, not_moved, only_case_differs, same_file};

#[path = "demo_rename_logged.rs"]
mod logged;
use logged::LoggedRename;

#[path = "demo_rename_journal.rs"]
mod journal;
use journal::{
    append_to_journal, is_taken_journal, journal_of, read_journal, remove_taken, take_journal,
    taken_journals, taken_journals_among,
};

#[cfg(test)]
#[path = "demo_rename_tests.rs"]
mod tests;
