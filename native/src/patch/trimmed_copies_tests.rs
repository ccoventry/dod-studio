use super::*;
use crate::patch::entity_trim::Trimmed;
use crate::patch::settled_demo::NotSettled;
use crate::test_support::Scratch;

#[test]
fn a_copy_is_named_for_its_demo_key_and_target() {
    let dir = Scratch::new("trimmed_copy_path");
    let demo = dir.join("wsod25_grp3_h1_hltv.dem");
    std::fs::write(&demo, b"HLDEMO\0\0 some bytes").unwrap();
    let path = copy_path(&dir.join("root"), &demo, 256).unwrap();
    let key = crate::utils::demo_hasher::key_and_end_text(&demo).unwrap();
    assert_eq!(
        path,
        dir.join("root")
            .join(format!("v{TRIM_VERSION}-246-{key}"))
            .join("wsod25_grp3_h1_hltv_trimmed.dem")
    );
    assert_eq!(
        copy_path(&dir.join("root"), &dir.join("missing.dem"), 256),
        None
    );
}

#[test]
fn a_different_file_under_the_same_name_gets_its_own_copy() {
    let dir = Scratch::new("trimmed_copy_key");
    let demo = dir.join("a.dem");
    std::fs::write(&demo, b"HLDEMO\0\0 first").unwrap();
    let first = copy_path(&dir, &demo, 256).unwrap();
    std::fs::write(&demo, b"HLDEMO\0\0 second, longer").unwrap();
    assert_ne!(copy_path(&dir, &demo, 256).unwrap(), first);
    // The same size and start, damaged at its end.
    let mut bytes = vec![7u8; 100_000];
    std::fs::write(&demo, &bytes).unwrap();
    let whole = copy_path(&dir, &demo, 256).unwrap();
    bytes[99_999] = 1;
    std::fs::write(&demo, &bytes).unwrap();
    assert_ne!(copy_path(&dir, &demo, 256).unwrap(), whole);
}

#[test]
fn a_copy_made_with_the_same_map_is_reused() {
    let dir = Scratch::new("trimmed_copy_state_current");
    let copy = dir.join("key").join("a_trimmed.dem");
    save_copy(&copy, b"HLDEMO copy").unwrap();
    let tag = map_tag(Some(b"BSP v30"));
    save_map_marker(&copy, &tag);
    assert_eq!(copy_state(&copy, &tag), CopyState::Current);
}

#[test]
fn a_copy_is_made_again_when_its_map_changes_appears_or_goes() {
    let dir = Scratch::new("trimmed_copy_state_map");
    let copy = dir.join("key").join("a_trimmed.dem");
    save_copy(&copy, b"HLDEMO copy").unwrap();
    save_map_marker(&copy, &map_tag(Some(b"BSP v30")));
    assert_eq!(
        copy_state(&copy, &map_tag(Some(b"BSP v30, edited"))),
        CopyState::MadeWithAnotherMap
    );
    assert_eq!(
        copy_state(&copy, &map_tag(None)),
        CopyState::MadeWithAnotherMap
    );
    save_map_marker(&copy, &map_tag(None));
    assert_eq!(
        copy_state(&copy, &map_tag(Some(b"BSP v30"))),
        CopyState::MadeWithAnotherMap
    );
}

#[test]
fn a_copy_with_no_map_marker_is_made_again() {
    let dir = Scratch::new("trimmed_copy_state_unmarked");
    let copy = dir.join("key").join("a_trimmed.dem");
    assert_eq!(copy_state(&copy, NO_MAP_TAG), CopyState::Missing);
    save_copy(&copy, b"HLDEMO copy").unwrap();
    assert_eq!(copy_state(&copy, NO_MAP_TAG), CopyState::MadeWithAnotherMap);
}

#[test]
fn a_new_copy_gets_its_maps_marker() {
    let dir = Scratch::new("trimmed_copy_store");
    let copy = dir.join("key").join("a_trimmed.dem");
    let tag = map_tag(Some(b"BSP v30"));
    store_copy(&copy, b"HLDEMO copy", &tag).unwrap();
    assert_eq!(copy_state(&copy, &tag), CopyState::Current);
}

