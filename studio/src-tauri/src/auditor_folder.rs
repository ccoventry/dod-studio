//! The folder a Demo Auditor search is pointed at, checked before the search
//! starts.

use std::path::Path;

/// Why `folder` can't be searched, or nothing. A folder Windows won't list
/// (no permission, a share that went away) would read as one with no demo to
/// find, so its search would end on "nothing here".
pub fn check(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(crate::messages::not_a_folder(folder.display()));
    }
    std::fs::read_dir(folder)
        .map(|_| ())
        .map_err(|e| crate::messages::folder_not_listed(folder.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_gone_or_a_file_is_refused() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(check(here), Ok(()));
        let gone = here.join("no such folder");
        assert_eq!(
            check(&gone),
            Err(crate::messages::not_a_folder(gone.display()))
        );
        assert!(check(&here.join("Cargo.toml")).is_err());
    }
}
