//! A batch's links and signal folders beside the game are removed only when
//! they are Studio's own: a real folder of one of their names may be
//! someone's, with takes in it (#2273).

use super::*;
use crate::test_support::Scratch;
use std::path::Path;

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// A signal folder the game made through HLAE holds only its take folders,
/// whatever is in them, and goes.
#[test]
fn a_signal_folder_holding_only_hlae_takes_is_removed() {
    let root = Scratch::new("signal_folder_hlae");
    let trigger = root.join("DOD_STUDIO_EXIT_TRIGGER");
    std::fs::create_dir_all(trigger.join("take0000").join("all")).unwrap();
    std::fs::write(trigger.join("take0000").join("sound.wav"), b"x").unwrap();
    std::fs::create_dir_all(trigger.join("TAKE0001")).unwrap();
    assert!(matches!(remove_signal_folder(&trigger), SignalFolder::Free));
    assert!(!exists(&trigger));
}

/// An empty one, or none at all, leaves the name free.
#[test]
fn an_empty_or_missing_signal_folder_leaves_the_name_free() {
    let root = Scratch::new("signal_folder_empty");
    let done = root.join("DOD_BATCH_DONE");
    std::fs::create_dir(&done).unwrap();
    assert!(matches!(remove_signal_folder(&done), SignalFolder::Free));
    assert!(!exists(&done));
    assert!(matches!(remove_signal_folder(&done), SignalFolder::Free));
}

/// #2273: `remove_dir_all` deleted a real folder of a signal folder's name
/// with everything in it. One that holds anything but HLAE's take folders,
/// or a file of that name, is left as it is.
#[test]
fn a_signal_folder_holding_anything_else_is_left_with_its_contents() {
    let root = Scratch::new("signal_folder_other");
    let with_file = root.join("with_file").join("DOD_STUDIO_EXIT_TRIGGER");
    std::fs::create_dir_all(with_file.join("take0000")).unwrap();
    std::fs::write(with_file.join("notes.txt"), b"mine").unwrap();
    let with_folder = root.join("with_folder").join("DOD_BATCH_DONE");
    std::fs::create_dir_all(with_folder.join("my clips")).unwrap();
    let a_file = root.join("DOD_BATCH_DONE");
    std::fs::write(&a_file, b"mine").unwrap();
    for path in [&with_file, &with_folder, &a_file] {
        assert!(
            matches!(remove_signal_folder(path), SignalFolder::NotStudios),
            "{}",
            path.display()
        );
    }
    assert!(with_file.join("notes.txt").is_file());
    assert!(with_file.join("take0000").is_dir());
    assert!(with_folder.join("my clips").is_dir());
    assert!(a_file.is_file());
}

/// A link of a signal folder's name is not one the game made: it and what
/// it points at stay.
#[cfg(windows)]
#[test]
fn a_link_with_a_signal_folders_name_is_left() {
    let root = Scratch::new("signal_folder_link");
    let target = root.join("elsewhere");
    std::fs::create_dir_all(target.join("take0000")).unwrap();
    let link = root.join("DOD_STUDIO_EXIT_TRIGGER");
    crate::sys::junction::create(&link, &target).unwrap();
    assert!(matches!(
        remove_signal_folder(&link),
        SignalFolder::NotStudios
    ));
    assert!(crate::sys::junction::is_junction(&link));
    assert!(target.join("take0000").is_dir());
    crate::sys::junction::remove(&link).unwrap();
}

/// #2273: a signal folder that couldn't be deleted (a file in it still open)
/// read as someone's folder. It is a failure with its error, and it stays.
#[cfg(windows)]
#[test]
fn a_signal_folder_that_cant_be_deleted_is_a_failure_not_someones() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = Scratch::new("signal_folder_held_open");
    let trigger = root.join("DOD_STUDIO_EXIT_TRIGGER");
    let take = trigger.join("take0000");
    std::fs::create_dir_all(&take).unwrap();
    let held = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .share_mode(0)
        .open(take.join("sound.wav"))
        .unwrap();
    let got = remove_signal_folder(&trigger);
    drop(held);
    assert!(matches!(got, SignalFolder::Failed(_)), "{got:?}");
    assert!(take.join("sound.wav").is_file(), "the folder stays");
}

