use super::*;
use crate::game_config::cfg_report::stated_for_view;
use crate::patch::launch_settings::RunningGame;
use crate::patch::{CommandRelation, CustomCommand};
use crate::test_support::Scratch;

/// `hl.exe` with `dod/` beside it: `config.cfg` sets cvars (one quoted with
/// spaces, two passwords) and execs `movie.cfg`, which sets one of them again
/// and runs commands that are not settings.
fn fake_game(tag: &str) -> (Scratch, String) {
    let root = Scratch::new(format_args!("values_{tag}"));
    let dod = root.join("dod");
    std::fs::create_dir_all(&dod).unwrap();
    std::fs::write(
        dod.join("config.cfg"),
        "bind \"F7\" \"r_decals 4000\"\nfps_max \"100\"\nhud_deathnotice_time \"6\"\n\
         con_color \"255 155 50\"\npassword \"hunter2\"\nrcon_password \"s3cret\"\nexec movie.cfg\n",
    )
    .unwrap();
    std::fs::write(
        dod.join("movie.cfg"),
        "hud_deathnotice_time \"10\"\necho \"movie on\"\nsay hello\nconnect 1.2.3.4\nmp3 stop\n",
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

fn kind(source: Option<&ValueSourceRow>) -> Option<&str> {
    source.map(|s| s.kind.as_str())
}

/// Every value text a row carries.
fn every_value(row: &SettingValueRow) -> Vec<String> {
    let mut values: Vec<String> = row.value.iter().cloned().collect();
    for source in row
        .stated
        .iter()
        .chain(row.applies.iter())
        .chain(row.batch_sets.iter())
    {
        values.push(source.value.clone());
    }
    values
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
    assert_eq!(kind(notice.applies.as_ref()), Some("initial"));

    // A Scheduled Before applies; its After is listed after it.
    let bob = row(&rows, "cl_bob");
    assert_eq!(bob.value.as_deref(), Some("0"));
    let kinds: Vec<&str> = bob.stated.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(kinds, ["before", "after"]);

    // Only an After states it: that is the value shown.
    assert_eq!(row(&rows, "gl_monolights").value.as_deref(), Some("1"));
    // Capture FPS is one of Studio's own additions.
    assert_eq!(
        kind(row(&rows, "mirv_movie_fps").applies.as_ref()),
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
fn from_files_a_quoted_value_with_spaces_is_one_setting() {
    let (_root, exe) = fake_game("quoted");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let rows = rows_from_files(&view);
    let color = row(&rows, "con_color");
    assert_eq!(color.value.as_deref(), Some("255 155 50"));
    assert_eq!(color.stated[0].file.as_deref(), Some("config.cfg"));
}

#[test]
fn from_files_commands_that_are_not_settings_get_no_row() {
    let (_root, exe) = fake_game("commands");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let rows = rows_from_files(&view);
    for command in ["echo", "say", "connect", "mp3", "exec", "bind"] {
        assert!(rows.iter().all(|r| r.name != command), "{command} listed");
    }
    // A plain setting still is.
    assert!(rows.iter().any(|r| r.name == "fps_max"));
}

#[test]
fn a_password_value_is_never_listed_from_files() {
    let (_root, exe) = fake_game("secret_files");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let rows = rows_from_files(&view);
    for name in ["password", "rcon_password"] {
        let secret = row(&rows, name);
        assert!(secret.protected && secret.value.is_none(), "{name}");
        // Where it is set is still shown, never what.
        assert_eq!(kind(secret.applies.as_ref()), Some("config"));
        assert!(every_value(secret).iter().all(String::is_empty), "{name}");
    }
    let json = serde_json::to_string(&rows).unwrap();
    assert!(!json.contains("hunter2") && !json.contains("s3cret"));
}

#[test]
fn live_set_by_names_the_source_of_the_current_value_and_the_batch_value_apart() {
    let (_root, exe) = fake_game("live");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let cvars = vec![
        cvar("fps_max", "250"),
        cvar("hud_deathnotice_time", "10"),
        cvar("volume", "0.8"),
        cvar("cl_bob", "0.01"),
    ];
    let (rows, not_settings) = rows_from_game(&cvars, Some(&view));
    assert_eq!(rows.len(), cvars.len(), "every cvar the game has, no more");

    // A default nobody states: listed, with no source.
    let volume = row(&rows, "volume");
    assert_eq!(volume.value.as_deref(), Some("0.8"));
    assert!(volume.stated.is_empty() && volume.applies.is_none());
    assert!(volume.batch_sets.is_none() && !volume.changed_in_game);

    // The game has movie.cfg's 10: that is what set it; a batch's Initial
    // Command would set 555, shown apart.
    let notice = row(&rows, "hud_deathnotice_time");
    assert_eq!(notice.value.as_deref(), Some("10"));
    let applies = notice.applies.as_ref().expect("a source");
    assert_eq!(
        (applies.file.as_deref(), applies.value.as_str()),
        (Some("movie.cfg"), "10")
    );
    let batch = notice.batch_sets.as_ref().expect("a batch value");
    assert_eq!(
        (batch.kind.as_str(), batch.value.as_str()),
        ("initial", "555")
    );
    assert!(!notice.changed_in_game);

    // Only an After states 0.01: it is the source; the Before is the batch's.
    let bob = row(&rows, "cl_bob");
    assert_eq!(kind(bob.applies.as_ref()), Some("after"));
    assert_eq!(kind(bob.batch_sets.as_ref()), Some("before"));

    // config.cfg says 100, the game has 250: changed in game, no source.
    let fps = row(&rows, "fps_max");
    assert!(fps.changed_in_game && fps.applies.is_none());

    // Stated names the game has no cvar for: HLAE's mirv_ commands, or a
    // cvar of a hook this game doesn't have.
    assert!(not_settings.contains(&"mirv_movie_fps".to_string()));
    assert!(not_settings.contains(&"gl_monolights".to_string()));
    assert!(!not_settings.contains(&"cl_bob".to_string()));
    assert!(!not_settings.contains(&"volume".to_string()));
}

#[test]
fn live_a_game_at_the_batch_value_is_set_by_the_batch_and_not_flagged() {
    let (_root, exe) = fake_game("at_batch");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let (rows, _) = rows_from_game(&[cvar("hud_deathnotice_time", "555")], Some(&view));
    assert_eq!(kind(rows[0].applies.as_ref()), Some("initial"));
    assert!(rows[0].batch_sets.is_none() && !rows[0].changed_in_game);
}

#[test]
fn live_a_value_no_source_states_is_changed_in_game() {
    let (_root, exe) = fake_game("seven");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let (rows, _) = rows_from_game(&[cvar("hud_deathnotice_time", "7")], Some(&view));
    assert!(rows[0].changed_in_game && rows[0].applies.is_none());
    assert_eq!(kind(rows[0].batch_sets.as_ref()), Some("initial"));
}

#[test]
fn live_a_quoted_value_with_spaces_is_attributed() {
    let (_root, exe) = fake_game("live_quoted");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let (rows, _) = rows_from_game(&[cvar("con_color", "255 155 50")], Some(&view));
    assert_eq!(kind(rows[0].applies.as_ref()), Some("config"));
    assert!(!rows[0].changed_in_game);
}

#[test]
fn live_a_password_value_is_never_listed() {
    let (_root, exe) = fake_game("secret_live");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    // An older hook could send a value; the name alone hides it.
    let cvars = [
        cvar("password", "hunter2"),
        cvar("rcon_password", "s3cret"),
        LiveCvar {
            name: "sv_flagged".into(),
            flags: 1 << 5,
            value: String::new(),
        },
    ];
    let (rows, _) = rows_from_game(&cvars, Some(&view));
    for secret in &rows {
        assert!(
            secret.protected && secret.value.is_none(),
            "{}",
            secret.name
        );
        assert!(every_value(secret).iter().all(String::is_empty));
        assert!(!secret.changed_in_game);
    }
    let json = serde_json::to_string(&rows).unwrap();
    assert!(!json.contains("hunter2") && !json.contains("s3cret"));
}

#[test]
fn secret_names_cover_every_password_and_rcon_cvar() {
    for name in ["password", "rcon_password", "sv_password", "RCON_ADDRESS"] {
        assert!(is_secret_name(name), "{name}");
    }
    // Privileged in the game; a config file carries no flags, so by name.
    assert!(is_secret_name("sv_logsecret"));
    assert!(!is_secret_name("fps_max"));
}

#[test]
fn numbers_that_read_the_same_are_not_a_change() {
    let (_root, exe) = fake_game("same");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let (rows, _) = rows_from_game(&[cvar("fps_max", "100.000000")], Some(&view));
    assert!(!rows[0].changed_in_game);
    assert_eq!(kind(rows[0].applies.as_ref()), Some("config"));
}

#[test]
fn the_in_game_windows_saved_settings_are_a_source() {
    let (root, exe) = fake_game("studio_settings");
    let ui = root.join("dod_addon").join("dodstudio_ui");
    std::fs::create_dir_all(&ui).unwrap();
    std::fs::write(
        ui.join("settings.cfg"),
        "ds_hud_hide_weapon_list \"1\"\nfps_max \"144\"\n",
    )
    .unwrap();
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let (rows, _) = rows_from_game(&[cvar("ds_hud_hide_weapon_list", "1")], Some(&view));
    let applies = rows[0].applies.as_ref().expect("a source");
    assert_eq!(
        (applies.kind.as_str(), applies.line),
        ("studioSettings", Some(1))
    );
    assert!(!rows[0].changed_in_game);
    // It runs after the configs: its fps_max is the value from files.
    let files = rows_from_files(&view);
    assert_eq!(row(&files, "fps_max").value.as_deref(), Some("144"));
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

fn game(pid: u32, exe: Option<&str>) -> RunningGame {
    RunningGame {
        pid,
        exe: exe.map(str::to_string),
        ..RunningGame::default()
    }
}

#[test]
fn only_games_of_the_configured_install_are_asked() {
    let (root, exe) = fake_game("install");
    let other = root.join("other").join("hl.exe");
    let other = other.to_string_lossy();
    assert!(same_install(&exe, &exe));
    assert!(!same_install(&other, &exe));

    let games = [game(1, Some(&other)), game(2, Some(&exe))];
    assert_eq!(games_to_ask(&games, &exe), Ok(vec![2]));
    assert_eq!(games_to_ask(&games[..1], &exe), Err(NotLive::OtherInstall));
}

#[test]
fn no_game_is_asked_without_an_hl_exe_path() {
    let games = [game(1, None), game(2, Some("C:/Games/hl.exe"))];
    assert_eq!(games_to_ask(&games, ""), Err(NotLive::NoPath));
    assert_eq!(games_to_ask(&games, " \"\" "), Err(NotLive::NoPath));
}

#[test]
fn a_game_whose_install_windows_withholds_is_not_asked() {
    let (_root, exe) = fake_game("unknown");
    assert_eq!(
        games_to_ask(&[game(1, None)], &exe),
        Err(NotLive::UnknownInstall)
    );
}
