//! The init commands a capture runs at demo load, and the check that each
//! fits a demo's command frame.

use crate::decals::MAX_RENDER_DECALS;
use crate::patch::MAX_CONSOLE_CMD_SAFE_LEN;
use crate::patch::builder::{RUN_IN_BACKGROUND, STAY_BEHIND, obs_game_fps_max};
use crate::patch::types::{PatchJob, PatcherConfig};

/// The commands in `commands` that cannot fit one ConsoleCommand frame (64
/// bytes or more, so no room for the NUL), in the order given. Initial and
/// Scheduled Commands are each written into exactly one frame, as typed, so
/// these have to be refused before a batch starts (#453) rather than reach
/// `engine::write_console_cmd`.
pub fn too_long_commands(commands: &[String]) -> Vec<String> {
    commands
        .iter()
        .filter(|c| c.len() > MAX_CONSOLE_CMD_SAFE_LEN)
        .cloned()
        .collect()
}

/// Every command the engine will run at demo load: the user's own init
/// commands, then the ones the pipeline adds for itself.
///
/// Extracted so it can be asked ahead of a capture as well as during one. The
/// app's own additions override whatever the game's configs set — `capture_fps`
/// beats a `mirv_movie_fps` in `movie.cfg` — or fill in what nothing states,
/// and a user is entitled to know that before it happens rather than by
/// noticing the result. Sound export and the decal pin are the exceptions:
/// each is left out when Initial Commands state it (for the pin, an `r_decals`
/// the pipeline reads), and when only a config the game runs at start-up
/// states it, that config's own value is sent again (`sound_export`, #2300;
/// `decal_pin`, #2057, after the demo loads).
pub fn final_init_commands(config: &PatcherConfig) -> Vec<String> {
    let mut out = config.init_commands.clone();
    out.push("sys_autodir".to_string());
    // AGR mode's sound-only movie (#450) runs at the AGR rate: the movie
    // recorder pins the timestep to `1 / mirv_movie_fps`, and that has to be
    // the timestep the `.agr` is stamped with.
    let movie_fps = if config.capture_mode == crate::patch::CaptureMode::Agr {
        config.effective_agr_fps()
    } else {
        config.capture_fps
    };
    out.push(format!("mirv_movie_fps {movie_fps}"));
    // HLAE writes a take's `sound.wav` only with sound export on, and leaves
    // it off. Studio's 1 when nothing states it, a config's own value again
    // when only a config does, nothing when Initial Commands do, so a user's
    // 0 stands (#2300; `sound_export`). None in OBS mode: HLAE records
    // nothing there.
    out.extend(super::sound_export::sound_export_default(config));

    // A batch runs at full speed with another window in front: without it the
    // engine waits up to 20 ms for input every frame while it isn't the active
    // app, which slows the fast-forward between clips 5-8x (measured on both
    // builds). The hook DLL's setting; without the hook it is an unknown
    // command and does nothing. Whether the window stays behind is a separate
    // setting, sent as 0 too when the user wants to watch, so a game left
    // running from an earlier batch (#666) drops it.
    out.push(format!("{RUN_IN_BACKGROUND} 1"));
    out.push(format!(
        "{STAY_BEHIND} {}",
        u8::from(config.keep_game_behind)
    ));

    // OBS mode is real time: HLAE issues no `mirv_movie_start` at all, so
    // `mirv_movie_fps` above is inert on this path — nothing reads it. OBS
    // samples whatever frame the game last drew, once per frame of its own
    // `obs_capture_fps` (obs::provision::ensure_dod_studio_setup), so the
    // game has to draw faster than that: at exactly OBS's rate the two beat
    // against each other and OBS repeats a frame every time the game is a
    // little late. Measured (#645, POST, 120 fps): 1.5-2.1% repeated frames
    // with `fps_max` at OBS's rate, 0.2-0.8% with the game drawing faster.
    // Hence twice OBS's rate, and `gl_vsync 0`, since vsync would cap the
    // game at the monitor's refresh, below OBS's rate on a 60 Hz screen.
    // `fps_override 1` first: GoldSrc's default `fps_max` ceiling (~100) is
    // below these, and `fps_max` alone is silently clamped under it.
    if config.capture_mode == crate::patch::CaptureMode::Obs {
        out.push("fps_override 1".to_string());
        out.push(format!("fps_max {}", obs_game_fps_max(config)));
        out.push("gl_vsync 0".to_string());
    }

    // The decal flush needs the ring set once, at demo load, and never again.
    // r_decals bounds how far the rotating index may travel before it wraps; it
    // does not evict anything, so lowering it once decals have accumulated
    // strands every one sitting above the new limit.
    //
    // The sweep is sized to that same number, so there is only one number here
    // and `r_decals` is where the engine reads it, at the same precedence
    // `ring_limit` itself resolves (see that function): Initial Commands, then
    // an executed config, then the app's own default. When Initial Commands
    // state it (in a Seek Between Clips batch, a config an Initial Command
    // `exec`s included, #1975), that line is already the pin: it runs after
    // the demo has loaded, like this list, so appending a second one here
    // would only overrule what Initial Commands asked for.
    //
    // A config the game runs at start-up is different: loading a demo sets
    // `r_decals` to `mp_decals` (measured on both builds, #2057's review:
    // `r_decals 300` at the menu, 4000 in the capture with `mp_decals 4000`),
    // so its value is gone before the first clip. Its readable value is sent
    // again here, after the demo loads, so the ring the flush is sized to is
    // the one the game uses. With nothing stating it anywhere, the app's own
    // default replaces the game's uncontrolled standing value.
    //
    // The default is not pinned at the maximum, though. r_decals is clamped to
    // MAX_RENDER_DECALS, so a sweep that size turns a full revolution whatever
    // the cvar happens to be — any smaller ring simply gets swept several times
    // over. Pinning then buys nothing and costs the precondition the rest of
    // this design works around: that nothing else may touch r_decals.
    out.extend(decal_pin(config).map(DecalPin::command));

    out
}

