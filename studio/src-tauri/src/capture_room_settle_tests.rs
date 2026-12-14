use super::*;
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
    let dir = crate::test_support::Scratch::new("settle_on_gone");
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

/// A PCM wav of `secs` at 1 kHz, 8-bit mono; `filled`: its `data` size is
/// written, as HLAE does at the clip's stop.
fn wav(secs: u32, filled: bool) -> Vec<u8> {
    let data = secs * 1000;
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    for field in [16u32, 1 | (1 << 16), 1000, 1000, 1 | (8 << 16)] {
        wav.extend_from_slice(&field.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(if filled { data } else { 0 }).to_le_bytes());
    wav.resize(wav.len() + data as usize, 0);
    wav
}

/// A take as HLAE writes a frame sequence, under `block`: `frames` BMPs and
/// `wav` beside them.
fn take(block: &Path, frames: usize, wav: &[u8]) {
    let take = block.join("take0000");
    let stream = take.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    for i in 0..frames {
        std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
    }
    std::fs::write(take.join("sound.wav"), wav).unwrap();
}

/// #2014, the owner's step 20b: the drive pulled a second into clip 1 left
/// a take that settled once the drive was back, with no frames and no sound
/// in it yet. It was rendered (one frame) and deleted as whole.
#[test]
fn a_take_cut_as_its_drive_went_is_never_whole() {
    let dir = crate::test_support::Scratch::new("settle_judge_2014");
    // An AVI never finalised (0 frames) and a wav with nothing after its
    // header: short by itself.
    let empty = dir.join("b0");
    let stream = empty.join("take0000").join("all");
    std::fs::create_dir_all(&stream).unwrap();
    let mut avi = b"RIFF\0\0\0\0AVI ".to_vec();
    avi.extend_from_slice(&[0u8; 64]);
    std::fs::write(stream.join("video.avi"), avi).unwrap();
    std::fs::write(empty.join("take0000").join("sound.wav"), wav(0, false)).unwrap();
    assert!(matches!(
        judge(&empty, 10, false, true),
        Verdict::StoppedEarly(s) if s.video_secs == 0.0 && s.audio_secs == 0.0
    ));
    assert!(matches!(
        judge(&empty, 10, false, false),
        Verdict::StoppedEarly(_)
    ));

    // Frames and sound that agree, the wav never finished: whole by its
    // lengths, not once its drive went.
    let cut = dir.join("b1");
    take(&cut, 30, &wav(3, false));
    assert_eq!(judge(&cut, 10, false, false), Verdict::Whole);
    assert!(matches!(
        judge(&cut, 10, false, true),
        Verdict::DriveWent(_)
    ));

    // A whole take passes even after its drive went (gone after it was
    // written, or another clip's link re-pointed).
    let whole = dir.join("b2");
    take(&whole, 30, &wav(3, true));
    assert_eq!(judge(&whole, 10, false, true), Verdict::Whole);
    // OBS's late start is said first.
    assert_eq!(judge(&whole, 10, true, true), Verdict::StartedLate);
}
