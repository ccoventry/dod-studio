//! Which take folder OBS records a clip into: the plan's folders, demo by
//! demo, and the place the batch has reached in them.

use std::path::PathBuf;

use crate::capture_engine::skipped_demo;
use crate::patch::PatchJob;

use super::log_tail::{Marker, MarkerKind};

/// A batch's take folders in recording order, and the next one to hand out.
///
/// Each clip's trigger takes the next folder ([`Self::take_next`]), and the
/// markers that name a demo or a clip move the place up to it
/// ([`Self::on_marker`]). The count alone falls behind: a demo the game
/// skips, or that stops early, sends no trigger for the clips it had left,
/// and every later clip would be recorded into an earlier clip's folder. The
/// names alone are not enough either: a clip chained to the one before has
/// no `NEXT_CLIP`.
#[derive(Debug, Clone, Default)]
pub struct TakeFolders {
    folders: Vec<PathBuf>,
    /// Where each demo's folders start in `folders`, in play order.
    demo_starts: Vec<usize>,
    next: usize,
    /// The folder last handed out.
    last: Option<usize>,
}

impl TakeFolders {
    /// The folders of `jobs`, whose demos play in this order. A job with no
    /// clips (the primer) is not one of the demos `DEMO_START` counts.
    pub fn of_jobs(jobs: &[PatchJob]) -> Self {
        Self::by_demo(
            jobs.iter()
                .filter(|job| !job.blocks.is_empty())
                .map(|job| job.blocks.iter().map(|b| b.take_folder.clone()).collect())
                .collect(),
        )
    }

    /// The folders given demo by demo.
    pub(crate) fn by_demo(demos: Vec<Vec<PathBuf>>) -> Self {
        let mut planned = Self::default();
        for folders in demos {
            planned.demo_starts.push(planned.folders.len());
            planned.folders.extend(folders);
        }
        planned
    }

