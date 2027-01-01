//! Serves Studio's analysis pipe (#565) without the app, for testing the
//! game's Highlights tab against it:
//!
//!     cargo run -p native --release --example analysis_server_probe -- [seconds]
//!
//! (Examples log to a temp folder by themselves; `DOD_STUDIO_LOG_DIR` only picks where.)
//! They keep their analyses in a temp folder too (`native::analyzer_cache_root`,
//! #2030), where the game doesn't look: it gets the progress and the answer
//! over the pipe, then finds no result in its own cache and analyses the demo
//! itself.
//! Exits after `seconds` (default 300).

fn main() {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    native::sys::analysis_server::start();
    println!(
        "serving {} for {seconds} s",
        native::sys::analysis_server::PIPE_NAME
    );
    std::thread::sleep(std::time::Duration::from_secs(seconds));
}
