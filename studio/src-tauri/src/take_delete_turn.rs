// studio/src-tauri/src/take_delete_turn.rs
//
// Two make-room clean-ups at once (a capture's and a render's, #2273) can plan
// the same oldest take. They take turns take by take, so the second finds what
// the first deleted instead of failing on it.

use lock_recover::lock_or_recover;
use native::hlcr::scanner::is_take_folder;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Held by the make-room clean-up that is deleting a take.
pub(crate) static ROOM_DELETES: Mutex<()> = Mutex::new(());

/// Deletes the take at `folder` with `delete` once `turn` is free. One that
/// is no take any more (another clean-up deleted it; its folder can stay
/// behind for its record) and one whose turn came after `cancel` have nothing
/// to delete, or to report as failed. False when `delete` couldn't. The room
/// a take made is counted by both plans, which each job's own space check
/// then sees.
pub(crate) fn delete_in_turn(
    turn: &Mutex<()>,
    folder: &Path,
    cancel: Option<&AtomicBool>,
    delete: impl FnOnce() -> bool,
) -> bool {
    let _one_at_a_time = lock_or_recover(turn);
    let cancelled = cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    cancelled || !is_take_folder(folder) || delete()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A take of one frame.
    fn take_in(dir: &Path) -> std::path::PathBuf {
        let take = dir.join("take0000");
        let stream = take.join("all");
        std::fs::create_dir_all(&stream).unwrap();
        std::fs::write(stream.join("00000.bmp"), b"BM").unwrap();
        assert!(is_take_folder(&take));
        take
    }

    /// #2273: two clean-ups that planned the same take delete it once, and
    /// the second has no failure to report, though the folder is still there.
    #[test]
    fn a_take_two_clean_ups_planned_is_deleted_once() {
        let dir = crate::test_support::Scratch::new("delete_turn_same_take");
        let take = take_in(dir.path());
        let turn = Mutex::new(());
        let deletes = AtomicUsize::new(0);
        let pass = || {
            delete_in_turn(&turn, &take, None, || {
                deletes.fetch_add(1, Ordering::SeqCst);
                std::fs::remove_dir_all(take.join("all")).is_ok()
            })
        };
        std::thread::scope(|scope| {
            let passes = [scope.spawn(pass), scope.spawn(pass)];
            assert!(passes.into_iter().all(|p| p.join().unwrap()));
        });
        assert_eq!(deletes.load(Ordering::SeqCst), 1);
        assert!(take.is_dir());
    }

    #[test]
    fn a_failed_delete_is_said_and_a_cancelled_one_is_not_made() {
        let dir = crate::test_support::Scratch::new("delete_turn_cancel");
        let take = take_in(dir.path());
        let turn = Mutex::new(());
        assert!(!delete_in_turn(&turn, &take, None, || false));
        let cancel = AtomicBool::new(true);
        let unwanted = || panic!("deleted after the cancel");
        assert!(delete_in_turn(&turn, &take, Some(&cancel), unwanted));
    }
}
