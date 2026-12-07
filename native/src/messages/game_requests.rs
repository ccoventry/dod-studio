//! Why a request line the game sends Studio over a pipe is refused
//! (`sys/game_convert_requests.rs`, `game_damage_notices.rs`,
//! `game_review_requests.rs`, `analysis_server.rs`).

use std::fmt::{Debug, Display};

/// The path in the request is relative.
pub fn not_a_full_path(path: impl Display) -> String {
    format!("{path} is not a full path")
}

/// The path in the request is not a demo.
pub fn not_a_dem_file(path: impl Display) -> String {
    format!("{path} is not a .dem file")
}

/// The demo in the request does not exist.
pub fn demo_isnt_there(path: impl Display) -> String {
    format!("{path} isn't there")
}

/// The line is not a `convert` request.
pub fn not_a_convert_request() -> String {
    "not a convert request".to_string()
}

/// The line is neither `review start` nor `review at`.
pub fn not_review_start_or_at() -> String {
    "not \"review start\" or \"review at\"".to_string()
}

/// A `review at` request with no demo after the time.
pub fn no_demo_after_the_time() -> String {
    "no demo after the time".to_string()
}

/// The time in the request is not a number of seconds.
pub fn not_a_time(text: impl Debug) -> String {
    format!("{text:?} is not a time")
}

/// The damage notice carries no reason.
pub fn no_reason() -> String {
    "no reason".to_string()
}

/// The damage notice carries no demo.
pub fn no_demo() -> String {
    "no demo".to_string()
}

/// The reason in the damage notice is not a lower-case word.
pub fn not_a_reason(reason: impl Debug) -> String {
    format!("{reason:?} is not a reason")
}

/// The line is not a `review` request.
pub fn not_a_review_request() -> String {
    "not a review request".to_string()
}

/// The line is not a `damaged` notice.
pub fn not_a_damaged_notice() -> String {
    "not a damaged-demo notice".to_string()
}

/// The damage notice carries no time.
pub fn no_time() -> String {
    "no time".to_string()
}

/// The line is not an `analyze` request.
pub fn not_an_analyze_request() -> String {
    "not an analyze request".to_string()
}

/// The analyze request's path is relative.
pub fn path_not_absolute() -> String {
    "the path is not absolute".to_string()
}

/// The analyze request's path is not a demo.
pub fn not_a_demo_file() -> String {
    "not a .dem file".to_string()
}

/// The analyze request's demo does not exist.
pub fn no_such_demo() -> String {
    "no such demo".to_string()
}
