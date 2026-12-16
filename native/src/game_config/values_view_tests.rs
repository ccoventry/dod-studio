use super::*;
use crate::game_config::cfg_report::stated_for_view;
use crate::game_config::cfg_scan::ValueSource;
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
        .chain(row.start_sets.iter())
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

/// One Initial Commands line holding several commands states each, the
/// `exec`'s file where it stands, as the pipeline reads it (#1975).
#[test]
fn from_files_a_line_with_several_commands_states_each_in_order() {
    let (root, exe) = fake_game("split_line");
    std::fs::write(root.join("dod").join("dice.cfg"), "r_decals 512\n").unwrap();
    let mut request = request(&exe);
    request.init_commands = vec![
        "exec dice.cfg; r_decals 64".to_string(),
        "fps_max 200; cl_bob 0.02".to_string(),
    ];
    let view = stated_for_view(&request).expect("game folder");
    let rows = rows_from_files(&view);
    let decals = row(&rows, "r_decals");
    let stated: Vec<(&str, &str)> = decals
        .stated
        .iter()
        .map(|s| (s.kind.as_str(), s.value.as_str()))
        .collect();
    assert_eq!(stated, [("exec", "512"), ("initial", "64")]);
    assert_eq!(decals.value.as_deref(), Some("64"));
    let fps = row(&rows, "fps_max");
    assert_eq!(fps.value.as_deref(), Some("200"));
    assert_eq!(kind(fps.applies.as_ref()), Some("initial"));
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

/// The hook's copy of the rule is tested on the same list.
#[test]
fn secret_names_are_hidden_and_ordinary_ones_are_not() {
    let list = include_str!("../../../test-fixtures/secret_cvar_names.txt");
    let mut seen = [0, 0];
    for line in list.lines().filter(|l| !l.starts_with('#')) {
        let (verdict, name) = line.split_once(' ').expect("a verdict and a name");
        let hide = verdict == "hide";
        assert_eq!(is_secret_name(name), hide, "{line}");
        seen[usize::from(hide)] += 1;
    }
    assert!(seen[0] > 5 && seen[1] > 10, "{seen:?}");
}

#[test]
fn live_a_stated_password_is_told_apart_from_one_nobody_states() {
    let (_root, exe) = fake_game("secret_stated");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let cvars = [cvar("rcon_password", ""), cvar("sv_password", "")];
    let (rows, _) = rows_from_game(&cvars, Some(&view));
    let stated = row(&rows, "rcon_password");
    assert_eq!(kind(stated.stated.first()), Some("config"));
    // A config line is what a new game sets, never a batch.
    assert_eq!(kind(stated.start_sets.as_ref()), Some("config"));
    assert!(stated.applies.is_none() && stated.batch_sets.is_none());
    let unstated = row(&rows, "sv_password");
    assert!(unstated.stated.is_empty() && unstated.start_sets.is_none());
}

#[test]
fn live_a_config_value_is_what_a_new_game_sets_not_a_batch() {
    let (_root, exe) = fake_game("start_sets");
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let cvars = [cvar("fps_max", "250"), cvar("hud_deathnotice_time", "7")];
    let (rows, _) = rows_from_game(&cvars, Some(&view));
    let fps = row(&rows, "fps_max");
    assert!(fps.batch_sets.is_none());
    let start = fps.start_sets.as_ref().expect("a new game's value");
    assert_eq!(
        (start.kind.as_str(), start.value.as_str()),
        ("config", "100")
    );
    // An Initial Command states this one last: the batch's.
    let notice = row(&rows, "hud_deathnotice_time");
    assert_eq!(kind(notice.batch_sets.as_ref()), Some("initial"));
    assert!(notice.start_sets.is_none());
}

/// `name`'s row with the game at `live`, its configs at `config` (in order),
/// and `init` and an After in Studio's lists.
fn attributed(
    config: &[&str],
    init: Option<&str>,
    after: Option<&str>,
    live: &str,
) -> SettingValueRow {
    let mut pool: Vec<StatedValue> = config
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let file = "config.cfg".into();
            stated(v, ValueSource::Config { file, line: i + 1 })
        })
        .collect();
    pool.extend(init.map(|v| stated(v, ValueSource::Initial)));
    let offset_seconds = 1.0;
    let after = after.map(|v| stated(v, ValueSource::ScheduledAfter { offset_seconds }));
    attributed_to(pool, after, live)
}

fn stated(value: &str, source: ValueSource) -> StatedValue {
    StatedValue {
        value: value.to_string(),
        source,
    }
}

