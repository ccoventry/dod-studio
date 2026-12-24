//! The game launches from a copy of the hook DLL (#1146), so neither the file
//! Studio ships nor a `local\test-*` build is ever locked by an open game:
//! a test DLL can be rebuilt in place, and Studio updated or uninstalled,
//! with DoD running.
//!
//! Windows refuses to overwrite or delete a DLL a process has loaded (#1143),
//! so each build gets its own folder under `%LOCALAPPDATA%\dod-studio\hooks`,
//! named for its build id and a hash of its bytes: a rebuild makes a new
//! folder rather than writing over a copy a game still runs. Beside each
//! copy, [`SOURCE_FILE`] names the file it was copied from, so the running-
//! game check can still name the folder the user picked.
//!
//! The hook resolves nothing relative to its own path (its data comes from
//! the folder Studio passes at launch, `HOOK_DATA_DIR_ENV`, else
//! `%APPDATA%\dod-studio`; game files from `hl.exe`'s folder), so the DLL is
//! the only file a copy needs.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The folder under Studio's local app-data folder that holds the copies.
pub const COPIES_DIR: &str = "hooks";

/// Beside each copy: the path of the file it was copied from. Rewritten on
/// every launch from that copy, so its time says when the copy was last used.
pub const SOURCE_FILE: &str = "dodstudio_hook_source.txt";

/// How long a copy is kept after its last launch even when no game has it
/// loaded: covers a game another launch is still starting, which has not
/// loaded its DLL yet.
const KEEP_AFTER_LAST_USE: Duration = Duration::from_secs(10 * 60);

/// The longest build id kept in a folder name; ids are far shorter.
const MAX_ID_IN_NAME: usize = 64;

/// The DLL a launch injects for `source`: a copy of it, or `source` itself
/// when no copy could be made, so a launch never fails over the copy. Says
/// which in the activity log, and removes copies no game uses any more.
pub fn for_launch(source: &Path) -> PathBuf {
    let root = crate::shared::paths::get_local_appdata_dir().join(COPIES_DIR);
    match launch_copy_in(&root, source) {
        Ok(copy) => {
            // The source too, should the Hooks DLL setting point into one of
            // the copies' folders.
            let own = copy
                .parent()
                .into_iter()
                .chain(source.parent())
                .map(Path::to_path_buf)
                .collect();
            remove_idle_copies(&root, own);
            crate::log_markdown(&crate::messages::hooks_launching_from_copy(
                copy.display(),
                source.display(),
            ));
            copy
        }
        Err(e) => {
            crate::log_markdown(&crate::messages::hooks_copy_failed(e, source.display()));
            source.to_path_buf()
        }
    }
}

/// Removes the copies left by earlier launches (and by an uninstalled or
/// replaced Studio's last run) at start-up, so they do not wait for the next
/// launch to go. The same rules as a launch's clean-up: nothing a game has
/// loaded and nothing launched from in the last [`KEEP_AFTER_LAST_USE`].
///
/// `configured` is the Hooks DLL setting: its folder is kept, as a launch
/// keeps its source's, since the setting may point into a copy's folder.
pub fn clean_at_start(configured: Option<&Path>) {
    let root = crate::shared::paths::get_local_appdata_dir().join(COPIES_DIR);
    remove_idle_copies(&root, folder_of(configured));
}

/// The folder of the DLL at `dll`, as a keep-list.
fn folder_of(dll: Option<&Path>) -> Vec<PathBuf> {
    dll.and_then(Path::parent)
        .map(Path::to_path_buf)
        .into_iter()
        .collect()
}

/// Removes the copies under `root` no game uses, but those in `keep`, and
/// says so in the activity log. Does nothing when a game's modules could not
/// be read, as no copy is then known to be free.
fn remove_idle_copies(root: &Path, mut keep: Vec<PathBuf>) {
    let Some(running) = folders_games_run() else {
        return;
    };
    keep.extend(running);
    let removed = remove_unused(root, &keep, SystemTime::now());
    if removed > 0 {
        crate::log_markdown(&crate::messages::hook_copies_removed(
            removed,
            root.display(),
        ));
    }
}

