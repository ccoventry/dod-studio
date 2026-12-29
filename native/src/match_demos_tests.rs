use super::*;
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

fn server(on: On) -> ServerStart {
    ServerStart {
        name: "KTP - Chicago 1".into(),
        spawn_count: on.spawn,
        user_ids: (0..12)
            .map(|n| (format!("765611979{n:08}"), on.first_id + n))
            .collect(),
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
        let path = self.file(name);
        let stamp = hl_demo_auditor::stamp(&path).unwrap();
        self.rosters.put_key(&path, stamp, name);
        let server = server(on);
        let players = server.user_ids.keys().map(|id| RosterPlayer {
            steam_id: Some(id.clone()),
            names: vec![format!("player {id}")],
            recorder: false,
        });
        let roster = Roster {
            demo_type,
            map: MAP.into(),
            maps: vec![MAP.into()],
            maps_read: true,
            recording: Some(format!("of {name}")),
            recording_read: true,
            players: players.collect(),
            server: Some(server),
            length_secs: Some(1300.0),
            hltv_name: None,
        };
        self.rosters.put_roster(name, roster);
        path
    }

    fn beside(&mut self, path: &Path, is_hltv: bool) -> Vec<MatchDemo> {
        let app = self.dir.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        let stores = Stores {
            known: app.join("known_demos.json"),
            rosters: app.join("player_search.json"),
            own_folders: vec![self.dir.path().join("own")],
        };
        let memory = serde_json::json!({ "version": 2, "files": self.known });
        std::fs::write(&stores.known, memory.to_string()).unwrap();
        self.rosters.save(&stores.rosters).unwrap();
        look(&stores, path, is_hltv, &|_| false)
    }

    fn names(&mut self, path: &Path, is_hltv: bool) -> Vec<String> {
        let demos = self.beside(path, is_hltv);
        demos.iter().map(|d| file_name(&d.path)).collect()
    }
}

fn file_name(path: &str) -> String {
    let name = Path::new(path).file_name().unwrap();
    name.to_string_lossy().into_owned()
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
    assert_eq!(library.names(&hltv, true), ["pov_h1.dem", "pov_h2.dem"]);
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
    assert_eq!(file_name(&demos[0].path), "whole.dem");
    assert_eq!(demos[0].files.len(), 3);

    std::fs::remove_file(whole).unwrap();
    assert_eq!(library.names(&pov, false), ["a_cut.dem"]);
}

#[test]
fn nothing_is_said_of_files_that_are_gone_or_studios_own() {
    let mut library = Library::new("match_demos_gone");
    let pov = library.scanned("pov.dem", FIRST_HALF, scan(false, 1));
    let gone = library.scanned("gone.dem", FIRST_HALF, scan(true, 1));
    std::fs::remove_file(gone).unwrap();
    std::fs::create_dir(library.dir.path().join("own")).unwrap();
    library.scanned("own/trimmed.dem", FIRST_HALF, scan(true, 1));

    assert!(library.beside(&pov, false).is_empty());
}

#[test]
fn a_demo_that_nothing_remembers_is_read_unless_it_is_only_in_the_cloud() {
    let library = Library::new("match_demos_reads");
    let path = library.dir.path().join("fixture.dem");
    std::fs::write(&path, crate::test_support::ci_fixture()).unwrap();
    let stores = Stores {
        known: library.dir.path().join("known_demos.json"),
        rosters: library.dir.path().join("player_search.json"),
        own_folders: Vec::new(),
    };
    // One player and bots: too few to tell a match by.
    assert!(look(&stores, &path, false, &|_| false).is_empty());
    assert!(look(&stores, &path, false, &|_| true).is_empty());
    let read = Read::read(&path).unwrap().began.unwrap();
    assert_eq!(read.map, MAP);
    assert!(read.server.spawn_count > 0);
}