/// The row of a setting stated by `pool` (in run order) and `after`, with the
/// game at `live`.
fn attributed_to(
    pool: Vec<StatedValue>,
    after: Option<StatedValue>,
    live: &str,
) -> SettingValueRow {
    let name = "cl_x".to_string();
    let view = StatedForView {
        afters: after.map(|v| (name.clone(), v)).into_iter().collect(),
        pool: vec![(name, pool)],
    };
    rows_from_game(&[cvar("cl_x", live)], Some(&view))
        .0
        .remove(0)
}

/// The in-game window's saved settings are start-up's too.
#[test]
fn live_an_in_game_setting_counts_as_set_at_start_up() {
    let pool = || {
        vec![
            stated("1", ValueSource::StudioSettings { line: 1 }),
            stated("1", ValueSource::Initial),
        ]
    };
    let row = attributed_to(pool(), None, "1");
    assert_eq!(kind(row.applies.as_ref()), Some("studioSettings"));
    assert!(row.batch_sets.is_none());
    let row = attributed_to(pool(), None, "0");
    assert!(row.changed_in_game && row.applies.is_none());
}

/// A file an Initial Command execs runs in a batch, not at start-up.
#[test]
fn live_a_setting_only_an_initial_execs_file_states_is_a_batchs() {
    let file = "movie.cfg".into();
    let pool = vec![stated("5", ValueSource::Exec { file, line: 1 })];
    let row = attributed_to(pool, None, "4");
    assert!(!row.changed_in_game && row.applies.is_none());
    assert_eq!(kind(row.batch_sets.as_ref()), Some("exec"));
    assert!(row.start_sets.is_none());
}

#[test]
fn live_the_start_up_value_is_named_before_a_batch_command_at_the_same_value() {
    // No batch need have run: the config has.
    let both = attributed(&["100"], Some("100"), None, "100");
    assert_eq!(kind(both.applies.as_ref()), Some("config"));
    // The batch command changes nothing, so it is only listed as stated.
    assert!(both.batch_sets.is_none() && both.start_sets.is_none());
    assert_eq!(both.stated.len(), 2);
    let after = attributed(&["0"], None, Some("0"), "0");
    assert_eq!(kind(after.applies.as_ref()), Some("config"));
    assert!(after.batch_sets.is_none() && after.start_sets.is_none());
    // Of two config lines at that value, the later one.
    let twice = attributed(&["5", "5"], None, None, "5");
    assert_eq!(twice.applies.and_then(|s| s.line), Some(2));
}

#[test]
fn live_a_setting_only_a_batch_states_is_not_changed_before_the_batch() {
    // The game's default: nothing has set it yet.
    let row = attributed(&[], Some("5"), None, "4");
    assert!(!row.changed_in_game && row.applies.is_none());
    assert_eq!(kind(row.batch_sets.as_ref()), Some("initial"));
    let row = attributed(&[], None, Some("5"), "4");
    assert!(!row.changed_in_game && row.applies.is_none());
    // A config sets it at start-up, so here something did change it.
    assert!(attributed(&["6"], Some("5"), None, "4").changed_in_game);
}

#[test]
fn live_a_config_value_another_line_replaced_is_not_what_set_it() {
    // Start-up ended on 10, so a 6 now is the Initial Command's.
    let row = attributed(&["6", "10"], Some("6"), None, "6");
    assert_eq!(kind(row.applies.as_ref()), Some("initial"));
    assert!(row.batch_sets.is_none() && row.start_sets.is_none());
    // With nothing else at that value, something put it back.
    let row = attributed(&["6", "10"], None, None, "6");
    assert!(row.changed_in_game && row.applies.is_none());
    assert_eq!(row.start_sets.and_then(|s| s.line), Some(2));
}