/// Copies `source` into its own folder under `root` (or finds the copy an
/// earlier launch made) and returns the copy's path.
pub fn launch_copy_in(root: &Path, source: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(source)
        .map_err(|e| crate::messages::could_not_read_hook_dll(source.display(), e))?;
    let name = source
        .file_name()
        .ok_or_else(|| crate::messages::hook_dll_names_no_file(source.display()))?;
    let dir = root.join(folder_name(&bytes));
    let copy = dir.join(name);
    std::fs::create_dir_all(&dir)
        .map_err(|e| crate::messages::could_not_make_hook_folder(dir.display(), e))?;
    let up_to_date = std::fs::read(&copy).is_ok_and(|existing| existing == bytes);
    if !up_to_date {
        // Written beside it and renamed into place, so a copy cut short by a
        // full disk or a crash is never launched.
        let partial = dir.join(format!("{}.partial", name.to_string_lossy()));
        std::fs::write(&partial, &bytes)
            .and_then(|()| std::fs::rename(&partial, &copy))
            .map_err(|e| crate::messages::could_not_copy_hook_dll(copy.display(), e))?;
    }
    std::fs::write(dir.join(SOURCE_FILE), source.to_string_lossy().as_bytes())
        .map_err(|e| crate::messages::could_not_write_hook_source(SOURCE_FILE, dir.display(), e))?;
    Ok(copy)
}

/// A build's folder: its id (`sys::hook_build`) and the start of a SHA-256
/// of its bytes. The id makes the folder readable; the hash keeps two
/// different files apart when the id doesn't (a build from before ids, or one
/// commit built with other settings).
fn folder_name(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(bytes);
    let hash: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
    let id = crate::sys::hook_build::build_id_in(bytes).unwrap_or_else(|| "no-id".into());
    let id: String = id
        .chars()
        .take(MAX_ID_IN_NAME)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{id}_{hash}")
}

/// The file the copy at `dll` was made from, read from [`SOURCE_FILE`]
/// beside it, or `None` when `dll` is not a launch copy.
pub fn source_of(dll: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dll.parent()?.join(SOURCE_FILE)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// The folders of the hook DLLs every running game has loaded, or `None`
/// when a game's modules could not be read: then no copy is known to be
/// free, and none is removed.
fn folders_games_run() -> Option<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for pid in crate::sys::process::game_pids() {
        let modules = crate::sys::modules::loaded_modules(pid)?;
        folders.extend(
            modules
                .iter()
                .filter(|m| {
                    m.file_name()
                        .is_some_and(|n| is_hook_dll_name(&n.to_string_lossy()))
                })
                .filter_map(|m| m.parent().map(Path::to_path_buf)),
        );
    }
    Some(folders)
}

/// Whether `name` is a hook DLL's file name: the plain one, or a labelled
/// test build (`dodstudio_goldsrc_hooks_910.dll`, `hook_dll_list.rs`), which
/// keeps its name in its copy.
fn is_hook_dll_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let plain = crate::patch::batch_reuse::HOOK_DLL_NAME;
    let stem = plain.trim_end_matches(".dll");
    name == plain || (name.starts_with(&format!("{stem}_")) && name.ends_with(".dll"))
}

