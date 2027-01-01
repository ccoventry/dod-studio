//! R&D for #2075: Find by Player's recording key for every demo in a list,
//! so a survey can check which files it joins (trims, cuts, copies of one
//! recording) and that it never joins two recordings.
//!
//!     cargo run --release -p native --example recording_key_survey -- <list.txt>
//!
//! `list.txt` holds one demo path a line. Prints `path<TAB>size<TAB>key` a
//! line, the key `-` when the demo has none, `error: ...` when it could not
//! be read.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use native::player_search::recording::recording_key;
use std::io::BufReader;

fn main() {
    let list = std::env::args()
        .nth(1)
        .expect("usage: recording_key_survey <list.txt>");
    let paths = std::fs::read_to_string(&list).expect("the list reads");
    for path in paths.lines().map(str::trim).filter(|p| !p.is_empty()) {
        let Ok(file) = std::fs::File::open(path) else {
            println!("{path}\t-\terror: could not open");
            continue;
        };
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        let key = match recording_key(&mut BufReader::new(file)) {
            Ok(Some(key)) => key,
            Ok(None) => "-".to_string(),
            Err(e) => format!("error: {e}"),
        };
        println!("{path}\t{size}\t{key}");
    }
}
