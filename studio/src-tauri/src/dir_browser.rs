// dir_browser.rs — filesystem browsing backend for the Demo Analyzer's
// Explorer sidebar: a native drive/folder tree plus the non-recursive
// contents (subfolders + `.dem` files) of whichever single folder is
// selected. Mirrors the `dev` branch egui GUI's SidePanel::left explorer +
// browser.rs's `desktop_files` list (see native/src/bin/gui/tree.rs's
// get_native_roots/get_subdirs/get_demo_map_name/count_demo_files and
// scan_demo_folders_async) — see docs/archive/tauri_parity_audit.md Area 3 for the
// full corrected design this was rebuilt against.

use hl_demo_auditor::test_demos::TestDemoFilter;
use native::sys::folder_walk::{Kind, Step, Walker};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub struct DirEntryLite {
    pub name: String,
    pub path: String,
    /// Non-recursive count of `.dem` files directly inside this folder —
    /// drives the tree's 📂/📁 icon + "(N)" suffix.
    pub demo_count: usize,
}

#[derive(Serialize)]
pub struct DemoFileEntry {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_unix_secs: f64,
    /// `None` in a listing: the map is in the file, which `read_demo_heads`
    /// reads afterwards.
    pub map_name: Option<String>,
    /// The file name's guess in a listing; `read_demo_heads` has the real one.
    pub demo_type: String,
}

/// What the start of one demo says (`read_demo_heads`).
#[derive(Serialize)]
pub struct DemoHead {
    pub path: String,
    pub map_name: String,
    pub demo_type: String,
}

#[derive(Serialize)]
pub struct DirListing {
    pub path: Option<String>,
    pub parent: Option<String>,
    pub subdirs: Vec<DirEntryLite>,
    pub demos: Vec<DemoFileEntry>,
    /// Test-made demos left out (#2135): this folder's own, and those in a
    /// `dstest` folder that `subdirs` leaves out.
    pub test_demos: usize,
}

fn is_dem_file(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.eq_ignore_ascii_case("dem"))
        .unwrap_or(false)
}

/// Non-recursive count of `.dem` files directly inside `dir`. Mirrors dev's
/// `tree.rs::count_demo_files`, less the test-made demos (#2135).
fn count_demo_files(dir: &Path) -> usize {
    let test_filter = TestDemoFilter::saved(&[dir]);
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|e| {
                    let p = e.path();
                    !p.is_dir() && is_dem_file(&p) && !test_filter.hides(&p)
                })
                .count()
        })
        .unwrap_or(0)
}

/// The map name and demo type, from the start of the file and no demo
/// parsing: the map from the `HLDEMO` header (`"-"` when unreadable), the type
/// from the HLTV proxy's connect message (`native::patch::is_hltv_head`, #566),
/// falling back to the file name for a file too short to say.
fn demo_map_and_type(path: &Path, name: &str) -> (String, String) {
    let mut head = Vec::with_capacity(4096);
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(4096).read_to_end(&mut head))
        .is_ok();
    let map = if read && head.len() >= 276 && &head[0..6] == b"HLDEMO" {
        let map_bytes = &head[16..276];
        let len = map_bytes.iter().position(|&c| c == 0).unwrap_or(260);
        String::from_utf8_lossy(&map_bytes[..len]).into_owned()
    } else {
        "-".to_string()
    };
    let hltv = if read && head.len() >= 2048 {
        native::patch::is_hltv_head(&head)
    } else {
        name_says_hltv(name)
    };
    (map, demo_type_label(hltv))
}

fn name_says_hltv(name: &str) -> bool {
    name.to_lowercase().contains("hltv")
}

fn demo_type_label(hltv: bool) -> String {
    if hltv { "HLTV" } else { "POV" }.to_string()
}