/// Removes every copy under `root` but those in `keep` (the one being
/// launched, the ones running games have loaded) that was not launched from
/// in the last [`KEEP_AFTER_LAST_USE`]; returns how many went. Windows also
/// refuses to delete a loaded DLL, so a copy whose DLL won't delete stays
/// for a later launch to remove.
pub fn remove_unused(root: &Path, keep: &[PathBuf], now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let same = |a: &Path, b: &Path| {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let dir = entry.path();
        // `file_type` does not follow links: a junction or symlink in here
        // is not a copy, and following it would delete DLLs outside `root`.
        let real_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if !real_dir || keep.iter().any(|k| same(k, &dir)) {
            continue;
        }
        let last_use = std::fs::metadata(dir.join(SOURCE_FILE))
            .or_else(|_| std::fs::metadata(&dir))
            .and_then(|m| m.modified());
        let recent =
            last_use.is_ok_and(|t| now.duration_since(t).unwrap_or_default() < KEEP_AFTER_LAST_USE);
        if recent || !dlls_deleted(&dir) {
            continue;
        }
        if std::fs::remove_dir_all(&dir).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Deletes the DLLs in `dir`, and says whether none is left: `false` when one
/// could not be deleted because a game has it loaded.
fn dlls_deleted(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().all(|e| {
        let path = e.path();
        let is_dll = path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("dll"));
        !is_dll || std::fs::remove_file(&path).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DLL_NAME: &str = "dodstudio_goldsrc_hooks.dll";

    /// A fresh folder for one test, with a source DLL in a `build` folder:
    /// the folder's guard (hold it, it removes the folder, #1595), the
    /// copies' root and the source DLL.
    fn setup(test: &str, dll: &[u8]) -> (crate::test_support::Scratch, PathBuf, PathBuf) {
        let base = crate::test_support::Scratch::new(format_args!("hook_copy_{test}"));
        let build = base.join("build");
        std::fs::create_dir_all(&build).unwrap();
        let source = build.join(DLL_NAME);
        std::fs::write(&source, dll).unwrap();
        let root = base.join("copies");
        (base, root, source)
    }

    fn copies(root: &Path) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
            .map(|e| e.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        dirs.sort();
        dirs
    }

    #[test]
    fn a_launch_copy_has_the_source_s_bytes_name_and_path() {
        let (_dir, root, source) = setup("copy", b"MZ DSHOOKBUILD:0.10.0+abc123\0 code");
        let copy = launch_copy_in(&root, &source).unwrap();
        assert_eq!(copy.file_name().unwrap(), DLL_NAME);
        assert_eq!(
            std::fs::read(&copy).unwrap(),
            std::fs::read(&source).unwrap()
        );
        assert_eq!(source_of(&copy), Some(source.clone()));
        let folder = copy
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy();
        assert!(folder.starts_with("0.10.0+abc123_"), "{folder}");
        // The same file again: the same copy, nothing new made.
        assert_eq!(launch_copy_in(&root, &source).unwrap(), copy);
        assert_eq!(copies(&root).len(), 1);
    }

    /// The point of #1146: the source can be rebuilt while a game holds the
    /// copy, and the new build gets its own copy rather than overwriting it.
    #[cfg(windows)]
    #[test]
    fn a_rebuild_while_a_game_holds_the_copy_gets_a_new_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_dir, root, source) = setup("rebuild", b"MZ DSHOOKBUILD:0.10.0+aaa\0 one");
        let first = launch_copy_in(&root, &source).unwrap();
        // Open without delete or write sharing, as a loaded DLL is held.
        const FILE_SHARE_READ: u32 = 1;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&first)
            .unwrap();
        std::fs::write(&source, b"MZ DSHOOKBUILD:0.10.0+bbb\0 two").unwrap();
        let second = launch_copy_in(&root, &source).unwrap();
        assert_ne!(first, second);
        assert_eq!(
            std::fs::read(&second).unwrap(),
            b"MZ DSHOOKBUILD:0.10.0+bbb\0 two"
        );
        // Long after both launches, only the held copy survives a clean-up.
        let later = SystemTime::now() + KEEP_AFTER_LAST_USE * 2;
        assert_eq!(remove_unused(&root, &[], later), 1);
        assert_eq!(copies(&root), vec![first.parent().unwrap().to_path_buf()]);
        drop(held);
        assert_eq!(remove_unused(&root, &[], later), 1);
        assert!(copies(&root).is_empty());
    }

    #[test]
    fn two_files_with_one_id_or_none_get_their_own_copies() {
        let (_dir, root, source) = setup("same_id", b"MZ DSHOOKBUILD:0.10.0+aaa\0 one");
        let a = launch_copy_in(&root, &source).unwrap();
        std::fs::write(&source, b"MZ DSHOOKBUILD:0.10.0+aaa\0 two").unwrap();
        let b = launch_copy_in(&root, &source).unwrap();
        assert_ne!(a, b);
        std::fs::write(&source, b"MZ an old build").unwrap();
        let c = launch_copy_in(&root, &source).unwrap();
        let folder = c.parent().unwrap().file_name().unwrap().to_string_lossy();
        assert!(folder.starts_with("no-id_"), "{folder}");
    }

    #[test]
    fn the_copy_being_launched_and_recent_ones_are_kept() {
        let (_dir, root, source) = setup("keep", b"MZ DSHOOKBUILD:0.10.0+aaa\0 one");
        let a = launch_copy_in(&root, &source).unwrap();
        std::fs::write(&source, b"MZ DSHOOKBUILD:0.10.0+bbb\0 two").unwrap();
        let b = launch_copy_in(&root, &source).unwrap();
        let keep = vec![b.parent().unwrap().to_path_buf()];
        // Just launched: both kept.
        assert_eq!(remove_unused(&root, &keep, SystemTime::now()), 0);
        assert_eq!(copies(&root).len(), 2);
        // Later: the one being launched is kept, the other goes.
        let later = SystemTime::now() + KEEP_AFTER_LAST_USE * 2;
        assert_eq!(remove_unused(&root, &keep, later), 1);
        assert_eq!(copies(&root), vec![b.parent().unwrap().to_path_buf()]);
        assert!(!a.exists());
    }

    /// A junction in the copies' folder is never followed: the DLL it
    /// points at, here the source itself, stays.
    #[cfg(windows)]
    #[test]
    fn a_junction_among_the_copies_is_left_alone() {
        let (_dir, root, source) = setup("junction", b"MZ DSHOOKBUILD:0.10.0+aaa\0 one");
        std::fs::create_dir_all(&root).unwrap();
        let link = root.join("link");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&link)
            .arg(source.parent().unwrap())
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let later = SystemTime::now() + KEEP_AFTER_LAST_USE * 2;
        assert_eq!(remove_unused(&root, &[], later), 0);
        assert!(source.exists());
        // Removed by hand: remove_dir_all on the junction drops only the link.
        std::fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn odd_characters_in_an_id_do_not_reach_the_folder_name() {
        let name = folder_name(b"DSHOOKBUILD:1.0+a/b:c\0");
        assert!(name.starts_with("1.0+a_b_c_"), "{name}");
        assert_eq!(name.len(), "1.0+a_b_c_".len() + 16);
    }

    #[test]
    fn a_dll_that_is_not_a_copy_has_no_source() {
        let (_dir, _, source) = setup("not_a_copy", b"MZ");
        assert_eq!(source_of(&source), None);
    }

    #[test]
    fn an_idle_copy_the_setting_points_at_survives_the_start_up_clean_up() {
        let (_dir, root, source) = setup("configured", b"MZ DSHOOKBUILD:0.10.0+aaa\0 one");
        let copy = launch_copy_in(&root, &source).unwrap();
        let later = SystemTime::now() + KEEP_AFTER_LAST_USE * 2;
        assert_eq!(remove_unused(&root, &folder_of(Some(&copy)), later), 0);
        assert_eq!(copies(&root).len(), 1);
        // With no setting pointing there, the idle copy goes.
        assert_eq!(remove_unused(&root, &folder_of(None), later), 1);
    }

    #[test]
    fn a_labelled_hook_dll_counts_as_a_hook_dll() {
        for name in [
            "dodstudio_goldsrc_hooks.dll",
            "dodstudio_goldsrc_hooks_910.dll",
            "DODSTUDIO_GOLDSRC_HOOKS_test-910b.DLL",
        ] {
            assert!(is_hook_dll_name(name), "{name}");
        }
        for name in [
            "dodstudio_goldsrc_hooks.dll.old",
            "dodstudio_goldsrc_hooks_910.txt",
            "dodstudio_goldsrc_hooks910.dll",
            "AfxHookGoldSrc.dll",
        ] {
            assert!(!is_hook_dll_name(name), "{name}");
        }
    }

    #[test]
    fn a_labelled_copy_is_made_under_its_own_name_and_removed_when_idle() {
        let (_dir, root, source) = setup("labelled", b"MZ DSHOOKBUILD:0.10.0+aaa\0 one");
        let labelled = source.with_file_name("dodstudio_goldsrc_hooks_910.dll");
        std::fs::rename(&source, &labelled).unwrap();
        let copy = launch_copy_in(&root, &labelled).unwrap();
        assert_eq!(copy.file_name().unwrap(), "dodstudio_goldsrc_hooks_910.dll");
        let later = SystemTime::now() + KEEP_AFTER_LAST_USE * 2;
        assert_eq!(remove_unused(&root, &[], later), 1);
        assert!(copies(&root).is_empty());
    }

    #[test]
    fn a_missing_source_is_an_error_naming_it() {
        let (_dir, root, source) = setup("missing", b"MZ");
        let missing = source.with_file_name("gone.dll");
        let err = launch_copy_in(&root, &missing).unwrap_err();
        assert!(err.contains("gone.dll"), "{err}");
    }
}
