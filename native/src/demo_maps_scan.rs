//! Which demos in a folder recorded more than one map (#624), for the Demo
//! Auditor's Split tab.
//!
//! Three sources, cheapest first:
//!
//! 1. **This scan's own cache** (`demo_maps.json` in the app data folder):
//!    a demo's maps, valid while its size and modified time are unchanged.
//! 2. **The analyzer cache**: an entry written since `signon_maps` existed
//!    lists every signon's map. Only that one key is read out of the entry,
//!    not the whole analysis. An entry of a damaged demo is passed over: its
//!    analysis stops at the damage, and knows no map after it.
//! 3. **The demo itself**, byte-scanned for `SvcServerInfo`
//!    (`demo_split::quick_maps`), about 30 ms for an 85 MB demo once read.
//!
//! What 2 and 3 find goes into 1, but for a demo that lost its directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use hl_demo_auditor::repair::{UnreadDemo, lost_directory_in};

use crate::demo_split::{header_protocol, quick_maps};
use crate::demo_split_pieces::whole_piece;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DemoMaps {
    pub path: String,
    pub size_bytes: u64,
    /// One per signon, in order.
    pub maps: Vec<String>,
    /// Where the answer came from: "cache", "analyzer" or "scan".
    pub source: String,
    /// For each map, the whole file a split already wrote for it next to the
    /// demo, if there is one ([`whole_split_files`]).
    #[serde(default)]
    pub split_files: Vec<Option<String>>,
}

/// For each of `maps`, the piece a split already wrote next to `demo`, by
/// the name Split Maps gives it (`<demo>_split<N>_<map>.dem`) or the one it
/// used before.
pub fn split_files(demo: &Path, maps: &[String]) -> Vec<Option<String>> {
    let (Some(dir), Some(stem)) = (demo.parent(), demo.file_stem()) else {
        return vec![None; maps.len()];
    };
    let stem = stem.to_string_lossy();
    let stems: Vec<String> = maps
        .iter()
        .map(|m| crate::demo_split::map_stem(m))
        .collect();
    let stems: Vec<&str> = stems.iter().map(String::as_str).collect();
    // Today's name first, then the one splits used before `_split<N>`.
    (0..maps.len())
        .map(|i| {
            [
                crate::demo_split::split_name_at(&stem, &stems, i),
                crate::demo_split::old_split_name_at(&stem, &stems, i),
            ]
            .into_iter()
            .map(|n| format!("{n}.dem"))
            .find(|name| dir.join(name).is_file())
        })
        .collect()
}

