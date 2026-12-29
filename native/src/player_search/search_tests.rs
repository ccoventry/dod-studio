use super::*;
use crate::test_support::Scratch;

const ALL_KINDS: [MatchKind; 3] = [MatchKind::Recorded, MatchKind::InHltv, MatchKind::InPov];

/// A folder holding `ci_fixture.dem`, a copy of it under another name in a
/// subfolder, and a `.dem` that is not a demo.
fn library(tag: &str) -> Scratch {
    let dir = Scratch::new(tag);
    let fixture = crate::test_support::ci_fixture();
    std::fs::write(dir.path().join("fixture.dem"), &fixture).unwrap();
    std::fs::create_dir_all(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub").join("renamed copy.dem"), &fixture).unwrap();
    std::fs::write(dir.path().join("broken.dem"), b"not a demo at all").unwrap();
    dir
}

fn fixture_roster() -> Roster {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    roster::read_roster(Path::new(path), &AtomicBool::new(false)).unwrap()
}

fn request(folder: &Path, query: PlayerQuery, kinds: &[MatchKind]) -> SearchRequest {
    SearchRequest {
        folders: vec![folder.to_path_buf()],
        query,
        kinds: kinds.to_vec(),
        read_cloud_only: false,
    }
}

fn recorder_query() -> PlayerQuery {
    PlayerQuery::SteamId(
        fixture_roster()
            .recorder()
            .unwrap()
            .steam_id
            .clone()
            .unwrap(),
    )
}

fn run(request: &SearchRequest, cache: &Path) -> SearchOutcome {
    search(request, cache, &AtomicBool::new(false), &|_| {})
}

#[test]
fn the_recorders_pov_demo_is_found_once_with_its_copy_named() {
    let dir = library("player_search_found");
    let cache = dir.path().join("cache").join("player_search.json");

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!(outcome.demos_found, 3);
    assert_eq!(outcome.copies_skipped, 1);
    assert_eq!(outcome.unreadable, 1);
    assert!(outcome.unreadable_examples[0].ends_with("broken.dem"));
    assert_eq!(outcome.matches.len(), 1);
    let found = &outcome.matches[0];
    assert_eq!(found.kind, MatchKind::Recorded);
    assert_eq!(found.demo_type, DemoType::Pov);
    assert_eq!(found.map, "dod_anzio");
    assert!(found.path.ends_with("fixture.dem"));
    assert_eq!(found.copies.len(), 1);
    assert!(found.copies[0].ends_with("renamed copy.dem"));
    let fixture = crate::test_support::ci_fixture();
    let expected_key = crate::utils::demo_hasher::key_text(
        crate::utils::demo_hasher::demo_key_of_head(&fixture, fixture.len() as u64),
    );
    assert_eq!(found.key, expected_key, "the key projects save as file_key");
}

#[test]
fn a_test_made_copy_is_left_out_and_counted() {
    let dir = library("player_search_test_made");
    let fixture = crate::test_support::ci_fixture();
    std::fs::write(dir.path().join("dstest_fixture.dem"), &fixture).unwrap();
    let cache = dir.path().join("cache").join("player_search.json");

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!(outcome.test_demos, 1);
    assert_eq!(outcome.demos_found, 3);
    assert_eq!(outcome.matches.len(), 1);
    assert_eq!(outcome.matches[0].copies.len(), 1);
}

#[test]
fn a_picked_test_folder_is_searched_beside_the_folder_around_it() {
    let dir = library("player_search_test_folder");
    let tests = dir.path().join("dstest");
    std::fs::create_dir_all(&tests).unwrap();
    std::fs::write(tests.join("a.dem"), crate::test_support::ci_fixture()).unwrap();
    let cache = dir.path().join("cache").join("player_search.json");
    let mut both = request(dir.path(), recorder_query(), &ALL_KINDS);
    // In another letter case, as a typed or saved path can be: the walk then
    // reaches the demo by two spellings.
    both.folders.push(dir.path().join("DSTEST"));

    let outcome = run(&both, &cache);

    assert_eq!(outcome.test_demos, 0);
    assert_eq!(outcome.demos_found, 4);
}

#[test]
fn a_second_search_reads_no_demo() {
    let dir = library("player_search_warm");
    let cache = dir.path().join("cache").join("player_search.json");
    let first = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    assert_eq!((first.read_now, first.from_cache), (1, 0));

    let second = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!((second.read_now, second.from_cache), (0, 1));
    assert_eq!(second.matches, first.matches);
}

#[test]
fn a_cache_from_before_paths_were_kept_gets_them_at_the_next_search() {
    let dir = library("player_search_spelling");
    let cache = dir.path().join("cache").join("player_search.json");
    let asked = request(dir.path(), recorder_query(), &ALL_KINDS);
    run(&asked, &cache);
    let read = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&cache).unwrap());
    let now = read().unwrap();
    let mut older = now.clone();
    for file in older["files"].as_object_mut().unwrap().values_mut() {
        assert!(file.as_object_mut().unwrap().remove("path").is_some());
    }
    std::fs::write(&cache, older.to_string()).unwrap();

    let outcome = run(&asked, &cache);

    assert_eq!(outcome.read_now, 0);
    assert_eq!(read().unwrap(), now);
}

