use super::*;
use crate::patch::types::CustomCommand;
use crate::test_support::fake_game;

fn config_for(exe: &std::path::Path, init: &[&str]) -> PatcherConfig {
    PatcherConfig {
        game_path: exe.to_string_lossy().to_string(),
        init_commands: init.iter().map(|s| s.to_string()).collect(),
        ..PatcherConfig::default()
    }
}

fn stated(value: &str, source: SoundExportSource) -> StatedSoundExport {
    StatedSoundExport {
        value: value.to_string(),
        source,
    }
}

fn movie_cfg(line: usize) -> SoundExportSource {
    SoundExportSource::Config {
        file: "movie.cfg".to_string(),
        line,
    }
}

fn scheduled(value: &str, offset: f32, relation: CommandRelation) -> CustomCommand {
    CustomCommand {
        command: format!("mirv_movie_export_sound {value}"),
        offset,
        relation,
    }
}

/// Saves `body` over `file` with a later modified time, as an editor does.
fn save(file: &std::path::Path, body: &str) {
    std::fs::write(file, body).unwrap();
    std::fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();
}

#[test]
fn with_nothing_stating_it_studio_turns_sound_export_on() {
    let (_root, exe) = fake_game("sound_unstated", "echo hi\n", None);
    let config = config_for(&exe, &[]);
    assert_eq!(stated_sound_export(&config), None);
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 1")
    );
}

#[test]
fn a_config_that_turns_sound_off_is_kept_named_and_sent_again() {
    let (_root, exe) = fake_game(
        "sound_config_off",
        "exec movie.cfg\n",
        Some("mirv_movie_export_sound 0\n"),
    );
    let config = config_for(&exe, &[]);
    let found = stated_sound_export(&config).unwrap();
    assert!(found.is_off());
    assert_eq!(found.source, movie_cfg(1));
    // The config's own 0, so a game left open from a batch whose Initial
    // Command said 1 records as the config says (#725).
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 0"),
        "the config's 0 stands"
    );
}

#[test]
fn a_config_that_turns_sound_on_is_sent_again_as_its_own_value() {
    let (_root, exe) = fake_game(
        "sound_config_on",
        "exec movie.cfg\n",
        Some("mirv_movie_export_sound 1\n"),
    );
    let config = config_for(&exe, &[]);
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 1")
    );
}

#[test]
fn a_config_value_is_sent_as_written_or_as_the_game_reads_it() {
    assert_eq!(resent_value("1.0"), "1.0");
    assert_eq!(resent_value("2"), "2");
    assert_eq!(resent_value("off"), "0");
    assert_eq!(resent_value("1abc"), "1");
    assert_eq!(resent_value("00000000000000000001"), "1");
}

#[test]
fn a_config_nothing_runs_states_nothing() {
    let (_root, exe) = fake_game(
        "sound_config_unrun",
        "echo hi\n",
        Some("mirv_movie_export_sound 0\n"),
    );
    let config = config_for(&exe, &[]);
    assert_eq!(stated_sound_export(&config), None);
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 1")
    );
}

#[test]
fn initial_commands_outrank_a_config_and_studio_sends_nothing() {
    let (_root, exe) = fake_game("sound_init_outranks", "mirv_movie_export_sound 0\n", None);
    let config = config_for(&exe, &["mirv_movie_export_sound 1"]);
    let found = stated_sound_export(&config).unwrap();
    assert_eq!(found.source, SoundExportSource::Initial);
    assert!(!found.is_off());
    assert_eq!(sound_export_default(&config), None);
}

#[test]
fn the_last_initial_command_wins_like_the_console_does() {
    let config = PatcherConfig {
        init_commands: vec![
            "mirv_movie_export_sound 1".to_string(),
            "mirv_movie_export_sound 0".to_string(),
        ],
        ..PatcherConfig::default()
    };
    assert!(stated_sound_export(&config).unwrap().is_off());
}

#[test]
fn a_word_or_zero_point_zero_reads_as_off_like_atof() {
    let off = |value: &str| stated(value, SoundExportSource::Initial).is_off();
    assert!(off("0"));
    assert!(off("0.0"));
    assert!(off("off"));
    assert!(!off("1"));
}

