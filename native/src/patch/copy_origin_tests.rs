use super::*;
use crate::patch::copy_cache::{save_copy, seed_analysis};
use crate::test_support::Scratch;

/// A test's folders: the two copy roots and the analyzer cache.
struct Folders {
    roots: CopyRoots,
    cache: PathBuf,
    dir: PathBuf,
}

impl Folders {
    fn new(dir: &Path) -> Self {
        Self {
            roots: CopyRoots {
                converted: dir.join("protocol48_demos"),
                trimmed: dir.join("trimmed_demos"),
            },
            cache: dir.join("cache"),
            dir: dir.to_path_buf(),
        }
    }

    /// A demo at `name` under the test folder, with a cache entry of its own.
    fn demo(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.join("demos").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        self.analysed_as(&path, &path);
        path
    }

    /// Gives `file` a cache entry that names `named`, with `named`'s size.
    fn analysed_as(&self, file: &Path, named: &Path) {
        let mut info = analysis::cache::FileInfo::of(named).unwrap();
        info.path = named.to_string_lossy().into_owned();
        analysis::cache::store(&self.cache, file, &info, &analysis::Analysis::default()).unwrap();
    }

    /// A copy of `original` under `root`, in a folder keyed by it and seeded
    /// as Studio does.
    fn copy(&self, root: &Path, original: &Path, name: &str) -> PathBuf {
        let key = crate::utils::demo_hasher::demo_key_text(original).unwrap();
        let copy = root.join(format!("v1-{key}")).join(name);
        // Each copy its own bytes, so a copy of a copy has its own key.
        save_copy(&copy, format!("HLDEMO\0\0 a copy named {name}").as_bytes()).unwrap();
        seed_analysis(&self.cache, original, &copy, None);
        copy
    }

    fn origin(&self, demo: &Path) -> Option<Origin> {
        origin(&self.roots, &self.cache, demo)
    }

    fn original(&self, demo: &Path) -> Option<PathBuf> {
        self.origin(demo).map(|o| o.original)
    }
}

#[test]
fn a_converted_copy_leads_back_to_its_original() {
    let dir = Scratch::new("copy_origin_converted");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    assert_eq!(
        f.origin(&copy),
        Some(Origin {
            original,
            through_trimmed: false
        })
    );
}

#[test]
fn the_games_spelling_of_a_copy_still_finds_its_original() {
    let dir = Scratch::new("copy_origin_spelling");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    // Forward slashes and another case, as the game may name it.
    let spelled = copy.to_string_lossy().replace('\\', "/").to_uppercase();
    assert_eq!(f.original(Path::new(&spelled)), Some(original));
}

#[test]
fn a_demo_that_is_no_copy_names_nothing() {
    let dir = Scratch::new("copy_origin_not_a_copy");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    assert_eq!(f.origin(&original), None);
    // The same file, with the copy folders elsewhere.
    let elsewhere = CopyRoots {
        converted: dir.join("nowhere"),
        trimmed: dir.join("nowhere either"),
    };
    assert_eq!(origin(&elsewhere, &f.cache, &copy), None);
}

#[test]
fn an_original_that_is_gone_is_not_named() {
    let dir = Scratch::new("copy_origin_gone");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    std::fs::remove_file(&original).unwrap();
    assert_eq!(f.origin(&copy), None);
}

#[test]
fn an_original_of_another_size_now_is_not_named() {
    let dir = Scratch::new("copy_origin_size");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    // Another demo saved over the name since.
    std::fs::write(&original, b"HLDEMO\0\0 another demo, longer").unwrap();
    assert_eq!(f.origin(&copy), None);
}

#[test]
fn a_copy_analysed_as_itself_has_no_original() {
    let dir = Scratch::new("copy_origin_itself");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    // The game's Highlights tab asked Studio to read the copy itself.
    f.analysed_as(&copy, &copy);
    assert_eq!(f.origin(&copy), None);
    // No entry at all: nothing to go on.
    assert_eq!(origin(&f.roots, &dir.join("empty"), &copy), None);
}

#[test]
fn an_original_named_with_dots_comes_back_without_them() {
    let dir = Scratch::new("copy_origin_dots");
    let f = Folders::new(&dir);
    let original = f.demo("merderet.dem", b"HLDEMO\0\0 original");
    let copy = f.copy(&f.roots.converted, &original, "merderet_p48.dem");
    // As an entry the game's analyze request wrote names it.
    let dotted = dir
        .join("demos")
        .join("..")
        .join("demos")
        .join(".")
        .join("merderet.dem");
    f.analysed_as(&copy, &dotted);
    assert_eq!(f.original(&copy), Some(original));
}