/// The map and type of each demo in `paths`, from the first 4 KB of each.
///
/// Apart from `browse_directory` because on a cloud drive each read can
/// fetch the file over the network: the Demos list shows a folder from its
/// file names at once and fills these in as they arrive.
#[tauri::command]
pub async fn read_demo_heads(paths: Vec<String>) -> Result<Vec<DemoHead>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        paths.into_iter().map(demo_head).collect()
    }))
    .await
}

fn demo_head(path: String) -> DemoHead {
    let p = PathBuf::from(&path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (map_name, demo_type) = demo_map_and_type(&p, &name);
    DemoHead {
        path,
        map_name,
        demo_type,
    }
}

fn native_roots() -> Vec<DirEntryLite> {
    #[cfg(target_os = "windows")]
    {
        (b'A'..=b'Z')
            .filter_map(|letter| {
                let drive = format!("{}:\\", letter as char);
                let p = PathBuf::from(&drive);
                if p.is_dir() {
                    let demo_count = count_demo_files(&p);
                    Some(DirEntryLite {
                        name: drive.clone(),
                        path: drive,
                        demo_count,
                    })
                } else {
                    None
                }
            })
            .collect()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let root = PathBuf::from("/");
        let demo_count = count_demo_files(&root);
        vec![DirEntryLite {
            name: "/".to_string(),
            path: "/".to_string(),
            demo_count,
        }]
    }
}

/// Lists the immediate subfolders and `.dem` files of `path`. `path: None`
/// returns the drive roots (Windows) or `/` (elsewhere) as the top of the tree.
/// Reads names and metadata only, never a demo's contents (`read_demo_heads`).
///
/// Runs on a blocking thread: on a cloud drive each subfolder's demo count
/// can be a network round trip, and on the main thread that froze the whole
/// window for ~30 s (#789).
#[tauri::command]
pub async fn browse_directory(path: Option<String>) -> Result<DirListing, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        list_directory(path)
    }))
    .await
}

fn list_directory(path: Option<String>) -> Result<DirListing, String> {
    let Some(path) = path else {
        return Ok(DirListing {
            path: None,
            parent: None,
            subdirs: native_roots(),
            demos: Vec::new(),
            test_demos: 0,
        });
    };

    let dir = PathBuf::from(&path);
    if !dir.is_dir() {
        return Err(crate::messages::not_a_directory(&path));
    }

    let mut subdirs = Vec::new();
    let mut demos = Vec::new();
    let test_filter = TestDemoFilter::saved(&[&dir]);
    let mut test_demos = 0;

    let entries =
        std::fs::read_dir(&dir).map_err(|e| crate::messages::failed_to_read_file(&path, e))?;
    for entry in entries.filter_map(Result::ok) {
        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();

        if entry_path.is_dir() {
            if name.starts_with('.') || name.starts_with('$') {
                continue;
            }
            if test_filter.hides_folder(&entry_path) {
                test_demos += Walker::new().demos(&entry_path).len();
                continue;
            }
            let demo_count = count_demo_files(&entry_path);
            subdirs.push(DirEntryLite {
                name,
                path: entry_path.to_string_lossy().into_owned(),
                demo_count,
            });
        } else if is_dem_file(&entry_path) && test_filter.hides(&entry_path) {
            test_demos += 1;
        } else if is_dem_file(&entry_path) {
            let meta = entry.metadata().ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified_unix_secs = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            // No file is opened here: on a cloud drive that fetched every
            // demo before the folder could show (read_demo_heads does it).
            let demo_type = demo_type_label(name_says_hltv(&name));
            demos.push(DemoFileEntry {
                name,
                path: entry_path.to_string_lossy().into_owned(),
                size_bytes,
                modified_unix_secs,
                map_name: None,
                demo_type,
            });
        }
    }

    subdirs.sort_by_key(|a| a.name.to_lowercase());
    demos.sort_by_key(|a| a.name.to_lowercase());

    // Drive roots (e.g. "C:\") have no useful parent; going "up" from one
    // should return to the drive-list root instead of erroring on `.parent()`.
    let parent = dir.parent().map(|p| p.to_string_lossy().into_owned());

    Ok(DirListing {
        path: Some(path),
        parent,
        subdirs,
        demos,
        test_demos,
    })
}

