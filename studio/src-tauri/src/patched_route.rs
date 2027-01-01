// patched_route.rs
// What changes in a planned batch when it turns out to run on patched demos
// and not through the hook's demo player (the install can't seek,
// `native::patch::seek_route`, or `hook_batch::prepare` found this batch
// can't): its commands, sound export and decal ring, the settings its takes
// are saved with, and the plans they are checked against, in the jobs about to
// run and in the batch's manifest.

use std::path::Path;

use native::patch::builder::kill_gaps;
use native::patch::builder::planned_kills::drop_unplaceable;
use native::patch::{PatchJob, PatcherConfig};

use crate::capture_manager::CaptureManifest;

/// Makes the planned batch a patched one, and says `why` it can't seek in the
/// activity log, with the commands the game then drops. A batch `config`
/// already planned as patched only gets the lines: nothing of it differs.
pub(crate) fn fall_back(
    why: &str,
    jobs: &mut [PatchJob],
    config: &mut PatcherConfig,
    manifest: Option<&mut CaptureManifest>,
) {
    native::log_markdown(&crate::messages::capture::batch_patched_instead_of_seeking(
        why,
    ));
    // A patched batch puts these in the demo, where the game's filter drops
    // some (`cfg_scan::demo_filter_rule`).
    let mut commands = config.init_commands.clone();
    commands.extend(config.custom_commands.iter().map(|c| c.command.clone()));
    if let Some(line) = crate::messages::dropped_when_patched(
        &native::game_config::cfg_scan::demo_filtered_commands(&commands),
    ) {
        native::log_markdown(&line);
    }
    // Jobs and recorded settings planned for a seeking batch count what a
    // config an Initial `exec` sets; patched, the filter drops that `exec`,
    // so the ring, the flush, the FOV and sound export go by the patched rule
    // (#1975, #2300).
    let planned_seeking = std::mem::replace(&mut config.hook_runs_batch, false);
    native::game_config::fit_jobs_to_patched_batch(jobs, config);
    if planned_seeking {
        native::game_config::sound_export::log_again_for_patched(config);
    }
    let Some(manifest) = manifest else {
        return;
    };
    let settings = native::hlcr::take_settings::CaptureSettings::from_config(
        config,
        env!("CARGO_PKG_VERSION"),
    );
    // The log and the file on disk said the seeking batch's settings; say
    // the ones the takes get.
    if manifest.settings.as_ref() != Some(&settings) {
        native::log_markdown(&crate::messages::capture::take_settings_recorded(&settings));
        manifest.settings = Some(settings);
        crate::manifest_file::write(manifest, "planned", None);
    }
}

/// Fits the plans of `jobs` and `manifest` to a patched batch: its gaps
/// record at real time (#831), and an OBS take's kills can't be placed
/// (#2067). The manifest was written before the route was known, so it is
/// written again in `dir`, for a batch caught up on after a restart.
pub(crate) fn fit_plans(dir: &Path, jobs: &mut [PatchJob], manifest: Option<&mut CaptureManifest>) {
    let kept_gaps = kill_gaps::keep_gaps(jobs);
    if kept_gaps > 0 {
        native::log_markdown(&native::messages::kill_gaps::kept_at_real_time(kept_gaps));
    }
    let blocks = jobs.iter_mut().flat_map(|job| &mut job.blocks);
    let without_kills = blocks.map(drop_unplaceable).filter(|&took| took).count();
    if without_kills > 0 {
        native::log_markdown(
            &native::messages::render::kill_times_dropped_for_patched_obs(without_kills),
        );
    }
    let Some(manifest) = manifest else {
        return;
    };
    for block in &mut manifest.blocks {
        kill_gaps::keep_block_gaps(block);
        drop_unplaceable(block);
    }
    crate::manifest_file::write_in(dir, manifest, "planned", None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::hlcr::take_plan::{PlannedKill, TakePlan};
    use native::patch::types::CaptureBlock;

    /// A block with one kill, recorded `lead_secs` after its video starts
    /// (`None`: not in OBS mode).
    fn block(lead_secs: Option<f64>) -> CaptureBlock {
        CaptureBlock {
            demo_name: "d".into(),
            block_index: 0,
            drive_index: 0,
            take_folder: "D:/raw/b0".into(),
            take_key: String::new(),
            source_streak_indices: vec![0],
            start_tick: 0,
            end_tick: 1,
            record_start_tick: 0,
            record_stop_tick: 1,
            ramped_gaps: 1,
            plan: Some(TakePlan {
                length_secs: 10.0,
                kill_offsets_secs: vec![4.0],
                sped_up: Vec::new(),
                lead_secs,
                kills: vec![PlannedKill {
                    at_secs: 4.0,
                    headshot: true,
                    weapon: "K98".to_string(),
                }],
            }),
            planned_bytes: None,
            route_link: None,
        }
    }

    fn manifest(blocks: Vec<CaptureBlock>) -> CaptureManifest {
        CaptureManifest {
            session_id: "session_1".into(),
            blocks,
            capture_fps: 120,
            capture_mode: String::new(),
            agr_fps: 0,
            streak_uids: vec![],
            one_alone: false,
            streak_sources: vec![],
            project_path: None,
            settings: None,
        }
    }

    fn kills(block: &CaptureBlock) -> usize {
        block.plan.as_ref().expect("a plan").kills.len()
    }

    /// The batch's plans on disk too: a catch-up reads them from there.
    #[test]
    fn an_obs_batch_on_patched_demos_loses_its_kills_and_another_keeps_them() {
        for (lead_secs, left) in [(Some(1.0), 0), (Some(0.0), 0), (None, 1)] {
            let dir = Scratch::new("patched_route");
            let mut batch = manifest(vec![block(lead_secs)]);
            crate::manifest_file::write_in(dir.path(), &batch, "planned", None).unwrap();
            let mut jobs = [PatchJob {
                source_demo: "d.dem".into(),
                output_demo: "p.dem".into(),
                streaks: vec![],
                target_player: None,
                init_commands: vec![],
                scheduled_commands: vec![],
                director_events: vec![],
                block_routes: vec![],
                blocks: vec![block(lead_secs)],
            }];
            fit_plans(dir.path(), &mut jobs, Some(&mut batch));
            assert_eq!(kills(&jobs[0].blocks[0]), left);
            assert_eq!(kills(&batch.blocks[0]), left);
            let on_disk = crate::manifest_file::read_planned_in(dir.path());
            assert_eq!(kills(&on_disk[0].blocks[0]), left);
            assert_eq!(on_disk[0].blocks[0].ramped_gaps, 0);
        }
    }
}
