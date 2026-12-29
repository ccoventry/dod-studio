//! Tests of running segments at once (#1512) with a stand-in for FFmpeg:
//! each "segment" is a short sleep that ends as the test says, so CI covers
//! the start order, the stops and the give-back without FFmpeg.

use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use super::*;
use crate::hlcr::config::RenderConfig;
use crate::hlcr::renderer::segment_runners::SegmentRunners;
use crate::hlcr::renderer::thread_share::LiveThreadShare;
use crate::hlcr::scanner::{ClipData, ClipType};

fn job_with(runners: &SegmentRunners) -> RenderJob {
    let (tx, _rx) = mpsc::channel();
    let config = RenderConfig {
        segment_runners: runners.clone(),
        ..RenderConfig::default()
    };
    let clip = ClipData {
        clip_name: None,
        take_folder: "D:/takes/s/take0000".to_string(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: "t".to_string(),
        frame_count: 100,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: None,
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
        finished_picture: false,
    };
    RenderJob::new(
        "7".to_string(),
        clip,
        config,
        tx,
        Arc::new(AtomicBool::new(false)),
    )
}

fn segments(count: usize) -> Vec<Segment> {
    (0..count)
        .map(|index| Segment {
            index,
            start_frame: index * 10,
            frames: 10,
        })
        .collect()
}

/// What the stand-in saw: segments running now and at most, and each
/// segment's starts in order.
#[derive(Default)]
struct Seen {
    now: AtomicUsize,
    most: AtomicUsize,
    starts: Mutex<Vec<usize>>,
    /// How many ran, itself included, as each started.
    running_at_start: Mutex<Vec<usize>>,
}

impl Seen {
    fn started(&self, index: usize) {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        self.starts.lock().unwrap().push(index);
        self.running_at_start.lock().unwrap().push(now);
    }

    fn ended(&self) {
        self.now.fetch_sub(1, Ordering::SeqCst);
    }

    fn starts(&self) -> Vec<usize> {
        self.starts.lock().unwrap().clone()
    }
}

/// How the stand-in ends a segment.
#[derive(Clone, Copy)]
enum Ends {
    /// Finished after this many ms.
    Next(u64),
    /// Failed after this many ms.
    Fails(u64),
    /// Short after this many ms.
    Short(u64),
    /// Runs until its stop flag is set (then Cancelled), else finishes after
    /// this many ms.
    UntilStopped(u64),
}

async fn stand_in(seen: Arc<Seen>, index: usize, ends: Ends, stop: Arc<AtomicBool>) -> Step {
    seen.started(index);
    let (ms, step) = match ends {
        Ends::Next(ms) | Ends::UntilStopped(ms) => (ms, Step::Next),
        Ends::Fails(ms) => (ms, Step::Ended(RunEnd::Failed("boom".to_string()))),
        Ends::Short(ms) => (ms, Step::Short(3)),
    };
    let began = std::time::Instant::now();
    let step = loop {
        if stop.load(Ordering::Relaxed) {
            break Step::Ended(RunEnd::Cancelled);
        }
        if began.elapsed() >= Duration::from_millis(ms) {
            break step;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    seen.ended();
    step
}

/// Runs `count` segments with `granted` runners, each ending as `ends`
/// says for its index and start (0 for its first start). `during` runs on
/// the scheduler's handle once the first segment has started.
async fn run_with(
    count: usize,
    granted: usize,
    ends: impl Fn(usize, usize) -> Ends,
    during: impl FnOnce(&SegmentRunners, &RenderJob) + Send,
) -> (Ran, SegmentBoard, Arc<Seen>) {
    let scheduler = SegmentRunners::linked();
    scheduler.grant(granted);
    let job = job_with(&scheduler);
    let segs = segments(count);
    let progress = CombinedProgress::new(count * 10, &segs, &[]);
    let mut board = SegmentBoard::new(count, &[]);
    let mut threads = SegmentThreads::new(Some(16), 1, LiveThreadShare::default(), count);
    let seen = Arc::new(Seen::default());
    let run = SegmentRun {
        job: &job,
        segments: &segs,
        progress: &progress,
    };
    let during = Mutex::new(Some(during));
    let ran = run_segments(&run, &mut board, &mut threads, |segment, _threads, stop| {
        let starts = seen
            .starts()
            .iter()
            .filter(|i| **i == segment.index)
            .count();
        if let Some(during) = during.lock().unwrap().take() {
            during(&scheduler, &job);
        }
        stand_in(
            seen.clone(),
            segment.index,
            ends(segment.index, starts),
            stop,
        )
    })
    .await;
    (ran, board, seen)
}

#[tokio::test]
async fn three_runners_run_three_at_once_and_the_clip_is_ready_to_join() {
    let (ran, board, seen) = run_with(7, 3, |_, _| Ends::Next(20), |_, _| {}).await;
    assert!(ran.first_end.is_none());
    assert!(board.ready_to_join());
    assert_eq!(seen.most.load(Ordering::SeqCst), 3);
    assert_eq!(seen.starts(), [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(ran.rendered_frames, 70);
}

/// A failing segment stops the ones after it; the one before it runs to
/// its end, and nothing new starts.
#[tokio::test]
async fn a_failure_stops_the_later_segments_and_lets_the_earlier_finish() {
    let (ran, board, seen) = run_with(
        6,
        4,
        |index, _| match index {
            0 => Ends::Next(80),
            1 => Ends::Fails(10),
            _ => Ends::UntilStopped(5_000),
        },
        |_, _| {},
    )
    .await;
    assert!(matches!(
        ran.first_end,
        Some((1, Step::Ended(RunEnd::Failed(_))))
    ));
    assert_eq!(seen.starts(), [0, 1, 2, 3], "nothing starts after it");
    assert!(!board.ready_to_join());
    assert_eq!(ran.rendered_frames, 10, "segment 0 finished");
}

/// #1698: segment 0 comes out short after segment 1
/// failed (its pictures are missing): short decides, so the take renders in
/// one piece as it does with one runner.
#[tokio::test]
async fn an_earlier_short_segment_wins_over_a_later_failure() {
    let (ran, _, _) = run_with(
        3,
        3,
        |index, _| match index {
            0 => Ends::Short(60),
            1 => Ends::Fails(5),
            _ => Ends::UntilStopped(5_000),
        },
        |_, _| {},
    )
    .await;
    assert!(matches!(ran.first_end, Some((0, Step::Short(3)))));
}

#[test]
fn the_earliest_end_decides() {
    let ends = vec![
        (4, Step::Ended(RunEnd::Failed("x".to_string()))),
        (2, Step::Short(5)),
        (3, Step::Ended(RunEnd::Cancelled)),
    ];
    assert!(matches!(deciding_end(ends), Some((2, Step::Short(5)))));
    assert!(deciding_end(Vec::new()).is_none());
}

/// Cancel seen between segments: nothing more starts, and nothing says
/// how it ended (the caller ends it Cancelled).
#[tokio::test]
async fn cancel_between_segments_starts_nothing_more() {
    let (ran, board, seen) = run_with(
        4,
        1,
        |_, _| Ends::Next(20),
        |_, job| job.cancel.store(true, Ordering::Relaxed),
    )
    .await;
    assert!(ran.first_end.is_none());
    assert!(!board.ready_to_join());
    assert_eq!(seen.starts(), [0]);
}

/// A grant lowered while three run (the cap dropping as a capture starts):
/// no new segment starts until they are under it, then one at a time.
#[tokio::test]
async fn a_lowered_grant_starts_nothing_new_until_under_it() {
    let (ran, board, seen) = run_with(
        8,
        3,
        |_, _| Ends::Next(60),
        |scheduler, _| {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                scheduler.grant(1);
            });
        },
    )
    .await;
    assert!(ran.first_end.is_none() && board.ready_to_join());
    let at_start = seen.running_at_start.lock().unwrap().clone();
    assert_eq!(&at_start[..3], [1, 2, 3], "three ran before the grant fell");
    assert!(
        at_start[3..].iter().all(|n| *n == 1),
        "then one at a time: {at_start:?}"
    );
}

/// #1698: a queued render (or a lowered cap) makes the scheduler
/// reclaim: the newest segments past the grant stop at once and are
/// rendered again later; the clip still joins whole.
#[tokio::test]
async fn reclaimed_runners_stop_the_newest_segments_which_render_again() {
    let (ran, board, seen) = run_with(
        4,
        3,
        // First starts wait to be stopped (or 300 ms); starts again are quick.
        |_, start| {
            if start == 0 {
                Ends::UntilStopped(300)
            } else {
                Ends::Next(5)
            }
        },
        |scheduler, _| {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(40)).await;
                scheduler.grant(1);
                scheduler.reclaim(true);
            });
        },
    )
    .await;
    assert!(ran.first_end.is_none(), "a given-back segment is no end");
    assert!(board.ready_to_join());
    let starts = seen.starts();
    assert_eq!(&starts[..3], [0, 1, 2]);
    // 1 and 2 were stopped and started again; 0 ran on.
    assert_eq!(starts.iter().filter(|i| **i == 2).count(), 2, "{starts:?}");
    assert_eq!(starts.iter().filter(|i| **i == 1).count(), 2, "{starts:?}");
    assert_eq!(starts.iter().filter(|i| **i == 0).count(), 1, "{starts:?}");
}

/// #1698: one queued render needs one runner, so a grant lowered from 3 to
/// 2 with reclaim stops only the newest segment; the other two run on.
#[tokio::test]
async fn a_grant_lowered_by_one_gives_back_only_the_newest_segment() {
    let (ran, board, seen) = run_with(
        4,
        3,
        |_, start| {
            if start == 0 {
                Ends::UntilStopped(300)
            } else {
                Ends::Next(5)
            }
        },
        |scheduler, _| {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(40)).await;
                scheduler.grant(2);
                scheduler.reclaim(true);
            });
        },
    )
    .await;
    assert!(ran.first_end.is_none() && board.ready_to_join());
    let starts = seen.starts();
    assert_eq!(&starts[..3], [0, 1, 2]);
    assert_eq!(starts.iter().filter(|i| **i == 2).count(), 2, "{starts:?}");
    assert_eq!(starts.iter().filter(|i| **i == 1).count(), 1, "{starts:?}");
    assert_eq!(starts.iter().filter(|i| **i == 0).count(), 1, "{starts:?}");
}