#[test]
fn a_value_an_initial_exec_runs_names_its_file_and_line() {
    let (root, exe) = fake_game("sound_exec_source", "echo hi\n", None);
    std::fs::write(
        root.join("dod").join("quiet.cfg"),
        "echo quiet\nmirv_movie_export_sound 0\n",
    )
    .unwrap();
    let config = PatcherConfig {
        hook_runs_batch: true,
        ..config_for(&exe, &["exec quiet.cfg"])
    };
    assert_eq!(
        stated_sound_export(&config).unwrap().source,
        SoundExportSource::Exec {
            file: "quiet.cfg".to_string(),
            line: 2,
            exec: "exec quiet.cfg".to_string(),
        }
    );
    assert_eq!(sound_export_default(&config), None);
}

#[test]
fn an_obs_batch_sends_nothing() {
    let (_root, exe) = fake_game("sound_obs", "echo hi\n", None);
    let config = PatcherConfig {
        capture_mode: CaptureMode::Obs,
        ..config_for(&exe, &[])
    };
    assert_eq!(sound_export_default(&config), None);
}

#[test]
fn a_config_saved_between_batches_counts_in_the_next() {
    let (root, exe) = fake_game("sound_saved_between", "exec movie.cfg\n", Some("echo hi\n"));
    let config = config_for(&exe, &[]);
    let dir = root.join("dod");
    let first = super::super::hold_followed_execs(&config);
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 1")
    );
    drop(first);

    save(&dir.join("movie.cfg"), "mirv_movie_export_sound 0\n");
    let second = super::super::hold_followed_execs(&config);
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 0"),
        "Studio's 1 must not override the new 0"
    );
    drop(second);

    save(&dir.join("movie.cfg"), "echo hi\n");
    let _third = super::super::hold_followed_execs(&config);
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 1"),
        "the removed 0 states nothing"
    );
}

#[test]
fn a_batch_reads_its_start_up_configs_once_while_it_holds_them() {
    let (root, exe) = fake_game("sound_held", "exec movie.cfg\n", Some("echo hi\n"));
    let config = config_for(&exe, &[]);
    let hold = super::super::hold_followed_execs(&config);
    assert_eq!(stated_sound_export(&config), None);
    save(
        &root.join("dod").join("movie.cfg"),
        "mirv_movie_export_sound 0\n",
    );
    assert_eq!(stated_sound_export(&config), None, "the batch's own read");
    drop(hold);
    let _next = super::super::hold_followed_execs(&config);
    assert!(
        stated_sound_export(&config).unwrap().is_off(),
        "the next batch's read"
    );
}

#[test]
fn scheduled_commands_are_read_in_firing_order() {
    let config = PatcherConfig {
        custom_commands: vec![
            scheduled("1", 1.0, CommandRelation::Before),
            scheduled("0", 3.0, CommandRelation::Before),
            scheduled("0", 2.0, CommandRelation::After),
            scheduled("1", 0.5, CommandRelation::After),
        ],
        ..PatcherConfig::default()
    };
    let found = scheduled_sound_export(&config);
    // Befores furthest back first, so the 1 s one fires last; Afters nearest
    // first, so the 2 s one fires last.
    assert_eq!(found.before_clip.unwrap().value, "1");
    assert_eq!(found.from_clip_on.unwrap().value, "0");
}

#[test]
fn a_patched_batch_reads_no_scheduled_line_the_demo_filter_drops() {
    let mut config = PatcherConfig {
        custom_commands: vec![CustomCommand {
            command: "exec x.cfg; mirv_movie_export_sound 0".to_string(),
            offset: 1.0,
            relation: CommandRelation::Before,
        }],
        hook_runs_batch: false,
        ..PatcherConfig::default()
    };
    assert_eq!(scheduled_sound_export(&config).before_clip, None);
    config.hook_runs_batch = true;
    assert_eq!(
        scheduled_sound_export(&config).before_clip.unwrap().value,
        "0"
    );
}

