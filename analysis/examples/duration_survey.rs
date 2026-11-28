//! Surveys what a demo's clocks say about its length: the directory's track
//! times, each entry's frame times, and the server clock (`svc_time`) the
//! Analyzer's old "Demo duration" row read at the end of the demo.
//!
//!     cargo run --release -p analysis --example duration_survey -- <folder-or-demo>...
//!
//! Prints one tab-separated line per demo: type, directory sum, playback
//! entries' frame span, first and last `svc_time` in the playback entries,
//! the last `svc_time` anywhere, and how often the server clock steps back or
//! jumps forward more than 5 s between two frames.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use dem::open_demo_from_bytes;
use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

fn demos_in(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    let Ok(read) = std::fs::read_dir(path) else {
        eprintln!("{}: not found, or not a readable folder", path.display());
        return;
    };
    for entry in read.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")) {
            out.push(p);
        }
    }
}

fn measure(path: &Path) -> String {
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    let Ok(bytes) = std::fs::read(path) else {
        return format!("{name}\tunreadable");
    };
    let Ok(demo) = open_demo_from_bytes(&bytes) else {
        return format!("{name}\tdoes not parse");
    };
    let info = analysis::DemoInfo::from(&demo);
    let dir_sum: f32 = demo.directory.entries.iter().map(|e| e.track_time).sum();
    let mut entries = String::new();
    let (mut svc_first, mut svc_last_playback, mut svc_last) = (None, None, None);
    let (mut back, mut jumps, mut jumped) = (0usize, 0usize, 0.0f32);
    let mut prev: Option<f32> = None;
    let mut span = 0.0f32;
    for entry in &demo.directory.entries {
        let first = entry.frames.first().map_or(0.0, |f| f.time);
        let last = entry.frames.last().map_or(0.0, |f| f.time);
        entries.push_str(&format!(
            "[t{} track {:.2} frames {} {:.2}-{:.2}]",
            entry.type_,
            entry.track_time,
            entry.frames.len(),
            first,
            last
        ));
        if entry.type_ == 1 {
            span += last - first;
        }
        for frame in &entry.frames {
            let FrameData::NetworkMessage(boxed) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &boxed.1.messages else {
                continue;
            };
            for msg in msgs {
                let NetMessage::EngineMessage(m) = msg else {
                    continue;
                };
                let EngineMessage::SvcTime(t) = &**m else {
                    continue;
                };
                svc_last = Some(t.time);
                if entry.type_ == 1 {
                    svc_first.get_or_insert(t.time);
                    svc_last_playback = Some(t.time);
                    if let Some(p) = prev {
                        if t.time < p - 0.5 {
                            back += 1;
                        } else if t.time > p + 5.0 {
                            jumps += 1;
                            jumped += t.time - p;
                        }
                    }
                    prev = Some(t.time);
                }
            }
        }
    }
    let f = |v: Option<f32>| v.map_or("-".to_string(), |v| format!("{v:.2}"));
    format!(
        "{name}\t{}\tplayback_time {:.2}\tdir_sum {:.2}\tspan {:.2}\tsvc_first {}\tsvc_last_pb {}\tsvc_last {}\tsvc_span {}\tback {back}\tjumps {jumps} ({jumped:.1}s)\t{entries}",
        info.demo_type,
        info.playback_time,
        dir_sum,
        span,
        f(svc_first),
        f(svc_last_playback),
        f(svc_last),
        f(svc_first.zip(svc_last_playback).map(|(a, b)| b - a)),
    )
}

fn main() {
    let mut demos = Vec::new();
    for arg in std::env::args().skip(1) {
        demos_in(Path::new(&arg), &mut demos);
    }
    let queue = Mutex::new(demos.into_iter());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let Some(path) = queue.lock().unwrap().next() else {
                        break;
                    };
                    println!("{}", measure(&path));
                }
            });
        }
    });
}