/// #2424's review: the clean-up logged every failure as "Failed to remove",
/// though a folder it couldn't read fails the same way. It says "clear".
#[cfg(windows)]
#[test]
fn a_signal_folder_that_cant_be_cleared_is_logged_as_not_cleared() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = Scratch::new("signal_folder_clear_logged");
    let trigger = root.join("DOD_STUDIO_EXIT_TRIGGER");
    let take = trigger.join("take0000");
    std::fs::create_dir_all(&take).unwrap();
    let held = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .share_mode(0)
        .open(take.join("sound.wav"))
        .unwrap();
    let log_before = std::fs::read_to_string(crate::activity_log_path())
        .map(|body| body.len())
        .unwrap_or(0);
    clear_signal_folder(&trigger);
    drop(held);
    let body = std::fs::read_to_string(crate::activity_log_path()).unwrap_or_default();
    let logged = body.get(log_before..).unwrap_or(&body);
    let line = crate::messages::cleanup_failed("clear", trigger.display(), "");
    assert!(logged.contains(&line), "{logged}");
    assert!(take.join("sound.wav").is_file(), "the folder stays");
}

/// HLAE numbers its take folders `take0000` on; nothing else counts.
#[test]
fn only_hlae_take_folder_names_count() {
    for name in ["take0000", "Take0001", "take12345"] {
        assert!(is_hlae_take_name(std::ffi::OsStr::new(name)), "{name}");
    }
    for name in [
        "take",
        "take001",
        "takes",
        "take000a",
        "my take0000",
        "mytake0000",
    ] {
        assert!(!is_hlae_take_name(std::ffi::OsStr::new(name)), "{name}");
    }
}

/// #2273: plain `remove_dir` on a link's name also deleted an empty real
/// folder of that name. Only Studio's junction goes; a real folder stays.
#[cfg(windows)]
#[test]
fn a_batch_link_is_unlinked_but_a_real_folder_of_its_name_stays() {
    let root = Scratch::new("unlink_batch_link_real");
    let target = root.join("takes");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("take.avi"), b"x").unwrap();
    let link = root.join("dodstudio_session");
    crate::sys::junction::create(&link, &target).unwrap();
    unlink_batch_link(&link);
    assert!(!exists(&link));
    assert!(target.join("take.avi").is_file());

    let real = root.join("dod_pool_0");
    std::fs::create_dir(&real).unwrap();
    unlink_batch_link(&real);
    assert!(real.is_dir(), "an empty real folder of a link's name stays");
}

/// The workspace's guard leaves a real session folder and a signal folder
/// that isn't the game's, and still unlinks its own links.
#[cfg(windows)]
#[test]
fn the_workspace_guard_leaves_real_folders_of_its_names() {
    let root = Scratch::new("workspace_guard_real");
    let game = root.join("game");
    let target = root.join("takes");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::create_dir_all(&game).unwrap();
    let session = game.join("dodstudio_session");
    std::fs::create_dir(&session).unwrap();
    let trigger = game.join("DOD_STUDIO_EXIT_TRIGGER");
    std::fs::create_dir_all(&trigger).unwrap();
    std::fs::write(trigger.join("notes.txt"), b"mine").unwrap();
    let pool = game.join("dod_pool_0");
    crate::sys::junction::create(&pool, &target).unwrap();
    drop(WorkspaceGuard {
        session_junction: session.clone(),
        exit_trigger: trigger.clone(),
        pool_junctions: vec![pool.clone()],
        route_junctions: Vec::new(),
        scratch: crate::shared::paths::ScratchClear::default(),
    });
    assert!(session.is_dir());
    assert!(trigger.join("notes.txt").is_file());
    assert!(!exists(&pool));
    assert!(target.is_dir());
}
