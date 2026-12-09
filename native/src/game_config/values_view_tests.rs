use super::*;
use crate::game_config::cfg_report::stated_for_view;
use crate::patch::{CommandRelation, CustomCommand};
use crate::test_support::Scratch;

/// `hl.exe` with `dod/` beside it: `config.cfg` sets two cvars and execs
/// `movie.cfg`, which sets one of them again and `echo`es.
fn fake_game(tag: &str) -> (Scratch, String) {
    let root = Scratch::new(format_args!("values_{tag}"));
    let dod = root.join("dod");
    std::fs::create_dir_all(&dod).unwrap();
    std::fs::write(
        dod.join("config.cfg"),
        "bind \"F7\" \"r_decals 4000\"\nfps_max \"100\"\nhud_deathnotice_time \"6\"\nexec movie.cfg\n",
    )
    .unwrap();
    std::fs::write(
        dod.join("movie.cfg"),
        "hud_deathnotice_time \"10\"\necho \"movie on\"\n",
    )
    .unwrap();
    let exe = root.join("hl.exe");
    std::fs::write(&exe, b"").unwrap();
    (root, exe.to_string_lossy().to_string())
}

fn request(game_path: &str) -> CfgReportRequest {
    CfgReportRequest {
        game_path: game_path.to_string(),
        init_commands: vec!["hud_deathnotice_time 555".to_string()],
        scheduled_commands: vec![
            CustomCommand {
                command: "cl_bob 0".to_string(),
                offset: 2.0,
                relation: CommandRelation::Before,
            },
            CustomCommand {
                command: "cl_bob 0.01".to_string(),
                offset: 1.0,
                relation: CommandRelation::After,
            },
            CustomCommand {
                command: "gl_monolights 1".to_string(),
                offset: 1.0,
                relation: CommandRelation::After,
            },
        ],
        capture_fps: Some(60),
        decal_flush: Some(false),
        hook_runs_batch: Some(true),
    }
}

fn cvar(name: &str, value: &str) -> LiveCvar {
    LiveCvar {
        name: name.to_string(),
        flags: 0,
        value: value.to_string(),
    }
}

fn row<'a>(rows: &'a [SettingValueRow], name: &str) -> &'a SettingValueRow {
    rows.iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no row for {name}"))
}