/// The game opens a demo with the C runtime's `fopen`, which shares it
/// for reading and writing but not deleting, so a rename can't replace it.
#[cfg(windows)]
#[test]
fn a_copy_the_game_holds_open_keeps_its_old_maps_marker() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
    let dir = Scratch::new("trimmed_copy_store_open");
    let copy = dir.join("key").join("a_trimmed.dem");
    let old_map = map_tag(Some(b"BSP v30"));
    let new_map = map_tag(Some(b"BSP v30, edited"));
    store_copy(&copy, b"HLDEMO old copy", &old_map).unwrap();
    let playing = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ_WRITE)
        .open(&copy)
        .unwrap();
    store_copy(&copy, b"HLDEMO new copy", &new_map).unwrap();
    drop(playing);
    assert_eq!(std::fs::read(&copy).unwrap(), b"HLDEMO old copy");
    assert_eq!(
        copy_state(&copy, &new_map),
        CopyState::MadeWithAnotherMap,
        "the old copy is made again next time, not reused with the new map"
    );
}

#[test]
fn a_copy_that_would_leave_its_drive_too_full_is_refused() {
    let folder = Path::new("C:/copies");
    let copy = 50 * 1024 * 1024;
    let enough = copy + crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
    assert_eq!(room_for(folder, Some(enough), copy), Ok(()));
    assert_eq!(
        room_for(folder, Some(enough - 1), copy),
        Err(TrimError::NoRoom {
            folder: folder.to_path_buf(),
            free_bytes: enough - 1,
            needed_bytes: copy,
        })
    );
    assert_eq!(room_for(folder, None, copy), Ok(()), "unknown: let through");
}

#[test]
fn reading_a_demo_with_no_known_peak_says_it_is_counting_not_copying() {
    assert_eq!(
        progress_of(false, Step::Reading(0.5)),
        Progress::Counting(0.5)
    );
    assert_eq!(
        progress_of(true, Step::Reading(0.5)),
        Progress::Reading(0.5)
    );
    assert_eq!(progress_of(false, Step::Writing), Progress::Writing);
    assert_eq!(
        progress_of(false, Step::Checking(0.2)),
        Progress::Checking(0.2)
    );
}

/// A copy of the CI fixture, and folders of the test's own.
struct Played {
    dir: Scratch,
    demo: PathBuf,
    folders: Folders,
}

impl Played {
    fn new(name: &str) -> Self {
        let dir = Scratch::new(format_args!("trimmed_copy_{name}"));
        let demo = dir.join("a.dem");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-fixtures/ci_fixture.dem");
        std::fs::copy(fixture, &demo).unwrap();
        let folders = Folders {
            copies: dir.join("copies"),
            counts: EntityCounts::at(&dir.join("counts")),
            analyzer: dir.join("cache"),
        };
        Self { dir, demo, folders }
    }

    /// Prepares the demo for an engine with `limit`: what plays, and
    /// whether the demo was read for it.
    fn prepare(&self, limit: u32) -> (Result<Playable, TrimError>, bool) {
        let (played, read, _) = self.prepare_listing(limit);
        (played, read)
    }

    /// [`prepare`](Self::prepare), and the list a caller checks at
    /// hand-over.
    fn prepare_listing(&self, limit: u32) -> (Result<Playable, TrimError>, bool, CheckedDemos) {
        let engine = Engine {
            limit,
            maps_dir: None,
        };
        let mut read = false;
        let mut originals = CheckedDemos::default();
        let played = prepare_playable_in(
            &self.folders,
            &self.demo,
            &engine,
            &mut originals,
            &|| false,
            &mut |_| read = true,
        );
        (played, read, originals)
    }

    /// The demo plays as it is, and a file put in its place afterwards is
    /// noticed at hand-over. `read`: whether it is read for that.
    fn plays_listed(&self, read: bool) {
        let (played, was_read, originals) = self.prepare_listing(256);
        assert_eq!((played, was_read), (Ok(Playable::Original), read));
        assert_eq!(originals.check_settled(), Ok(()));
        let mut other = std::fs::read(&self.demo).unwrap();
        other.push(0);
        std::fs::write(&self.demo, other).unwrap();
        assert_eq!(
            originals.check_settled(),
            Err((self.demo.as_path(), NotSettled::Changed))
        );
    }
}