#[test]
fn a_trimmed_copy_leads_back_through_a_trimmed_copy() {
    let dir = Scratch::new("copy_origin_trimmed");
    let f = Folders::new(&dir);
    let original = f.demo("lennon.dem", b"HLDEMO\0\0 original");
    let trimmed = f.copy(&f.roots.trimmed, &original, "lennon_trimmed.dem");
    assert_eq!(
        f.origin(&trimmed),
        Some(Origin {
            original,
            through_trimmed: true
        })
    );
}

/// As a batch makes it: the converted copy's entry is the trimmed copy's,
/// so it names the first original straight away; its folder says it was
/// made from the trimmed copy.
#[test]
fn a_converted_copy_of_a_trimmed_copy_leads_back_through_a_trimmed_copy() {
    let dir = Scratch::new("copy_origin_chain");
    let f = Folders::new(&dir);
    let original = f.demo("lennon.dem", b"HLDEMO\0\0 original");
    let trimmed = f.copy(&f.roots.trimmed, &original, "lennon_trimmed.dem");
    let converted = f.copy(&f.roots.converted, &trimmed, "lennon_trimmed_p48.dem");
    assert_eq!(
        f.origin(&converted),
        Some(Origin {
            original,
            through_trimmed: true
        })
    );
}

#[test]
fn a_copy_whose_entry_names_another_copy_is_followed_to_the_first_original() {
    let dir = Scratch::new("copy_origin_follow");
    let f = Folders::new(&dir);
    let original = f.demo("lennon.dem", b"HLDEMO\0\0 original");
    let trimmed = f.copy(&f.roots.trimmed, &original, "lennon_trimmed.dem");
    let converted = f.copy(&f.roots.converted, &trimmed, "lennon_trimmed_p48.dem");
    f.analysed_as(&converted, &trimmed);
    assert_eq!(
        f.origin(&converted),
        Some(Origin {
            original,
            through_trimmed: true
        })
    );
}

#[test]
fn a_copy_whose_entry_names_a_copy_that_leads_nowhere_names_nothing() {
    let dir = Scratch::new("copy_origin_dead_end");
    let f = Folders::new(&dir);
    let original = f.demo("lennon.dem", b"HLDEMO\0\0 original");
    let trimmed = f.copy(&f.roots.trimmed, &original, "lennon_trimmed.dem");
    let converted = f.copy(&f.roots.converted, &trimmed, "lennon_trimmed_p48.dem");
    f.analysed_as(&converted, &trimmed);
    // The trimmed copy's own entry is now its own: its original is lost.
    f.analysed_as(&trimmed, &trimmed);
    assert_eq!(f.origin(&converted), None, "never a copy as the original");
}

#[test]
fn copies_naming_each_other_end() {
    let dir = Scratch::new("copy_origin_loop");
    let f = Folders::new(&dir);
    let original = f.demo("a.dem", b"HLDEMO\0\0 original");
    let one = f.copy(&f.roots.converted, &original, "a_p48.dem");
    let two = f.copy(&f.roots.trimmed, &original, "a_trimmed.dem");
    f.analysed_as(&one, &two);
    f.analysed_as(&two, &one);
    assert_eq!(f.origin(&one), None);
}

#[test]
fn a_review_takes_only_a_chain_of_converted_copies() {
    let to = |through_trimmed| {
        Some(Origin {
            original: PathBuf::from("D:/demos/a.dem"),
            through_trimmed,
        })
    };
    assert_eq!(
        review_original(to(false)),
        Some(PathBuf::from("D:/demos/a.dem"))
    );
    assert_eq!(review_original(to(true)), None);
    assert_eq!(review_original(None), None);
}

#[test]
fn only_a_chain_through_a_trimmed_copy_is_kept_for_trimming() {
    let to = |through_trimmed| {
        Some(Origin {
            original: PathBuf::from("D:/demos/a.dem"),
            through_trimmed,
        })
    };
    assert_eq!(
        kept_for_trimming(&to(true)),
        Some(Path::new("D:/demos/a.dem"))
    );
    assert_eq!(kept_for_trimming(&to(false)), None);
    assert_eq!(kept_for_trimming(&None), None);
}

#[test]
fn a_request_names_the_original_when_there_is_one() {
    let found =
        |demo: &Path| (demo == Path::new("C:/c/a_p48.dem")).then(|| PathBuf::from("D:/a.dem"));
    assert_eq!(
        queued_demo(PathBuf::from("C:/c/a_p48.dem"), found),
        PathBuf::from("D:/a.dem")
    );
    assert_eq!(
        queued_demo(PathBuf::from("D:/b.dem"), found),
        PathBuf::from("D:/b.dem")
    );
}
