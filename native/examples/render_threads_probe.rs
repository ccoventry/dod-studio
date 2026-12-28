#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]
//! Measures #1512: a long segmented render beside two short ones, with its
//! FFmpeg threads fixed at the start (`old`, how renders worked before),
//! recounted per segment from a live share (`new`), or recounted and given
//! the runners the short ones leave free for its segments, as the scheduler
//! grants them (`shared`, step 3); or the long one alone (`alone`), or alone
//! in one piece (`onepiece`, the frame-exact reference). Renders synthetic
//! 2560x1440 300 fps BMP takes to ProRes 422 through the real renderer. The
//! BMPs are hard links to 300 distinct frames, so a 10,500-frame take costs
//! 300 frames of disk.
//!
//! Usage (the activity log, which holds the thread-change line, goes to a temp
//! folder by itself; `DOD_STUDIO_LOG_DIR` only picks where):
//!   cargo run -p native --example render_threads_probe -- <ffmpeg.exe> <work dir> <alone|onepiece|old|new|shared>
//!
//! Environment: `PROBE_KEEP=1` keeps the long clip (its path is printed);
//! `PROBE_EXIT_AFTER=<s>` closes the renders as Studio's way out does after
//! that many seconds and ends the probe (run it again to resume);
//! `PROBE_CANCEL_AFTER=<s>` cancels the long render then.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use native::hlcr::config::{RenderCodec, RenderConfig};
use native::hlcr::renderer::segment_runners::{Runners, SegmentRunners, occupied, plan_grants};
use native::hlcr::renderer::thread_share::{Game, LiveThreadShare, ShareCount, thread_share};
use native::hlcr::renderer::{RenderUpdate, run_render_job};
use native::hlcr::scanner::{ClipData, ClipType};

const FPS: u32 = 300;
const DISTINCT_FRAMES: usize = 300;
/// A 5-kill clip in the issue's batch: about 35 s, four segments.
const LONG_FRAMES: usize = 10_500;
/// 15 s: one piece (up to two segments' length renders whole).
const SHORT_FRAMES: usize = 4_500;
const RENDERS_AT_ONCE: usize = 3;

/// The scheduler's share with `running` renders and no capture.
fn share_with(running: usize) -> usize {
    thread_share(ShareCount {
        running,
        batch_renders: RENDERS_AT_ONCE,
        game: Game::Idle,
    })
}

fn ffmpeg_ok(ffmpeg: &str, cwd: &Path, args: &[&str]) {
    let out = std::process::Command::new(ffmpeg)
        .current_dir(cwd)
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A BMP take of `frames` frames with a wav as long, made once.
fn make_take(ffmpeg: &str, work: &Path, name: &str, frames: usize) -> PathBuf {
    let distinct = work.join("frames");
    if !distinct
        .join(format!("{:05}.bmp", DISTINCT_FRAMES - 1))
        .is_file()
    {
        std::fs::create_dir_all(&distinct).unwrap();
        let source = format!("testsrc2=size=2560x1440:rate={FPS}");
        let count = DISTINCT_FRAMES.to_string();
        ffmpeg_ok(
            ffmpeg,
            &distinct,
            &[
                "-f",
                "lavfi",
                "-i",
                &source,
                "-frames:v",
                &count,
                "-start_number",
                "0",
                "%05d.bmp",
            ],
        );
    }
    let take = work.join(name).join("take0000");
    let all = take.join("all");
    if !all.join(format!("{:05}.bmp", frames - 1)).is_file() {
        std::fs::create_dir_all(&all).unwrap();
        for i in 0..frames {
            let link = all.join(format!("{i:05}.bmp"));
            if !link.is_file() {
                std::fs::hard_link(
                    distinct.join(format!("{:05}.bmp", i % DISTINCT_FRAMES)),
                    link,
                )
                .unwrap();
            }
        }
        let tone = format!(
            "aevalsrc=0.3*sin(2*PI*440*t):s=48000:d={}",
            frames as f64 / f64::from(FPS)
        );
        ffmpeg_ok(
            ffmpeg,
            &take,
            &["-f", "lavfi", "-i", &tone, "-c:a", "pcm_s16le", "sound.wav"],
        );
    }
    take
}

fn clip_for(take: &Path, name: &str, frames: usize) -> ClipData {
    ClipData {
        clip_name: Some(name.to_string()),
        take_folder: take.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: name.to_string(),
        frame_count: frames,
        // Unknown size: the reservation asks its fixed 2 GiB rather than the
        // raw frames' 116 GB, which no test drive has.
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: None,
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
        finished_picture: false,
    }
}

struct Ran {
    name: &'static str,
    took: Duration,
    speed: String,
    /// The most segments the speed cell said ran at once.
    most_at_once: usize,
}

/// Seconds from the environment variable `name`, if set.
fn env_seconds(name: &str) -> Option<Duration> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map(Duration::from_secs_f64)
}

/// Runs one job and deletes its clip once it is done (disk is short),
/// unless it is the long one and `PROBE_KEEP` is set.
async fn run(
    name: &'static str,
    clip: ClipData,
    config: RenderConfig,
    reservations: Arc<Mutex<HashMap<PathBuf, u64>>>,
    cancel: Arc<AtomicBool>,
) -> Ran {
    let (tx, rx) = mpsc::channel();
    let began = Instant::now();
    run_render_job(name.to_string(), clip, config, tx, cancel, reservations).await;
    let took = began.elapsed();
    let keep = name == "long" && std::env::var("PROBE_KEEP").is_ok();
    let mut speed = String::new();
    let mut most_at_once = 1;
    for update in rx.try_iter() {
        match update {
            RenderUpdate::Speed(_, s) => {
                if let Some(n) = s
                    .strip_suffix(" segments at once")
                    .and_then(|rest| rest.rsplit(", ").next())
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    most_at_once = most_at_once.max(n);
                }
                speed = s;
            }
            RenderUpdate::OutputPath(_, path) if keep => println!("kept {name}: {path}"),
            RenderUpdate::OutputPath(_, path) => {
                let _ = std::fs::remove_file(path);
            }
            RenderUpdate::Finished(_, ok, err) => println!("{name} finished ok={ok} {err:?}"),
            _ => {}
        }
    }
    Ran {
        name,
        took,
        speed,
        most_at_once,
    }
}