#[test]
fn only_the_kinds_asked_for_are_listed() {
    let dir = library("player_search_kinds");
    let cache = dir.path().join("cache").join("player_search.json");
    let roster = fixture_roster();
    let bot = roster.players.iter().find(|p| !p.recorder).unwrap();
    // Searched by the first name it had, listed by its last (the fixture's
    // Gefr. Doll was renamed Cpl. Preddy).
    let (first_name, last_name) = (bot.names[0].clone(), bot.names.last().unwrap().clone());
    let by_bot = |kinds: &[MatchKind]| {
        run(
            &request(dir.path(), PlayerQuery::Name(first_name.clone()), kinds),
            &cache,
        )
    };

    assert!(
        by_bot(&[MatchKind::Recorded, MatchKind::InHltv])
            .matches
            .is_empty()
    );
    let in_pov = by_bot(&[MatchKind::InPov]);
    assert_eq!(in_pov.matches.len(), 1, "{in_pov:?}");
    assert_eq!(in_pov.matches[0].kind, MatchKind::InPov);
    assert_eq!(in_pov.matches[0].player_name, last_name);
}

#[test]
fn a_cancelled_search_reads_nothing_and_says_so() {
    let dir = library("player_search_cancel");
    let cache = dir.path().join("cache").join("player_search.json");

    let outcome = search(
        &request(dir.path(), recorder_query(), &ALL_KINDS),
        &cache,
        &AtomicBool::new(true),
        &|_| {},
    );

    assert!(outcome.cancelled);
    assert_eq!(outcome.read_now, 0);
    assert!(outcome.matches.is_empty());
}

#[test]
fn reading_reports_the_bytes_it_will_read() {
    let dir = library("player_search_progress");
    let cache = dir.path().join("cache").join("player_search.json");
    let reports = Mutex::new(Vec::new());

    search(
        &request(dir.path(), recorder_query(), &ALL_KINDS),
        &cache,
        &AtomicBool::new(false),
        &|p| lock_or_recover(&reports).push(p.clone()),
    );

    let reports = reports.into_inner().unwrap();
    let steps: Vec<SearchStep> = reports.iter().map(|r| r.step).collect();
    assert_eq!(steps.first(), Some(&SearchStep::Listing));
    let reading = reports
        .iter()
        .find(|r| r.step == SearchStep::Reading)
        .unwrap();
    // One read for the demo and its copy, and one for broken.dem, which has
    // a key like any file but no roster.
    assert_eq!(reading.total, 2);
    let broken = "not a demo at all".len() as u64;
    assert_eq!(
        reading.bytes_total,
        crate::test_support::ci_fixture().len() as u64 + broken
    );
}

#[test]
fn a_demo_moved_out_of_a_searched_folder_is_forgotten() {
    let dir = library("player_search_moved");
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    std::fs::remove_file(dir.path().join("sub").join("renamed copy.dem")).unwrap();

    let after = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert!(after.matches[0].copies.is_empty());
    let text = std::fs::read_to_string(&cache).unwrap();
    assert!(
        !text.contains("renamed copy"),
        "the moved demo's entry is gone"
    );
}

#[test]
fn a_folder_missing_at_search_time_keeps_its_cache_and_is_named() {
    let dir = Scratch::new("player_search_missing_folder");
    let lib = dir.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("fixture.dem"), crate::test_support::ci_fixture()).unwrap();
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(&lib, recorder_query(), &ALL_KINDS), &cache);
    // An unplugged drive, or a renamed folder.
    std::fs::rename(&lib, dir.path().join("lib away")).unwrap();

    let away = run(&request(&lib, recorder_query(), &ALL_KINDS), &cache);
    std::fs::rename(dir.path().join("lib away"), &lib).unwrap();
    let back = run(&request(&lib, recorder_query(), &ALL_KINDS), &cache);

    assert_eq!(away.folders_not_found, vec![lib.display().to_string()]);
    assert_eq!(away.demos_found, 0);
    assert_eq!(
        (back.read_now, back.from_cache),
        (0, 1),
        "the folder's cache entries were kept"
    );
    assert!(back.folders_not_found.is_empty());
}

