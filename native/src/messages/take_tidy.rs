// messages/take_tidy.rs
// Why a folder holding only dodstudio_take.json was left alone or failed to
// be tidied (`hlcr/take_tidy.rs`, #1527). Each function returns the text
// only; `folder` is the folder's `.display()`.

use std::fmt::Display;

pub fn not_a_folder(folder: impl Display) -> String {
    format!("{folder} isn't a folder that can be looked in")
}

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
