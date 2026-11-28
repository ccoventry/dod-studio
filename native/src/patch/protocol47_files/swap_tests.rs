use super::*;
use crate::patch::protocol47::tests_support::as_protocol_47;
use crate::test_support::Scratch;

fn p48() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .unwrap()
}

/// `dir/name` holding the fixture made protocol 47; returns its path and
/// both versions' bytes.
fn old_demo(dir: &Scratch, name: &str) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let new = p48();
    let old = as_protocol_47(&new);
    let path = dir.join(name);
    std::fs::write(&path, &old).unwrap();
    (path, old, new)
}

fn target<'a>(s: &'a Swapped) -> UndoTarget<'a> {
    UndoTarget {
        path: &s.path,
        kept: &s.kept,
        size_bytes: s.size_bytes,
        hash: &s.hash,
        twin: s.adopted_twin.as_deref(),
    }
}

/// Files in `dir`, sorted, for checking nothing else was left behind.
fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn a_demo_is_converted_under_its_name_and_the_original_kept_as_p47() {
    let dir = Scratch::new("p47_swap_basic");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    let s = convert_and_swap(&path, None).unwrap();
    assert_eq!(s.kept, dir.join("match_p47.dem"));
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
    assert_eq!(s.adopted_twin, None);
    assert_eq!(s.server_infos, 1);
    assert_eq!(
        (s.size_bytes, s.hash.clone()),
        (new.len() as u64, hash_text(&new))
    );
    // The recording's date stays, a second on, so caches see a new file.
    let after = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(after.duration_since(before).unwrap(), MODIFIED_LATER_BY);
    assert_eq!(listing(dir.path()), vec!["match.dem", "match_p47.dem"]);
}

#[test]
fn a_taken_p47_name_is_never_replaced() {
    let dir = Scratch::new("p47_swap_collision");
    let (path, old, _) = old_demo(&dir, "match.dem");
    std::fs::write(dir.join("match_p47.dem"), b"someone else's").unwrap();
    let s = convert_and_swap(&path, None).unwrap();
    assert_eq!(s.kept, dir.join("match_p47-2.dem"));
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
    assert_eq!(
        std::fs::read(dir.join("match_p47.dem")).unwrap(),
        b"someone else's"
    );
}

#[test]
fn a_failed_second_move_puts_the_original_back() {
    let dir = Scratch::new("p47_swap_restore");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let kept = keep_original(&path).unwrap();
    assert!(!path.exists());
    // A part file that is gone by the time it is moved: the move fails.
    let err = place_converted(&dir.join("gone.part"), &path, &kept, false).unwrap_err();
    assert!(matches!(
        err,
        SwapError::PlaceConverted { restored: true, .. }
    ));
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert!(!kept.exists());
}

#[test]
fn a_protocol_48_demo_and_one_without_a_server_info_are_skipped_unchanged() {
    let dir = Scratch::new("p47_swap_refused");
    let path = dir.join("new.dem");
    std::fs::write(&path, p48()).unwrap();
    assert!(matches!(
        convert_and_swap(&path, None),
        Err(SwapError::Convert(ConvertError::NotProtocol47 { .. }))
    ));
    let mut header_only = as_protocol_47(&p48());
    header_only.truncate(crate::patch::DEMO_HEADER_SIZE);
    let bare = dir.join("bare.dem");
    std::fs::write(&bare, &header_only).unwrap();
    assert!(matches!(
        convert_and_swap(&bare, None),
        Err(SwapError::Convert(ConvertError::NoServerInfo))
    ));
    assert_eq!(listing(dir.path()), vec!["bare.dem", "new.dem"]);
}

#[test]
fn a_read_only_demo_is_skipped_unchanged() {
    let dir = Scratch::new("p47_swap_read_only");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let mut perms = std::fs::metadata(&path).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&path, perms.clone()).unwrap();
    let result = convert_and_swap(&path, None);
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&path, perms).unwrap();
    assert!(matches!(result, Err(SwapError::ReadOnly)), "{result:?}");
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert_eq!(listing(dir.path()), vec!["match.dem"]);
}

#[cfg(windows)]
#[test]
fn a_demo_another_program_has_open_is_skipped_unchanged() {
    let dir = Scratch::new("p47_swap_in_use");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let held = std::fs::File::open(&path).unwrap();
    let result = convert_and_swap(&path, None);
    drop(held);
    assert!(matches!(result, Err(SwapError::InUse)), "{result:?}");
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert_eq!(listing(dir.path()), vec!["match.dem"]);
}

#[test]
fn a_twin_holding_exactly_the_conversion_is_adopted_without_a_write() {
    let dir = Scratch::new("p47_swap_twin");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let twin = dir.join("match_p48.dem");
    std::fs::write(&twin, &new).unwrap();
    let twin_modified = std::fs::metadata(&twin).unwrap().modified().unwrap();
    let s = convert_and_swap(&path, Some(&twin)).unwrap();
    assert_eq!(s.adopted_twin.as_deref(), Some(twin.as_path()));
    assert_eq!(listing(dir.path()), vec!["match.dem", "match_p47.dem"]);
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
    // The twin itself moved: its date is its own, not a new write's.
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        twin_modified
    );

    undo_swap(target(&s)).unwrap();
    assert_eq!(listing(dir.path()), vec!["match.dem", "match_p48.dem"]);
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert_eq!(std::fs::read(&twin).unwrap(), new);
}

