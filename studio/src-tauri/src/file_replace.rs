//! Replaces a file whole (`native::utils::file_replace`), with the text to
//! show when that fails. Project files go through this (#1085): after the
//! first save in a new format, nothing else covers them.

use crate::messages;
pub use native::utils::file_replace::replace;
use std::path::Path;

/// [`replace`], with the error text to show.
pub fn replace_file(path: &Path, contents: &str) -> Result<(), String> {
    replace(path, contents)
        .map_err(|e| messages::failed_to_write_file(&path.display().to_string(), e))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failure_names_the_file() {
        let gone = std::env::temp_dir().join("ds_file_replace_no_such_folder");
        let err = super::replace_file(&gone.join("a.dodstudio"), "new").unwrap_err();
        assert!(err.contains("a.dodstudio"), "{err}");
    }
}
