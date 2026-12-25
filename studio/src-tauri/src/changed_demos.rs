//! Whether demos are still the files they were scanned from (#21): asked
//! before a batch, and before a copy leaves the queue (#1963).

use std::path::Path;

use native::moved_demos::KnownDemo;

/// The demos whose file is still there but is no longer the one that was
/// scanned: its key (size + first 64 KB) differs from the saved one. Their
/// highlights are frame numbers in the old file, so they don't line up (#21).
/// Missing files and demos with no saved key are left out.
///
/// `checked(done, total)` runs after each demo, so Start Capture's line can
/// count them (#953). Every call; the caller throttles.
pub fn changed_demos_with_progress(
    demos: &[KnownDemo],
    mut checked: impl FnMut(usize, usize),
) -> Vec<String> {
    let mut changed = Vec::new();
    for (i, d) in demos.iter().enumerate() {
        // The same recording in the other protocol (converted in place from
        // protocol 47, #1553) is not a changed demo: its ticks line up.
        if !d.file_key.is_empty()
            && Path::new(&d.path).is_file()
            && native::utils::demo_hasher::is_same_recording(Path::new(&d.path), &d.file_key)
                == Some(false)
        {
            changed.push(d.path.clone());
        }
        checked(i + 1, demos.len());
    }
    changed
}

/// The paths of `demos` whose file can't be shown to be the one that was
/// scanned: changed, unreadable, gone, or with no key to compare. For taking
/// demos out of the queue (#1963), where a doubt keeps the demo;
/// `changed_demos_with_progress` lists only files known to have changed.
pub fn demos_not_as_scanned(demos: &[KnownDemo]) -> Vec<String> {
    demos
        .iter()
        .filter(|d| {
            native::utils::demo_hasher::is_same_recording(Path::new(&d.path), &d.file_key)
                != Some(true)
        })
        .map(|d| d.path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::utils::demo_hasher::demo_key_text;

    #[test]
    fn a_demo_replaced_in_place_is_changed_and_an_untouched_one_is_not() {
        let scratch = Scratch::new("changed_demos");
        let same = scratch.path().join("same.dem");
        let replaced = scratch.path().join("replaced.dem");
        std::fs::write(&same, b"HLDEMO the scanned file").unwrap();
        std::fs::write(&replaced, b"HLDEMO the scanned file, too").unwrap();
        let demos = vec![
            KnownDemo {
                cut_off: false,
                path: same.to_string_lossy().into_owned(),
                file_key: demo_key_text(&same).unwrap(),
            },
            KnownDemo {
                cut_off: false,
                path: replaced.to_string_lossy().into_owned(),
                file_key: demo_key_text(&replaced).unwrap(),
            },
            KnownDemo {
                cut_off: false,
                path: scratch
                    .path()
                    .join("gone.dem")
                    .to_string_lossy()
                    .into_owned(),
                file_key: "1-00".into(),
            },
        ];
        std::fs::write(&replaced, b"HLDEMO a different, shorter one").unwrap();
        assert_eq!(
            changed_demos_with_progress(&demos, |_, _| {}),
            vec![replaced.to_string_lossy().into_owned()]
        );
    }

    #[test]
    fn a_demo_that_cannot_be_read_is_not_as_scanned() {
        let scratch = Scratch::new("not_as_scanned");
        let same = scratch.path().join("same.dem");
        let locked = scratch.path().join("locked.dem");
        let no_key = scratch.path().join("no_key.dem");
        for path in [&same, &locked, &no_key] {
            std::fs::write(path, b"HLDEMO the scanned file").unwrap();
        }
        let known = |path: &Path, file_key: String| KnownDemo {
            cut_off: false,
            path: path.to_string_lossy().into_owned(),
            file_key,
        };
        let key = demo_key_text(&same).unwrap();
        let demos = vec![
            known(&same, key.clone()),
            known(&locked, key),
            known(&no_key, String::new()),
        ];
        // Open in another program that shares nothing: there, but not readable.
        #[cfg(windows)]
        let _held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&locked)
                .unwrap()
        };
        #[cfg(not(windows))]
        std::fs::remove_file(&locked).unwrap();
        assert!(changed_demos_with_progress(&demos, |_, _| {}).is_empty());
        assert_eq!(
            demos_not_as_scanned(&demos),
            vec![demos[1].path.clone(), demos[2].path.clone()]
        );
    }

    #[test]
    fn the_changed_demo_check_counts_every_demo_it_reads() {
        let scratch = Scratch::new("changed_count");
        let same = scratch.path().join("same.dem");
        std::fs::write(&same, b"HLDEMO the scanned one").unwrap();
        let demos = vec![
            KnownDemo {
                cut_off: false,
                path: same.to_string_lossy().into_owned(),
                file_key: demo_key_text(&same).unwrap(),
            },
            KnownDemo {
                cut_off: false,
                path: scratch
                    .path()
                    .join("gone.dem")
                    .to_string_lossy()
                    .into_owned(),
                file_key: "1-00".into(),
            },
        ];
        let mut seen = Vec::new();
        let changed = changed_demos_with_progress(&demos, |done, total| seen.push((done, total)));
        assert!(changed.is_empty());
        assert_eq!(seen, vec![(1, 2), (2, 2)]);
    }
}