/// The `r_decals` pin [`final_init_commands`] adds for the decal flush, if it
/// adds one (its comment says when): none with Flush Decals off or when
/// Initial Commands state a value, otherwise [`decal_pin_after_configs`].
/// [`DecalPin::command`] is the command sent. Reads the (cached) config scan.
/// Never writes a file.
pub(super) fn decal_pin(config: &PatcherConfig) -> Option<DecalPin> {
    if !config.decal_flush || super::ring_limit_stated_by_init(config).is_some() {
        return None;
    }
    decal_pin_after_configs(config)
}

/// Where the `r_decals` value [`decal_pin`] sends comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DecalPin {
    /// A config the game runs at start-up states this readable value
    /// (`ring_limit_from_game_config`), sent again after the demo loads
    /// because loading one sets `r_decals` to `mp_decals` (#2057).
    ConfigsValue(u32),
    /// No config states a readable value: Studio's own default ring.
    StudiosDefault(u32),
}

impl DecalPin {
    /// The console command that sends this ring.
    pub(super) fn command(self) -> String {
        let (Self::ConfigsValue(ring) | Self::StudiosDefault(ring)) = self;
        format!("r_decals {ring}")
    }
}

/// The `r_decals` [`decal_pin`] sends when Initial Commands state none,
/// whether or not Flush Decals is on: a start-up config's readable value
/// (0 and the ceiling included, since the game would otherwise use
/// `mp_decals` instead), else Studio's default unless that is 0 or the
/// ceiling (`final_init_commands` says why), else none. Reads the (cached)
/// config scan. Never writes a file.
pub(super) fn decal_pin_after_configs(config: &PatcherConfig) -> Option<DecalPin> {
    if let Some(ring) = super::ring_limit_from_game_config(config) {
        return Some(DecalPin::ConfigsValue(ring));
    }
    let ring = config.decal_ring_limit.min(MAX_RENDER_DECALS);
    (ring > 0 && ring < MAX_RENDER_DECALS).then_some(DecalPin::StudiosDefault(ring))
}