/// What the scheduler does every pass for the `shared` mode: with nothing
/// queued, the long render gets the runners the short ones running leave
/// free (`RunnerBook::regrant`), and the share counts renders.
fn regrant(long: &SegmentRunners, shorts_running: usize, live: &LiveThreadShare) {
    let mut states = vec![long.snapshot().unwrap_or_default()];
    states.extend(std::iter::repeat_n(Runners::default(), shorts_running));
    let grants = plan_grants(RENDERS_AT_ONCE, &states);
    let planned: Vec<Runners> = states
        .iter()
        .zip(&grants)
        .map(|(s, &granted)| Runners { granted, ..*s })
        .collect();
    // Threads by renders, as the scheduler counts them (`share_for`);
    // `PROBE_SHARE_BY=runners` splits them by runners instead, for the
    // comparison in `share_for`'s comment.
    let share = if std::env::var("PROBE_SHARE_BY").is_ok_and(|v| v == "runners") {
        occupied(&planned)
    } else {
        1 + shorts_running
    };
    live.set(share_with(share));
    long.grant(grants[0]);
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (ffmpeg, work, mode) = (&args[1], PathBuf::from(&args[2]), args[3].as_str());
    let long_take = make_take(ffmpeg, &work, "long", LONG_FRAMES);
    let short_take = make_take(ffmpeg, &work, "short", SHORT_FRAMES);
    let export = work.join("export");
    std::fs::create_dir_all(&export).unwrap();
    let reservations = Arc::new(Mutex::new(HashMap::new()));
    let config = |share: usize, live: LiveThreadShare, runners: SegmentRunners| RenderConfig {
        ffmpeg_path: ffmpeg.clone(),
        export_directories: vec![export.clone()],
        fps: FPS,
        target_codec: RenderCodec::ProRes422,
        max_concurrent_renders: share,
        resumable_renders: mode != "onepiece",
        live_thread_share: live,
        segment_runners: runners,
        ..RenderConfig::default()
    };
    let long_cancel = Arc::new(AtomicBool::new(false));
    if let Some(after) = env_seconds("PROBE_EXIT_AFTER") {
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            native::hlcr::renderer::stop_renders_for_exit();
            println!("closed the renders as Studio's way out does at {after:?}");
            std::process::exit(0);
        });
    }
    if let Some(after) = env_seconds("PROBE_CANCEL_AFTER") {
        let cancel = long_cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            cancel.store(true, Ordering::Relaxed);
            println!("cancelled the long render at {after:?}");
        });
    }
    let began = Instant::now();
    let mut ran = Vec::new();
    if mode == "alone" || mode == "onepiece" {
        ran.push(
            run(
                "long",
                clip_for(&long_take, "long", LONG_FRAMES),
                config(1, LiveThreadShare::new(1), SegmentRunners::default()),
                reservations,
                long_cancel,
            )
            .await,
        );
    } else {
        let share = share_with(RENDERS_AT_ONCE);
        let live = LiveThreadShare::new(share);
        let long_live = if mode == "old" {
            LiveThreadShare::default()
        } else {
            live.clone()
        };
        let long_runners = if mode == "shared" {
            SegmentRunners::linked()
        } else {
            SegmentRunners::default()
        };
        let shorts_running = Arc::new(AtomicUsize::new(2));
        if mode == "shared" {
            let (long_runners, shorts_running, live) =
                (long_runners.clone(), shorts_running.clone(), live.clone());
            tokio::spawn(async move {
                loop {
                    regrant(&long_runners, shorts_running.load(Ordering::Relaxed), &live);
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
            });
        }
        let long = tokio::spawn(run(
            "long",
            clip_for(&long_take, "long", LONG_FRAMES),
            config(share, long_live, long_runners),
            reservations.clone(),
            long_cancel,
        ));
        let shorts: Vec<_> = ["short1", "short2"]
            .into_iter()
            .map(|name| {
                let shorts_running = shorts_running.clone();
                let job = run(
                    name,
                    clip_for(&short_take, name, SHORT_FRAMES),
                    config(share, live.clone(), SegmentRunners::default()),
                    reservations.clone(),
                    Arc::new(AtomicBool::new(false)),
                );
                tokio::spawn(async move {
                    let ran = job.await;
                    shorts_running.fetch_sub(1, Ordering::Relaxed);
                    ran
                })
            })
            .collect();
        for short in shorts {
            ran.push(short.await.unwrap());
        }
        // What the scheduler's next pass does once both have finished.
        if mode != "shared" {
            live.set(share_with(1));
        }
        println!("shorts done at {:.1} s", began.elapsed().as_secs_f64());
        ran.push(long.await.unwrap());
    }
    for r in &ran {
        println!(
            "{mode} {}: {:.1} s, speed cell {:?}, at most {} segment(s) at once",
            r.name,
            r.took.as_secs_f64(),
            r.speed,
            r.most_at_once
        );
    }
    println!("{mode} batch: {:.1} s", began.elapsed().as_secs_f64());
}