/// #1962: with no analyzer cache entry at all.
#[test]
fn a_demo_under_the_limit_is_read_once_and_never_again() {
    let p = Played::new("counted_once");
    assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
    assert_eq!(p.prepare(256), (Ok(Playable::Original), false));
    assert_eq!(p.prepare(1024), (Ok(Playable::Original), false));
}

#[test]
fn a_demo_read_and_found_under_the_limit_is_checked_again_at_hand_over() {
    Played::new("listed_read").plays_listed(true);
}

#[test]
fn a_demo_with_a_known_count_is_checked_again_at_hand_over() {
    let p = Played::new("listed_known");
    assert_eq!(p.prepare(256).0, Ok(Playable::Original));
    p.plays_listed(false);
}

#[test]
fn a_damaged_demo_that_plays_is_checked_again_at_hand_over() {
    let p = Played::new("listed_damaged");
    p.damage();
    p.plays_listed(true);
}

/// The game opens Studio's copy, so what happens to the demo is no reason
/// to stop it.
#[test]
fn a_demo_that_plays_a_copy_or_is_refused_is_not_checked_at_hand_over() {
    let p = Played::new("not_listed");
    let (refused, _, of_refused) = p.prepare_listing(11);
    assert!(refused.is_err());
    let limit = FIXTURE_COUNT - 1;
    let path = copy_path(&p.folders.copies, &p.demo, limit).unwrap();
    store_copy(&path, b"HLDEMO a copy", NO_MAP_TAG).unwrap();
    let (played, _, of_copied) = p.prepare_listing(limit);
    assert_eq!(played, Ok(Playable::Copy { path, made: false }));
    std::fs::remove_file(&p.demo).unwrap();
    assert_eq!(of_refused.check_settled(), Ok(()));
    assert_eq!(of_copied.check_settled(), Ok(()));
}

/// The real count of the CI fixture.
const FIXTURE_COUNT: u32 = 94;
/// Where the CI fixture is cut to leave frames, but no snapshot.
const CUT_BEFORE_SNAPSHOTS: usize = 20_000;

impl Played {
    /// Every step reported while the demo is prepared for `limit`.
    fn steps(&self, limit: u32) -> Vec<Progress> {
        let engine = Engine {
            limit,
            maps_dir: None,
        };
        let mut steps = Vec::new();
        let played = prepare_playable_in(
            &self.folders,
            &self.demo,
            &engine,
            &mut CheckedDemos::default(),
            &|| false,
            &mut |s| steps.push(s),
        );
        assert_eq!(played, Ok(Playable::Original));
        steps
    }

    fn kept(&self) -> Option<u32> {
        self.folders.counts.find(&FileId::of(&self.demo)?)
    }

    /// Whether anything at all is under the counts' folder.
    fn keeps_nothing(&self) -> bool {
        !self.dir.join("counts").exists()
    }

    fn modified(&self) -> std::time::SystemTime {
        std::fs::metadata(&self.demo).unwrap().modified().unwrap()
    }

    /// Writes the demo with the modified time `at`.
    fn write(&self, bytes: &[u8], at: std::time::SystemTime) {
        std::fs::write(&self.demo, bytes).unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(&self.demo)
            .unwrap();
        file.set_modified(at).unwrap();
    }

    /// Its analyzer cache entry, saying `count`.
    fn analysed(&self, count: u32) {
        let mut analysis = analysis::Analysis::default();
        analysis.demo_info.peak_packet_entities = Some(count);
        let info = analysis::cache::FileInfo::of(&self.demo).unwrap();
        analysis::cache::store(
            &self.folders.analyzer,
            &self.demo,
            &analysis::cache::DemoRead::now(&self.demo, &info).unwrap(),
            &analysis,
        )
        .unwrap();
    }

    /// Cuts the demo off halfway: damaged, its first half readable.
    fn damage(&self) {
        let bytes = std::fs::read(&self.demo).unwrap();
        std::fs::write(&self.demo, &bytes[..bytes.len() / 2]).unwrap();
    }
}

