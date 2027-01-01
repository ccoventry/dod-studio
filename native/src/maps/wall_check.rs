//! Whether a wallshot went through a wall or past a corner, for the highlight
//! tags (#621). The demo only shows that the bullet went through something
//! solid; the map it was recorded on tells what (`crossing`).
//!
//! Without that very build of the map there is no answer: in another build a
//! wall can stand somewhere else.

use super::bsp::Bsp;
use super::bsp_entities::parse_entities;
use super::build_plan::status_for_launch;
use super::crossing::{Crossed, Scene, WallMap};
use super::map_check::{MapReference, MapStatus, map_reference};
use super::map_wads::launch_map_file;
use analysis::{Analysis, BulletPath, KillPosition};
use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once, OnceLock};

/// The gap from which a solid is a wall and not a corner. The kills judged in
/// game on 2026-12-24 were corners up to 13 units from an edge.
const WALL_GAP: u32 = 16;
/// The same for a door: it is 48 wide or so, and its middle is still a door.
const DOOR_GAP: u32 = 6;
/// From this many of the 9 body points on, the victim was in plain view.
const IN_VIEW: usize = 6;
/// Heights on a victim to look for, from their origin, and how far to either
/// side.
const BODY_STANDING: [f32; 3] = [28.0, 6.0, -20.0];
const BODY_CROUCHED: [f32; 3] = [22.0, 5.0, -12.0];
const BODY_PRONE: [f32; 3] = [-2.0, -8.0, -14.0];
const BODY_SIDES: [f32; 3] = [0.0, -12.0, 12.0];
/// The highest a low player's eyes are above their origin.
const LOW_EYES: f32 = 18.0;

/// What a kill's bullet went through on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Through {
    /// A wall, a floor or a closed door.
    Wall,
    /// The edge of one: a corner, a door frame or a window's sill.
    Corner,
}

/// The points on the victim's body to look for from `eyes`.
fn body_points(eyes: [f32; 3], victim: [f32; 3], victim_eyes: f32) -> Vec<[f32; 3]> {
    let (dx, dy) = (victim[0] - eyes[0], victim[1] - eyes[1]);
    let length = dx.hypot(dy).max(0.001);
    let heights = match victim_eyes {
        up if up < 0.0 => BODY_PRONE,
        up if up <= LOW_EYES => BODY_CROUCHED,
        _ => BODY_STANDING,
    };
    let point = |up: f32, side: f32| {
        [
            victim[0] - dy / length * side,
            victim[1] + dx / length * side,
            victim[2] + up,
        ]
    };
    let sides = |up: f32| BODY_SIDES.map(|side| point(up, side));
    heights.into_iter().flat_map(sides).collect()
}

/// What the bullet of `path` went through to a victim at `victim`: the most
/// solid thing at any of its holes. `None` for glass, a railing, nothing at
/// all, or a victim in plain view.
fn judge(scene: &Scene, path: &BulletPath, victim: [f32; 3]) -> Option<Through> {
    let through = |hole: &[f32; 3]| {
        let Crossed {
            crossing,
            gap,
            is_door,
        } = scene.crossed(path.eyes, *hole)?;
        let least = if is_door { DOOR_GAP } else { WALL_GAP };
        let is_wall = gap.is_none_or(|gap| gap >= least);
        crossing.kind.hides().then_some(is_wall)
    };
    let is_wall = path.holes.iter().filter_map(through).max()?;
    let points = body_points(path.eyes, victim, path.victim_eyes);
    let in_view = points.iter().filter(|p| !scene.hidden(path.eyes, **p));
    if in_view.count() >= IN_VIEW {
        return None;
    }
    Some(match is_wall {
        true => Through::Wall,
        false => Through::Corner,
    })
}

impl WallMap {
    /// Reads a map file.
    fn from_file(file: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
        let entities = parse_entities(&bytes)?;
        let bsp = Bsp::parse(&bytes).map_err(|e| e.to_string())?;
        Ok(Self::new(bsp, &entities))
    }

    /// What the killing bullet of `kill` went through first.
    pub fn through(&self, analysis: &Analysis, kill: &KillPosition) -> Option<Through> {
        let path = kill.wallshot.as_deref()?;
        let by_now = |sent: &Vec<(u32, usize)>| {
            let earlier = sent.iter().filter(|(_, at)| *at <= kill.time.frame_index);
            earlier.map(|(model, _)| *model).collect::<Vec<u32>>()
        };
        let sent = analysis.state.sent_brushes.as_ref().map(by_now);
        let scene = self.at(path, sent.as_deref());
        judge(&scene, path, kill.victim_origin?)
    }
}

/// One map and build, `None` for one that can't be used.
type ReadMap = Arc<OnceLock<Option<Arc<WallMap>>>>;

/// The maps of a game install, each read once however many demos want it.
pub struct WallMaps {
    /// The folder of the game's exe; `None` finds no map.
    game_root: Option<PathBuf>,
    /// The log says once that there is no game to read maps from.
    told_no_game: Once,
    read: Mutex<HashMap<(String, u32), ReadMap>>,
}

impl Default for WallMaps {
    /// No game, so no map.
    fn default() -> Self {
        Self {
            game_root: None,
            told_no_game: Once::new(),
            read: Mutex::default(),
        }
    }
}

impl WallMaps {
    /// The maps of the game whose exe is `game_exe`.
    pub fn new(game_exe: Option<&Path>) -> Self {
        Self {
            game_root: game_exe.and_then(Path::parent).map(Path::to_path_buf),
            ..Self::default()
        }
    }

    /// The map `demo` was recorded on, when the game has that very build or
    /// Studio's own map builds do. Only a demo with a wallshot is asked about,
    /// so a folder without any reads no map.
    pub fn of(&self, demo: &Path, analysis: &Analysis) -> Option<Arc<WallMap>> {
        let mut kills = analysis.state.kill_positions.iter();
        kills.find(|k| k.wallshot.is_some())?;
        let Some(root) = self.game_root.as_deref() else {
            let tell = || crate::log_markdown(crate::messages::map_check::NO_GAME_FOR_WALLSHOTS);
            self.told_no_game.call_once(tell);
            return None;
        };
        let reference = map_reference(demo).ok()?;
        let key = (reference.map_name.clone(), reference.expected_checksum?);
        // Only the demos of one map wait while it is read.
        let map = Arc::clone(lock_or_recover(&self.read).entry(key).or_default());
        let read = map.get_or_init(|| match read_map(&reference, root) {
            Ok(map) => Some(Arc::new(map)),
            Err(why) => {
                crate::log_markdown(&crate::messages::map_check::no_wallshot_tags(why));
                None
            }
        });
        read.clone()
    }
}

/// The map `reference` names, in the build it wants, or why it can't be used.
fn read_map(reference: &MapReference, root: &Path) -> Result<WallMap, String> {
    let status = status_for_launch(reference, root);
    let is_that_build = matches!(status, MapStatus::Ok { .. } | MapStatus::FromLibrary { .. });
    let file = launch_map_file(reference, &status, root).filter(|_| is_that_build);
    let file = file.ok_or_else(|| status.summary(&reference.map_name))?;
    WallMap::from_file(&file).map_err(|e| crate::messages::labeled(file.display(), e))
}

#[cfg(test)]
#[path = "wall_check_tests.rs"]
mod tests;