#[test]
fn a_cancelled_search_forgets_nothing() {
    let dir = library("player_search_cancel_keeps");
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    let before = std::fs::read_to_string(&cache).unwrap();
    // Gone, so only the cancel keeps its entry.
    std::fs::remove_file(dir.path().join("sub").join("renamed copy.dem")).unwrap();
    let cancel = AtomicBool::new(false);

    let outcome = search(
        &request(dir.path(), recorder_query(), &ALL_KINDS),
        &cache,
        &cancel,
        &|p| {
            if p.step == SearchStep::Listing {
                cancel.store(true, Ordering::Release);
            }
        },
    );

    assert!(outcome.cancelled);
    assert_eq!(std::fs::read_to_string(&cache).unwrap(), before);
}

#[test]
fn progress_reports_are_throttled() {
    let count = AtomicUsize::new(0);
    let on_progress = |_: &SearchProgress| {
        count.fetch_add(1, Ordering::Relaxed);
    };
    let reporter = Reporter::new(&on_progress);

    reporter.begin(SearchStep::Keying, 1000, 0);
    for _ in 0..1000 {
        reporter.update(|s| s.done += 1);
    }

    // begin's report and at most a couple more; a slow test machine gets
    // some slack, not one report per update.
    let reports = count.load(Ordering::Relaxed);
    assert!(reports <= 5, "{reports} reports for 1000 updates");
}

/// A run over a scratch cache, for testing one stage.
fn stage_run<'a>(
    cancel: &'a AtomicBool,
    on_progress: &'a (dyn Fn(&SearchProgress) + Sync),
    read_cloud_only: bool,
    online_only: &'a (dyn Fn(&Path) -> bool + Sync),
) -> SearchRun<'a> {
    SearchRun {
        cache: RosterCache::default(),
        cancel,
        reporter: Reporter::new(on_progress),
        outcome: SearchOutcome::default(),
        read_cloud_only,
        online_only,
    }
}

#[test]
fn the_keying_bar_reaches_its_total_when_a_file_cannot_be_read() {
    let dir = Scratch::new("player_search_keying_total");
    let reports = Mutex::new(Vec::new());
    let on_progress = |p: &SearchProgress| lock_or_recover(&reports).push(p.clone());
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &on_progress, false, &|_| false);

    // Listed, then gone before it was keyed.
    run.key_demos(&[dir.path().join("gone.dem")]);

    assert_eq!(run.outcome.unreadable, 1);
    let last = lock_or_recover(&reports).last().cloned().unwrap();
    assert_eq!(
        (last.step, last.done, last.total),
        (SearchStep::Keying, 1, 1)
    );
}

/// The fixture as a cloud-only copy and `broken.dem` as a local copy of one
/// demo (same key), so which copy was read shows in `read_now`.
fn cloud_and_local(dir: &Scratch) -> (Keyed, Keyed) {
    let cloud = dir.path().join("a cloud.dem");
    let local = dir.path().join("b local.dem");
    std::fs::write(&cloud, crate::test_support::ci_fixture()).unwrap();
    std::fs::write(&local, b"not a demo at all").unwrap();
    let keyed = |path: PathBuf| Keyed {
        path,
        key: "k".to_string(),
        size: 1,
        zeros_from: None,
    };
    (keyed(cloud), keyed(local))
}

fn is_cloud(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().contains("cloud"))
}

#[test]
fn a_roster_is_read_from_a_local_copy_never_a_cloud_one() {
    let dir = Scratch::new("player_search_cloud_copy");
    let (cloud, local) = cloud_and_local(&dir);
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&cloud, &local])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &is_cloud);

    run.read_missing_rosters(&groups);

    // The cloud copy, first by path and readable, was left alone; the local
    // one was tried and isn't a demo.
    assert_eq!((run.outcome.read_now, run.outcome.unreadable), (0, 1));
}

