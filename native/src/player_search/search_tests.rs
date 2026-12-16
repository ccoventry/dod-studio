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