#[test]
fn a_count_at_the_limit_plays_and_one_over_it_does_not() {
    let p = Played::new("boundary");
    assert_eq!(p.prepare(FIXTURE_COUNT).0, Ok(Playable::Original));
    assert_eq!(p.kept(), Some(FIXTURE_COUNT));
    assert_eq!(p.prepare(FIXTURE_COUNT), (Ok(Playable::Original), false));
    assert_ne!(p.prepare(FIXTURE_COUNT - 1).0, Ok(Playable::Original));
}

#[test]
fn a_demo_known_to_be_over_the_limit_is_never_played_as_it_is() {
    let p = Played::new("known_over");
    p.folders
        .counts
        .keep(&p.demo, FileId::of(&p.demo).as_ref(), FIXTURE_COUNT);
    let (played, read) = p.prepare(11);
    assert!(
        matches!(played, Err(TrimError::NotEnough { .. })),
        "{played:?}"
    );
    assert!(read);
}

/// The copy is under the limit; the demo it was made from isn't.
#[test]
fn a_trimmed_demo_keeps_its_own_count_not_its_copys() {
    let trimmed = Trimmed {
        bytes: Vec::new(),
        peak_before: 300,
        peak_after: 246,
        dropped: Vec::new(),
    };
    assert_eq!(counted(&Ok(Outcome::Trimmed(trimmed))), Some(300));
}

/// An entry's stamp is whole seconds, taken after the parse: it can be of
/// a file since replaced.
#[test]
fn an_analysis_never_says_a_demo_is_under_the_limit() {
    let p = Played::new("entry_under");
    p.analysed(5);
    assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
    assert_eq!(p.kept(), Some(FIXTURE_COUNT), "the file's, not the entry's");
    let p = Played::new("entry_wrongly_under");
    p.analysed(5);
    assert_ne!(p.prepare(11).0, Ok(Playable::Original));
}

/// "Over" only words the progress line; the read still decides.
#[test]
fn an_analysis_over_the_limit_is_believed_only_until_the_demo_is_read() {
    let p = Played::new("entry_over");
    p.analysed(300);
    let engine = Engine {
        limit: 256,
        maps_dir: None,
    };
    let mut steps = Vec::new();
    let played = prepare_playable_in(
        &p.folders,
        &p.demo,
        &engine,
        &mut CheckedDemos::default(),
        &|| false,
        &mut |s| steps.push(s),
    );
    assert_eq!(played, Ok(Playable::Original));
    assert!(steps.iter().all(|s| matches!(s, Progress::Reading(_))));
    assert_eq!(p.kept(), Some(FIXTURE_COUNT));
}

#[test]
fn a_demo_analysed_as_under_the_limit_is_said_to_be_checked_not_copied() {
    let p = Played::new("entry_under_words");
    p.analysed(5);
    let steps = p.steps(256);
    assert!(!steps.is_empty());
    assert!(
        steps.iter().all(|s| matches!(s, Progress::Counting(_))),
        "{steps:?}"
    );
}

/// What was read is of neither file: the one the game would open may be
/// over the limit.
#[test]
fn a_demo_that_changes_while_it_is_read_is_refused_and_keeps_no_count() {
    // Over the limit of the second engine, so "can't be trimmed" isn't
    // said of a file that isn't there any more either.
    for limit in [256, 11] {
        let p = Played::new("changed_while_read");
        let engine = Engine {
            limit,
            maps_dir: None,
        };
        let later = p.modified() + std::time::Duration::from_secs(5);
        let mut longer = std::fs::read(&p.demo).unwrap();
        longer.push(0);
        let played = prepare_playable_in(
            &p.folders,
            &p.demo,
            &engine,
            &mut CheckedDemos::default(),
            &|| false,
            &mut |_| p.write(&longer, later),
        );
        assert_eq!(played, Err(TrimError::NotSettled(NotSettled::Changed)));
        assert!(p.keeps_nothing(), "under neither file's name");
    }
}

/// A writer that paused, with the file looking whole: read for the first
/// time, and with its count known.
#[cfg(windows)]
#[test]
fn a_whole_demo_still_open_for_writing_is_refused_until_it_is_closed() {
    let p = Played::new("whole_being_written");
    let open = || std::fs::File::options().append(true).open(&p.demo).unwrap();
    let refused = Err(TrimError::NotSettled(NotSettled::BeingWritten));
    let writer = open();
    assert_eq!(p.prepare(256).0, refused);
    assert!(p.keeps_nothing());
    drop(writer);
    assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
    let _writer = open();
    assert_eq!(p.prepare(256), (refused, false));
}