fn line(mode: CaptureMode, found: Option<&StatedSoundExport>) -> Option<String> {
    sound_export_line(mode, found, &ScheduledSoundExports::default())
}

#[test]
fn an_obs_batch_writes_no_sound_line() {
    assert_eq!(line(CaptureMode::Obs, None), None);
    let off = stated("0", movie_cfg(3));
    assert_eq!(line(CaptureMode::Obs, Some(&off)), None);
}

#[test]
fn the_line_says_studio_turned_sound_on_when_nothing_states_it() {
    use crate::messages::sound_export as text;
    assert_eq!(
        line(CaptureMode::FrameSequence, None).unwrap(),
        text::on_by_studio(SOUND_EXPORT_CVAR, "1", false)
    );
    assert_eq!(
        line(CaptureMode::Agr, None).unwrap(),
        text::on_by_studio(SOUND_EXPORT_CVAR, "1", true)
    );
}

#[test]
fn the_line_names_a_stated_on_and_where_it_is() {
    let on = stated("1", movie_cfg(3));
    assert_eq!(
        line(CaptureMode::DirectToVideo, Some(&on)).unwrap(),
        "🔊 **Sound**: on, from `mirv_movie_export_sound 1` in `movie.cfg` line 3."
    );
}

#[test]
fn the_off_warning_names_the_file_an_initial_exec_runs() {
    let off = stated(
        "0",
        SoundExportSource::Exec {
            file: "quiet.cfg".to_string(),
            line: 1,
            exec: "exec quiet.cfg".to_string(),
        },
    );
    let text = line(CaptureMode::FrameSequence, Some(&off)).unwrap();
    assert!(
        text.contains("`quiet.cfg` line 1 (run by `exec quiet.cfg` in Initial Commands) turns"),
        "{text}"
    );
    assert!(
        text.contains("Render Studio gives each clip a silent sound track"),
        "{text}"
    );
}

#[test]
fn the_off_warning_in_agr_mode_names_the_agr_s_sound() {
    let off = stated("0", SoundExportSource::Initial);
    let text = line(CaptureMode::Agr, Some(&off)).unwrap();
    assert!(
        text.contains("no `.agr` gets its sound beside it"),
        "{text}"
    );
    assert!(!text.contains("Render Studio"), "{text}");
    assert!(
        !text.contains("Blender"),
        "the Blender page never reads the .wav: {text}"
    );
}

#[test]
fn a_scheduled_before_decides_what_recording_sees() {
    let on = stated("1", movie_cfg(3));
    let found = ScheduledSoundExports {
        before_clip: Some(ScheduledSoundExport {
            value: "0".to_string(),
            offset_seconds: 2.0,
            relation: CommandRelation::Before,
        }),
        from_clip_on: None,
    };
    let text = sound_export_line(CaptureMode::FrameSequence, Some(&on), &found).unwrap();
    assert!(text.starts_with("⚠️ **No sound"), "{text}");
    assert!(
        text.contains("Scheduled Commands (2 s before each highlight)"),
        "{text}"
    );
    // And a scheduled 1 over a config's 0 records sound.
    let off = stated("0", movie_cfg(3));
    let found = ScheduledSoundExports {
        before_clip: Some(ScheduledSoundExport {
            value: "1".to_string(),
            offset_seconds: 2.0,
            relation: CommandRelation::Before,
        }),
        from_clip_on: None,
    };
    let text = sound_export_line(CaptureMode::FrameSequence, Some(&off), &found).unwrap();
    assert!(text.starts_with("🔊 **Sound**: on"), "{text}");
}

#[test]
fn a_scheduled_after_that_turns_sound_the_other_way_is_noted() {
    let after = |value: &str| ScheduledSoundExports {
        before_clip: None,
        from_clip_on: Some(ScheduledSoundExport {
            value: value.to_string(),
            offset_seconds: 1.5,
            relation: CommandRelation::After,
        }),
    };
    let text = sound_export_line(CaptureMode::FrameSequence, None, &after("0")).unwrap();
    assert!(
        text.ends_with(
            "A Scheduled Command 1.5 s after each highlight then sets `mirv_movie_export_sound \
             0`, which turns sound off for any later highlight of the same demo."
        ),
        "{text}"
    );
    let same = sound_export_line(CaptureMode::FrameSequence, None, &after("1")).unwrap();
    assert!(!same.contains("Scheduled"), "{same}");
}