/// Fits `jobs`, planned for a Seek Between Clips batch, to a batch that
/// falls back to patching once its jobs are built. `config` is the batch's
/// config with `hook_runs_batch` already off. A seeking batch counts what a
/// config an Initial Command `exec`s sets; a patched one cannot, since the
/// demo filter drops the `exec` (#1975). So two of Studio's own commands can
/// be missing: the decal pin and sound export (#2300). A patched batch never
/// states more than a seeking one, so each is only added, where
/// [`final_init_commands`] puts it, to each job without it, and the activity
/// log gets the sound line again when the patched batch's differs.
pub fn fit_jobs_to_patched_batch(jobs: &mut [PatchJob], config: &PatcherConfig) {
    // Right after Studio's `mirv_movie_fps`, before the run-in-background line.
    let sound = super::sound_export::sound_export_default(config);
    add_to_each(jobs, sound, |job| {
        job.init_commands
            .iter()
            .rposition(|c| c.starts_with(RUN_IN_BACKGROUND))
            .unwrap_or_else(|| before_spec_lock(job))
    });
    // Last of Studio's own, before the spec lock.
    add_to_each(
        jobs,
        decal_pin(config).map(DecalPin::command),
        before_spec_lock,
    );
    super::sound_export::log_again_for_patched(config);
}

/// Inserts `command`, if any, at `at` in each job of `jobs` without it.
fn add_to_each(jobs: &mut [PatchJob], command: Option<String>, at: impl Fn(&PatchJob) -> usize) {
    let Some(command) = command else { return };
    for job in jobs
        .iter_mut()
        .filter(|j| !j.init_commands.contains(&command))
    {
        let index = at(job);
        job.init_commands.insert(index, command.clone());
    }
}