#[test]
fn a_quoted_alias_or_exec_in_a_config_is_read_as_the_command_it_is() {
    let (root, exe) = fake_game("quoted_commands");
    std::fs::write(
        root.join("dod").join("config.cfg"),
        "\"alias\" \"password hunter2\"\n\"bind\" \"password hunter2\"\n\"exec\" \"movie.cfg\"\n",
    )
    .unwrap();
    let view = stated_for_view(&request(&exe)).expect("game folder");
    let rows = rows_from_files(&view);
    assert!(!serde_json::to_string(&rows).unwrap().contains("hunter2"));
    assert!(rows.iter().all(|r| r.name != "alias" && r.name != "bind"));
    // movie.cfg was followed.
    assert_eq!(row(&rows, "hud_deathnotice_time").stated.len(), 2);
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

/// The hook picks the folder, then reads the file there only.
#[test]
fn the_in_game_settings_come_from_the_folder_the_hook_reads() {
    let (root, _exe) = fake_game("studio_settings_folder");
    let dod = root.join("dod");
    let old = dod.join("dodstudio_ui");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("settings.cfg"), "fps_max \"144\"\n").unwrap();
    // Only `dod` has the folder: its file.
    assert_eq!(studio_settings(&dod).len(), 1);
    // The addon has one with nothing saved yet: no settings, not the old file.
    std::fs::create_dir_all(root.join("dod_addon").join("dodstudio_ui")).unwrap();
    assert!(studio_settings(&dod).is_empty());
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

#[test]
fn with_two_installs_open_only_the_configured_ones_game_is_read() {
    let (root, exe) = fake_game("two_installs");
    let other = root.join("other").join("hl.exe");
    let other = other.to_string_lossy();
    for games in [
        [game(1, Some(&other)), game(2, Some(&exe))],
        [game(2, Some(&exe)), game(1, Some(&other))],
    ] {
        let mut read = Vec::new();
        let asked = ask_games(&games, &exe, |pid| {
            read.push(pid);
            Ok(CvarAnswer::Values(vec![cvar("from_pid", &pid.to_string())]))
        });
        assert_eq!(asked, Asked::Live(2, vec![cvar("from_pid", "2")]));
        assert_eq!(read, [2], "the other install's pipe is never opened");
    }
    // Only the other install's game runs: nothing is read.
    let asked = ask_games(&[game(1, Some(&other))], &exe, |pid| {
        panic!("read {pid}");
    });
    assert_eq!(asked, Asked::NotLive(NotLive::OtherInstall, None));
}

#[test]
fn with_two_games_of_one_install_the_first_to_answer_is_shown() {
    let (_root, exe) = fake_game("two_games");
    let games = [1, 2, 3].map(|pid| game(pid, Some(&exe)));
    let mut read = Vec::new();
    let asked = ask_games(&games, &exe, |pid| {
        read.push(pid);
        Ok(match pid {
            1 => CvarAnswer::NotListening,
            _ => CvarAnswer::Values(vec![cvar("from_pid", &pid.to_string())]),
        })
    });
    assert_eq!(asked, Asked::Live(2, vec![cvar("from_pid", "2")]));
    assert_eq!(read, [1, 2], "not asked past the first answer");
    // None answers: the last reason given, a game without the pipe aside.
    let asked = ask_games(&games[..2], &exe, |pid| {
        Ok(match pid {
            1 => CvarAnswer::Busy,
            _ => CvarAnswer::NotListening,
        })
    });
    assert_eq!(asked, Asked::NotLive(NotLive::Busy, None));
}

/// The defaults of an install of `hw_dll` with Day of Defeat's own client.
fn defaults_of(hw_dll: (u32, u32)) -> CvarDefaults {
    CvarDefaults::for_dlls(Some(hw_dll.into()), None, false)
}
const PRE_HW_DLL: (u32, u32) = (0x5f3d_8dcc, 0x0125_9000);

#[test]
fn a_value_differs_from_its_default_as_the_console_compares_them() {
    let cvars = [
        cvar("gamma", "2.500000"),
        cvar("fps_max", "250"),
        cvar("sv_contact", ""),
        cvar("mirv_movie_fps", "60"),
    ];
    let (mut rows, _) = rows_from_game(&cvars, None);
    add_defaults(&mut rows, &defaults_of(PRE_HW_DLL));
    let gamma = row(&rows, "gamma");
    assert_eq!(gamma.default.as_ref().unwrap().value, "2.5");
    assert!(!gamma.differs_from_default);
    assert!(row(&rows, "fps_max").differs_from_default);
    assert!(!row(&rows, "sv_contact").differs_from_default);
    // HLAE's: no default is known, so nothing is said to differ.
    let hlae = row(&rows, "mirv_movie_fps");
    assert_eq!(hlae.default, None);
    assert!(!hlae.differs_from_default);
}

#[test]
fn a_hidden_setting_is_never_compared_with_its_default() {
    let (mut rows, _) = rows_from_game(&[cvar("rcon_password", "s3cret")], None);
    add_defaults(&mut rows, &defaults_of(PRE_HW_DLL));
    assert_eq!(rows[0].default, None);
    assert!(!rows[0].differs_from_default);
}

#[test]
fn the_files_view_compares_what_a_highlight_records_at() {
    let (_root, exe) = fake_game("defaults");
    let mut rows = rows_from_files(&stated_for_view(&request(&exe)).unwrap());
    add_defaults(&mut rows, &defaults_of(PRE_HW_DLL));
    // `fps_max "100"` in config.cfg, 100.0 in the engine.
    let fps_max = row(&rows, "fps_max");
    assert_eq!(fps_max.default.as_ref().unwrap().value, "100.0");
    assert!(!fps_max.differs_from_default);
}

#[test]
fn an_install_whose_engine_is_not_known_names_no_build() {
    // `fake_game` has no hw.dll.
    let (_root, exe) = fake_game("defaults_unknown");
    let values = setting_values(&request(&exe), None);
    assert_eq!(values.defaults_of, None);
    assert_eq!(row(&values.rows, "fps_max").default, None);
}

/// Values are compared as numbers only when the whole text is one. The
/// engine's own `atof` would read `1.0f` and `1` alike, but also
/// `255 155 50` and `255 180 30` (`con_color`), which are two colours.
#[test]
fn text_that_only_starts_with_a_number_is_compared_as_text() {
    let cvars = [
        cvar("con_color", "255 155 50"),
        cvar("fps_max", "100.0f"),
        cvar("gamma", " 2.5"),
    ];
    let (mut rows, _) = rows_from_game(&cvars, None);
    add_defaults(&mut rows, &defaults_of(PRE_HW_DLL));
    assert!(rows.iter().all(|row| row.differs_from_default));
}

#[test]
fn a_config_value_the_game_replaces_is_not_a_change() {
    let (root, exe) = fake_game("set_by_game");
    std::fs::write(
        root.join("dod").join("config.cfg"),
        "room_refl 0.7\ngl_overbright 1\n",
    )
    .unwrap();
    let mut rows = rows_from_files(&stated_for_view(&request(&exe)).unwrap());
    add_defaults(&mut rows, &defaults_of(PRE_HW_DLL));
    let room = row(&rows, "room_refl");
    assert!(room.set_by_game && !room.differs_from_default);
    // The engine clears it before the configs run, so a config's value lasts.
    let overbright = row(&rows, "gl_overbright");
    assert!(!overbright.set_by_game && overbright.differs_from_default);
    // The game's own value is compared as any other.
    let (mut live, _) = rows_from_game(&[cvar("room_refl", "0.7")], None);
    add_defaults(&mut live, &defaults_of(PRE_HW_DLL));
    assert!(!live[0].set_by_game && live[0].differs_from_default);
}

#[test]
fn a_setting_only_the_other_build_has_says_so() {
    let (root, exe) = fake_game("other_build");
    std::fs::write(
        root.join("dod").join("config.cfg"),
        "gl_use_shaders 0\nmirv_x 1\n",
    )
    .unwrap();
    let mut rows = rows_from_files(&stated_for_view(&request(&exe)).unwrap());
    add_defaults(&mut rows, &defaults_of(PRE_HW_DLL));
    let shaders = row(&rows, "gl_use_shaders");
    assert!(shaders.only_in_other_build && !shaders.differs_from_default);
    assert!(!row(&rows, "mirv_x").only_in_other_build);
}

#[test]
fn a_quoted_game_path_finds_the_configs_too() {
    let (_root, exe) = fake_game("quoted_path");
    let values = setting_values(&request(&format!(" \"{exe}\" ")), None);
    assert!(values.game_dir_found);
    assert_eq!(row(&values.rows, "fps_max").value.as_deref(), Some("100"));
}

#[test]
fn an_open_games_hook_is_the_loaded_one_and_a_closed_ones_the_file() {
    let dll = std::path::Path::new("hook.dll");
    let file = |_: &std::path::Path| Some(b"file".to_vec());
    let loaded = |pid| (pid == 7).then(|| b"loaded".to_vec());
    let read = |pid| hook_bytes(pid, Some(dll), loaded, file);
    assert_eq!(read(Some(7)).as_deref(), Some(b"loaded".as_slice()));
    // A loaded hook that can't be read is never made up for by the file.
    assert_eq!(read(Some(8)), None);
    assert_eq!(read(None).as_deref(), Some(b"file".as_slice()));
    assert_eq!(hook_bytes(None, None, loaded, file), None);
}

#[test]
fn a_closed_games_studio_defaults_are_those_of_the_hook_file() {
    let (root, exe) = fake_game("hook_file");
    std::fs::write(root.join("dod").join("config.cfg"), "ds_spec_match_pov 1\n").unwrap();
    let dll = root.join("hook.dll");
    let table = crate::game_config::cvar_defaults::DOD_STUDIO.as_bytes();
    for (bytes, known) in [(table, true), (b"MZ old hook".as_slice(), false)] {
        std::fs::write(&dll, bytes).unwrap();
        let values = setting_values(&request(&exe), Some(&dll));
        let pov = row(&values.rows, "ds_spec_match_pov");
        assert_eq!(values.studio_defaults_known, known);
        assert_eq!(pov.default.is_some(), known);
        assert_eq!(pov.differs_from_default, known);
    }
}