#[test]
fn a_demo_only_in_the_cloud_is_counted_not_read() {
    let dir = Scratch::new("player_search_all_cloud");
    let (cloud, _) = cloud_and_local(&dir);
    let other_cloud = Keyed {
        path: dir.path().join("c cloud copy.dem"),
        key: "k".to_string(),
        size: 1,
        zeros_from: None,
    };
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&cloud, &other_cloud])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &is_cloud);

    run.read_missing_rosters(&groups);

    // Files, as Keying counts them, so one demo is never counted twice.
    assert_eq!((run.outcome.read_now, run.outcome.in_cloud), (0, 2));
}

#[test]
fn with_cloud_reading_allowed_the_local_copy_is_still_tried_first() {
    let dir = Scratch::new("player_search_cloud_allowed");
    let (cloud, local) = cloud_and_local(&dir);
    let copies = [&cloud, &local];

    let order = copies_to_read(&copies, true, &is_cloud);

    assert_eq!(order.len(), 2);
    assert_eq!(order[0].path, local.path);
    assert!(copies_to_read(&copies, false, &is_cloud).len() == 1);
}

#[test]
fn a_folder_that_cannot_be_listed_or_is_a_file_is_not_searched() {
    let folders = [
        PathBuf::from(r"C:\demos"),
        PathBuf::from(r"C:\locked"),
        PathBuf::from(r"C:\a file.dem"),
    ];

    let (walked, not_searched) = usable_roots(&folders, |f| f.ends_with("demos"));

    assert_eq!(walked, vec![PathBuf::from(r"C:\demos")]);
    assert_eq!(
        not_searched,
        vec![PathBuf::from(r"C:\locked"), PathBuf::from(r"C:\a file.dem")]
    );
}

/// A cache file in the version 1 layout: what a build from before the map
/// list wrote, its roster without `maps` and `maps_read`.
fn write_version_1_cache(file: &Path, keyed_path: &Path, stamp: hl_demo_auditor::Stamp, key: &str) {
    let mut roster = serde_json::to_value(fixture_roster()).unwrap();
    let fields = roster.as_object_mut().unwrap();
    fields.remove("maps");
    fields.remove("maps_read");
    let files = serde_json::json!({
        hl_demo_auditor::comparable_path(keyed_path): {
            "size": stamp.size, "modified_ns": stamp.modified_ns, "key": key,
        }
    });
    let disk = serde_json::json!({ "version": 1, "files": files, "rosters": { key: roster } });
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, serde_json::to_vec(&disk).unwrap()).unwrap();
}

#[test]
fn a_version_1_cache_keeps_its_keys_and_reads_its_demos_again_for_their_maps() {
    let dir = library("player_search_v1");
    let cache = dir.path().join("cache").join("player_search.json");
    let demo = dir.path().join("fixture.dem");
    let stamp = hl_demo_auditor::stamp(&demo).unwrap();
    let fixture = crate::test_support::ci_fixture();
    let key = crate::utils::demo_hasher::key_text(crate::utils::demo_hasher::demo_key_of_head(
        &fixture,
        fixture.len() as u64,
    ));
    write_version_1_cache(&cache, &demo, stamp, &key);
    assert_eq!(
        RosterCache::load(&cache).key_of(&demo, stamp),
        Some((key.as_str(), None))
    );

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    // The roster lacked its maps, so the demo was read again; its match now has them.
    assert_eq!(outcome.read_now, 1);
    assert_eq!(outcome.matches[0].maps, ["dod_anzio"]);
    // Read once, it is not read again.
    let again = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    assert_eq!(again.read_now, 0);
}

#[test]
fn a_cloud_only_version_1_roster_is_still_listed_and_not_counted_as_in_the_cloud() {
    let dir = Scratch::new("player_search_v1_cloud");
    let (cloud, _) = cloud_and_local(&dir);
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&cloud])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &is_cloud);
    let mut old = fixture_roster();
    old.maps.clear();
    old.maps_read = false;
    run.cache.put_roster("k", old);

    run.read_missing_rosters(&groups);

    assert_eq!(
        (
            run.outcome.read_now,
            run.outcome.in_cloud,
            run.outcome.from_cache
        ),
        (0, 0, 1)
    );
    assert!(run.cache.roster("k").is_some());
}

#[test]
fn a_version_1_roster_that_cannot_be_read_again_is_still_listed_and_not_unreadable() {
    let dir = Scratch::new("player_search_v1_unreadable");
    let (_, local) = cloud_and_local(&dir);
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&local])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &is_cloud);
    let mut old = fixture_roster();
    old.maps.clear();
    old.maps_read = false;
    run.cache.put_roster("k", old);

    run.read_missing_rosters(&groups);

    assert_eq!(
        (
            run.outcome.read_now,
            run.outcome.unreadable,
            run.outcome.from_cache
        ),
        (0, 0, 1)
    );
    assert!(run.cache.roster("k").is_some_and(|r| !r.maps_read));
}