/// [`split_files`] with only the pieces that are whole. One a split left cut
/// short (an older build that failed while writing it) is written again by the
/// next split, so its map is not split yet, unless the whole piece is beside
/// it as `name (2).dem`; nor is one that another map's recording has the
/// piece's name of ([`whole_piece`]).
pub fn whole_split_files(demo: &Path, maps: &[String]) -> Vec<Option<String>> {
    let dir = demo.parent().unwrap_or_else(|| Path::new(""));
    split_files(demo, maps)
        .into_iter()
        .zip(maps)
        .map(|(found, map)| found.and_then(|name| whole_piece(dir, name, map)))
        .collect()
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Remembered {
    size_bytes: u64,
    modified: u64,
    maps: Vec<String>,
    /// [`RULES`] when it was found. 0 in one saved before there was any.
    #[serde(default)]
    rules: u32,
}

/// Which rules a remembered answer was found by. Raised when they change, so
/// the demos are read again. 1: a damaged demo's maps come from its file, not
/// from an analysis that stops at the damage.
const RULES: u32 = 1;

fn cache_file() -> PathBuf {
    crate::shared::paths::get_appdata_dir().join("demo_maps.json")
}

fn load_remembered(path: &Path) -> HashMap<String, Remembered> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_remembered(path: &Path, map: &HashMap<String, Remembered>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec(map) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// `"signon_maps":[...]` out of an analyzer cache entry's text, or `None`
/// when the entry predates the key.
pub fn signon_maps_in_entry(json: &[u8]) -> Option<Vec<String>> {
    const KEY: &[u8] = b"\"signon_maps\":";
    let at = json.windows(KEY.len()).position(|w| w == KEY)? + KEY.len();
    let rest = &json[at..];
    let end = rest.iter().position(|&b| b == b']')? + 1;
    let maps: Vec<String> = serde_json::from_slice(&rest[..end]).ok()?;
    (!maps.is_empty()).then_some(maps)
}

/// Whether an analyzer cache entry's text is of a demo that stopped being read
/// partway: `demo_info.damage` holds an object, and nothing else in an entry
/// has that key with one.
fn is_of_damaged_demo(json: &[u8]) -> bool {
    const KEY: &[u8] = b"\"damage\":{";
    json.windows(KEY.len()).any(|w| w == KEY)
}

fn from_analyzer_cache(root: &Path, demo: &Path) -> Option<Vec<String>> {
    let (size, modified) = analysis::cache::stamp(demo)?;
    let entry = std::fs::read(analysis::cache::entry_path(root, demo)?).ok()?;
    // The stamp is the entry's first two keys.
    let head = String::from_utf8_lossy(&entry[..entry.len().min(200)]).to_string();
    let valid = head.contains(&format!("\"size_bytes\":{size},"))
        && head.contains(&format!("\"modified_unix_secs\":{modified},"));
    // A demo cut off on a frame edge has no damage in an entry from before
    // #1983: its directory is what is lost.
    if !valid || is_of_damaged_demo(&entry) || lost_directory_in(demo).unwrap_or(true) {
        return None;
    }
    signon_maps_in_entry(&entry)
}

/// The demos under `folder` (its subfolders when `recursive`), less the
/// originals an in-place convert kept beside their converted demos (#1553):
/// each recording is listed once, under its converted name. Test-made demos
/// are left out too (`test_demos`).
fn demos_in(folder: &Path, recursive: bool, out: &mut Vec<PathBuf>) {
    let walker = crate::sys::folder_walk::Walker::new().skip_system_folders();
    let walker = if recursive {
        walker
    } else {
        walker.max_depth(1)
    };
    let mut demos = walker.demos(folder);
    crate::test_demos::leave_out(folder, &mut demos);
    out.extend(crate::patch::protocol47_files::kept::without_kept_originals(demos).0);
}

/// The list's entry for the demo at `demo`, with the pieces next to it now.
fn listed(demo: &Path, size_bytes: u64, maps: Vec<String>, source: &str) -> DemoMaps {
    DemoMaps {
        path: demo.to_string_lossy().to_string(),
        size_bytes,
        split_files: whole_split_files(demo, &maps),
        maps,
        source: source.to_string(),
    }
}

/// What [`find_multi_map_demos`] found.
#[derive(Debug, Default, serde::Serialize)]
pub struct MultiMapSearch {
    /// The demos with more than one map.
    pub demos: Vec<DemoMaps>,
    /// Those it couldn't read, so it can't say.
    pub unread: Vec<UnreadDemo>,
}

/// Every demo under `folder` with more than one map, and every one that
/// couldn't be read. `progress(done, total, demo)` is called before each demo;
/// `cancel` stops between demos.
pub fn find_multi_map_demos(
    folder: &Path,
    recursive: bool,
    analyzer_cache_root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &Path),
) -> MultiMapSearch {
    let remembered = cache_file();
    find_remembering(
        &remembered,
        folder,
        recursive,
        analyzer_cache_root,
        cancel,
        progress,
    )
}

/// [`find_multi_map_demos`], with its remembered answers in `cache_path`.
fn find_remembering(
    cache_path: &Path,
    folder: &Path,
    recursive: bool,
    analyzer_cache_root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &Path),
) -> MultiMapSearch {
    let mut demos = Vec::new();
    demos_in(folder, recursive, &mut demos);
    demos.sort();
    let mut remembered = load_remembered(cache_path);
    let mut found = MultiMapSearch::default();
    let mut changed = false;
    for (i, demo) in demos.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress(i, demos.len(), demo);
        let mut unread = |error: String| {
            found.unread.push(UnreadDemo {
                path: demo.clone(),
                error,
            });
        };
        let Some((size, modified)) = analysis::cache::stamp(demo) else {
            let why = std::fs::metadata(demo).err();
            unread(
                why.map_or_else(crate::messages::demo_split::no_file_details, |e| {
                    e.to_string()
                }),
            );
            continue;
        };
        let key = demo.to_string_lossy().to_string();
        let (maps, source) = match remembered.get(&key) {
            Some(r) if r.size_bytes == size && r.modified == modified && r.rules == RULES => {
                (r.maps.clone(), "cache")
            }
            _ => {
                let (maps, source) = match from_analyzer_cache(analyzer_cache_root, demo) {
                    Some(m) => (m, "analyzer"),
                    None => {
                        let bytes = match std::fs::read(demo) {
                            Ok(bytes) => bytes,
                            Err(e) => {
                                unread(e.to_string());
                                continue;
                            }
                        };
                        (
                            quick_maps(&bytes, header_protocol(&bytes).unwrap_or(48)),
                            "scan",
                        )
                    }
                };
                // Not of a demo without its directory: a copy that stopped at
                // full size keeps the size and date of the whole one that is
                // put in its place.
                if !lost_directory_in(demo).unwrap_or(true) {
                    remembered.insert(
                        key,
                        Remembered {
                            size_bytes: size,
                            modified,
                            maps: maps.clone(),
                            rules: RULES,
                        },
                    );
                    changed = true;
                }
                (maps, source)
            }
        };
        if maps.len() > 1 {
            found.demos.push(listed(demo, size, maps, source));
        }
    }
    progress(demos.len(), demos.len(), folder);
    if changed {
        save_remembered(cache_path, &remembered);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original an in-place convert kept (#1553) is left out: the
    /// recording is listed once, under its converted name.
    #[test]
    fn a_kept_original_is_left_out() {
        let dir = crate::test_support::Scratch::new("demo_maps_kept");
        let p48 = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        let mut found = Vec::new();
        demos_in(dir.path(), false, &mut found);
        assert_eq!(found, vec![dir.join("match.dem")]);
    }

    #[test]
    fn a_test_made_demo_is_left_out() {
        let dir = crate::test_support::Scratch::new("demo_maps_test_made");
        std::fs::write(dir.join("match_split1_anzio.dem"), b"").unwrap();
        std::fs::write(dir.join("dstest_match.dem"), b"").unwrap();
        let mut found = Vec::new();
        demos_in(dir.path(), false, &mut found);
        assert_eq!(found, vec![dir.join("match_split1_anzio.dem")]);
    }

    #[test]
    fn a_piece_already_written_next_to_the_demo_is_found() {
        let dir = std::env::temp_dir().join(format!("demo_maps_split_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let demo = dir.join("m.dem");
        std::fs::write(&demo, b"x").unwrap();
        std::fs::write(dir.join("m_dod_anzio_1.dem"), b"x").unwrap();
        let maps = vec!["dod_anzio".to_string(), "maps/dod_anzio.bsp".to_string()];
        assert_eq!(
            split_files(&demo, &maps),
            vec![Some("m_dod_anzio_1.dem".to_string()), None]
        );
        // A map that doesn't repeat has no number.
        std::fs::write(dir.join("m_dod_flash.dem"), b"x").unwrap();
        let two = vec!["dod_anzio".to_string(), "dod_flash".to_string()];
        assert_eq!(
            split_files(&demo, &two),
            vec![None, Some("m_dod_flash.dem".to_string())]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A map whose piece is cut short is not split yet: Split Maps ticks it.
    #[test]
    fn the_list_leaves_out_a_piece_cut_short() {
        let dir = crate::test_support::Scratch::new("demo_maps_cut_piece");
        let whole = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        std::fs::write(dir.join("m_split1_anzio.dem"), &whole).unwrap();
        std::fs::write(dir.join("m_split2_flash.dem"), &whole[..whole.len() / 2]).unwrap();
        let maps = vec!["dod_anzio".to_string(), "dod_flash".to_string()];
        assert_eq!(
            listed(&dir.join("m.dem"), 1, maps, "scan").split_files,
            [Some("m_split1_anzio.dem".to_string()), None]
        );
    }

    #[test]
    fn reads_only_the_signon_maps_key() {
        let entry = br#"{"size_bytes":5,"modified_unix_secs":6,"file_info":{},"analysis":{"state":{"map_changed":true,"signon_maps":["dod_anzio","dod_flash"],"x":[1,2]}}}"#;
        assert_eq!(
            signon_maps_in_entry(entry),
            Some(vec!["dod_anzio".to_string(), "dod_flash".to_string()])
        );
    }

    /// Writes the analyzer's cache entry of `demo` under `root`: it signed on
    /// to `maps`, and `damage` is where it stopped being read.
    fn write_entry(root: &Path, demo: &Path, maps: &[&str], damage: &str) {
        let (size, modified) = analysis::cache::stamp(demo).unwrap();
        let entry = analysis::cache::entry_path(root, demo).unwrap();
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        let maps = serde_json::to_string(maps).unwrap();
        let json = format!(
            r#"{{"size_bytes":{size},"modified_unix_secs":{modified},"analysis":{{"demo_info":{{"damage":{damage}}},"state":{{"signon_maps":{maps}}}}}}}"#
        );
        std::fs::write(entry, json).unwrap();
    }

    fn find(dir: &Path, root: &Path) -> MultiMapSearch {
        let cancel = AtomicBool::new(false);
        let remembered = root.join("demo_maps.json");
        find_remembering(&remembered, dir, false, root, &cancel, &mut |_, _, _| {})
    }

    /// The analysis of a damaged demo stops at the damage, so it lists only
    /// the maps before it: a demo that had been analysed was left out of Split
    /// Maps, and one that hadn't was listed.
    #[test]
    fn an_analysed_damaged_demo_is_listed_with_all_its_maps() {
        let bytes = crate::test_support::two_map_demo(20.0, false);
        let (dir, demo) = crate::test_support::demo_in_own_folder("maps_scan_damaged", &bytes);
        let root = crate::test_support::Scratch::new("maps_scan_damaged_cache");
        let damage = r#"{"reason":"x","read_up_to_secs":1.0}"#;
        write_entry(root.path(), &demo, &["dod_anzio"], damage);
        // And the answer an older build remembered from that entry.
        let (size_bytes, modified) = analysis::cache::stamp(&demo).unwrap();
        let key = demo.to_string_lossy().to_string();
        let old =
            format!(r#"{{"size_bytes":{size_bytes},"modified":{modified},"maps":["dod_anzio"]}}"#);
        let old: Remembered = serde_json::from_str(&old).unwrap();
        let remembered = root.join("demo_maps.json");
        save_remembered(&remembered, &HashMap::from([(key, old)]));
        assert_eq!(from_analyzer_cache(root.path(), &demo), None);
        let found = find(dir.path(), root.path());
        assert_eq!(found.demos.len(), 1, "{found:?}");
        assert_eq!(found.demos[0].maps, ["dod_anzio", "dod_anzio"]);
        assert_eq!(found.demos[0].source, "scan");
        assert!(found.unread.is_empty(), "{found:?}");
        // The answer found now is the one remembered.
        assert_eq!(find(dir.path(), root.path()).demos[0].source, "cache");
        // A whole demo's entry is still taken as it is.
        write_entry(root.path(), &demo, &["dod_a", "dod_b"], "null");
        assert_eq!(
            from_analyzer_cache(root.path(), &demo),
            Some(vec!["dod_a".to_string(), "dod_b".to_string()])
        );
        // Not when its directory is lost: such a demo was cached with no
        // damage noted once.
        std::fs::write(&demo, &bytes[..bytes.len() / 2]).unwrap();
        write_entry(root.path(), &demo, &["dod_a"], "null");
        assert_eq!(from_analyzer_cache(root.path(), &demo), None);
    }

    /// A copy that stopped has its full size, and the good copy put in its
    /// place its date: the answer for the first is none for the second.
    #[test]
    fn a_demo_without_its_directory_is_not_remembered() {
        let bytes = crate::test_support::two_map_demo(20.0, false);
        let mut stopped = bytes.clone();
        let half = stopped.len() / 2;
        stopped[half..].fill(0);
        let (dir, demo) = crate::test_support::demo_in_own_folder("maps_scan_stopped", &stopped);
        let root = crate::test_support::Scratch::new("maps_scan_stopped_cache");
        let recorded = std::fs::metadata(&demo).unwrap().modified().unwrap();
        assert!(find(dir.path(), root.path()).demos.is_empty());
        std::fs::write(&demo, &bytes).unwrap();
        let file = std::fs::File::options().write(true).open(&demo).unwrap();
        file.set_modified(recorded).unwrap();
        assert_eq!(find(dir.path(), root.path()).demos.len(), 1);
    }

    /// A demo another program holds is named, not passed over as one with a
    /// single map.
    #[cfg(windows)]
    #[test]
    fn a_demo_that_cannot_be_read_is_named() {
        use std::os::windows::fs::OpenOptionsExt;
        let bytes = crate::test_support::ci_fixture();
        let (dir, demo) = crate::test_support::demo_in_own_folder("maps_scan_held", &bytes);
        let root = crate::test_support::Scratch::new("maps_scan_held_cache");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&demo)
            .unwrap();
        let found = find(dir.path(), root.path());
        drop(held);
        assert!(found.demos.is_empty(), "{found:?}");
        assert_eq!(found.unread.len(), 1, "{found:?}");
        assert_eq!(found.unread[0].path, demo);
        assert!(find(dir.path(), root.path()).unread.is_empty());
    }

    #[test]
    fn an_older_entry_has_no_answer() {
        assert_eq!(signon_maps_in_entry(br#"{"analysis":{"state":{}}}"#), None);
        assert_eq!(signon_maps_in_entry(br#"{"signon_maps":[]}"#), None);
    }
}
