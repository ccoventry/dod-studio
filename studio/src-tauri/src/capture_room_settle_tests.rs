use super::*;
use crate::test_support::{Scratch, TakeSound, hlae_take};
use native::hlcr::take_length::PartialCause;
use std::cell::Cell;
use std::sync::atomic::Ordering;

/// Runs [`settle_with`] over scripted looks (`None`: the drive isn't there),
/// every take renderable, until the looks run out. How many looks it took.
fn settle_over(looks: &[Option<u64>]) -> (Option<u64>, usize) {
    let at = Cell::new(0);
    let settled = settle_with(
        || {
            let look = looks[at.get()];
            at.set(at.get() + 1);
            look
        },
        || true,
        || at.get() < looks.len(),
        || {},
    );
    (settled, at.get())
}

/// Three looks with the same size settle a take.
#[test]
fn a_take_that_stops_changing_settles() {
    assert_eq!(
        settle_over(&[Some(5), Some(9), Some(9), Some(9)]),
        (Some(9), 4)
    );
    assert_eq!(settle_over(&[Some(9), Some(9), Some(12)]), (None, 3));
}

/// #2014: a drive gone for a moment after the clip stopped holds the take
/// up, not loses it: once it is back and the take stops changing, it
/// settles.
#[test]
fn a_take_whose_drive_comes_back_still_settles() {
    assert_eq!(
        settle_over(&[Some(9), None, None, Some(9), Some(9), Some(9)]),
        (Some(9), 6)
    );
}

/// #2014: a drive gone between two equal looks starts the count over: what
/// it held before says nothing once it is back.
#[test]
fn a_gone_look_starts_the_count_over() {
    assert_eq!(
        settle_over(&[Some(9), Some(9), None, Some(9), Some(9)]),
        (None, 5)
    );
}

/// A drive that never comes back settles nothing; the limit or the cancel
/// ends the wait.
#[test]
fn a_take_on_a_drive_that_stays_gone_never_settles() {
    assert_eq!(settle_over(&[None, None, None]), (None, 3));
}

/// #2014: each look that finds the drive gone is said (`on_gone`), so the
/// take that settles once it is back is judged as one written while it went.
#[test]
fn a_look_at_a_gone_drive_is_said() {
    let dir = Scratch::new("settle_on_gone");
    let cancel = AtomicBool::new(false);
    let gone = Cell::new(0);
    let settled = settle(
        &dir.join("b0"),
        || {
            // One look, then the batch ends.
            cancel.store(true, Ordering::Relaxed);
            false
        },
        || gone.set(gone.get() + 1),
        &cancel,
    );
    assert_eq!((settled, gone.get()), (None, 1));
}

/// The cause `judge` gives the take at `folder` (`None`: whole, or started
/// late), at 10 fps.
fn cause(folder: &Path, drive_went: bool) -> Option<PartialCause> {
    match judge(folder, 10, false, drive_went) {
        Verdict::Partial(p) => Some(p.cause),
        Verdict::Whole | Verdict::StartedLate => None,
    }
}

/// #2014, the owner's step 20b: the drive pulled a second into clip 1 left
/// a take that settled once the drive was back, with an AVI never
/// finalised (0 frames) and no sound in its wav yet. It was rendered (one
/// frame) and deleted as whole; it holds no frames, whether or not its drive
/// was seen gone.
#[test]
fn a_take_with_no_frames_is_never_whole() {
    let dir = Scratch::new("settle_judge_no_frames_2014");
    let empty = dir.join("b0");
    let stream = empty.join("take0000").join("all");
    std::fs::create_dir_all(&stream).unwrap();
    let mut avi = b"RIFF\0\0\0\0AVI ".to_vec();
    avi.extend_from_slice(&[0u8; 64]);
    std::fs::write(stream.join("video.avi"), avi).unwrap();
    std::fs::write(
        empty.join("take0000").join("sound.wav"),
        crate::test_support::wav_bytes(0, 0),
    )
    .unwrap();
    assert_eq!(cause(&empty, true), Some(PartialCause::NoFrames));
    assert_eq!(cause(&empty, false), Some(PartialCause::NoFrames));
}

/// #2014, the owner's step 47 on #2020: the same unfinished AVI beside a
/// wav with sound whose size HLAE never filled in is cut off, not "no
/// frames": the unfinished sound file is why.
#[test]
fn a_take_with_no_frames_and_unfinished_sound_is_cut_off() {
    let dir = Scratch::new("settle_judge_no_frames_cut_off_2014");
    let cut = dir.join("b1");
    crate::test_support::unfinished_avi_take(&cut, crate::test_support::wav_bytes(0, 1530));
    assert_eq!(cause(&cut, false), Some(PartialCause::CutOff));
    assert_eq!(cause(&cut, true), Some(PartialCause::CutOff));
}

/// #2014: frames and sound that agree, the wav never
/// finished: cut off by its files alone, with no look having seen its drive
/// go (the last clip, a hold, a gap between looks).
#[test]
fn a_take_whose_wav_was_never_finished_is_never_whole() {
    let dir = Scratch::new("settle_judge_cut_off_2014");
    let cut = dir.join("b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    assert_eq!(cause(&cut, false), Some(PartialCause::CutOff));
    assert_eq!(cause(&cut, true), Some(PartialCause::CutOff));
}

/// A whole take passes whether or not its drive was seen gone (gone after
/// it was written, or another clip's link re-pointed).
#[test]
fn a_whole_take_is_whole_even_after_its_drive_went() {
    let dir = Scratch::new("settle_judge_whole_2014");
    let whole = dir.join("b0");
    hlae_take(&whole, 30, 3, TakeSound::Finished);
    assert_eq!(judge(&whole, 10, false, false), Verdict::Whole);
    assert_eq!(judge(&whole, 10, false, true), Verdict::Whole);
}

/// An OBS take's files prove nothing: whole unless its drive was seen gone,
/// partial when it was.
#[test]
fn an_obs_take_is_partial_only_when_its_drive_was_seen_gone() {
    let dir = Scratch::new("settle_judge_obs_2014");
    let obs = dir.join("b0");
    let stream = obs.join("take0000").join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"mp4").unwrap();
    assert_eq!(cause(&obs, false), None);
    assert_eq!(cause(&obs, true), Some(PartialCause::DriveWent));
}

/// OBS's late start is said first, before anything its files show.
#[test]
fn a_late_obs_start_is_said_before_what_the_files_show() {
    let dir = Scratch::new("settle_judge_late_2014");
    let cut = dir.join("b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    assert_eq!(judge(&cut, 10, true, true), Verdict::StartedLate);
}