/// A copy damaged after its start has the demo's key. It used to count as
/// the demo, so the row could be of the damaged one, named "+1 copy" of it.
#[test]
fn a_damaged_copy_is_not_the_demo_nor_a_copy_of_it() {
    let dir = Scratch::new("player_search_damaged");
    let whole = crate::test_support::ci_fixture();
    let mut damaged = whole.clone();
    let half = damaged.len() / 2;
    damaged[half..].fill(0);
    std::fs::write(dir.path().join("a damaged.dem"), &damaged).unwrap();
    std::fs::write(dir.path().join("b whole.dem"), &whole).unwrap();
    std::fs::write(dir.path().join("c whole copy.dem"), &whole).unwrap();
    let cache = dir.path().join("cache").join("player_search.json");

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!((outcome.read_now, outcome.copies_skipped), (2, 1));
    assert_eq!(outcome.matches.len(), 1, "one recording, so one row");
    let found = &outcome.matches[0];
    assert!(found.path.ends_with("b whole.dem"), "{}", found.path);
    assert_eq!(found.copies.len(), 1);
    let other = &found.other_lengths[0];
    assert!(other.path.ends_with("a damaged.dem"));
    assert_eq!(other.key, found.key);
    let end_of = |name: &str| DemoEnd::of(&dir.path().join(name)).unwrap();
    assert_eq!(found.end.as_deref(), Some(end_of("b whole.dem").text()));
    assert_eq!(other.end.as_deref(), Some(end_of("a damaged.dem").text()));

    // The damaged one replaced by the whole: read again, though the size and
    // the start are the same, and with the others it is one demo now.
    std::fs::write(dir.path().join("a damaged.dem"), &whole).unwrap();
    let again = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    assert_eq!((again.read_now, again.copies_skipped), (0, 2));
}

/// Two copies that stopped part way both have the demo's size and no
/// length: the one that stopped later is the fuller one.
#[test]
fn of_two_copies_that_stopped_part_way_the_fuller_one_is_the_row() {
    let dir = Scratch::new("player_search_stopped");
    let whole = crate::test_support::ci_fixture();
    for (name, thirds) in [("a.dem", 1), ("b.dem", 2)] {
        let mut stopped = whole.clone();
        stopped[whole.len() * thirds / 3..].fill(0);
        std::fs::write(dir.path().join(name), stopped).unwrap();
    }
    let cache = dir.path().join("cache").join("player_search.json");

    // The second time from the cache.
    for read_now in [2, 0] {
        let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
        assert_eq!(outcome.read_now, read_now);
        assert_eq!(outcome.matches.len(), 1);
        let found = &outcome.matches[0];
        assert!(found.path.ends_with("b.dem"), "{}", found.path);
        assert_eq!(found.other_lengths.len(), 1);
        assert!(found.other_lengths[0].path.ends_with("a.dem"));
    }
}

/// Rewrites the cache in `file` as an older Studio left it, from before the
/// ends were kept: its rosters are under the keys alone.
fn forget_ends(file: &Path) {
    let mut disk: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    for file in disk["files"].as_object_mut().unwrap().values_mut() {
        file.as_object_mut().unwrap().remove("end");
    }
    let rosters: serde_json::Map<String, serde_json::Value> = disk["rosters"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, roster)| (key_and_end(key).0.to_owned(), roster.clone()))
        .collect();
    disk["rosters"] = rosters.into();
    std::fs::write(file, serde_json::to_vec(&disk).unwrap()).unwrap();
}

/// They stay in use once the ends are read.
#[test]
fn an_older_caches_rosters_are_kept_when_the_ends_are_read() {
    let dir = library("player_search_no_ends");
    let cache = dir.path().join("cache").join("player_search.json");
    let first = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    forget_ends(&cache);

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!((outcome.read_now, outcome.from_cache), (0, 1));
    assert_eq!(outcome.matches, first.matches);
}

