use super::*;
use crate::known_demos::ScannedAs;
use crate::player_search::recording::ServerStart;
use crate::player_search::roster::{Roster, RosterPlayer};
use crate::test_support::Scratch;
use hl_demo_auditor::comparable_path;
use std::path::PathBuf;

const MAP: &str = "dod_anzio";

/// A folder with demos in it, and what Studio remembers of them.
struct Library {
    dir: Scratch,
    known: serde_json::Map<String, serde_json::Value>,
    rosters: RosterCache,
}

/// How a demo of a match began: on which map load, with the user ids from `first_id` on.
#[derive(Clone, Copy)]
struct On {
    spawn: i32,
    first_id: i32,
}

const FIRST_HALF: On = On {
    spawn: 5,
    first_id: 20,
};
const SECOND_HALF: On = On {
    spawn: 6,
    first_id: 20,
};

fn steam_id(n: i32) -> String {
    format!("765611979{n:08}")
}

fn server(on: On) -> ServerStart {
    ServerStart {
        name: "KTP - Chicago 1".into(),
        spawn_count: on.spawn,
        user_ids: (0..12).map(|n| (steam_id(n), on.first_id + n)).collect(),
    }
}

fn scan(is_hltv: bool, loads: usize) -> ScannedAs {
    ScannedAs {
        length_secs: Some(1200.0),
        maps: vec![MAP.into(); loads],
        is_hltv,
        ..ScannedAs::default()
    }
}

impl Library {
    fn new(tag: &str) -> Self {
        Self {
            dir: Scratch::new(tag),
            known: serde_json::Map::new(),
            rosters: RosterCache::default(),
        }
    }

    /// The file named `name`, its bytes its name.
    fn file(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        if !path.exists() {
            std::fs::write(&path, name).unwrap();
        }
        path
    }

    /// A demo that a scan read as `scan`.
    fn scanned(&mut self, name: &str, on: On, scan: ScannedAs) -> PathBuf {
        let recording = format!("of {name}");
        self.scanned_of(&recording, name, on, scan)
    }

    fn scanned_of(&mut self, recording: &str, name: &str, on: On, scan: ScannedAs) -> PathBuf {
        let path = self.file(name);
        let stamp = hl_demo_auditor::stamp(&path).unwrap();
        let entry = serde_json::json!({
            "path": path.display().to_string(),
            "size": stamp.size,
            "modified_ns": stamp.modified_ns,
            "recording": recording,
            "began": { "map": MAP, "server": server(on) },
            "scan": scan,
        });
        self.known.insert(comparable_path(&path), entry);
        path
    }

    /// A demo that only Find by Player read.
    fn searched(&mut self, name: &str, on: On, demo_type: DemoType) -> PathBuf {
        self.searched_as(name, demo_type, 1, Some(server(on)))
    }

    /// The same of one that goes through `loads` map loads; an older cache has no server.
    fn searched_as(
        &mut self,
        name: &str,
        demo_type: DemoType,
        loads: usize,
        server: Option<ServerStart>,
    ) -> PathBuf {
        let path = self.file(name);
        let stamp = hl_demo_auditor::stamp(&path).unwrap();
        self.rosters.put_key(&path, stamp, name, None);
        let players = (0..12).map(|n| RosterPlayer {
            steam_id: Some(steam_id(n)),
            names: vec![format!("player {n}")],
            recorder: false,
        });
        let roster = Roster {
            demo_type,
            map: MAP.into(),
            maps: vec![MAP.into(); loads],
            maps_read: true,
            recording: Some(format!("of {name}")),
            recording_read: true,
            players: players.collect(),
            server,
            length_secs: Some(1300.0),
            hltv_name: None,
        };
        self.rosters.put_roster(name, roster);
        path
    }

    fn beside(&mut self, path: &Path, is_hltv: bool) -> Vec<MatchDemo> {
        self.beside_with(path, is_hltv, 1)
    }

    fn beside_with(&mut self, path: &Path, is_hltv: bool, loads: usize) -> Vec<MatchDemo> {
        let app = self.dir.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        let stores = Stores {
            known: app.join("known_demos.json"),
            rosters: app.join("player_search.json"),
            whole_files: app.join("audit_keys.json"),
            own_folders: vec![self.dir.path().join("own")],
        };
        let memory = serde_json::json!({ "version": 2, "files": self.known });
        std::fs::write(&stores.known, memory.to_string()).unwrap();
        self.rosters.save(&stores.rosters).unwrap();
        let open = OpenDemo {
            path,
            is_hltv,
            loads,
        };
        match_demos(&stores, &open)
    }