/// A download that set its size first, then filled in under the same
/// modified time: the same name before and after. Half written, it reads as
/// a demo cut off where its zeros start (#2059), which plays up to there from
/// a copy, and its count is of that part only, so not kept.
#[test]
fn a_demo_whose_tail_is_not_written_yet_keeps_no_count() {
    let p = Played::new("tail_unwritten");
    let (whole, at) = (std::fs::read(&p.demo).unwrap(), p.modified());
    let mut half_written = whole.clone();
    half_written[whole.len() / 2..].fill(0);
    p.write(&half_written, at);
    let played = p.prepare(256).0;
    assert!(matches!(played, Ok(Playable::Copy { .. })), "{played:?}");
    assert!(p.keeps_nothing());
    p.write(&whole, at);
    assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
    assert_eq!(p.kept(), Some(FIXTURE_COUNT));
}

#[test]
fn a_damaged_demo_within_the_limit_plays_and_is_read_every_time() {
    let p = Played::new("damaged_under");
    p.damage();
    assert_eq!(p.prepare(FIXTURE_COUNT), (Ok(Playable::Original), true));
    assert!(p.keeps_nothing());
    assert_eq!(p.prepare(FIXTURE_COUNT), (Ok(Playable::Original), true));
}

/// A copy that stopped at full size (#2059): the game would read its zeros for
/// minutes, so it gets a copy without them, which a second play finds there.
#[test]
fn a_demo_that_ends_in_zeros_plays_from_a_copy_without_them() {
    let p = Played::new("zero_tail");
    let mut bytes = std::fs::read(&p.demo).unwrap();
    let half = bytes.len() / 2;
    bytes[half..].fill(0);
    std::fs::write(&p.demo, &bytes).unwrap();
    let (played, _, originals) = p.prepare_listing(FIXTURE_COUNT);
    let Ok(Playable::Copy { path, made: true }) = played else {
        panic!("{played:?}");
    };
    let copy = std::fs::read(&path).unwrap();
    assert!(copy.len() <= half && bytes.starts_with(&copy));
    std::fs::remove_file(&p.demo).unwrap();
    assert_eq!(originals.check_settled(), Ok(()), "only the copy plays");
    std::fs::write(&p.demo, &bytes).unwrap();
    let again = p.prepare(FIXTURE_COUNT).0;
    assert_eq!(again, Ok(Playable::Copy { path, made: false }));
    assert!(p.prepare(11).0.is_err(), "over the limit: still refused");
}

#[test]
fn a_damaged_demo_over_the_limit_before_its_damage_is_refused() {
    let p = Played::new("damaged_over");
    p.damage();
    let (played, _) = p.prepare(FIXTURE_COUNT - 1);
    assert!(
        matches!(
            played,
            Err(TrimError::DamagedOver {
                peak: FIXTURE_COUNT,
                ..
            })
        ),
        "{played:?}"
    );
    assert!(p.keeps_nothing());
}

/// Still being copied: it reads as damaged, but it isn't the same file
/// after the second read.
#[test]
fn a_damaged_demo_that_changes_between_its_two_reads_is_refused() {
    let p = Played::new("damaged_changed");
    p.damage();
    let engine = Engine {
        limit: 256,
        maps_dir: None,
    };
    let (bytes, later) = (
        std::fs::read(&p.demo).unwrap(),
        p.modified() + std::time::Duration::from_secs(5),
    );
    // `cancel` is asked once between the two reads.
    let between_reads = || {
        p.write(&bytes, later);
        false
    };
    let played = prepare_playable_in(
        &p.folders,
        &p.demo,
        &engine,
        &mut CheckedDemos::default(),
        &between_reads,
        &mut |_| {},
    );
    assert_eq!(played, Err(TrimError::NotSettled(NotSettled::Changed)));
}