/// Where the builder's spec lock stands in `job`'s init commands, or their end.
fn before_spec_lock(job: &PatchJob) -> usize {
    job.init_commands
        .iter()
        .position(|c| c.starts_with(crate::patch::builder::SPEC_LOCK))
        .unwrap_or(job.init_commands.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_game;

    fn job(init_commands: Vec<String>) -> PatchJob {
        PatchJob {
            source_demo: "unused.dem".to_string(),
            output_demo: std::path::PathBuf::from("unused_output.dem"),
            streaks: Vec::new(),
            target_player: None,
            init_commands,
            scheduled_commands: Vec::new(),
            director_events: Vec::new(),
            block_routes: Vec::new(),
            blocks: Vec::new(),
        }
    }

    #[test]
    fn a_batch_that_falls_back_to_patching_gets_the_pin_the_exec_stood_for() {
        // #1975: planned seeking, the exec'd config's r_decals 512 stood in
        // for the pin; patched, the demo filter drops the exec.
        let (root, exe) = fake_game("fallback_pin", "echo hi\n", None);
        std::fs::write(root.join("dod").join("dice.cfg"), "r_decals 512\n").unwrap();
        let mut config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            decal_ring_limit: 128,
            decal_flush: true,
            hook_runs_batch: true,
            init_commands: vec!["exec dice.cfg".to_string()],
            ..PatcherConfig::default()
        };
        let planned = final_init_commands(&config);
        assert!(
            !planned.contains(&"r_decals 128".to_string()),
            "{planned:?}"
        );
        let spec_lock = format!("{} 1", crate::patch::builder::SPEC_LOCK);
        let mut with_lock = planned.clone();
        with_lock.push(spec_lock.clone());
        let mut jobs = vec![job(planned), job(with_lock)];

        config.hook_runs_batch = false;
        fit_jobs_to_patched_batch(&mut jobs, &config);

        assert_eq!(jobs[0].init_commands, final_init_commands(&config));
        let mut expected = final_init_commands(&config);
        expected.push(spec_lock);
        assert_eq!(
            jobs[1].init_commands, expected,
            "the pin before the spec lock"
        );
        assert_eq!(
            crate::game_config::ring_limit(&config),
            128,
            "the flush agrees"
        );
    }

    /// A game whose `config.cfg` runs `exec movie.cfg`, holding `movie_cfg`,
    /// with Flush Decals on, a default ring of 128 and `init_commands`.
    fn game_with_movie_cfg(
        tag: &str,
        movie_cfg: &str,
        init_commands: &[&str],
    ) -> (crate::test_support::Scratch, PatcherConfig) {
        let (root, exe) = fake_game(tag, "exec movie.cfg\n", Some(movie_cfg));
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            decal_ring_limit: 128,
            decal_flush: true,
            init_commands: init_commands.iter().map(|c| c.to_string()).collect(),
            ..PatcherConfig::default()
        };
        (root, config)
    }

    /// The `r_decals` lines in `commands`, in order.
    fn r_decals_lines(commands: &[String]) -> Vec<&str> {
        commands
            .iter()
            .map(String::as_str)
            .filter(|c| c.split_whitespace().next() == Some("r_decals"))
            .collect()
    }

    #[test]
    fn a_readable_start_up_configs_r_decals_is_sent_again_after_the_demo_loads() {
        // #2057: loading a demo sets r_decals to mp_decals, so the config's
        // 300 only holds if the list run after the demo loads sends it, after
        // the user's own lines like Studio's default would be.
        for seeking in [false, true] {
            let tag = format!("resend_ring_{seeking}");
            let (_root, mut config) = game_with_movie_cfg(&tag, "r_decals 300\n", &["echo hi"]);
            config.hook_runs_batch = seeking;

            let commands = final_init_commands(&config);

            assert_eq!(
                r_decals_lines(&commands),
                ["r_decals 300"],
                "seeking {seeking}"
            );
            let at = commands
                .iter()
                .position(|c| c == "r_decals 300")
                .expect("sent");
            assert!(
                at >= config.init_commands.len(),
                "after the user's lines: {commands:?}"
            );
        }
    }

    #[test]
    fn a_patched_job_carries_the_configs_r_decals_where_studios_default_would_go() {
        let (_root, config) = game_with_movie_cfg("resend_ring_patched", "r_decals 300\n", &[]);
        let mut jobs = vec![job(final_init_commands(&config))];

        fit_jobs_to_patched_batch(&mut jobs, &config);

        assert_eq!(r_decals_lines(&jobs[0].init_commands), ["r_decals 300"]);
    }

    #[test]
    fn a_configs_r_decals_zero_is_sent_again_too() {
        // Without it the demo's mp_decals would put decals back that the
        // config switched off and the flush, sized to 0, never clears.
        let (_root, config) = game_with_movie_cfg("resend_ring_zero", "r_decals \"0\"\n", &[]);

        assert_eq!(
            r_decals_lines(&final_init_commands(&config)),
            ["r_decals 0"]
        );
    }

    #[test]
    fn a_configs_r_decals_past_the_ceiling_is_sent_as_the_ceiling() {
        let (_root, config) = game_with_movie_cfg("resend_ring_ceiling", "r_decals 99999\n", &[]);

        assert_eq!(
            r_decals_lines(&final_init_commands(&config)),
            [format!("r_decals {MAX_RENDER_DECALS}")]
        );
    }

    #[test]
    fn an_unreadable_configs_r_decals_still_gets_studios_own() {
        let (_root, config) = game_with_movie_cfg("resend_ring_unreadable", "r_decals -1\n", &[]);

        assert_eq!(
            decal_pin_after_configs(&config),
            Some(DecalPin::StudiosDefault(128))
        );
        assert_eq!(
            r_decals_lines(&final_init_commands(&config)),
            ["r_decals 128"]
        );
    }

    #[test]
    fn initial_commands_that_state_r_decals_get_no_resend_of_the_configs() {
        let (_root, config) =
            game_with_movie_cfg("resend_ring_init", "r_decals 300\n", &["r_decals 64"]);

        assert_eq!(
            r_decals_lines(&final_init_commands(&config)),
            ["r_decals 64"]
        );
    }

    #[test]
    fn with_flush_decals_off_nothing_is_sent_for_the_configs_r_decals() {
        let (_root, mut config) = game_with_movie_cfg("resend_ring_off", "r_decals 300\n", &[]);
        config.decal_flush = false;

        assert!(r_decals_lines(&final_init_commands(&config)).is_empty());
    }

    #[test]
    fn a_job_that_already_has_the_pin_is_left_alone() {
        let config = PatcherConfig {
            decal_ring_limit: 128,
            decal_flush: true,
            hook_runs_batch: false,
            ..PatcherConfig::default()
        };
        let mut jobs = vec![job(final_init_commands(&config))];
        let before = jobs[0].init_commands.clone();
        fit_jobs_to_patched_batch(&mut jobs, &config);
        assert_eq!(jobs[0].init_commands, before);
    }

    #[test]
    fn sound_export_is_turned_on_when_nothing_states_it() {
        // #2300: HLAE leaves it at 0, and then no take gets a sound.wav.
        let (_root, exe) = fake_game("sound_on", "echo hi\n", None);
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };
        assert!(
            final_init_commands(&config).contains(&"mirv_movie_export_sound 1".to_string()),
            "{:?}",
            final_init_commands(&config)
        );
    }

    #[test]
    fn a_config_that_turns_sound_export_off_is_not_overruled() {
        // Its own 0 is sent again, never Studio's 1 (#2300).
        let (_root, exe) = fake_game(
            "sound_off_kept",
            "exec movie.cfg\n",
            Some("mirv_movie_export_sound 0\n"),
        );
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };
        let commands = final_init_commands(&config);
        let sound: Vec<&String> = commands
            .iter()
            .filter(|c| c.starts_with("mirv_movie_export_sound"))
            .collect();
        assert_eq!(sound, ["mirv_movie_export_sound 0"], "{commands:?}");
    }

    #[test]
    fn an_initial_exec_states_sound_export_only_when_seeking() {
        // A patched batch's demo filter drops the `exec`, so its 0 never
        // runs and Studio's own 1 goes in; a seeking batch runs it (#1975).
        let (root, exe) = fake_game("sound_exec", "echo hi\n", None);
        std::fs::write(
            root.join("dod").join("quiet.cfg"),
            "mirv_movie_export_sound 0\n",
        )
        .unwrap();
        let mut config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            init_commands: vec!["exec quiet.cfg".to_string()],
            hook_runs_batch: false,
            ..PatcherConfig::default()
        };
        let on = "mirv_movie_export_sound 1".to_string();
        assert!(final_init_commands(&config).contains(&on), "patched");
        config.hook_runs_batch = true;
        assert!(!final_init_commands(&config).contains(&on), "seeking");
    }

    #[test]
    fn a_batch_that_falls_back_to_patching_gets_the_sound_export_the_exec_stood_for() {
        // #2300: planned seeking, the exec'd config's 1 stood in for Studio's;
        // patched, the demo filter drops the exec and nothing would set it.
        let (root, exe) = fake_game("fallback_sound", "echo hi\n", None);
        std::fs::write(
            root.join("dod").join("loud.cfg"),
            "mirv_movie_export_sound 1\n",
        )
        .unwrap();
        let mut config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            hook_runs_batch: true,
            init_commands: vec!["exec loud.cfg".to_string()],
            ..PatcherConfig::default()
        };
        let on = "mirv_movie_export_sound 1".to_string();
        let planned = final_init_commands(&config);
        assert!(!planned.contains(&on), "{planned:?}");
        let spec_lock = format!("{} 1", crate::patch::builder::SPEC_LOCK);
        let mut with_lock = planned.clone();
        with_lock.push(spec_lock.clone());
        let mut jobs = vec![job(planned), job(with_lock)];

        config.hook_runs_batch = false;
        fit_jobs_to_patched_batch(&mut jobs, &config);

        assert_eq!(jobs[0].init_commands, final_init_commands(&config));
        let mut expected = final_init_commands(&config);
        expected.push(spec_lock);
        assert_eq!(jobs[1].init_commands, expected);
        assert!(jobs.iter().all(|j| j.init_commands.contains(&on)));
    }

    #[test]
    fn an_obs_batch_gets_no_sound_export() {
        let (_root, exe) = fake_game("sound_obs_none", "echo hi\n", None);
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            capture_mode: crate::patch::CaptureMode::Obs,
            ..PatcherConfig::default()
        };
        assert!(
            !final_init_commands(&config)
                .iter()
                .any(|c| c.starts_with("mirv_movie_export_sound"))
        );
    }
}