#[test]
fn a_twin_that_differs_is_left_alone_and_the_demo_converted_anyway() {
    let dir = Scratch::new("p47_swap_twin_differs");
    let (path, _, new) = old_demo(&dir, "match.dem");
    let twin = dir.join("match_p48.dem");
    let mut other = new.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    std::fs::write(&twin, &other).unwrap();
    let s = convert_and_swap(&path, Some(&twin)).unwrap();
    assert_eq!(s.adopted_twin, None);
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&twin).unwrap(), other);
    assert_eq!(
        listing(dir.path()),
        vec!["match.dem", "match_p47.dem", "match_p48.dem"]
    );
}

/// A twin in another folder is never moved across: the demo is converted
/// anyway and the twin stays where it is.
#[test]
fn a_twin_in_another_folder_is_not_adopted() {
    let dir = Scratch::new("p47_swap_twin_elsewhere");
    let (path, _, new) = old_demo(&dir, "match.dem");
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let twin = dir.join("other").join("copy.dem");
    std::fs::write(&twin, &new).unwrap();
    let s = convert_and_swap(&path, Some(&twin)).unwrap();
    assert_eq!(s.adopted_twin, None);
    assert_eq!(std::fs::read(&twin).unwrap(), new);
    assert_eq!(std::fs::read(&path).unwrap(), new);
}

/// Any name beside it is adopted once its bytes match, and Undo gives that
/// name back.
#[test]
fn a_twin_under_any_name_beside_it_is_adopted() {
    let dir = Scratch::new("p47_swap_twin_any_name");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let twin = dir.join("fixed by hlae.dem");
    std::fs::write(&twin, &new).unwrap();
    let s = convert_and_swap(&path, Some(&twin)).unwrap();
    assert_eq!(s.adopted_twin.as_deref(), Some(twin.as_path()));
    undo_swap(target(&s)).unwrap();
    assert_eq!(std::fs::read(&twin).unwrap(), new);
    assert_eq!(std::fs::read(&path).unwrap(), old);
}

#[test]
fn undo_puts_the_original_back_and_removes_the_converted_demo() {
    let dir = Scratch::new("p47_swap_undo");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    let s = convert_and_swap(&path, None).unwrap();
    assert_eq!(undo_swap(target(&s)).unwrap(), Undone::default());
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(listing(dir.path()), vec!["match.dem"]);
}

#[test]
fn undo_refuses_a_converted_demo_that_changed_since() {
    let dir = Scratch::new("p47_swap_undo_changed");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None).unwrap();
    let mut edited = new.clone();
    edited[1000] ^= 0xff;
    std::fs::write(&path, &edited).unwrap();
    assert!(matches!(
        undo_swap(target(&s)),
        Err(UndoError::ConvertedChanged)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), edited);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
}

#[test]
fn undo_refuses_when_the_kept_original_is_gone_or_replaced() {
    let dir = Scratch::new("p47_swap_undo_kept");
    let (path, _, new) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None).unwrap();
    std::fs::write(&s.kept, &new).unwrap();
    assert!(matches!(undo_swap(target(&s)), Err(UndoError::KeptChanged)));
    std::fs::remove_file(&s.kept).unwrap();
    assert!(matches!(undo_swap(target(&s)), Err(UndoError::KeptGone)));
    assert_eq!(std::fs::read(&path).unwrap(), new);
}

#[test]
fn undo_of_a_twin_refuses_when_its_old_name_is_taken() {
    let dir = Scratch::new("p47_swap_undo_twin_taken");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let twin = dir.join("match_p48.dem");
    std::fs::write(&twin, &new).unwrap();
    let s = convert_and_swap(&path, Some(&twin)).unwrap();
    assert!(s.adopted_twin.is_some());
    std::fs::write(dir.join("match_p48.dem"), b"new file").unwrap();
    assert!(matches!(
        undo_swap(target(&s)),
        Err(UndoError::TwinNameTaken)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
}

#[test]
fn undo_of_a_moved_converted_demo_still_brings_the_original_back() {
    let dir = Scratch::new("p47_swap_undo_moved");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None).unwrap();
    std::fs::rename(&path, dir.join("elsewhere.dem")).unwrap();
    undo_swap(target(&s)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), old);
}

#[test]
fn a_kept_name_maps_back_to_its_partner() {
    let d = Path::new("C:\\demos");
    assert_eq!(partner_of_kept(&d.join("a_p47.dem")), Some(d.join("a.dem")));
    assert_eq!(
        partner_of_kept(&d.join("a_p47-12.dem")),
        Some(d.join("a.dem"))
    );
    assert_eq!(partner_of_kept(&d.join("a_p47-.dem")), None);
    assert_eq!(partner_of_kept(&d.join("a_p47x.dem")), None);
    assert_eq!(partner_of_kept(&d.join("_p47.dem")), None);
    assert_eq!(partner_of_kept(&d.join("a.dem")), None);
    assert_eq!(kept_name(&d.join("a.dem"), 1), Some(d.join("a_p47.dem")));
    assert_eq!(kept_name(&d.join("a.dem"), 3), Some(d.join("a_p47-3.dem")));
}

#[test]
fn only_the_protocol_bytes_may_differ() {
    let new = p48();
    let old = as_protocol_47(&new);
    assert!(is_converted_from(&old, &new, 1));
    assert!(!is_converted_from(&old, &new, 2));
    let mut extra = new.clone();
    extra[5000] ^= 1;
    assert!(!is_converted_from(&old, &extra, 1));
    assert!(!is_converted_from(&old, &new[..new.len() - 1], 1));
    assert!(!is_converted_from(&old, &old, 0));
}
