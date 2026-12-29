// messages/vegas.rs
// Why putting DoD Studio's VEGAS scripts into VEGAS's script menu failed
// (`vegas/`, #429, #1514, #2067, #1928). Each function returns the text only;
// paths are the caller's `.display()`.

use std::fmt::Display;

pub const NO_SCRIPTS: &str = "This copy of DoD Studio doesn't have all its VEGAS scripts to install (the vegas folder in the DoD Studio repo).";

pub const NO_DOCUMENTS: &str = "Windows did not say where your Documents folder is, so Studio can't reach VEGAS's script menu.";

pub fn create_menu_folder(folder: impl Display, err: impl Display) -> String {
    format!("{folder}: {err}")
}

pub fn copy_failed(from: impl Display, to: impl Display, err: impl Display) -> String {
    format!("{from} to {to}: {err}")
}

/// A script Studio ships couldn't be read to compare with VEGAS's copy.
pub fn read_failed(path: impl Display, err: impl Display) -> String {
    format!("DoD Studio's own copy {path} couldn't be read: {err}")
}

pub fn unknown_script(id: impl Display) -> String {
    format!("DoD Studio has no VEGAS script called {id}")
}

pub fn not_an_old_copy(name: impl Display) -> String {
    format!("{name} isn't an old copy of a DoD Studio VEGAS script, so it was left where it is")
}

pub fn recycle_failed(path: impl Display, err: impl Display) -> String {
    format!("couldn't send {path} to the Recycle Bin: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vegas_errors_keep_their_wording() {
        // The two the install showed before #2067, word for word.
        assert_eq!(
            copy_failed("A.cs", "B.cs", "denied"),
            "A.cs to B.cs: denied"
        );
        assert_eq!(create_menu_folder("D:/menu", "denied"), "D:/menu: denied");
        assert!(NO_SCRIPTS.contains("VEGAS scripts"));
        assert_eq!(
            NO_DOCUMENTS,
            "Windows did not say where your Documents folder is, so Studio can't reach VEGAS's script menu."
        );
        assert_eq!(
            read_failed("C:/Studio/vegas-scripts/A.cs", "denied"),
            "DoD Studio's own copy C:/Studio/vegas-scripts/A.cs couldn't be read: denied"
        );
        assert!(not_an_old_copy("x.cs").starts_with("x.cs isn't an old copy"));
    }
}
