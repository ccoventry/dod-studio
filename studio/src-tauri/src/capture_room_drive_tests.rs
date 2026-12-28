use super::*;
use crate::test_support::Scratch;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// #2014: a folder on its own volume is there; the same path read as
/// another volume (another stick on the letter, a mount point that went)
/// is not.
#[test]
fn a_clip_drive_is_there_only_on_the_volume_it_was_given() {
    let dir = Scratch::new("clip_drive_there_volume");
    let folder = dir.join("session").join("b0");
    let volume = volume_of(&folder);
    assert!(clip_drive_there(&folder, &volume, None));
    assert!(!clip_drive_there(
        &folder,
        r"\\?\volume{00000000-0000-0000-0000-000000000000}\",
        None
    ));
}

/// #2014: a clip's link that leads nowhere (its target folder went) is a
/// drive that isn't there; a link never made, or one that still leads to a
/// folder, is.
#[cfg(windows)]
#[test]
fn a_clip_whose_link_leads_nowhere_has_no_drive() {
    let dir = Scratch::new("clip_drive_there_link");
    let target = dir.join("session");
    std::fs::create_dir_all(&target).unwrap();
    let link = dir.join("_take_a_b0");
    native::sys::junction::create(&link, &target).unwrap();
    let folder = target.join("b0");
    let volume = volume_of(&folder);
    assert!(clip_drive_there(&folder, &volume, Some(&link)));
    assert!(clip_drive_there(
        &folder,
        &volume,
        Some(&dir.join("never made"))
    ));
    std::fs::remove_dir_all(&target).unwrap();
    assert!(!clip_drive_there(&folder, &volume, Some(&link)));
    native::sys::junction::remove(&link).unwrap();
}

/// #2014, the owner's step 26: takes kept (no folder link) on a disk
/// mounted in a folder that was unplugged. The folder still names the
/// disk's volume, so only reading it tells the clip's drive is gone. A
/// volume that isn't there stands in for the unplugged disk.
#[cfg(windows)]
#[test]
fn a_clip_on_a_disk_mounted_in_a_folder_that_went_has_no_drive() {
    let dir = Scratch::new("clip_drive_there_mount");
    let mount = dir.join("mnt");
    native::sys::junction::create_volume_mount(
        &mount,
        r"\\?\Volume{00000000-2014-2014-2014-000000000026}\",
    )
    .unwrap();
    let folder = mount.join("cap").join("session").join("b0");
    // The volume the batch read at its start: the disk's own, unchanged.
    let volume = volume_of(&folder);
    assert!(!clip_drive_there(&folder, &volume, None));
    native::sys::junction::remove(&mount).unwrap();
}

/// #2056: a line names the drive by its letter, or the folder a disk is
/// mounted at. (That a folder behind a junction is placed on the drive the
/// junction points at is `disk::landing_mount`'s own test.)
#[test]
fn a_drive_is_named_by_the_mount_its_files_land_on() {
    assert_eq!(mount_name(Path::new(r"H:\")), "H:");
    assert_eq!(mount_name(Path::new(r"D:\Captures\")), r"D:\Captures");
    #[cfg(windows)]
    {
        let dir = Scratch::new("drive_name");
        let mount = native::sys::disk::landing_mount(&dir).unwrap();
        assert_eq!(drive_name(&dir.join("not made yet")), mount_name(&mount));
        let share = Path::new(r"\\server\share\caps");
        assert_eq!(drive_name(share), drive_label(share));
    }
}

/// What the waits below wait on: a flag, as `State::check_wanted` is.
fn flag() -> Arc<(Mutex<bool>, ClipBegan)> {
    Arc::new((Mutex::new(false), ClipBegan::default()))
}

/// #2014: a wake (a clip start, the batch's end) ends the wait at once,
/// not at its next look.
#[test]
fn a_wake_ends_the_wait_at_once() {
    let shared = flag();
    let waker = Arc::clone(&shared);
    let started = Instant::now();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        *waker.0.lock().unwrap() = true;
        waker.1.wake();
    });
    let (lock, began) = &*shared;
    began.wait(lock.lock().unwrap(), |set| *set, Duration::from_secs(30));
    thread.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// #2014: a start noted just before the wait is seen without waiting.
#[test]
fn a_start_before_the_wait_is_seen_without_waiting() {
    let shared = flag();
    *shared.0.lock().unwrap() = true;
    let started = Instant::now();
    let (lock, began) = &*shared;
    began.wait(lock.lock().unwrap(), |set| *set, Duration::from_secs(30));
    assert!(started.elapsed() < Duration::from_secs(10));
}