    fn names(&mut self, path: &Path, is_hltv: bool) -> Vec<String> {
        offered(&self.beside(path, is_hltv))
    }
}

/// The names of the files that `demos` offers.
fn offered(demos: &[MatchDemo]) -> Vec<String> {
    let paths = demos.iter().filter_map(|d| d.path.as_deref());
    paths
        .map(|path| {
            let name = Path::new(path).file_name().unwrap();
            name.to_string_lossy().into_owned()
        })
        .collect()
}

#[test]
fn a_pov_demo_and_the_hltv_demo_of_its_half_find_each_other() {
    let mut library = Library::new("match_demos_both");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let hltv = library.scanned("hltv.dem", FIRST_HALF, scan(true, 1));
    library.scanned("teammate.dem", FIRST_HALF, scan(false, 1));
    library.scanned("hltv_h2.dem", SECOND_HALF, scan(true, 1));

    assert_eq!(library.names(&pov, false), ["hltv.dem"]);
    assert_eq!(library.names(&hltv, true), ["pov.dem", "teammate.dem"]);
}

#[test]
fn an_hltv_demo_that_goes_through_both_halves_is_of_the_second_too() {
    let mut library = Library::new("match_demos_whole_match");
    let first = library.scanned("pov_h1.dem", FIRST_HALF, scan(false, 1));
    let second = library.scanned("pov_h2.dem", SECOND_HALF, scan(false, 1));
    let hltv = library.scanned("hltv.dem", FIRST_HALF, scan(true, 2));

    assert_eq!(library.names(&first, false), ["hltv.dem"]);
    assert_eq!(library.names(&second, false), ["hltv.dem"]);
    // The project says how many loads the open one goes through.
    let demos = library.beside_with(&hltv, true, 2);
    assert_eq!(offered(&demos), ["pov_h1.dem", "pov_h2.dem"]);
}

#[test]
fn a_whole_match_that_find_by_player_read_is_of_the_second_half_too() {
    let mut library = Library::new("match_demos_whole_searched");
    let second = library.scanned("pov_h2.dem", SECOND_HALF, scan(false, 1));
    library.searched_as("hltv.dem", DemoType::Hltv, 2, Some(server(FIRST_HALF)));

    assert_eq!(library.names(&second, false), ["hltv.dem"]);
}

#[test]
fn the_piece_of_a_whole_match_stands_for_it_in_its_own_half() {
    let mut library = Library::new("match_demos_piece");
    let first = library.scanned("pov_h1.dem", FIRST_HALF, scan(false, 1));
    let second = library.scanned("pov_h2.dem", SECOND_HALF, scan(false, 1));
    library.scanned("hltv.dem", FIRST_HALF, scan(true, 2));
    let piece = library.scanned("hltv_split2_anzio.dem", SECOND_HALF, scan(true, 1));

    assert_eq!(library.names(&first, false), ["hltv.dem"]);
    let demos = library.beside(&second, false);
    assert_eq!(offered(&demos), ["hltv_split2_anzio.dem"]);
    // The whole one is told too, as it may be the one in the project.
    assert_eq!(demos.len(), 2);
    std::fs::remove_file(piece).unwrap();
    assert_eq!(library.names(&second, false), ["hltv.dem"]);
}

#[test]
fn a_players_whole_match_counts_beside_another_players_second_half() {
    let mut library = Library::new("match_demos_players");
    let hltv = library.scanned("hltv_h2.dem", SECOND_HALF, scan(true, 1));
    library.scanned("one_whole.dem", FIRST_HALF, scan(false, 2));
    library.scanned("two_h2.dem", SECOND_HALF, scan(false, 1));

    assert_eq!(library.names(&hltv, true), ["one_whole.dem", "two_h2.dem"]);
}

#[test]
fn a_file_that_changed_since_its_search_is_known_as_it_is_now() {
    let mut library = Library::new("match_demos_changed");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let hltv = library.searched("hltv.dem", FIRST_HALF, DemoType::Hltv);
    std::fs::write(&hltv, "written again, longer").unwrap();
    assert_eq!(library.names(&pov, false), [""; 0]);

    library.scanned("hltv.dem", FIRST_HALF, scan(true, 1));
    let demos = library.beside(&pov, false);
    assert_eq!(offered(&demos), ["hltv.dem"]);
    assert_eq!(demos[0].files.len(), 1);
}