/// An older Studio read the damaged copy in one folder and kept its roster
/// under the key it shares with the whole demo in another. A search of that
/// other folder alone doesn't take it for the whole demo's.
#[test]
fn an_older_roster_of_a_damaged_copy_elsewhere_is_not_taken_for_the_demos() {
    let dir = Scratch::new("player_search_older_elsewhere");
    let whole = crate::test_support::ci_fixture();
    let mut damaged = whole.clone();
    let third = damaged.len() / 3;
    damaged[third..].fill(0);
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    for (folder, bytes) in [(&a, &damaged), (&b, &whole)] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("demo.dem"), bytes).unwrap();
    }
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(&a, recorder_query(), &ALL_KINDS), &cache);
    forget_ends(&cache);

    let outcome = run(&request(&b, recorder_query(), &ALL_KINDS), &cache);

    assert_eq!((outcome.read_now, outcome.from_cache), (1, 0));
    let length = fixture_roster().length_secs;
    assert!(length.is_some(), "the damaged copy has none");
    assert_eq!(outcome.matches[0].length_secs, length);
}

/// A file whose end isn't known (keyed by an older Studio, now only in the
/// cloud) is a copy of the demo with its key, not one more demo.
#[test]
fn a_file_with_no_known_end_counts_as_a_copy() {
    let keyed = |name: &str, key: &str| Keyed {
        path: PathBuf::from(name),
        key: key.to_string(),
        size: 1,
        zeros_from: None,
    };
    let mut demos = [keyed("cloud.dem", "1-aa"), keyed("local.dem", "1-aa-e1")];
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &|_| false);

    run.settle_unknown_ends(&mut demos);

    assert_eq!(group_by_key(&demos).len(), 1);
}

/// A folder holding `ci_fixture.dem`, an end trim of it (its first third, as
/// a cut or a trim leaves it) and a copy of that trim.
fn trims(tag: &str) -> Scratch {
    let dir = Scratch::new(tag);
    let fixture = crate::test_support::ci_fixture();
    std::fs::write(dir.path().join("a whole.dem"), &fixture).unwrap();
    let trim = &fixture[..fixture.len() / 3];
    std::fs::write(dir.path().join("b trim.dem"), trim).unwrap();
    std::fs::write(dir.path().join("c trim copy.dem"), trim).unwrap();
    dir
}

#[test]
fn a_trim_of_a_found_demo_is_listed_as_its_other_length_not_a_row() {
    let dir = trims("player_search_trims");
    let cache = dir.path().join("cache").join("player_search.json");

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!(outcome.matches.len(), 1, "one row for the recording");
    let found = &outcome.matches[0];
    assert!(found.path.ends_with("a whole.dem"), "the longest is shown");
    assert_eq!(found.other_lengths.len(), 1);
    let other = &found.other_lengths[0];
    assert!(other.path.ends_with("b trim.dem"));
    assert_eq!(other.copies.len(), 1);
    assert!(other.copies[0].ends_with("c trim copy.dem"));
    assert_eq!(other.length_secs, None, "a cut has no directory");
    assert_ne!(other.key, found.key);
    assert!(
        crate::messages::player_search::ended_line(&outcome)
            .contains(", 1 other length of a listed recording folded into its row"),
        "the activity log counts them"
    );
}

#[test]
fn a_trim_cut_before_the_player_joined_is_still_an_other_length_of_their_row() {
    // Whether a trim folds into a row must not depend on the name searched.
    let dir = trims("player_search_trim_without_player");
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    // Empty the trim's roster, as if it were cut before the player's first
    // user info (the cut has no directory, so no length).
    let mut disk: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    let mut emptied = 0;
    for roster in disk["rosters"].as_object_mut().unwrap().values_mut() {
        if roster["length_secs"].is_null() {
            roster["players"] = serde_json::json!([]);
            emptied += 1;
        }
    }
    assert_eq!(emptied, 1, "one roster for the trim and its copy");
    std::fs::write(&cache, serde_json::to_vec(&disk).unwrap()).unwrap();

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!(outcome.read_now, 0, "the edited cache is used");
    assert_eq!(outcome.matches.len(), 1);
    assert!(outcome.matches[0].path.ends_with("a whole.dem"));
    assert_eq!(outcome.matches[0].other_lengths.len(), 1);
    assert!(
        outcome.matches[0].other_lengths[0]
            .path
            .ends_with("b trim.dem")
    );
}

#[test]
fn a_demo_of_another_recording_on_the_same_map_stays_its_own_row() {
    let dir = Scratch::new("player_search_other_recording");
    let fixture = crate::test_support::ci_fixture();
    std::fs::write(dir.path().join("a.dem"), &fixture).unwrap();
    // The same recorder, map and server, recording from another server
    // time: the first playback message's svc_time is moved on.
    let mut other = fixture.clone();
    let Ok(start) = super::recording::find_start(&mut std::io::Cursor::new(&fixture)) else {
        panic!("the fixture has a start");
    };
    let time_at = start.message_spans[0].0 as usize;
    other[time_at + 1] ^= 0x01;
    std::fs::write(dir.path().join("b.dem"), &other).unwrap();
    let cache = dir.path().join("cache").join("player_search.json");

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!(outcome.matches.len(), 2);
    assert!(outcome.matches.iter().all(|m| m.other_lengths.is_empty()));
}

