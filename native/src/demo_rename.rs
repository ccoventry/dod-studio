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
    /// `"pov"` or `"hltv"`.
    pub demo_type: String,
    /// The recording player, in a POV demo whose recorder was found.
    pub name: Option<String>,
    /// The recording player's SteamID64, for the Players tab's Use as name
    /// (#686). `None` when the demo carries none (a bot, a LAN server).
    pub steam_id: Option<String>,
    pub kills: Option<i32>,
    pub deaths: Option<i32>,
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
    match crate::run_analyzer_cached(&path.to_path_buf(), |_, _| {}) {
        Ok((_, mut analysis, _)) => {
            let facts = facts_from(path, &analysis);
            analysis::trim_for_grouping(&mut analysis);
            (facts, Some(analysis))
        }
        Err(error) => (
            DemoFacts {
                path: path.to_string_lossy().to_string(),
                file_name: file_name(path),
                modified_unix_secs: modified_unix_secs(path),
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
            team: p.team.clone(),
            kills: p.stats.1,
            deaths: p.stats.2,
        })
        .collect();
    let hltv = analysis.demo_info.demo_type.eq_ignore_ascii_case("HLTV");
    let own = if hltv {
        None
    } else {
        recorder(state.pov_player_index, &players)
    };
    let map = Some(analysis.demo_info.map_name.clone()).filter(|m| !m.is_empty());
    DemoFacts {
        path: path.to_string_lossy().to_string(),
        file_name: file_name(path),
        map,
        modified_unix_secs: modified_unix_secs(path),
        demo_type: if hltv { "hltv" } else { "pov" }.to_string(),
        name: own.map(|p| p.name.to_string()).filter(|n| !n.is_empty()),
        steam_id: own.and_then(|p| p.steam_id.clone()),
        kills: own.map(|p| p.kills),
        deaths: own.map(|p| p.deaths),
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
    match crate::run_analyzer_cached(&path.to_path_buf(), |_, _| {}) {
        Ok((_, analysis, _)) => facts_from(path, &analysis),
        Err(error) => DemoFacts {
            path: path.to_string_lossy().to_string(),
            file_name: file_name(path),
            modified_unix_secs: modified_unix_secs(path),
            error: Some(error),
            ..DemoFacts::default()
        },
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn modified_unix_secs(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

/// Every `.dem` under `folder`, subfolders too, sorted by path. Never the
/// Recycle Bin's: renaming a deleted demo there would be wrong (#843). Never
/// the original an in-place convert kept beside its converted demo
/// (`protocol47_files::kept`, #1553): it is that recording again, and its
/// `_p47` name is what ties it to the converted one, so it is renamed with
/// that one instead.
pub fn demos_in(folder: &Path) -> Vec<PathBuf> {
    let demos = crate::sys::folder_walk::Walker::new()
        .skip_system_folders()
        .demos(folder);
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
}

/// A batch's log file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct RenameLog {
    created_unix_secs: u64,
    renames: Vec<RenamePair>,
    #[serde(default)]
    undone: bool,
}

/// The batch the Undo button would reverse.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UndoableBatch {
    pub log: String,
    pub count: usize,
    pub created_unix_secs: u64,
}

/// Characters Windows refuses in a file name, as `clip_name.js` refuses them.
const INVALID_CHARS: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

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
        .any(|c| INVALID_CHARS.contains(&c) || c.is_control())
        || new_name.trim_end_matches(['.', ' ']) != new_name
        || !new_name.to_ascii_lowercase().ends_with(".dem")
        || new_name.len() <= ".dem".len()
    {
        return Some(crate::messages::rename_bad_name(&new_name));
    }
    if !from.is_file() {
        return Some(crate::messages::RENAME_SOURCE_GONE.to_string());
    }
    // A change of case alone names the same file on Windows, so "exists" is
    // true for it; that one is allowed.
    if to.exists() && !same_file(from, to) {
        return Some(crate::messages::RENAME_TARGET_EXISTS.to_string());
    }
    None
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Renames one demo, moving its analyzer cache entry with it, and its kept
/// original with it when it is a converted demo (see the module doc).
/// `convert_records` is the protocol-47 convert record folder.
fn rename_one(pair: &RenamePair, convert_records: &Path) -> Result<(), String> {
    use crate::messages::protocol47 as m;
    use crate::patch::protocol47_files::{kept, lock, record};
    if let Some(why) = refusal(pair) {
        return Err(why);
    }
    let from = PathBuf::from(&pair.from);
    let to = PathBuf::from(&pair.to);
    let kept = kept::kept_originals_of(&from);
    // The record is rewritten below whenever it names this demo: no convert
    // or Undo, in this Studio or another, may write it meanwhile (two
    // writers' temporary files and snapshots would clash).
    let on_record = !kept.is_empty() || record::names(convert_records, &from);
    let _lock = match on_record {
        false => None,
        true => Some(lock::try_hold(convert_records).map_err(|e| e.to_string())?),
    };
    move_with_cache(&from, &to).map_err(|e| e.to_string())?;
    // Every file moved, demo first, so a failure puts them all back: a pair
    // is renamed whole, with its record, or not at all.
    let mut moved: Vec<(PathBuf, PathBuf)> = vec![(from.clone(), to.clone())];
    for k in &kept {
        match move_kept(k, &to) {
            Ok(new_kept) => moved.push((k.clone(), new_kept)),
            Err(e) => return Err(put_back(&moved, m::kept_not_renamed(e))),
        }
    }
    // The volume the renamed files are on: another stick's entries for the
    // same path stay where they are (#1561).
    let volume = to.parent().and_then(crate::sys::volume::serial_of);
    if on_record && let Err(e) = record::follow_rename(convert_records, &moved, volume) {
        return Err(put_back(&moved, m::record_not_followed(e)));
    }
    for (old, new) in &moved[1..] {
        crate::log_markdown(&m::kept_renamed_with(old.display(), new.display()));
    }
    Ok(())
}

/// Moves every file in `moved` (`(from, to)`, in the order they moved)
/// back, last first, and says why the rename was not done (`why`) and,
/// when a file could not go back, where it is now; that is logged too.
fn put_back(moved: &[(PathBuf, PathBuf)], why: String) -> String {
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
        return m::rename_put_back(why);
    }
    let text = m::rename_not_put_back(why, &stuck);
    crate::log_markdown(&text);
    text
}

/// Renames `from` to `to`, moving its analyzer cache entry with it.
fn move_with_cache(from: &Path, to: &Path) -> std::io::Result<()> {
    let old_cache = crate::analyzer_cache_path(from);
    std::fs::rename(from, to)?;
    if let Some(old_cache) = old_cache {
        crate::move_analyzer_cache_entry(&old_cache, to);
    }
    Ok(())
}

/// Moves the kept original `kept` to the first free `_p47` name of the
/// renamed demo `demo` (its own name again when only the case changed), and
/// returns that name. Never replaces a file.
fn move_kept(kept: &Path, demo: &Path) -> std::io::Result<PathBuf> {
    use crate::patch::protocol47_files::swap::kept_name;
    for n in 1..=1000 {
        let Some(name) = kept_name(demo, n) else {
            break;
        };
        if name.exists() && !same_file(kept, &name) {
            continue;
        }
        if same_file(kept, &name) {
            // A change of case alone: the same file under a new spelling.
            move_with_cache(kept, &name)?;
        } else {
            crate::sys::file_move::move_no_replace(kept, &name)?;
            if let Some(old_cache) = crate::analyzer_cache_path(kept) {
                crate::move_analyzer_cache_entry(&old_cache, &name);
            }
        }
        return Ok(name);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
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
    let mut outcome = RenameOutcome::default();
    let todo: Vec<&RenamePair> = pairs.iter().filter(|p| p.from != p.to).collect();
    for (i, pair) in todo.iter().enumerate() {
        match rename_one(pair, convert_records) {
            Ok(()) => outcome.renamed.push((*pair).clone()),
            Err(error) => outcome.failed.push(RenameFailure {
                from: pair.from.clone(),
                to: pair.to.clone(),
                error,
            }),
        }
        on_done(i + 1, todo.len());
    }
    if !outcome.renamed.is_empty() {
        let log = RenameLog {
            created_unix_secs: now_unix_secs(),
            renames: outcome.renamed.clone(),
            undone: false,
        };
        outcome.log = write_log(log_dir, &log).map(|p| p.to_string_lossy().to_string());
    }
    outcome
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_log(log_dir: &Path, log: &RenameLog) -> Option<PathBuf> {
    std::fs::create_dir_all(log_dir).ok()?;
    // Seconds plus a counter, so two batches in one second keep both logs.
    let mut n = 0;
    let path = loop {
        let candidate = log_dir.join(format!("rename_{}_{n:03}.json", log.created_unix_secs));
        if !candidate.exists() {
            break candidate;
        }
        n += 1;
    };
    let json = serde_json::to_vec_pretty(log).ok()?;
    std::fs::write(&path, json).ok()?;
    Some(path)
}

/// The logs in `log_dir`, newest first (their names sort by time).
fn logs(log_dir: &Path) -> Vec<(PathBuf, RenameLog)> {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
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
            let log = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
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
        })
}

/// Puts the newest batch not undone yet back, last rename first. A demo that
/// has since moved or been renamed again is reported and left alone. The log
/// then keeps only the renames refused for now (a convert holding the
/// record, a file in use): their files are still where the rename put them
/// and their old names are free, so the next Undo tries them again (#1561).
/// Once none is left it is marked undone, so the next Undo reaches the batch
/// before it.
pub fn undo_last(log_dir: &Path, convert_records: &Path) -> RenameOutcome {
    undo_last_reporting(log_dir, convert_records, &mut |_, _| {})
}

/// [`undo_last`], calling `on_done(done, total)` after each file (#958).
pub fn undo_last_reporting(
    log_dir: &Path,
    convert_records: &Path,
    on_done: &mut dyn FnMut(usize, usize),
) -> RenameOutcome {
    let Some((path, mut log)) = logs(log_dir).into_iter().find(|(_, log)| !log.undone) else {
        return RenameOutcome::default();
    };
    let mut outcome = RenameOutcome::default();
    let total = log.renames.len();
    let mut again: Vec<RenamePair> = Vec::new();
    for (i, pair) in log.renames.iter().rev().enumerate() {
        let back = RenamePair {
            from: pair.to.clone(),
            to: pair.from.clone(),
        };
        match rename_one(&back, convert_records) {
            Ok(()) => outcome.renamed.push(back),
            Err(error) => {
                if refusal(&back).is_none() {
                    again.push(pair.clone());
                }
                outcome.failed.push(RenameFailure {
                    from: back.from,
                    to: back.to,
                    error,
                });
            }
        }
        on_done(i + 1, total);
    }
    // Back in the order they were renamed, for the next Undo's reverse.
    again.reverse();
    match again.is_empty() {
        true => log.undone = true,
        false => log.renames = again,
    }
    if let Ok(json) = serde_json::to_vec_pretty(&log) {
        let _ = std::fs::write(&path, json);
    }
    outcome.log = Some(path.to_string_lossy().to_string());
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn player(client_id: Option<u8>, name: &str, team: Option<Team>) -> PlayerFacts<'_> {
        PlayerFacts {
            client_id,
            name,
            steam_id: None,
            team,
            kills: 7,
            deaths: 3,
        }
    }

    #[test]
    fn listed_demos_get_their_match_and_an_unread_one_gets_none() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let (_, mut analysis) =
            crate::run_analyzer_with_progress(&PathBuf::from(fixture), |_, _| {})
                .expect("fixture parses");
        let mut facts = vec![
            facts_from(Path::new(fixture), &analysis),
            DemoFacts {
                path: "C:/demos/broken.dem".into(),
                error: Some("no frames".into()),
                ..DemoFacts::default()
            },
        ];
        analysis::trim_for_grouping(&mut analysis);
        apply_grouping(&mut facts, &[Some(analysis), None]);
        assert_eq!(facts[0].match_number, Some(1));
        // One bot game alone: nothing says which half.
        assert_eq!(facts[0].half, None);
        assert_eq!(facts[1].match_number, None);
    }

    #[test]
    fn the_recorder_is_the_player_in_the_pov_slot() {
        let players = [
            player(Some(1), "other", Some(Team::Axis)),
            player(None, "left", Some(Team::Allies)),
            player(Some(4), "me", Some(Team::Allies)),
        ];
        assert_eq!(recorder(Some(4), &players).unwrap().name, "me");
        // A slot nobody connected holds, and an HLTV demo's missing slot.
        assert_eq!(recorder(Some(9), &players), None);
        assert_eq!(recorder(None, &players), None);
    }

    #[test]
    fn the_recorders_steam_id_is_kept_when_the_demo_has_one() {
        let mut me = player(Some(4), "me", Some(Team::Allies));
        me.steam_id = analysis::steam_id_of("76561197961831029");
        assert_eq!(
            recorder(Some(4), &[me]).unwrap().steam_id.as_deref(),
            Some("76561197961831029")
        );
        // A bot's or a LAN server's id names nobody.
        assert_eq!(analysis::steam_id_of("PLAYER_3"), None);
    }

    #[test]
    fn allies_read_british_on_a_british_map() {
        assert_eq!(side_name(&Team::Allies, false), Some("Allies"));
        assert_eq!(side_name(&Team::Allies, true), Some("British"));
        assert_eq!(side_name(&Team::Axis, true), Some("Axis"));
        assert_eq!(side_name(&Team::Spectators, false), None);
    }

    fn pair(dir: &Path, from: &str, to: &str) -> RenamePair {
        RenamePair {
            from: dir.join(from).to_string_lossy().to_string(),
            to: dir.join(to).to_string_lossy().to_string(),
        }
    }

    #[test]
    fn a_batch_renames_logs_and_undoes() {
        let dir = Scratch::new("demo_rename_batch");
        let logs = dir.join("logs");
        std::fs::write(dir.join("a.dem"), b"aaaa").unwrap();
        std::fs::write(dir.join("b.dem"), b"bb").unwrap();

        let outcome = apply(
            &[
                pair(&dir, "a.dem", "me_v_them.dem"),
                pair(&dir, "b.dem", "b.dem"),
            ],
            &logs,
            &dir.join("p47"),
        );
        assert_eq!(outcome.renamed, vec![pair(&dir, "a.dem", "me_v_them.dem")]);
        assert!(outcome.failed.is_empty());
        assert_eq!(std::fs::read(dir.join("me_v_them.dem")).unwrap(), b"aaaa");
        assert!(!dir.join("a.dem").exists());

        let batch = undoable(&logs).unwrap();
        assert_eq!(batch.count, 1);
        assert_eq!(Some(batch.log.clone()), outcome.log);

        let undone = undo_last(&logs, &dir.join("p47"));
        assert_eq!(undone.renamed, vec![pair(&dir, "me_v_them.dem", "a.dem")]);
        assert!(dir.join("a.dem").exists());
        assert_eq!(undoable(&logs), None);
        // Nothing left to undo is not an error.
        assert_eq!(undo_last(&logs, &dir.join("p47")), RenameOutcome::default());
    }

    #[test]
    fn apply_and_undo_count_every_file_they_try() {
        let dir = Scratch::new("demo_rename_counts");
        let logs = dir.join("logs");
        std::fs::write(dir.join("a.dem"), b"a").unwrap();
        std::fs::write(dir.join("b.dem"), b"b").unwrap();
        std::fs::write(dir.join("taken.dem"), b"t").unwrap();
        let mut counts = Vec::new();
        let outcome = apply_reporting(
            &[
                pair(&dir, "a.dem", "x.dem"),
                // Left alone: not a rename, so not counted.
                pair(&dir, "b.dem", "b.dem"),
                // Refused (never replaces a file), but still counted.
                pair(&dir, "b.dem", "taken.dem"),
            ],
            &logs,
            &dir.join("p47"),
            &mut |done, total| counts.push((done, total)),
        );
        assert_eq!(outcome.renamed.len(), 1);
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(counts, vec![(1, 2), (2, 2)]);

        let mut counts = Vec::new();
        undo_last_reporting(&logs, &dir.join("p47"), &mut |done, total| {
            counts.push((done, total))
        });
        assert_eq!(counts, vec![(1, 1)]);
        assert!(dir.join("a.dem").exists());
    }

    #[test]
    fn undo_reaches_the_batch_before_once_the_newest_is_undone() {
        let dir = Scratch::new("demo_rename_two_batches");
        let logs = dir.join("logs");
        std::fs::write(dir.join("a.dem"), b"a").unwrap();
        apply(&[pair(&dir, "a.dem", "b.dem")], &logs, &dir.join("p47"));
        apply(&[pair(&dir, "b.dem", "c.dem")], &logs, &dir.join("p47"));
        undo_last(&logs, &dir.join("p47"));
        assert!(dir.join("b.dem").exists());
        undo_last(&logs, &dir.join("p47"));
        assert!(dir.join("a.dem").exists());
    }

    #[test]
    fn never_replaces_a_file_or_leaves_the_folder() {
        let dir = Scratch::new("demo_rename_refusals");
        let logs = dir.join("logs");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.dem"), b"a").unwrap();
        std::fs::write(dir.join("taken.dem"), b"t").unwrap();

        let outcome = apply(
            &[
                pair(&dir, "a.dem", "taken.dem"),
                pair(&dir, "a.dem", "sub/a.dem"),
                pair(&dir, "a.dem", "a.txt"),
                pair(&dir, "a.dem", "what?.dem"),
                pair(&dir, "a.dem", "trailing.dem."),
                pair(&dir, "missing.dem", "x.dem"),
            ],
            &logs,
            &dir.join("p47"),
        );
        assert!(outcome.renamed.is_empty());
        assert_eq!(outcome.failed.len(), 6);
        assert_eq!(outcome.log, None);
        assert_eq!(std::fs::read(dir.join("taken.dem")).unwrap(), b"t");
        assert!(dir.join("a.dem").exists());
        assert_eq!(undoable(&logs), None);
    }

    #[test]
    fn a_change_of_case_alone_is_allowed() {
        let dir = Scratch::new("demo_rename_case");
        std::fs::write(dir.join("anzio.dem"), b"a").unwrap();
        let outcome = apply(
            &[pair(&dir, "anzio.dem", "Anzio.dem")],
            &dir.join("logs"),
            &dir.join("p47"),
        );
        assert_eq!(outcome.failed, vec![]);
        let names: Vec<String> = std::fs::read_dir(&*dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".dem"))
            .collect();
        assert_eq!(names, vec!["Anzio.dem"]);
    }

    #[test]
    fn demos_are_found_in_subfolders_and_nothing_else_is() {
        let dir = Scratch::new("demo_rename_list");
        std::fs::create_dir_all(dir.join("half2")).unwrap();
        std::fs::write(dir.join("one.dem"), b"").unwrap();
        std::fs::write(dir.join("half2/two.DEM"), b"").unwrap();
        std::fs::write(dir.join("notes.txt"), b"").unwrap();
        let found: Vec<String> = demos_in(&dir).iter().map(|p| file_name(p)).collect();
        assert_eq!(found, vec!["two.DEM", "one.dem"]);
    }

    /// The original an in-place convert kept is never listed, so never
    /// renamed apart from its converted demo (#1553).
    #[test]
    fn a_kept_original_is_not_listed() {
        let dir = Scratch::new("demo_rename_kept");
        let p48 = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        let found: Vec<String> = demos_in(&dir).iter().map(|p| file_name(p)).collect();
        assert_eq!(found, vec!["match.dem"]);
    }

    fn p48_and_p47() -> (Vec<u8>, Vec<u8>) {
        let p48 = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
        (p48, p47)
    }

    /// Renaming a converted demo renames its kept original with it, taking
    /// the next `_p47` name when the first is taken, and Rename's own Undo
    /// puts both back (#1553).
    #[test]
    fn a_converted_demo_is_renamed_with_its_kept_original() {
        let dir = Scratch::new("demo_rename_pair");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        std::fs::write(dir.join("final_p47.dem"), b"someone else's").unwrap();
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        assert!(outcome.failed.is_empty(), "{outcome:?}");
        assert_eq!(std::fs::read(dir.join("final.dem")).unwrap(), p48);
        assert_eq!(std::fs::read(dir.join("final_p47-2.dem")).unwrap(), p47);
        assert_eq!(
            std::fs::read(dir.join("final_p47.dem")).unwrap(),
            b"someone else's"
        );
        assert!(!dir.join("match_p47.dem").exists());
        undo_last(&logs, &records);
        assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
        assert_eq!(std::fs::read(dir.join("match_p47.dem")).unwrap(), p47);
        assert!(!dir.join("final_p47-2.dem").exists());
    }

    /// While a convert or Undo holds the record lock, a converted demo is
    /// not renamed (its record is being written): refused, nothing moved.
    #[test]
    fn a_converted_demo_is_not_renamed_while_a_convert_runs() {
        let dir = Scratch::new("demo_rename_pair_locked");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        drop(held);
        assert_eq!(outcome.failed.len(), 1);
        assert!(dir.join("match.dem").exists() && dir.join("match_p47.dem").exists());
    }

    /// A record entry naming `demo` (its kept original `kept`) in `records`,
    /// in a new batch; returns the batch file.
    fn on_record(
        records: &Path,
        demo: &Path,
        kept: &Path,
        state: crate::patch::protocol47_files::record::EntryState,
    ) -> PathBuf {
        use crate::patch::protocol47_files::record;
        let mut file = record::start_batch(records, 1).unwrap();
        file.batch.entries.push(record::ConvertEntry {
            path: demo.to_path_buf(),
            kept: kept.to_path_buf(),
            size_bytes: 1,
            hash: "00".into(),
            twin: None,
            part: None,
            aside: None,
            volume: None,
            state,
        });
        record::save(&file).unwrap();
        file.path
    }

    /// A demo a record names with no kept original beside it (undone, so
    /// the original again) is renamed only with the lock: its record is
    /// rewritten, and a convert running would write it too.
    #[test]
    fn a_demo_on_record_is_not_renamed_while_a_convert_runs() {
        use crate::patch::protocol47_files::record::EntryState;
        let dir = Scratch::new("demo_rename_on_record_locked");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (_, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p47).unwrap();
        on_record(
            &records,
            &dir.join("match.dem"),
            &dir.join("match_p47.dem"),
            EntryState::Undone,
        );
        let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        drop(held);
        assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
        assert!(dir.join("match.dem").exists() && !dir.join("final.dem").exists());
        // Free, it is renamed and its record follows.
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        assert!(outcome.failed.is_empty(), "{outcome:?}");
    }

    /// The kept original can't be renamed (another program has it open):
    /// the converted demo's own rename is put back, so the pair stays a pair.
    #[cfg(windows)]
    #[test]
    fn a_pair_whose_kept_original_cannot_move_is_put_back() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = Scratch::new("demo_rename_pair_put_back");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        // Readable (so it is told as the kept original), but not movable.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(dir.join("match_p47.dem"))
            .unwrap();
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        drop(held);
        assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
        assert!(outcome.failed[0].error.contains("nothing changed"));
        assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
        assert!(dir.join("match_p47.dem").exists() && !dir.join("final.dem").exists());
    }

    /// The record can't follow the rename (it can't be written): the files
    /// are put back and the demo is reported not renamed, never renamed
    /// with a record that lost it.
    #[test]
    fn a_rename_the_record_cannot_follow_is_put_back() {
        use crate::patch::protocol47_files::record::{self, EntryState};
        let dir = Scratch::new("demo_rename_record_not_followed");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        let batch = on_record(
            &records,
            &dir.join("match.dem"),
            &dir.join("match_p47.dem"),
            EntryState::Converted,
        );
        let readonly = |on: bool| {
            let mut perms = std::fs::metadata(&batch).unwrap().permissions();
            perms.set_readonly(on);
            std::fs::set_permissions(&batch, perms).unwrap();
        };
        readonly(true);
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        readonly(false);
        assert!(outcome.renamed.is_empty(), "{outcome:?}");
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
        assert_eq!(std::fs::read(dir.join("match_p47.dem")).unwrap(), p47);
        assert!(!dir.join("final.dem").exists() && !dir.join("final_p47.dem").exists());
        assert_eq!(
            record::read(&batch).unwrap().batch.entries[0].path,
            dir.join("match.dem")
        );
    }

    /// A rename onto the name another converted demo's live entry holds
    /// (that demo renamed away outside Studio) is refused and put back.
    #[test]
    fn a_rename_onto_another_converted_demos_name_is_refused() {
        use crate::patch::protocol47_files::record::EntryState;
        let dir = Scratch::new("demo_rename_onto_live_entry");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        on_record(
            &records,
            &dir.join("final.dem"),
            &dir.join("final_p47.dem"),
            EntryState::Converted,
        );
        on_record(
            &records,
            &dir.join("match.dem"),
            &dir.join("match_p47.dem"),
            EntryState::Converted,
        );
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
        assert!(dir.join("match.dem").exists() && dir.join("match_p47.dem").exists());
        assert!(!dir.join("final.dem").exists());
    }

    /// Two sticks used at one letter, the same converted demo path on each:
    /// renaming it on this stick moves this stick's entry and leaves the
    /// other stick's on its name (#1561).
    #[cfg(windows)]
    #[test]
    fn a_rename_leaves_another_sticks_entry_at_the_same_path_alone() {
        use crate::patch::protocol47_files::record::{self, EntryState};
        let dir = Scratch::new("demo_rename_two_sticks");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        let here = crate::sys::volume::serial_of(dir.path()).unwrap();
        for volume in [here, here.wrapping_add(1)] {
            let batch = on_record(
                &records,
                &dir.join("match.dem"),
                &dir.join("match_p47.dem"),
                EntryState::Converted,
            );
            let mut file = record::read(&batch).unwrap();
            file.batch.entries[0].volume = Some(volume);
            record::save(&file).unwrap();
        }
        let outcome = apply(&[pair(&dir, "match.dem", "final.dem")], &logs, &records);
        assert!(outcome.failed.is_empty(), "{outcome:?}");
        let paths: Vec<(Option<u32>, PathBuf)> = record::batches(&records)
            .iter()
            .map(|b| (b.batch.entries[0].volume, b.batch.entries[0].path.clone()))
            .collect();
        assert!(
            paths.contains(&(Some(here), dir.join("final.dem"))),
            "{paths:?}"
        );
        assert!(
            paths.contains(&(Some(here.wrapping_add(1)), dir.join("match.dem"))),
            "{paths:?}"
        );
    }

    /// Rename's Undo refused for a pair it can still do later (a convert
    /// holds the record) keeps that pair on offer; a pair that can never
    /// go back (its file gone) is dropped, and the rest are undone (#1561).
    #[test]
    fn a_rename_undo_refused_for_now_can_be_tried_again() {
        let dir = Scratch::new("demo_rename_undo_retry");
        let (logs, records) = (dir.join("logs"), dir.join("p47"));
        let (p48, p47) = p48_and_p47();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        std::fs::write(dir.join("x.dem"), b"x").unwrap();
        std::fs::write(dir.join("a.dem"), b"a").unwrap();
        let outcome = apply(
            &[
                pair(&dir, "match.dem", "final.dem"),
                pair(&dir, "x.dem", "y.dem"),
                pair(&dir, "a.dem", "b.dem"),
            ],
            &logs,
            &records,
        );
        assert!(outcome.failed.is_empty(), "{outcome:?}");
        std::fs::remove_file(dir.join("y.dem")).unwrap();
        let held = crate::patch::protocol47_files::lock::try_hold(&records).unwrap();
        let undone = undo_last(&logs, &records);
        drop(held);
        assert_eq!(undone.renamed, vec![pair(&dir, "b.dem", "a.dem")]);
        assert_eq!(undone.failed.len(), 2, "{undone:?}");
        assert_eq!(undoable(&logs).map(|b| b.count), Some(1));
        let again = undo_last(&logs, &records);
        assert_eq!(again.renamed, vec![pair(&dir, "final.dem", "match.dem")]);
        assert_eq!(std::fs::read(dir.join("match.dem")).unwrap(), p48);
        assert_eq!(undoable(&logs), None);
    }

    /// A put-back that fails says where the file is, never "nothing
    /// changed".
    #[test]
    fn a_put_back_that_fails_says_where_the_file_is() {
        let dir = Scratch::new("demo_rename_put_back_fails");
        let moved = [(dir.join("a.dem"), dir.join("gone.dem"))];
        let text = put_back(&moved, "why".into());
        assert!(text.contains("putting the rename back failed"), "{text}");
        assert!(text.contains("gone.dem") && !text.contains("nothing changed"));
        std::fs::write(dir.join("b2.dem"), b"b").unwrap();
        let text = put_back(&[(dir.join("b.dem"), dir.join("b2.dem"))], "why".into());
        assert!(text.contains("nothing changed") && dir.join("b.dem").exists());
    }
}
