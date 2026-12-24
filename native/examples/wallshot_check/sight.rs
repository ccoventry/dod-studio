//! Line of sight through a map's point hull: does a straight line cross solid
//! world or a solid brush entity? From #622's `bsp_trace.rs`, cut to what this
//! check asks. Brush entities are traced where the map places them, so a door
//! that stood open at the time is still closed here.

use native::maps::bsp::{Bsp, CONTENTS_SOLID};
use native::maps::bsp_entities::MapEntity;

/// Brush entities that stop a line of sight while closed or standing.
const SOLID_BRUSH_CLASSES: &[&str] = &[
    "func_door",
    "func_door_rotating",
    "func_wall",
    "func_wall_toggle",
    "func_breakable",
    "momentary_door",
    "func_pushable",
    "func_rotating",
];

/// What stands between two points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sight {
    Clear,
    /// A brush entity (a door, a table, a breakable) and nothing else.
    Object,
    World,
}

pub struct SightMap {
    bsp: Bsp,
    /// A brush entity's head node and the offset its coordinates are from.
    solids: Vec<(i32, [f32; 3])>,
}

impl SightMap {
    pub fn new(bsp: Bsp, entities: &[MapEntity]) -> Self {
        let solids = entities
            .iter()
            .filter(|e| SOLID_BRUSH_CLASSES.contains(&e.classname()))
            .filter_map(|e| {
                let model = bsp.models.get(e.brush_submodel()? as usize)?;
                let mut origin = [0.0; 3];
                if let Some(text) = e.get("origin") {
                    for (axis, word) in origin.iter_mut().zip(text.split_whitespace()) {
                        *axis = word.parse().unwrap_or(0.0);
                    }
                }
                Some((model.head_node, origin))
            })
            .collect();
        Self { bsp, solids }
    }

    pub fn sight(&self, a: [f32; 3], b: [f32; 3]) -> Sight {
        if self.blocked(self.bsp.head_node, a, b, 0) {
            return Sight::World;
        }
        let from = |p: [f32; 3], o: [f32; 3]| [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
        let object = self
            .solids
            .iter()
            .any(|(head, origin)| self.blocked(*head, from(a, *origin), from(b, *origin), 0));
        if object { Sight::Object } else { Sight::Clear }
    }

    /// `SV_RecursiveHullCheck` reduced to a yes or no.
    fn blocked(&self, node: i32, a: [f32; 3], b: [f32; 3], depth: u32) -> bool {
        // A malformed tree must not recurse forever.
        if depth > 4096 {
            return false;
        }
        if node < 0 {
            let leaf = self.bsp.leaves.get((-1 - node) as usize);
            return leaf.is_some_and(|l| l.contents == CONTENTS_SOLID);
        }
        let Some(n) = self.bsp.nodes.get(node as usize) else {
            return false;
        };
        let Some(plane) = self.bsp.planes.get(n.plane as usize) else {
            return false;
        };
        let side = |p: [f32; 3]| {
            plane.normal[0] * p[0] + plane.normal[1] * p[1] + plane.normal[2] * p[2] - plane.dist
        };
        let (t1, t2) = (side(a), side(b));
        if t1 >= 0.0 && t2 >= 0.0 {
            return self.blocked(n.children[0], a, b, depth + 1);
        }
        if t1 < 0.0 && t2 < 0.0 {
            return self.blocked(n.children[1], a, b, depth + 1);
        }
        let part = t1 / (t1 - t2);
        let mid = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * part);
        let near = usize::from(t1 < 0.0);
        self.blocked(n.children[near], a, mid, depth + 1)
            || self.blocked(n.children[1 - near], mid, b, depth + 1)
    }
}