#[test]
fn an_older_search_that_kept_no_server_leaves_it_to_the_scan() {
    let mut library = Library::new("match_demos_older_search");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    library.searched_as("hltv.dem", DemoType::Hltv, 1, None);
    assert!(library.beside(&pov, false).is_empty());

    library.scanned("hltv.dem", FIRST_HALF, scan(true, 1));
    assert_eq!(library.names(&pov, false), ["hltv.dem"]);
}

#[test]
fn another_day_at_the_same_count_and_map_is_another_match() {
    let mut library = Library::new("match_demos_other_day");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let other_day = On {
        first_id: 300,
        ..FIRST_HALF
    };
    library.scanned("hltv.dem", other_day, scan(true, 1));
    library.searched("searched.dem", other_day, DemoType::Hltv);

    assert!(library.beside(&pov, false).is_empty());
}

#[test]
fn what_only_find_by_player_read_is_known_on_either_side() {
    let mut library = Library::new("match_demos_searched");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let hltv = library.searched("hltv.dem", FIRST_HALF, DemoType::Hltv);

    assert_eq!(library.names(&pov, false), ["hltv.dem"]);
    assert_eq!(library.names(&hltv, true), ["pov.dem"]);
    // Known both ways, it is one demo still.
    library.scanned("hltv.dem", FIRST_HALF, scan(true, 1));
    let demos = library.beside(&pov, false);
    assert_eq!(demos.len(), 1);
    assert_eq!(demos[0].files.len(), 1);
}

#[test]
fn one_recordings_files_are_one_demo_by_its_best_file_that_is_there() {
    let mut library = Library::new("match_demos_files");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let long = ScannedAs {
        length_secs: Some(1500.0),
        ..scan(true, 1)
    };
    let damaged = ScannedAs {
        damaged: true,
        length_secs: Some(2000.0),
        ..scan(true, 1)
    };
    library.scanned_of("hltv", "a_cut.dem", FIRST_HALF, scan(true, 1));
    library.scanned_of("hltv", "damaged.dem", FIRST_HALF, damaged);
    let whole = library.scanned_of("hltv", "whole.dem", FIRST_HALF, long);

    let demos = library.beside(&pov, false);
    assert_eq!(demos.len(), 1);
    assert_eq!(offered(&demos), ["whole.dem"]);
    assert_eq!(demos[0].files.len(), 3);

    // A project can still have it at the path that is gone.
    std::fs::remove_file(whole).unwrap();
    let demos = library.beside(&pov, false);
    assert_eq!(offered(&demos), ["a_cut.dem"]);
    assert_eq!(demos[0].files.len(), 3);
}

#[test]
fn a_damaged_file_that_both_know_comes_after_a_whole_one() {
    let mut library = Library::new("match_demos_damaged_searched");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let damaged = ScannedAs {
        damaged: true,
        ..scan(true, 1)
    };
    library.searched("damaged.dem", FIRST_HALF, DemoType::Hltv);
    // Of the recording that the search found in it, and shorter.
    library.scanned_of("of damaged.dem", "damaged.dem", FIRST_HALF, damaged);
    library.scanned_of("of damaged.dem", "whole.dem", FIRST_HALF, scan(true, 1));

    assert_eq!(library.names(&pov, false), ["whole.dem"]);
}

#[test]
fn nothing_is_said_of_files_that_are_gone_or_studios_own() {
    let mut library = Library::new("match_demos_gone");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let gone = library.scanned("gone.dem", FIRST_HALF, scan(true, 1));
    std::fs::remove_file(gone).unwrap();
    std::fs::create_dir(library.dir.path().join("own")).unwrap();
    library.scanned("own/trimmed.dem", FIRST_HALF, scan(true, 1));
    library.searched("own/converted.dem", FIRST_HALF, DemoType::Hltv);

    let demos = library.beside(&pov, false);
    assert_eq!(offered(&demos), [""; 0]);
    // A project can still have the one that is gone.
    assert_eq!(demos.len(), 1);
}

#[test]
fn a_demo_that_nothing_remembers_is_read_unless_it_is_only_in_the_cloud() {
    let library = Library::new("match_demos_reads");
    let path = library.dir.path().join("fixture.dem");
    std::fs::write(&path, crate::test_support::ci_fixture()).unwrap();
    let stamp = hl_demo_auditor::stamp(&path).unwrap();
    let began = |in_cloud: bool| {
        let online_only = move |_: &Path| in_cloud;
        began_of(&KnownDemos::default(), &path, stamp, &online_only)
    };

    let read = began(false).unwrap();
    assert_eq!(read.map, MAP);
    assert!(read.server.spawn_count > 0);
    assert_eq!(began(true), None);
}