#[test]
fn a_version_2_roster_has_only_its_start_read_for_the_recording_key() {
    let dir = trims("player_search_v2");
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    // Rewrite the cache as version 2 wrote it: no recording key.
    let mut disk: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    disk["version"] = 2.into();
    for roster in disk["rosters"].as_object_mut().unwrap().values_mut() {
        let fields = roster.as_object_mut().unwrap();
        fields.remove("recording");
        fields.remove("recording_read");
    }
    std::fs::write(&cache, serde_json::to_vec(&disk).unwrap()).unwrap();
    let progress = Mutex::new(Vec::new());

    let outcome = search(
        &request(dir.path(), recorder_query(), &ALL_KINDS),
        &cache,
        &AtomicBool::new(false),
        &|p| lock_or_recover(&progress).push(p.clone()),
    );

    assert_eq!(
        (outcome.read_now, outcome.starts_read, outcome.from_cache),
        (0, 2, 2),
        "both rosters had only their start read"
    );
    assert!(
        crate::messages::player_search::ended_line(&outcome)
            .contains(", 2 from the cache, 0 read, 1 match, 2 starts read for the new grouping"),
        "the activity log names the start reads apart"
    );
    assert_eq!(outcome.matches.len(), 1);
    assert_eq!(outcome.matches[0].other_lengths.len(), 1);
    let reading = lock_or_recover(&progress)
        .iter()
        .rev()
        .find(|p| p.step == SearchStep::Reading)
        .cloned()
        .unwrap();
    assert_eq!(
        reading.bytes_total,
        2 * START_READ_BYTES,
        "only the starts are counted"
    );
    let again = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    assert_eq!((again.read_now, again.starts_read), (0, 0));
    assert_eq!(again.matches[0].other_lengths.len(), 1);
}

#[test]
fn a_cloud_only_version_2_roster_is_still_listed_without_a_recording_key() {
    let dir = Scratch::new("player_search_v2_cloud");
    let (cloud, _) = cloud_and_local(&dir);
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&cloud])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &is_cloud);
    let mut old = fixture_roster();
    old.recording = None;
    old.recording_read = false;
    run.cache.put_roster("k", old);

    run.read_missing_rosters(&groups);

    assert_eq!(
        (
            run.outcome.read_now,
            run.outcome.in_cloud,
            run.outcome.from_cache
        ),
        (0, 0, 1)
    );
    assert!(run.cache.needs_recording("k"));
}

#[test]
fn a_cloud_only_version_3_roster_stays_listed_without_a_match() {
    // Two recordings of one half, both only in the cloud, cached by version
    // 3 (a recording key, no server): their starts are not read, so they are
    // listed apart until the cloud may be read.
    let dir = Scratch::new("player_search_v3_cloud");
    let (cloud, _) = cloud_and_local(&dir);
    let other = Keyed {
        path: dir.path().join("b cloud.dem"),
        key: "k2".to_string(),
        size: cloud.size,
        zeros_from: None,
    };
    std::fs::write(&other.path, crate::test_support::ci_fixture()).unwrap();
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&cloud]), ("k2", vec![&other])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &is_cloud);
    for (key, recording) in [("k", "one"), ("k2", "two")] {
        let mut old = fixture_roster();
        old.recording = Some(recording.into());
        old.server = None;
        old.recording_read = false;
        run.cache.put_roster(key, old);
    }

    run.read_missing_rosters(&groups);
    let rows = match_groups(
        &groups,
        &run.cache,
        &request(dir.path(), recorder_query(), &ALL_KINDS),
        &cancel,
    );

    assert_eq!(
        (
            run.outcome.read_now,
            run.outcome.in_cloud,
            run.outcome.from_cache,
            run.outcome.starts_read
        ),
        (0, 0, 2, 0)
    );
    assert!(run.cache.needs_recording("k") && run.cache.needs_recording("k2"));
    let shown: Vec<Option<usize>> = rows.iter().map(|r| r.same_match).collect();
    assert_eq!(shown, [None, None]);
}

