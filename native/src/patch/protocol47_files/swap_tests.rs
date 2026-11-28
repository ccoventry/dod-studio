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

/// A record that always saves.
fn no_record(_: Intent<'_>) -> std::io::Result<()> {
    Ok(())
}

fn no_undo_record(_: Option<&Path>) -> std::io::Result<()> {
    Ok(())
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
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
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
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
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
    let kept = kept_name(&path, 1).unwrap();
    move_no_replace(&path, &kept).unwrap();
    assert!(!path.exists());
    // A part file that is gone by the time it is moved: the move fails.
    let err = place_converted(&Source::Part(dir.join("gone.part")), &path, &kept).unwrap_err();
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
        convert_and_swap(&path, None, &mut no_record),
        Err(SwapError::Convert(ConvertError::NotProtocol47 { .. }))
    ));
    let mut header_only = as_protocol_47(&p48());
    header_only.truncate(crate::patch::DEMO_HEADER_SIZE);
    let bare = dir.join("bare.dem");
    std::fs::write(&bare, &header_only).unwrap();
    assert!(matches!(
        convert_and_swap(&bare, None, &mut no_record),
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
    let result = convert_and_swap(&path, None, &mut no_record);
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
    let result = convert_and_swap(&path, None, &mut no_record);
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
    let s = convert_and_swap(&path, Some(&twin), &mut no_record).unwrap();
    assert_eq!(s.adopted_twin.as_deref(), Some(twin.as_path()));
    assert_eq!(listing(dir.path()), vec!["match.dem", "match_p47.dem"]);
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
    // The twin itself moved: its date is its own, not a new write's.
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        twin_modified
    );

    undo_swap(target(&s), &mut no_undo_record).unwrap();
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
    let s = convert_and_swap(&path, Some(&twin), &mut no_record).unwrap();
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
    let s = convert_and_swap(&path, Some(&twin), &mut no_record).unwrap();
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
    let s = convert_and_swap(&path, Some(&twin), &mut no_record).unwrap();
    assert_eq!(s.adopted_twin.as_deref(), Some(twin.as_path()));
    undo_swap(target(&s), &mut no_undo_record).unwrap();
    assert_eq!(std::fs::read(&twin).unwrap(), new);
    assert_eq!(std::fs::read(&path).unwrap(), old);
}

#[test]
fn undo_puts_the_original_back_and_removes_the_converted_demo() {
    let dir = Scratch::new("p47_swap_undo");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    assert_eq!(
        undo_swap(target(&s), &mut no_undo_record).unwrap().leftover,
        None
    );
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
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    let mut edited = new.clone();
    edited[1000] ^= 0xff;
    std::fs::write(&path, &edited).unwrap();
    assert!(matches!(
        undo_swap(target(&s), &mut no_undo_record),
        Err(UndoError::ConvertedChanged)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), edited);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
}

#[test]
fn undo_refuses_when_the_kept_original_is_gone_or_replaced() {
    let dir = Scratch::new("p47_swap_undo_kept");
    let (path, _, new) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    std::fs::write(&s.kept, &new).unwrap();
    assert!(matches!(
        undo_swap(target(&s), &mut no_undo_record),
        Err(UndoError::KeptChanged)
    ));
    std::fs::remove_file(&s.kept).unwrap();
    assert!(matches!(
        undo_swap(target(&s), &mut no_undo_record),
        Err(UndoError::KeptGone)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), new);
}

#[test]
fn undo_of_a_twin_refuses_when_its_old_name_is_taken() {
    let dir = Scratch::new("p47_swap_undo_twin_taken");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let twin = dir.join("match_p48.dem");
    std::fs::write(&twin, &new).unwrap();
    let s = convert_and_swap(&path, Some(&twin), &mut no_record).unwrap();
    assert!(s.adopted_twin.is_some());
    std::fs::write(dir.join("match_p48.dem"), b"new file").unwrap();
    assert!(matches!(
        undo_swap(target(&s), &mut no_undo_record),
        Err(UndoError::TwinNameTaken)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&s.kept).unwrap(), old);
}