    /// Every folder, in recording order.
    pub fn all(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Moves up to the demo a `DEMO_START` names, the clip a `NEXT_CLIP`
    /// names, or past a demo the hook says it skipped. Never back: a folder
    /// already handed out holds its own clip, so a marker that comes after
    /// its clip's trigger changes nothing. A marker of another number of
    /// demos is an earlier batch's, left in a game that was open already.
    pub(crate) fn on_marker(&mut self, marker: &Marker) {
        let named = match marker.kind {
            MarkerKind::DemoStart => marker.demo_progress.map(|(demo, of, _)| (demo, of, 1)),
            MarkerKind::NextClip => marker
                .next_clip_progress
                .map(|(demo, of, clip, _)| (demo, of, clip)),
            // The skip itself, not only the next demo's DEMO_START: a kill in
            // a demo's first seconds puts its clip's trigger ahead of that.
            MarkerKind::Other => skipped_demo(&marker.label).map(|(demo, of)| (demo + 1, of, 1)),
            _ => None,
        };
        let place = named
            .filter(|&(_, of, _)| of as usize == self.demo_starts.len())
            .and_then(|(demo, _, clip)| self.place_of(demo, clip));
        if let Some(place) = place {
            self.next = self.next.max(place);
        }
    }

    /// Whether `marker` says that the demo of the clip last handed a folder
    /// no longer plays: the hook skipped that very demo, or a later one is on.
    /// A skip of a later one says nothing of it: the hook sends that at once,
    /// ahead of a `STOP_RECORD` the engine has still to print. Nor does a skip
    /// of an earlier one, which a pipe that connects late still delivers.
    pub(super) fn says_demo_over(&self, marker: &Marker) -> bool {
        let Some(playing) = self.last.map(|place| self.demo_of(place)) else {
            return false;
        };
        let ours = |of: u32| of as usize == self.demo_starts.len();
        match marker.kind {
            MarkerKind::DemoStart => marker
                .demo_progress
                .is_some_and(|(demo, of, _)| ours(of) && demo as usize > playing),
            MarkerKind::NextClip => marker
                .next_clip_progress
                .is_some_and(|(demo, of, ..)| ours(of) && demo as usize > playing),
            MarkerKind::Other => skipped_demo(&marker.label)
                .is_some_and(|(demo, of)| ours(of) && demo as usize == playing),
            _ => false,
        }
    }

    /// Whether the next clip is of another demo than the one last handed a
    /// folder.
    pub(super) fn next_is_in_another_demo(&self) -> bool {
        self.last
            .is_some_and(|last| self.demo_of(last) != self.demo_of(self.next))
    }

    /// The demo, 1-based as the markers count them, of the clip at `place`.
    fn demo_of(&self, place: usize) -> usize {
        self.demo_starts.partition_point(|&start| start <= place)
    }

    /// The place of a demo's clip, both 1-based as the markers count them.
    fn place_of(&self, demo: u32, clip: u32) -> Option<usize> {
        let demo_start = self
            .demo_starts
            .get((demo as usize).checked_sub(1)?)
            .copied()?;
        Some(demo_start + (clip as usize).checked_sub(1)?)
    }

    /// The folder for the clip whose trigger just came, or the number of
    /// folders already handed out or passed over when none is left.
    pub(crate) fn take_next(&mut self) -> Result<PathBuf, usize> {
        let folder = self.folders.get(self.next).cloned().ok_or(self.next)?;
        self.last = Some(self.next);
        self.next += 1;
        Ok(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obs::log_tail::parse_marker;

    fn two_demos() -> TakeFolders {
        TakeFolders::by_demo(vec![
            vec!["a1".into(), "a2".into(), "a3".into()],
            vec!["b1".into(), "b2".into()],
        ])
    }

    /// The folder each `AUDIO_SYNC` in `lines` gets.
    fn handed_out(mut folders: TakeFolders, lines: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for line in lines {
            let marker = parse_marker(&format!("[dod-studio] {line}")).expect("a marker");
            folders.on_marker(&marker);
            if marker.kind == MarkerKind::AudioSync {
                out.push(match folders.take_next() {
                    Ok(folder) => folder.display().to_string(),
                    Err(place) => format!("none at {place}"),
                });
            }
        }
        out
    }

    #[test]
    fn a_whole_batch_gets_every_folder_in_order() {
        // Demo A's third clip is chained: it has no NEXT_CLIP.
        assert_eq!(
            handed_out(
                two_demos(),
                &[
                    "DEMO_START 1 2 3",
                    "NEXT_CLIP 1 2 1 3",
                    "AUDIO_SYNC - Tick 100",
                    "NEXT_CLIP 1 2 2 3",
                    "AUDIO_SYNC - Tick 200",
                    "AUDIO_SYNC - Tick 300",
                    "DEMO_START 2 2 2",
                    "NEXT_CLIP 2 2 1 2",
                    "AUDIO_SYNC - Tick 100",
                    "NEXT_CLIP 2 2 2 2",
                    "AUDIO_SYNC - Tick 200",
                ]
            ),
            ["a1", "a2", "a3", "b1", "b2"]
        );
    }

    #[test]
    fn a_skipped_demo_leaves_the_next_demos_clips_their_folders() {
        assert_eq!(
            handed_out(
                two_demos(),
                &[
                    "BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing",
                    "DEMO_START 2 2 2",
                    "NEXT_CLIP 2 2 1 2",
                    "AUDIO_SYNC - Tick 100",
                    "NEXT_CLIP 2 2 2 2",
                    "AUDIO_SYNC - Tick 200",
                ]
            ),
            ["b1", "b2"]
        );
    }

    #[test]
    fn a_trigger_ahead_of_its_demos_markers_still_passes_a_skipped_demo() {
        assert_eq!(
            handed_out(
                two_demos(),
                &[
                    "BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing",
                    "AUDIO_SYNC - Tick 10",
                    "DEMO_START 2 2 2",
                    "NEXT_CLIP 2 2 1 2",
                    "NEXT_CLIP 2 2 2 2",
                    "AUDIO_SYNC - Tick 200",
                ]
            ),
            ["b1", "b2"]
        );
    }

    #[test]
    fn a_demo_that_stops_early_leaves_the_next_demos_clips_their_folders() {
        assert_eq!(
            handed_out(
                two_demos(),
                &[
                    "DEMO_START 1 2 3",
                    "NEXT_CLIP 1 2 1 3",
                    "AUDIO_SYNC - Tick 100",
                    "DEMO_START 2 2 2",
                    "NEXT_CLIP 2 2 1 2",
                    "AUDIO_SYNC - Tick 100",
                ]
            ),
            ["a1", "b1"]
        );
    }

    /// A trigger ahead of its demo's own markers took the demo's first
    /// folder; the markers that follow must not hand it out again.
    #[test]
    fn a_marker_after_its_clips_trigger_never_goes_back() {
        assert_eq!(
            handed_out(
                two_demos(),
                &[
                    "AUDIO_SYNC - Tick 10",
                    "DEMO_START 1 2 3",
                    "NEXT_CLIP 1 2 1 3",
                    "AUDIO_SYNC - Tick 200",
                ]
            ),
            ["a1", "a2"]
        );
    }

    /// A line an earlier batch left in a game that was open already (#725).
    #[test]
    fn another_batchs_skip_leaves_this_batchs_place_alone() {
        assert_eq!(
            handed_out(
                two_demos(),
                &[
                    "BATCH_PROBLEM\tdemo 1 of 5 skipped: the demo stopped playing",
                    "DEMO_START 1 2 3",
                    "AUDIO_SYNC - Tick 100",
                ]
            ),
            ["a1"]
        );
    }

    /// Markers that name no demo or clip of the plan leave the count alone.
    #[test]
    fn a_marker_outside_the_plan_changes_nothing() {
        assert_eq!(
            handed_out(
                TakeFolders::by_demo(vec![vec!["a1".into()]]),
                &[
                    "DEMO_START",
                    "DEMO_START 0 1 1",
                    "NEXT_CLIP 3 3 1 1",
                    "AUDIO_SYNC - Tick 10",
                    "AUDIO_SYNC - Tick 20",
                ]
            ),
            ["a1", "none at 1"]
        );
    }
}
