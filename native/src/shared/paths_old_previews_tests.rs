//! `remove_old_previews`: the `_preview.dem` copies an older Studio patched
//! for Launch Preview are cleared, and only those (#2269).

use super::*;
use crate::test_support::Scratch;

fn make_preview(dir: &Path, stem: &str) -> (PathBuf, PathBuf) {
    let demo = dir.join(format!("{stem}_preview.dem"));
    let sidecar = demo.with_extension(PREVIEW_SIDECAR_EXT);
    std::fs::write(&demo, b"demo").unwrap();
    std::fs::write(&sidecar, b"").unwrap();
    (demo, sidecar)
}

fn scratch(name: &str) -> Scratch {
    let root = Scratch::new(format_args!("oldprev_{name}"));
    std::fs::create_dir_all(root.join("dod")).unwrap();
    root
}

#[test]
fn a_preview_with_its_sidecar_is_removed() {
    let root = scratch("pair");
    let (demo, sidecar) = make_preview(&root.join("dod"), "match1");

    // With every Auto-clear setting off: old previews go regardless (#2269).
    clear_capture_scratch(&root, ScratchClear::default());

    assert!(!demo.exists(), "the preview demo should be gone");
    assert!(!sidecar.exists(), "its sidecar should be gone with it");
}

#[test]
fn a_user_named_preview_without_a_sidecar_is_left_alone() {
    let root = scratch("nosidecar");
    let demo = root.join("dod").join("my_own_preview.dem");
    std::fs::write(&demo, b"demo").unwrap();

    assert_eq!(remove_old_previews(&root, &[]), 0);

    assert!(
        demo.exists(),
        "a demo the user named this way is not ours to delete"
    );
}

/// The sidecar is the only thing marking a `_preview.dem` as ours. If it is
/// removed while the demo itself could not be, the demo stops being
/// recognisable and sits in the game folder permanently -- cleanup can
/// never pick it up again on any later batch. So a failed demo removal must
/// leave the sidecar in place.
///
/// Windows only, for the same reason `remove_file_retrying`'s own
/// lock test is: `File::open`'s default share mode includes
/// FILE_SHARE_DELETE, so a plain open would not block the delete and this
/// would pass without testing anything.
#[cfg(target_os = "windows")]
#[test]
fn a_sidecar_outlives_a_demo_that_could_not_be_removed() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = scratch("orphan");
    let (demo, sidecar) = make_preview(&root.join("dod"), "locked");

    let handle = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&demo)
        .unwrap();
    assert!(
        std::fs::remove_file(&demo).is_err(),
        "the fixture itself is wrong if a plain remove_file succeeds here"
    );

    assert_eq!(remove_old_previews(&root, &[]), 0);

    assert!(demo.exists(), "the locked demo could not have been removed");
    assert!(
        sidecar.exists(),
        "the sidecar must survive, or this demo can never be cleaned up again"
    );

    drop(handle);
}

/// A preview the old Launch Preview left in the folder above the game folder
/// goes too, and the count says how many went.
#[test]
fn old_previews_in_both_folders_are_counted() {
    let root = scratch("both");
    let (in_dod, _) = make_preview(&root.join("dod"), "a");
    let (in_root, _) = make_preview(&root, "b");

    assert_eq!(remove_old_previews(&root, &[]), 2);
    assert!(!in_dod.exists());
    assert!(!in_root.exists());
}

/// The demo a preview is about to play stays, even when it is one of these
/// copies; the others go.
#[test]
fn an_old_preview_being_previewed_is_kept() {
    let root = scratch("keep");
    let (kept, kept_sidecar) = make_preview(&root.join("dod"), "playing");
    let (other, _) = make_preview(&root.join("dod"), "other");

    assert_eq!(remove_old_previews(&root, &[kept.as_path()]), 1);
    assert!(kept.exists() && kept_sidecar.exists());
    assert!(!other.exists());
}

/// A copy marked with the pre-#257 spelling goes too.
#[test]
fn an_old_preview_with_the_legacy_sidecar_is_removed() {
    let root = scratch("legacy");
    let demo = root.join("dod").join("old_preview.dem");
    let sidecar = demo.with_extension(LEGACY_PREVIEW_SIDECAR_EXT);
    std::fs::write(&demo, b"demo").unwrap();
    std::fs::write(&sidecar, b"").unwrap();

    assert_eq!(remove_old_previews(&root, &[]), 1);
    assert!(!demo.exists());
    assert!(!sidecar.exists());
}
