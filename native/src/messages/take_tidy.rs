// messages/take_tidy.rs
// Why a folder holding only dodstudio_take.json was left alone or failed to
// be tidied (`hlcr/take_tidy.rs`, #1527). Each function returns the text
// only; `folder` is the folder's `.display()`.

use std::fmt::Display;

pub fn not_a_folder(folder: impl Display) -> String {
    format!("{folder} isn't a folder that can be looked in")
}

pub fn is_a_link(folder: impl Display) -> String {
    format!("{folder} is a link or junction; pick the folder it points to")
}

pub fn in_a_system_folder(folder: impl Display) -> String {
    format!(
        "{folder} is in the Recycle Bin or System Volume Information; pick a folder outside them"
    )
}

pub fn link_left_alone(folder: impl Display) -> String {
    format!("{folder} is a link or junction, so it was left alone")
}

pub fn destinations(folder: impl Display) -> String {
    format!("{folder} is a Destinations folder, so it was left alone")
}

pub fn shares_its_block(folder: impl Display) -> String {
    format!(
        "{folder}: the folder above it holds other things too, and its record would answer for them, so it was left alone; {BY_HAND}"
    )
}

/// The way out offered for a folder whose record can't be kept.
const BY_HAND: &str = "delete the folder by hand if you don't need its history";

pub fn record_conflict(folder: impl Display) -> String {
    format!(
        "{folder}: a different record is already kept for this folder, so it was left alone; {BY_HAND}"
    )
}

pub fn record_shared(folder: impl Display) -> String {
    format!(
        "{folder}: this folder's record would share its place in app data with a different one, so it was left alone; {BY_HAND}"
    )
}

pub fn read_only_folder(folder: impl Display) -> String {
    format!("{folder}: the folder is read-only, so it was left alone")
}

pub fn record_not_read_back(folder: impl Display) -> String {
    format!(
        "{folder}: its record in Studio's app data didn't read back the same, so it was left alone"
    )
}

pub const CANCELLED: &str = "The look was cancelled.";

pub fn not_a_full_path(folder: impl Display) -> String {
    format!("{folder} isn't a full path")
}

pub fn outside_the_picked_folder(folder: impl Display, root: impl Display) -> String {
    format!("{folder} isn't inside {root}, so it was left alone")
}

pub fn no_longer_json_only(folder: impl Display) -> String {
    format!("{folder} no longer holds only dodstudio_take.json, so it was left alone")
}

pub fn read_only(folder: impl Display) -> String {
    format!("{folder}: its dodstudio_take.json is read-only, so it was left alone")
}

pub fn unreadable(folder: impl Display) -> String {
    format!(
        "{folder}: its dodstudio_take.json can't be read by this version of Studio, so it was left alone"
    )
}

pub fn cant_be_listed(folder: impl Display) -> String {
    format!("{folder} can't be listed, so it was left alone")
}

pub fn could_not_keep_record(folder: impl Display, err: impl Display) -> String {
    format!(
        "Couldn't keep the record of {folder} in Studio's app data, so it was left alone: {err}"
    )
}

pub fn could_not_remove_file(folder: impl Display, err: impl Display) -> String {
    format!(
        "Couldn't delete the dodstudio_take.json in {folder} (its record is kept in app data): {err}"
    )
}

pub fn could_not_remove_folder(folder: impl Display, err: impl Display) -> String {
    format!(
        "Couldn't remove {folder} after its dodstudio_take.json went (its record is kept in app data): {err}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_tidy_text_keeps_its_wording() {
        assert_eq!(
            is_a_link("f"),
            "f is a link or junction; pick the folder it points to"
        );
        assert_eq!(
            record_conflict("f"),
            "f: a different record is already kept for this folder, so it was left alone; delete the folder by hand if you don't need its history"
        );
        assert_eq!(
            record_shared("f"),
            "f: this folder's record would share its place in app data with a different one, so it was left alone; delete the folder by hand if you don't need its history"
        );
        assert_eq!(
            shares_its_block("f"),
            "f: the folder above it holds other things too, and its record would answer for them, so it was left alone; delete the folder by hand if you don't need its history"
        );
        assert_eq!(
            in_a_system_folder("f"),
            "f is in the Recycle Bin or System Volume Information; pick a folder outside them"
        );
        assert_eq!(
            link_left_alone("f"),
            "f is a link or junction, so it was left alone"
        );
        assert_eq!(
            destinations("f"),
            "f is a Destinations folder, so it was left alone"
        );
        assert_eq!(
            read_only_folder("f"),
            "f: the folder is read-only, so it was left alone"
        );
        assert_eq!(
            record_not_read_back("f"),
            "f: its record in Studio's app data didn't read back the same, so it was left alone"
        );
        assert_eq!(not_a_folder("f"), "f isn't a folder that can be looked in");
        assert_eq!(not_a_full_path("f"), "f isn't a full path");
        assert_eq!(
            outside_the_picked_folder("f", "r"),
            "f isn't inside r, so it was left alone"
        );
        assert_eq!(
            no_longer_json_only("f"),
            "f no longer holds only dodstudio_take.json, so it was left alone"
        );
        assert_eq!(
            read_only("f"),
            "f: its dodstudio_take.json is read-only, so it was left alone"
        );
        assert_eq!(
            unreadable("f"),
            "f: its dodstudio_take.json can't be read by this version of Studio, so it was left alone"
        );
        assert_eq!(
            cant_be_listed("f"),
            "f can't be listed, so it was left alone"
        );
        assert_eq!(
            could_not_keep_record("f", "e"),
            "Couldn't keep the record of f in Studio's app data, so it was left alone: e"
        );
        assert_eq!(
            could_not_remove_file("f", "e"),
            "Couldn't delete the dodstudio_take.json in f (its record is kept in app data): e"
        );
        assert_eq!(
            could_not_remove_folder("f", "e"),
            "Couldn't remove f after its dodstudio_take.json went (its record is kept in app data): e"
        );
    }
}
