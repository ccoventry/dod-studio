//! R&D for #2119: Find by Player's fast read (`player_search::roster`) of
//! every demo in a list, as one JSON line each, so a survey can measure how
//! well the rosters alone tell which demos record the same match.
//!
//!     cargo run --release -p native --example roster_survey -- <list.txt>
//!
//! `list.txt` holds one demo path a line. Prints
//! `{"path":..,"size":..,"modified":..,"roster":{..}}` a line (`modified` in
//! seconds since 1970), or `{"path":..,"error":".."}` when it could not be read.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use native::player_search::roster::read_roster;
use std::sync::atomic::AtomicBool;

fn main() {
    let list = std::env::args()
        .nth(1)
        .expect("usage: roster_survey <list.txt>");
    let paths = std::fs::read_to_string(&list).expect("the list reads");
    let cancel = AtomicBool::new(false);
    for path in paths.lines().map(str::trim).filter(|p| !p.is_empty()) {
        let meta = std::fs::metadata(path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let line = match read_roster(std::path::Path::new(path), &cancel) {
            Ok(roster) => serde_json::json!({
                "path": path, "size": size, "modified": modified, "roster": roster,
            }),
            Err(e) => serde_json::json!({ "path": path, "error": e.to_string() }),
        };
        println!("{line}");
    }
}