/// A copy whose writer pauses is cut short at that moment, and the same
/// file before and after both reads.
#[cfg(windows)]
#[test]
fn a_cut_off_demo_still_open_for_writing_is_not_taken_as_damaged() {
    let p = Played::new("damaged_being_written");
    p.damage();
    let writer = std::fs::File::options().append(true).open(&p.demo).unwrap();
    assert_eq!(
        p.prepare(256).0,
        Err(TrimError::NotSettled(NotSettled::BeingWritten))
    );
    drop(writer);
    assert_eq!(p.prepare(256).0, Ok(Playable::Original));
}

#[cfg(windows)]
#[test]
fn a_writer_that_opens_a_damaged_demo_between_its_two_reads_is_noticed() {
    let p = Played::new("damaged_writer_between");
    p.damage();
    let engine = Engine {
        limit: 256,
        maps_dir: None,
    };
    let writer = std::cell::RefCell::new(None);
    // `cancel` is asked once between the two reads.
    let between_reads = || {
        *writer.borrow_mut() = std::fs::File::options().append(true).open(&p.demo).ok();
        false
    };
    let played = prepare_playable_in(
        &p.folders,
        &p.demo,
        &engine,
        &mut CheckedDemos::default(),
        &between_reads,
        &mut |_| {},
    );
    assert!(writer.borrow().is_some());
    assert_eq!(played, Err(TrimError::NotSettled(NotSettled::BeingWritten)));
}

#[test]
fn a_demo_damaged_before_its_first_snapshot_is_refused() {
    let p = Played::new("damaged_at_once");
    let bytes = std::fs::read(&p.demo).unwrap();
    std::fs::write(&p.demo, &bytes[..CUT_BEFORE_SNAPSHOTS]).unwrap();
    let info = analysis::Analysis::try_from_bytes_decoding(
        &bytes[..CUT_BEFORE_SNAPSHOTS],
        analysis::Sounds::Skip,
        |_, _| (),
    )
    .unwrap()
    .demo_info;
    assert!(info.damage.is_some(), "damaged, with nothing counted");
    assert_eq!(info.peak_packet_entities, Some(0));
    let (played, _) = p.prepare(256);
    assert!(
        matches!(played, Err(TrimError::Unreadable(_))),
        "{played:?}"
    );
}

/// The second read isn't the first one starting over.
#[test]
fn a_damaged_demos_second_read_has_a_step_of_its_own() {
    let p = Played::new("damaged_steps");
    p.damage();
    let steps = p.steps(256);
    let second = steps
        .iter()
        .position(|s| matches!(s, Progress::CountingReadable(_)))
        .expect("read again");
    assert!(
        steps[second..]
            .iter()
            .all(|s| matches!(s, Progress::CountingReadable(_))),
        "{steps:?}"
    );
}

#[test]
fn a_demo_replaced_under_the_same_name_is_read_again() {
    let p = Played::new("replaced");
    assert!(p.prepare(256).1);
    let mut bytes = std::fs::read(&p.demo).unwrap();
    bytes.push(0);
    std::fs::write(&p.demo, bytes).unwrap();
    assert!(p.prepare(256).1);
}

#[test]
fn a_damaged_count_is_made_again_and_the_demo_still_plays() {
    let p = Played::new("damaged_count");
    assert!(p.prepare(256).0.is_ok());
    let counts = std::fs::read_dir(p.dir.join("counts").join("v1")).unwrap();
    for file in counts.flatten().filter(|f| f.path().is_file()) {
        std::fs::write(file.path(), b"5").unwrap();
    }
    assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
    assert_eq!(p.prepare(256), (Ok(Playable::Original), false));
}

/// Too many entities for one engine, and fine on the other: the count
/// made for the first answers for the second.
#[test]
fn a_demo_that_cannot_be_trimmed_keeps_its_count_for_the_other_engine() {
    let p = Played::new("not_enough");
    let (played, read) = p.prepare(11);
    assert!(
        matches!(played, Err(TrimError::NotEnough { .. })),
        "{played:?}"
    );
    assert!(read);
    assert_eq!(p.prepare(1024), (Ok(Playable::Original), false));
}

#[test]
fn the_engine_is_named_by_its_limit() {
    let pre = Engine {
        limit: 256,
        maps_dir: None,
    };
    let anniversary = Engine {
        limit: 1024,
        maps_dir: None,
    };
    assert_eq!(pre.name(), "pre-Anniversary");
    assert_eq!(anniversary.name(), "25th Anniversary");
}