#[test]
fn undo_of_a_moved_converted_demo_still_brings_the_original_back() {
    let dir = Scratch::new("p47_swap_undo_moved");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    std::fs::rename(&path, dir.join("elsewhere.dem")).unwrap();
    undo_swap(target(&s), &mut no_undo_record).unwrap();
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

/// The record is written before the first rename: when it is called, the
/// original is still under its name and the part file holds the conversion.
#[test]
fn the_step_is_recorded_before_anything_moves() {
    let dir = Scratch::new("p47_swap_intent");
    let (path, old, new) = old_demo(&dir, "match.dem");
    let mut seen = Vec::new();
    let s = convert_and_swap(&path, None, &mut |intent| {
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert!(!intent.kept.exists());
        let Source::Part(part) = intent.source else {
            panic!("a part file");
        };
        assert_eq!(std::fs::read(part).unwrap(), new);
        seen.push(intent.kept.to_path_buf());
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, vec![s.kept.clone()]);
}

/// A record that can't be saved stops the conversion before any rename,
/// and its part file is removed.
#[test]
fn a_record_that_cannot_be_saved_moves_nothing() {
    let dir = Scratch::new("p47_swap_no_record");
    let (path, old, _) = old_demo(&dir, "match.dem");
    let result = convert_and_swap(&path, None, &mut |_| {
        Err(std::io::Error::other("disk full"))
    });
    assert!(matches!(result, Err(SwapError::Record(_))), "{result:?}");
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert_eq!(listing(dir.path()), vec!["match.dem"]);
}

/// A copy that reads back other bytes, or bytes that change more than the
/// protocol, is never renamed into place.
#[test]
fn a_part_file_that_reads_back_wrong_is_refused() {
    let new = p48();
    let old = as_protocol_47(&new);
    assert!(read_back_matches(&old, &new, &new, 1));
    let mut short = new.clone();
    short.pop();
    assert!(!read_back_matches(&old, &new, &short, 1));
    let mut flipped = new.clone();
    flipped[4000] ^= 1;
    assert!(!read_back_matches(&old, &new, &flipped, 1));
}

/// Undo checks the kept file is the original, not merely a protocol-47
/// demo: another recording put at the `_p47` name is left alone.
#[test]
fn undo_refuses_a_kept_file_replaced_by_another_recording() {
    let dir = Scratch::new("p47_swap_undo_replaced");
    let (path, _, new) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    let mut other = new.clone();
    let last = other.len() - 1;
    other[last] ^= 0x5a;
    let other47 = as_protocol_47(&other);
    std::fs::write(&s.kept, &other47).unwrap();
    assert!(matches!(
        undo_swap(target(&s), &mut no_undo_record),
        Err(UndoError::KeptChanged)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), new);
    assert_eq!(std::fs::read(&s.kept).unwrap(), other47);
}

/// A folder that is not there (a drive unplugged) is not a kept original
/// gone: Undo refuses for now and the refusal is not final.
#[test]
fn undo_with_the_folder_away_is_tried_again_later() {
    let dir = Scratch::new("p47_swap_undo_away");
    std::fs::create_dir_all(dir.join("drive")).unwrap();
    let path = dir.join("drive").join("match.dem");
    std::fs::write(&path, as_protocol_47(&p48())).unwrap();
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    std::fs::rename(dir.join("drive"), dir.join("unplugged")).unwrap();
    let err = undo_swap(target(&s), &mut no_undo_record).unwrap_err();
    assert!(matches!(err, UndoError::FolderMissing), "{err:?}");
    assert!(!err.is_final());
    std::fs::rename(dir.join("unplugged"), dir.join("drive")).unwrap();
    undo_swap(target(&s), &mut no_undo_record).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), as_protocol_47(&p48()));
}

/// Undo records where the converted demo goes aside before it moves it.
#[test]
fn undo_records_the_aside_name_before_it_moves() {
    let dir = Scratch::new("p47_swap_undo_intent");
    let (path, _, new) = old_demo(&dir, "match.dem");
    let s = convert_and_swap(&path, None, &mut no_record).unwrap();
    let mut asides = Vec::new();
    undo_swap(target(&s), &mut |aside| {
        assert_eq!(std::fs::read(&path).unwrap(), new);
        asides.push(aside.map(Path::to_path_buf));
        Ok(())
    })
    .unwrap();
    assert_eq!(asides.len(), 1);
    let aside = asides[0].clone().unwrap();
    assert!(aside.to_string_lossy().ends_with(ASIDE_SUFFIX));
    assert!(!aside.exists());
}
