// messages/two_files.rs
// Text of `sys/two_files.rs`: why two paths can't be told to be two files.
// Each reads on after "Not deleted: <path> could not be told apart from the
// copy being kept, <path>: ".

use std::fmt::Display;

pub const MAY_BE_ONE: &str =
    "they may be one file at two places, and then deleting one deletes both";

pub fn in_use(err: impl Display) -> String {
    format!("one of them is open in another program, close it and try again ({err})")
}