/// A sensible starting folder for the picker — the user's Documents
/// directory, falling back to their home directory.
#[tauri::command(async)]
pub fn default_browse_dir() -> Option<String> {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .map(|p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo(dir: &Path, name: &str, connect: &[u8]) -> PathBuf {
        let mut bytes = vec![0u8; 4096];
        bytes[..6].copy_from_slice(b"HLDEMO");
        bytes[16..25].copy_from_slice(b"dod_anzio");
        bytes[1000..1000 + connect.len()].copy_from_slice(connect);
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_type_comes_from_the_demo_not_its_name() {
        let dir = std::env::temp_dir().join(format!("dir_browser_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hltv = demo(&dir, "scrim_1790730448.dem", b"Spawn count 19 (HLTV)\n");
        let pov = demo(&dir, "my_hltv_named_pov.dem", b"BUILD 4319 SERVER (0 CRC)");
        assert_eq!(
            demo_map_and_type(&hltv, "scrim_1790730448.dem"),
            ("dod_anzio".to_string(), "HLTV".to_string())
        );
        assert_eq!(demo_map_and_type(&pov, "my_hltv_named_pov.dem").1, "POV");
        // Too short to say: the name decides.
        let short = dir.join("short_hltv.dem");
        std::fs::write(&short, b"HLDEMO").unwrap();
        assert_eq!(demo_map_and_type(&short, "short_hltv.dem").1, "HLTV");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A listing is names only, so a cloud folder shows without fetching
    // every demo; the heads come after.
    #[test]
    fn a_listing_leaves_the_map_to_read_demo_heads() {
        let dir = std::env::temp_dir().join(format!("dir_browser_heads_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hltv = demo(&dir, "scrim_1790730448.dem", b"Spawn count 19 (HLTV)\n");
        let listing = list_directory(Some(dir.to_string_lossy().into_owned())).unwrap();
        assert_eq!(listing.demos.len(), 1);
        assert_eq!(listing.demos[0].map_name, None);
        assert_eq!(listing.demos[0].demo_type, "POV");
        let head = demo_head(hltv.to_string_lossy().into_owned());
        assert_eq!(head.map_name, "dod_anzio");
        assert_eq!(head.demo_type, "HLTV");
        assert_eq!(head.path, listing.demos[0].path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_listing_leaves_test_made_demos_out_and_counts_them() {
        let scratch = crate::test_support::Scratch::new("dir_browser_test_demos");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("dstest/run1")).unwrap();
        for f in [
            "match_split1_anzio.dem",
            "dstest_a.dem",
            "dstest/b.dem",
            "dstest/run1/c.dem",
        ] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let names = |listing: &DirListing| -> Vec<String> {
            listing.demos.iter().map(|d| d.name.clone()).collect()
        };
        let listing = list_directory(Some(dir.to_string_lossy().into_owned())).unwrap();
        assert_eq!(names(&listing), ["match_split1_anzio.dem"]);
        assert_eq!(listing.test_demos, 3);
        assert!(listing.subdirs.is_empty(), "the test folder isn't listed");
        assert_eq!(count_demo_files(dir), 1);
        let hits = demo_folders_under(dir);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].demo_count, 1);
        // Opened itself, the test folder shows what is in it.
        let inside = dir.join("dstest");
        let listing = list_directory(Some(inside.to_string_lossy().into_owned())).unwrap();
        assert_eq!(names(&listing), ["b.dem"]);
        assert_eq!(count_demo_files(&inside), 1);
    }
}

/// Non-recursive `.dem` count for a single folder — used by the Explorer
/// sidebar's Quick Links rows (Pinned/Recent/Local), which don't otherwise
/// need a full directory listing.
///
/// On a blocking thread for the same reason as `browse_directory` (#789).
#[tauri::command]
pub async fn count_demo_files_in_folder(path: String) -> Result<usize, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        count_demo_files(&PathBuf::from(path))
    }))
    .await
}

fn is_drive_root(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let s = path.to_string_lossy();
        s.len() <= 3 && s.ends_with(":\\")
    }
    #[cfg(not(target_os = "windows"))]
    {
        path == Path::new("/")
    }
}

#[derive(Serialize)]
pub struct DemoFolderHit {
    pub path: String,
    pub demo_count: usize,
}

const SCAN_SKIP_DIRS: [&str; 5] = ["target", "node_modules", ".git", "src", "assets"];

/// Bounded background scan for folders containing at least one `.dem` file,
/// rooted at `root` (falling back to the default browse dir). Feeds the
/// Explorer sidebar's "Local" Quick Links tier.
#[tauri::command]
pub async fn scan_demo_folders(root: Option<String>) -> Result<Vec<DemoFolderHit>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let root_dir = root
            .map(PathBuf::from)
            .or_else(dirs::document_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        demo_folders_under(&root_dir)
    }))
    .await
}

