// messages/map_wads.rs
// A map's WAD files (`maps::map_wads`, `maps::wad_fetch`, #1592): errors and
// activity-log lines. Each function returns the text only.

use std::fmt::Display;

pub fn could_not_read(path: impl Display, err: impl Display) -> String {
    format!("could not read {path}: {err}")
}

pub fn could_not_write(path: impl Display, err: impl Display) -> String {
    format!("could not write {path}: {err}")
}

pub fn not_a_wad_name(name: &str) -> String {
    format!("`{name}` is not a usable WAD file name")
}

pub fn not_found(name: &str, mirror_error: &str) -> String {
    format!(
        "{name} is not on the map mirror ({mirror_error}) and no Half-Life install on this PC has it"
    )
}

pub fn not_a_wad(from: impl Display) -> String {
    format!("{from} is not a WAD file")
}

pub fn getting(count: usize, folder: impl Display) -> String {
    format!(
        "- Map WADs: getting {} into {folder}",
        if count == 1 {
            "1 WAD".to_string()
        } else {
            format!("{count} WADs")
        }
    )
}

/// The mirror answered, but with something that isn't a WAD file.
pub fn mirror_not_a_wad(url: &str) -> String {
    format!("{url} sent something that isn't a WAD file")
}

pub fn mirror_failed(name: &str, err: &str) -> String {
    format!("- Map WADs: {name} not from the mirror ({err}); looking in the other installs")
}

pub fn got(name: &str, source: &str, to: impl Display, bytes: u64) -> String {
    if source.is_empty() {
        format!("- Map WADs: {name} is already in {to}")
    } else {
        format!("- Map WADs: {name} from {source} to {to} ({bytes} bytes)")
    }
}

pub fn failed(name: &str, err: impl Display) -> String {
    format!("- Map WADs: could not get {name}: {err}")
}

pub fn got_all(ok: usize, of: usize, ms: u128) -> String {
    format!("- Map WADs: {ok} of {of} in place in {ms} ms")
}

pub const CANCELLED: &str = "- Map WADs: cancelled; the WADs not yet in place were left out";
