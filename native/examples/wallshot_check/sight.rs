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

/// The offsets `SightMap::edge` tries, in units.
const EDGE_STEPS: [u32; 12] = [0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48];

/// What stands between two points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sight {
    Clear,
    /// A brush entity (a door, a table, a breakable) and nothing else.
    Object,
    World,
}

/// A brush entity that stops a line of sight.
struct Solid {
    head: i32,
    /// The offset its coordinates are from.
    origin: [f32; 3],
    /// Its class, first texture and render mode. A texture that starts with
    /// `{` or a render mode above 0 may be see-through.
    label: String,
}

pub struct SightMap {
    pub bsp: Bsp,
    pub entities: Vec<MapEntity>,
    solids: Vec<Solid>,
}

fn minus(p: [f32; 3], o: [f32; 3]) -> [f32; 3] {
    [p[0] - o[0], p[1] - o[1], p[2] - o[2]]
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
                let first_face = usize::try_from(model.first_face).ok()?;
                let label = format!(
                    "{} {} mode {}",
                    e.classname(),
                    bsp.texture_name(first_face).unwrap_or("?"),
                    e.get("rendermode").unwrap_or("0"),
                );
                Some(Solid {
                    head: model.head_node,
                    origin,
                    label,
                })
            })
            .collect();
        Self {
            bsp,
            entities: entities.to_vec(),
            solids,
        }
    }

    pub fn sight(&self, a: [f32; 3], b: [f32; 3]) -> Sight {
        if self.blocked(self.bsp.head_node, a, b, 0) {
            return Sight::World;
        }
        match self.object_between(a, b) {
            Some(_) => Sight::Object,
            None => Sight::Clear,
        }
    }

    /// The first brush entity the line crosses.
    pub fn object_between(&self, a: [f32; 3], b: [f32; 3]) -> Option<&str> {
        self.solids
            .iter()
            .find(|s| self.blocked(s.head, minus(a, s.origin), minus(b, s.origin), 0))
            .map(|s| s.label.as_str())
    }

    /// How many units of the line are inside something solid.
    pub fn thickness(&self, a: [f32; 3], b: [f32; 3]) -> u32 {
        let way = minus(b, a);
        let length = way.iter().map(|x| x * x).sum::<f32>().sqrt().max(1.0);
        let inside = |step: &u32| {
            let part = *step as f32 / length;
            let at = [0, 1, 2].map(|i| a[i] + way[i] * part);
            self.sight(at, at) != Sight::Clear
        };
        (0..length as u32).filter(inside).count() as u32
    }

    /// How far to the side of `b`, at the least, a clear view from `a` ends:
    /// 0 on a clear line, small when it only clips an edge. None past the
    /// widest step.
    pub fn edge(&self, a: [f32; 3], b: [f32; 3]) -> Option<u32> {
        let way = minus(b, a);
        let flat = way[0].hypot(way[1]).max(0.001);
        let right = [way[1] / flat, -way[0] / flat];
        EDGE_STEPS.into_iter().find(|step| {
            (0..8).any(|turn| {
                let angle = turn as f32 * std::f32::consts::FRAC_PI_4;
                let (side, up) = (angle.cos() * *step as f32, angle.sin() * *step as f32);
                let to = [b[0] + right[0] * side, b[1] + right[1] * side, b[2] + up];
                self.sight(a, to) == Sight::Clear
            })
        })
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