/// The folders under `root_dir` with a `.dem` directly in them, sorted by
/// path. Four folder levels down, 2000 folders at most, skipping `.`/`$`
/// folders, build trees and test-made demos (#2135); a drive root is only
/// looked at itself. Junctions
/// and symlinks are never entered (`folder_walk`, #376).
fn demo_folders_under(root_dir: &Path) -> Vec<DemoFolderHit> {
    if !root_dir.is_dir() {
        return Vec::new();
    }
    let max_depth = if is_drive_root(root_dir) { 1 } else { 5 };
    let max_folders_checked = 2000;
    let mut folders_checked = 1;
    let mut counts: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let test_filter = TestDemoFilter::saved(&[root_dir]);
    Walker::new()
        .max_depth(max_depth)
        .skip_system_folders()
        .walk(root_dir, &mut |found| match found.kind {
            Kind::Dir => {
                let name = found.file_name();
                let skip = name.starts_with('.')
                    || name.starts_with('$')
                    || SCAN_SKIP_DIRS.contains(&name.to_lowercase().as_str())
                    || test_filter.hides_folder(&found.path)
                    || folders_checked >= max_folders_checked;
                if !skip {
                    folders_checked += 1;
                }
                (!skip).into()
            }
            Kind::File => {
                if is_dem_file(&found.path)
                    && !test_filter.hides(&found.path)
                    && let Some(dir) = found.path.parent()
                {
                    *counts.entry(dir.to_path_buf()).or_default() += 1;
                }
                Step::Enter
            }
            Kind::Link => Step::Skip,
        });

    counts
        .into_iter()
        .map(|(dir, demo_count)| DemoFolderHit {
            path: dir.to_string_lossy().into_owned(),
            demo_count,
        })
        .collect()
}

#[cfg(all(test, windows))]
mod scan_tests {
    use super::*;

    #[test]
    fn the_folder_scan_counts_each_folder_once_past_a_loop() {
        let root = std::env::temp_dir().join(format!("dir_browser_scan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("lan/day2")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        for f in ["lan/a.dem", "lan/b.dem", "lan/day2/c.dem", ".hidden/d.dem"] {
            std::fs::write(root.join(f), b"").unwrap();
        }
        native::sys::junction::create(&root.join("lan/day2/loop"), &root).unwrap();

        let hits = demo_folders_under(&root);

        let found: Vec<(String, usize)> = hits
            .iter()
            .map(|h| {
                let rel = Path::new(&h.path)
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                (rel, h.demo_count)
            })
            .collect();
        assert_eq!(found, [("lan".to_string(), 2), ("lan/day2".to_string(), 1)]);
        let _ = native::sys::junction::remove(&root.join("lan/day2/loop"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