#[test]
fn from_files_every_stated_setting_shows_the_value_a_highlight_records_at() {
    let (_root, exe) = fake_game("files");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let rows = rows_from_files(&view);

    // configs, then Initial Commands: the Initial one applies.
    let notice = row(&rows, "hud_deathnotice_time");
    assert_eq!(notice.value.as_deref(), Some("555"));
    let kinds: Vec<&str> = notice.stated.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(kinds, ["config", "config", "initial"]);
    assert_eq!(notice.stated[1].file.as_deref(), Some("movie.cfg"));
    assert_eq!(
        notice.applies.as_ref().map(|a| a.kind.as_str()),
        Some("initial")
    );

    // A Scheduled Before applies; its After is listed after it.
    let bob = row(&rows, "cl_bob");
    assert_eq!(bob.value.as_deref(), Some("0"));
    let kinds: Vec<&str> = bob.stated.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(kinds, ["before", "after"]);

    // Only an After states it: that is the value shown.
    assert_eq!(row(&rows, "gl_monolights").value.as_deref(), Some("1"));
    // Capture FPS is one of Studio's own additions.
    assert_eq!(
        row(&rows, "mirv_movie_fps")
            .applies
            .as_ref()
            .map(|a| a.kind.as_str()),
        Some("app")
    );
    // A bind's payload sets nothing.
    assert!(rows.iter().all(|r| r.name != "r_decals"));
    // Sorted by name.
    let names: Vec<String> = rows.iter().map(|r| r.name.to_ascii_lowercase()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn from_the_game_every_cvar_is_listed_with_what_the_files_say() {
    let (_root, exe) = fake_game("live");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let cvars = vec![
        cvar("fps_max", "250"),
        cvar("hud_deathnotice_time", "10"),
        cvar("volume", "0.8"),
        LiveCvar {
            name: "password".to_string(),
            flags: 1 << 5,
            value: String::new(),
        },
        cvar("cl_bob", "0.01"),
    ];
    let (rows, not_settings) = rows_from_game(&cvars, Some(&view));
    assert_eq!(rows.len(), cvars.len(), "every cvar the game has, no more");

    // A default nobody states: listed, with no source.
    let volume = row(&rows, "volume");
    assert_eq!(volume.value.as_deref(), Some("0.8"));
    assert!(volume.stated.is_empty() && volume.applies.is_none());
    assert!(!volume.changed_since_configs);

    // The game's value is the configs' last: not changed in game, though a
    // capture's Initial Command would set another.
    let notice = row(&rows, "hud_deathnotice_time");
    assert_eq!(notice.value.as_deref(), Some("10"));
    assert!(!notice.changed_since_configs);
    assert_eq!(
        notice.applies.as_ref().map(|a| a.value.as_str()),
        Some("555")
    );

    // config.cfg says 100, the game has 250: changed since.
    assert!(row(&rows, "fps_max").changed_since_configs);

    // A password's value is never shown.
    let password = row(&rows, "password");
    assert!(password.protected && password.value.is_none());

    // Stated names the game has no cvar for: HLAE's mirv_ commands, or a
    // cvar of a hook this game doesn't have.
    assert!(
        not_settings.contains(&"mirv_movie_fps".to_string()),
        "{not_settings:?}"
    );
    assert!(
        not_settings.contains(&"gl_monolights".to_string()),
        "{not_settings:?}"
    );
    assert!(!not_settings.contains(&"cl_bob".to_string()));
    assert!(!not_settings.contains(&"volume".to_string()));
}

#[test]
fn numbers_that_read_the_same_are_not_a_change() {
    let (_root, exe) = fake_game("same");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let (rows, _) = rows_from_game(&[cvar("fps_max", "100.000000")], Some(&view));
    assert!(!rows[0].changed_since_configs);
}

#[test]
fn without_a_game_folder_the_game_still_lists_its_values() {
    let (rows, not_settings) = rows_from_game(&[cvar("volume", "1")], None);
    assert_eq!(rows.len(), 1);
    assert!(not_settings.is_empty());
}

#[test]
fn a_game_that_answers_makes_the_view_live() {
    let (_root, exe) = fake_game("build");
    let view = stated_for_view(&request(&exe));
    let live = build(Asked::Live(42, vec![cvar("volume", "1")]), view);
    assert!(live.live && live.pid == Some(42) && live.not_live.is_none());
    assert!(live.game_dir_found);
    assert_eq!(live.rows.len(), 1);
}

#[test]
fn a_game_that_does_not_answer_falls_back_to_the_files_and_says_why() {
    let (_root, exe) = fake_game("fallback");
    let busy = build(
        Asked::NotLive(NotLive::Busy, None),
        stated_for_view(&request(&exe)),
    );
    assert!(!busy.live);
    assert_eq!(busy.not_live, Some(NotLive::Busy));
    assert!(busy.rows.iter().any(|r| r.name == "hud_deathnotice_time"));

    let closed = build(Asked::NoGame, stated_for_view(&request(&exe)));
    assert!(!closed.live && closed.not_live.is_none());

    let failed = build(
        Asked::NotLive(NotLive::Failed, Some("broken".to_string())),
        None,
    );
    assert_eq!(failed.error.as_deref(), Some("broken"));
    assert!(!failed.game_dir_found && failed.rows.is_empty());
}

#[test]
fn a_game_from_another_install_is_not_this_install() {
    let (root, exe) = fake_game("install");
    assert!(same_install(Some(&exe), &exe));
    assert!(same_install(None, &exe));
    let other = root.join("other").join("hl.exe");
    assert!(!same_install(Some(&other.to_string_lossy()), &exe));
}