#[test]
fn a_start_that_cannot_be_read_is_counted_logged_and_tried_again() {
    let dir = Scratch::new("player_search_start_unread");
    let gone = Keyed {
        path: dir.path().join("gone.dem"),
        key: "k".to_string(),
        size: 1,
        zeros_from: None,
    };
    let groups: BTreeMap<&str, Vec<&Keyed>> = [("k", vec![&gone])].into();
    let cancel = AtomicBool::new(false);
    let mut run = stage_run(&cancel, &|_| {}, false, &|_| false);
    let mut old = fixture_roster();
    old.recording = None;
    old.recording_read = false;
    run.cache.put_roster("k", old);

    run.read_missing_rosters(&groups);

    let outcome = &run.outcome;
    assert_eq!(
        (
            outcome.from_cache,
            outcome.starts_read,
            outcome.starts_unread
        ),
        (1, 0, 1)
    );
    let error = outcome.first_start_error.as_deref().unwrap();
    assert!(error.contains("gone.dem"), "{error}");
    assert!(run.cache.needs_recording("k"), "tried again next search");
    let line = crate::messages::player_search::ended_line(outcome);
    assert!(
        line.contains(", 1 start could not be read, tried again next search (first: "),
        "{line}"
    );
}

#[test]
fn a_version_3_roster_has_its_start_read_again_for_the_server() {
    let dir = trims("player_search_v3");
    let cache = dir.path().join("cache").join("player_search.json");
    run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    // Rewrite the cache as version 3 wrote it: a recording key, no server.
    let mut disk: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    disk["version"] = 3.into();
    for roster in disk["rosters"].as_object_mut().unwrap().values_mut() {
        roster.as_object_mut().unwrap().remove("server");
    }
    std::fs::write(&cache, serde_json::to_vec(&disk).unwrap()).unwrap();

    let outcome = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);

    assert_eq!((outcome.read_now, outcome.starts_read), (0, 2));
    let saved = RosterCache::load(&cache);
    let found = &outcome.matches[0];
    let server = saved
        .roster(&roster_key(&found.key, found.end.as_deref()))
        .and_then(|r| r.server.clone())
        .expect("the start read gave the server");
    assert_eq!(server, fixture_roster().server.unwrap());
    assert!(!server.user_ids.is_empty(), "and the user ids at the start");
    let again = run(&request(dir.path(), recorder_query(), &ALL_KINDS), &cache);
    assert_eq!((again.read_now, again.starts_read), (0, 0));
}

#[test]
fn the_rows_of_one_match_are_listed_together_and_numbered() {
    // Three demos the player is in, by path a, b, c: a and c record one half
    // on one server, b another game.
    let keyed: Vec<Keyed> = ["a.dem", "b.dem", "c.dem"]
        .iter()
        .map(|name| Keyed {
            path: PathBuf::from(format!(r"C:\demos\{name}")),
            key: name.to_string(),
            size: 1,
            zeros_from: None,
        })
        .collect();
    let groups = group_by_key(&keyed);
    let me = fixture_roster().recorder().unwrap().clone();
    let others: Vec<roster::RosterPlayer> = (0..5)
        .map(|n| roster::RosterPlayer {
            steam_id: Some(format!("7656119790000000{n}")),
            names: vec![format!("p{n}")],
            recorder: false,
        })
        .collect();
    let with = |map: &str, server: &str| {
        let mut r = fixture_roster();
        r.map = map.into();
        // Each its own recording, so none folds into another as a trim.
        r.recording = Some(format!("{map} {server}"));
        r.server = Some(recording::ServerStart {
            name: server.into(),
            spawn_count: 5,
            user_ids: Default::default(),
        });
        r.players = std::iter::once(me.clone()).chain(others.clone()).collect();
        r
    };
    let mut cache = RosterCache::default();
    cache.put_roster("a.dem", with("dod_armory_b6", "Philly Lan Server 1"));
    cache.put_roster("b.dem", with("dod_anzio", "Philly Lan Server 1"));
    cache.put_roster("c.dem", with("dod_armory_b6", "Philly Lan Server 1:0"));
    let req = SearchRequest {
        folders: Vec::new(),
        query: recorder_query(),
        kinds: ALL_KINDS.to_vec(),
        read_cloud_only: false,
    };

    let rows = match_groups(&groups, &cache, &req, &AtomicBool::new(false));

    let shown: Vec<(&str, Option<usize>)> = rows
        .iter()
        .map(|m| (m.path.rsplit('\\').next().unwrap(), m.same_match))
        .collect();
    assert_eq!(
        shown,
        [("a.dem", Some(1)), ("c.dem", Some(1)), ("b.dem", None)]
    );
}