/// A batch with a 5 s start lead whose Scheduled Commands are `commands`.
fn leading_by_5(exe: &std::path::Path, commands: Vec<CustomCommand>) -> PatcherConfig {
    PatcherConfig {
        record_start_lead: 5.0,
        custom_commands: commands,
        ..config_for(exe, &[])
    }
}

/// Seen in the game: with a 0 set 1 s before the kills, the first take had its
/// `sound.wav` and the next one none, under a line that said no take gets one.
#[test]
fn a_before_inside_the_clip_changes_only_later_highlights() {
    let (_root, exe) = fake_game("sound_inside_clip", "echo hi\n", None);
    let config = leading_by_5(&exe, vec![scheduled("0", 1.0, CommandRelation::Before)]);
    let text = line_for(&config).unwrap();
    assert!(text.starts_with("🔊 **Sound**: on."), "{text}");
    assert!(
        text.ends_with(
            "A Scheduled Command 1 s before each highlight, once its capture has started, then \
             sets `mirv_movie_export_sound 0`, which turns sound off for any later highlight of \
             the same demo."
        ),
        "{text}"
    );
}

#[test]
fn a_before_counts_for_its_own_clip_only_ahead_of_the_start_lead() {
    let (_root, exe) = fake_game("sound_ahead_of_clip", "echo hi\n", None);
    for (offset, own_clip) in [(4.9, false), (5.0, false), (5.1, true)] {
        let before = scheduled("0", offset, CommandRelation::Before);
        let found = scheduled_sound_export(&leading_by_5(&exe, vec![before]));
        assert_eq!(found.before_clip.is_some(), own_clip, "{offset}");
        assert_eq!(found.from_clip_on.is_some(), !own_clip, "{offset}");
    }
}

#[test]
fn an_after_runs_later_than_a_before_inside_the_clip() {
    let (_root, exe) = fake_game("sound_inside_then_after", "echo hi\n", None);
    let config = leading_by_5(
        &exe,
        vec![
            scheduled("1", 2.0, CommandRelation::After),
            scheduled("0", 1.0, CommandRelation::Before),
        ],
    );
    // Off inside each clip and on again after it: every take has sound.
    let text = line_for(&config).unwrap();
    assert!(!text.contains("Scheduled"), "{text}");
}

#[test]
fn the_line_for_a_config_reads_its_scheduled_commands_too() {
    let (_root, exe) = fake_game("sound_line_sched", "echo hi\n", None);
    let config = PatcherConfig {
        custom_commands: vec![scheduled("0", 1.0, CommandRelation::Before)],
        ..config_for(&exe, &[])
    };
    assert!(line_for(&config).unwrap().starts_with("⚠️ **No sound"));
}

/// `config.cfg` runs after `autoexec.cfg` (`docs/goldsrc_dod_quirks.md`,
/// Command Precedence), so its 0 is what the game ends on, and Studio must
/// send that 0, never autoexec's 1. Studio sends the config's value again
/// every batch, so the order of `cfg_scan`'s entry list decides what the
/// game gets.
#[test]
fn a_config_cfg_0_after_an_autoexec_cfg_1_is_never_overridden() {
    let (root, exe) = fake_game(
        "sound_autoexec_then_config",
        "mirv_movie_export_sound 0\n",
        None,
    );
    std::fs::write(
        root.join("dod").join("autoexec.cfg"),
        "mirv_movie_export_sound 1\n",
    )
    .unwrap();
    let config = config_for(&exe, &[]);
    assert_eq!(
        stated_sound_export(&config).map(|s| s.source),
        Some(SoundExportSource::Config {
            file: "config.cfg".to_string(),
            line: 1,
        })
    );
    assert_eq!(
        sound_export_default(&config).as_deref(),
        Some("mirv_movie_export_sound 0"),
        "the 0 the game ends on stands"
    );
}
