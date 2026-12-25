//! What did a bullet go through, by the map: a wall, glass, a railing, or just
//! the edge of something?
//!
//! The demo gives the holes, on the far side of whatever the bullet left. The
//! map gives the solid the bullet was in just before the hole (`Crossed`): how
//! thick it was, which texture its faces have, whether a brush entity is glass
//! or drawn see-through, and how far to the side it ends (`gap`).
//!
//! Brush entities are traced where the demo has them at the kill, so an open
//! door is open. One the demo does not send then stays where the map puts it,
//! unless it is broken (`Live`): a shot-out shutter still stands in the map.

use native::maps::bsp::{Bsp, CONTENTS_SOLID, Model};
use native::maps::bsp_entities::MapEntity;
use std::collections::{BTreeMap, HashMap};

/// Brush entities that stop a bullet.
const SOLID_BRUSH_CLASSES: &[&str] = &[
    "func_door",
    "func_door_rotating",
    "func_wall",
    "func_wall_toggle",
    "func_breakable",
    "func_button",
    "func_rotating",
    "func_pushable",
    "func_train",
    "func_tracktrain",
    "func_plat",
    "momentary_door",
    "momentary_rot_button",
];
/// The offsets `gap` tries, in units.
pub const GAP_STEPS: [u32; 16] = [1, 2, 3, 4, 6, 8, 10, 12, 16, 20, 24, 32, 40, 48, 64, 96];
/// How many directions around the bullet's line it tries them in.
const GAP_TURNS: u32 = 16;
/// How far before and after the solid the shifted lines run too.
const GAP_PAD: f32 = 4.0;
/// How far a hole may be from the solid's own far side: holes come in eighths
/// of a unit, and the bullet's line is off by the players' own positions.
const HOLE_REACH: f32 = 10.0;
/// How far past the hole to look for the solid's far side.
const PAST_HOLE: f32 = 128.0;
/// `func_breakable`'s `material` for glass and unbreakable glass. It is 0,
/// glass, when the map leaves it out.
const GLASS: [i32; 2] = [0, 7];
/// `rendermode`s that `renderamt` fades: color, texture, glow, additive.
const FADED_MODES: [i32; 4] = [1, 2, 3, 5];
/// `kRenderTransAlpha`: a texture that starts with `{` has see-through holes.
const ALPHA_MODE: i32 = 4;
/// A tree deeper than this is malformed.
const MAX_DEPTH: u32 = 4096;

/// What the eye makes of a solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Drawn whole: nobody sees through it.
    Solid,
    /// Not drawn at all: a clip brush, often around a model that is.
    Unseen,
    /// Drawn, but see-through.
    Glass,
    /// A railing, a fence or leaves.
    Grate,
}

impl Kind {
    fn hides(self) -> bool {
        matches!(self, Kind::Solid | Kind::Unseen)
    }
}

/// Where a brush entity is and how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub origin: [f32; 3],
    pub yaw: f32,
    pub mode: i32,
    pub amt: i32,
}

/// How far a broken thing's middle and size may be from the map's: the server
/// has a brush 1 larger to each side, and sends eighths.
const BREAK_REACH: f32 = 3.0;
/// How long after the message a broken thing may still be sent, in seconds.
const BREAK_LAG: f32 = 0.25;
/// `CBreakable`s: what `TE_BREAKMODEL` can be about.
const BREAKABLE_CLASSES: [&str; 2] = ["func_breakable", "func_pushable"];

/// The brush entities as a demo has them at a kill.
#[derive(Clone, Debug, Default)]
pub struct Live {
    /// The ones its snapshot has, by submodel.
    pub placed: HashMap<u32, Placed>,
    /// An HLTV demo is sent every entity, so what its snapshot lacks and had
    /// before is gone, and so is any breakable it lacks: that one may have
    /// broken before the recording began.
    pub sent_all: bool,
    /// When a snapshot last had each one.
    pub last_seen: HashMap<u32, f32>,
    /// When something broke, its middle and its size. A player's demo also
    /// lacks what is out of view, so there only this tells.
    pub broken: Vec<(f32, Point, Point)>,
    /// What went missing after this still stands: the kill's own bullet may
    /// have broken it.
    pub since: f32,
}

struct Brush {
    model: u32,
    class: String,
    material: Option<i32>,
    placed: Placed,
    /// Its corners in the map file, without its origin.
    bounds: Option<(Point, Point)>,
}

/// One solid on a line, in units from the line's start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub from: f32,
    pub to: f32,
    pub kind: Kind,
    /// The brush entity's submodel; 0 for the world.
    pub model: u32,
}

/// What a hole's bullet had gone through.
#[derive(Clone, Debug)]
pub struct Crossed {
    pub crossing: Crossing,
    /// How far from the bullet's line, at the least, the solid ends: small at
    /// an edge. None past the widest step.
    pub gap: Option<u32>,
    /// What it is: the class, how it is drawn and its far side's texture.
    pub label: String,
}

pub struct CrossMap<'a> {
    pub bsp: &'a Bsp,
    brushes: Vec<Brush>,
}

pub type Point = [f32; 3];

pub fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|i| a[i] - b[i])
}

/// `a` moved `by` units along `way`.
pub fn moved(a: Point, way: Point, by: f32) -> Point {
    [0, 1, 2].map(|i| a[i] + way[i] * by)
}

pub fn toward(a: Point, b: Point) -> (Point, f32) {
    let way = sub(b, a);
    let length = dot(way, way).sqrt().max(0.001);
    (way.map(|x| x / length), length)
}

/// Two directions at right angles to `way` and each other.
pub fn across(way: Point) -> (Point, Point) {
    let flat = way[0].hypot(way[1]);
    let right = match flat > 0.001 {
        true => [way[1] / flat, -way[0] / flat, 0.0],
        false => [1.0, 0.0, 0.0],
    };
    let up = [
        right[1] * way[2] - right[2] * way[1],
        right[2] * way[0] - right[0] * way[2],
        right[0] * way[1] - right[1] * way[0],
    ];
    (right, up)
}

/// A world point as the brush entity's own coordinates have it.
fn local(p: Point, placed: &Placed) -> Point {
    let q = sub(p, placed.origin);
    turned(q, placed.yaw)
}

/// `q` turned back by `yaw` degrees.
fn turned(q: Point, yaw: f32) -> Point {
    if yaw == 0.0 {
        return q;
    }
    let (sin, cos) = yaw.to_radians().sin_cos();
    [q[0] * cos + q[1] * sin, q[1] * cos - q[0] * sin, q[2]]
}

impl<'a> CrossMap<'a> {
    pub fn new(bsp: &'a Bsp, entities: &[MapEntity]) -> Self {
        let brush = |e: &MapEntity| {
            let mut origin = [0.0; 3];
            for (axis, word) in origin
                .iter_mut()
                .zip(e.get("origin").unwrap_or("").split_whitespace())
            {
                *axis = word.parse().unwrap_or(0.0);
            }
            let (mode, amt) = e.render();
            let model = e.brush_submodel()?;
            Some(Brush {
                model,
                bounds: bounds(bsp, model),
                class: e.classname().to_string(),
                material: e.get("material").and_then(|m| m.trim().parse().ok()),
                placed: Placed {
                    origin,
                    // A door turns from where the map draws it, whatever its
                    // `angles` key says.
                    yaw: 0.0,
                    mode,
                    amt,
                },
            })
        };
        let brushes = entities
            .iter()
            .filter(|e| SOLID_BRUSH_CLASSES.contains(&e.classname()))
            .filter_map(brush)
            .collect();
        Self { bsp, brushes }
    }

    fn placed(brush: &Brush, live: &Live) -> Placed {
        let sent = live.placed.get(&brush.model).copied();
        sent.unwrap_or(brush.placed)
    }

    /// Whether the brush is still there, not shot out.
    fn stands(brush: &Brush, live: &Live) -> bool {
        let seen = live.last_seen.get(&brush.model).copied();
        if live.placed.contains_key(&brush.model) || seen.is_some_and(|at| at > live.since) {
            return true;
        }
        let breakable = BREAKABLE_CLASSES.contains(&brush.class.as_str());
        if live.sent_all {
            return seen.is_none() && !breakable;
        }
        let Some((low, high)) = brush.bounds.filter(|_| breakable) else {
            return true;
        };
        let middle = [0, 1, 2].map(|i| (low[i] + high[i]) / 2.0 + brush.placed.origin[i]);
        let near = |a: Point, b: Point| sub(a, b).iter().all(|x| x.abs() <= BREAK_REACH);
        // Seen again after it broke, it is whole again.
        !live.broken.iter().any(|(at, spot, size)| {
            *at <= live.since
                && seen.is_none_or(|seen| *at >= seen - BREAK_LAG)
                && near(*spot, middle)
                && near(*size, sub(high, low))
        })
    }

    /// How many brush entities of each class are not there, by whether the demo
    /// ever sent them.
    pub fn missing(&self, live: &Live) -> BTreeMap<(&str, bool), usize> {
        let mut found = BTreeMap::new();
        for brush in self.brushes.iter().filter(|b| !Self::stands(b, live)) {
            let sent = live.last_seen.contains_key(&brush.model);
            *found.entry((brush.class.as_str(), sent)).or_default() += 1;
        }
        found
    }

    /// Every solid on the line from `a` to `b`, nearest first.
    pub fn crossings(&self, live: &Live, a: Point, b: Point) -> Vec<Crossing> {
        let (way, length) = toward(a, b);
        let mut found = Vec::new();
        let mut parts = Vec::new();
        self.solid_parts(self.bsp.head_node, a, b, (0.0, 1.0), 0, &mut parts);
        found.extend(joined(&parts).into_iter().map(|(from, to)| Crossing {
            from: from * length,
            to: to * length,
            kind: Kind::Solid,
            model: 0,
        }));
        for brush in self.brushes.iter().filter(|b| Self::stands(b, live)) {
            let Some(model) = self.bsp.models.get(brush.model as usize) else {
                continue;
            };
            let placed = Self::placed(brush, live);
            let (la, lb) = (local(a, &placed), local(b, &placed));
            parts.clear();
            self.solid_parts(model.head_node, la, lb, (0.0, 1.0), 0, &mut parts);
            for (from, to) in joined(&parts) {
                let (from, to) = (from * length, to * length);
                let texture = |at: f32, sign: f32| {
                    let normal = turned(way, placed.yaw).map(|x| x * sign);
                    self.texture_at(model, local(moved(a, way, at), &placed), normal)
                };
                let near = texture(from, -1.0).or_else(|| texture(to, 1.0));
                let kind = kind_of(brush, &placed, near.unwrap_or(""));
                let model = brush.model;
                found.push(Crossing {
                    from,
                    to,
                    kind,
                    model,
                });
            }
        }
        found.sort_by(|x, y| x.from.total_cmp(&y.from));
        found
    }

    /// Whether something nobody sees through is on the line.
    pub fn hidden(&self, live: &Live, a: Point, b: Point) -> bool {
        self.crossings(live, a, b).iter().any(|c| c.kind.hides())
    }

    /// What a bullet from `eyes` had gone through when it left its mark at
    /// `hole`: the solid that ends nearest to the hole. A solid that only
    /// starts there was not gone through: another bullet stopped on its front.
    pub fn crossed(&self, live: &Live, eyes: Point, hole: Point) -> Option<Crossed> {
        let (way, length) = toward(eyes, hole);
        let end = moved(hole, way, PAST_HOLE);
        let off = |c: &Crossing| (c.to - length).abs();
        let crossing = self
            .crossings(live, eyes, end)
            .into_iter()
            .filter(|c| c.from < length - 1.0)
            .filter(|c| off(c) <= HOLE_REACH || c.to > length)
            .min_by(|x, y| off(x).total_cmp(&off(y)))?;
        let gap = self.gap(live, eyes, way, &crossing);
        let label = self.label(live, &crossing, moved(eyes, way, crossing.to), way);
        Some(Crossed {
            crossing,
            gap,
            label,
        })
    }

    /// How far away the solid the line crosses ends, at the least. The line
    /// slides along the solid's near and far side until it meets nothing that
    /// hides: straight sideways, a slanted line would leave a thin wall that
    /// goes on. What counts is how far that took it across its own way: along
    /// the side, a slanted line past a wall's end would seem deep in it.
    fn gap(&self, live: &Live, a: Point, way: Point, crossing: &Crossing) -> Option<u32> {
        let from = moved(a, way, crossing.from - GAP_PAD);
        let to = moved(a, way, crossing.to + GAP_PAD);
        let mut least: Option<f32> = None;
        for normal in self.sides(live, a, way, crossing) {
            let (right, up) = across(normal);
            for turn in 0..GAP_TURNS {
                let angle = turn as f32 / GAP_TURNS as f32 * std::f32::consts::TAU;
                let along = moved(right.map(|x| x * angle.cos()), up, angle.sin());
                let open = GAP_STEPS.into_iter().find(|step| {
                    let shift = |p: Point| moved(p, along, *step as f32);
                    !self.hidden(live, shift(from), shift(to))
                });
                if let Some(step) = open {
                    let sideways = moved(along, way, -dot(along, way));
                    let by = dot(sideways, sideways).sqrt() * step as f32;
                    least = Some(least.map_or(by, |least| least.min(by)));
                }
            }
        }
        least.map(|by| by.round() as u32)
    }

    /// Which way the solid's near and far side look where the line meets them.
    pub fn sides(&self, live: &Live, a: Point, way: Point, crossing: &Crossing) -> [Point; 2] {
        let (near, far) = (moved(a, way, crossing.from), moved(a, way, crossing.to));
        [
            self.side(live, crossing, near, way.map(|x| -x)),
            self.side(live, crossing, far, way),
        ]
    }

    /// Which way the solid's side at `p` looks, or `way` where it has no face.
    fn side(&self, live: &Live, crossing: &Crossing, p: Point, way: Point) -> Point {
        let Some(model) = self.bsp.models.get(crossing.model as usize) else {
            return way;
        };
        let brush = self.brushes.iter().find(|b| b.model == crossing.model);
        let placed = brush.map(|b| Self::placed(b, live));
        let (at, along, yaw) = match placed {
            Some(placed) => (local(p, &placed), turned(way, placed.yaw), placed.yaw),
            None => (p, way, 0.0),
        };
        let normal = self
            .face_at(model, at, along)
            .and_then(|f| self.bsp.face_normal(f));
        normal.map_or(way, |n| turned(n, -yaw))
    }

    /// The solid's class, how it is drawn and the texture where the bullet
    /// left it.
    fn label(&self, live: &Live, crossing: &Crossing, at: Point, way: Point) -> String {
        let Some(brush) = self.brushes.iter().find(|b| b.model == crossing.model) else {
            let world = self.bsp.models.first();
            let texture = world.and_then(|m| self.texture_at(m, at, way));
            return format!("world {}", texture.unwrap_or("?"));
        };
        let placed = Self::placed(brush, live);
        let model = self.bsp.models.get(brush.model as usize);
        let normal = turned(way, placed.yaw);
        let texture = model.and_then(|m| self.texture_at(m, local(at, &placed), normal));
        format!(
            "{} *{} material {:?} mode {} amt {} {}{}",
            brush.class,
            brush.model,
            brush.material,
            placed.mode,
            placed.amt,
            texture.unwrap_or("?"),
            if live.placed.contains_key(&brush.model) {
                ""
            } else {
                " not sent"
            },
        )
    }

    /// The texture of the model's face at `p` that looks along `normal`.
    fn texture_at(&self, model: &Model, p: Point, normal: Point) -> Option<&str> {
        self.bsp.texture_name(self.face_at(model, p, normal)?)
    }

    /// The model's face at `p` that looks along `normal`.
    fn face_at(&self, model: &Model, p: Point, normal: Point) -> Option<usize> {
        let first = usize::try_from(model.first_face).ok()?;
        let faces = first..first + usize::try_from(model.num_faces).ok()?;
        faces
            .filter(|f| {
                self.bsp
                    .face_normal(*f)
                    .is_some_and(|n| dot(n, normal) > 0.0)
            })
            .filter_map(|f| Some((f, self.bsp.point_on_face(f, &p, 1.5)?)))
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(f, _)| f)
    }

    /// Collects the parts (0 to 1) of a line inside solid leaves.
    fn solid_parts(
        &self,
        node: i32,
        a: Point,
        b: Point,
        part: (f32, f32),
        depth: u32,
        out: &mut Vec<(f32, f32)>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        if node < 0 {
            let leaf = self.bsp.leaves.get((-1 - node) as usize);
            if leaf.is_some_and(|l| l.contents == CONTENTS_SOLID) {
                out.push(part);
            }
            return;
        }
        let Some(n) = self.bsp.nodes.get(node as usize) else {
            return;
        };
        let Some(plane) = self.bsp.planes.get(n.plane as usize) else {
            return;
        };
        let side = |p: Point| dot(plane.normal, p) - plane.dist;
        let (t1, t2) = (side(a), side(b));
        if t1 >= 0.0 && t2 >= 0.0 {
            return self.solid_parts(n.children[0], a, b, part, depth + 1, out);
        }
        if t1 < 0.0 && t2 < 0.0 {
            return self.solid_parts(n.children[1], a, b, part, depth + 1, out);
        }
        let share = t1 / (t1 - t2);
        let mid = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * share);
        let cut = part.0 + (part.1 - part.0) * share;
        let near = usize::from(t1 < 0.0);
        self.solid_parts(n.children[near], a, mid, (part.0, cut), depth + 1, out);
        self.solid_parts(n.children[1 - near], mid, b, (cut, part.1), depth + 1, out);
    }
}

/// The corners of a submodel, from its faces.
fn bounds(bsp: &Bsp, model: u32) -> Option<(Point, Point)> {
    let model = bsp.models.get(model as usize)?;
    let first = usize::try_from(model.first_face).ok()?;
    let faces = bsp.faces.get(first..)?.iter();
    let faces = faces.take(usize::try_from(model.num_faces).ok()?);
    let edges = faces.flat_map(|f| {
        let first = f.first_edge as usize;
        first..first + f.num_edges as usize
    });
    let corners = edges.filter_map(|e| {
        let edge = *bsp.surfedges.get(e)?;
        let [a, b] = *bsp.edges.get(edge.unsigned_abs() as usize)?;
        bsp.vertices
            .get(usize::from(if edge < 0 { b } else { a }))
            .copied()
    });
    corners.fold(None, |found, p| {
        let (low, high) = found.unwrap_or((p, p));
        Some((
            [0, 1, 2].map(|i| p[i].min(low[i])),
            [0, 1, 2].map(|i| p[i].max(high[i])),
        ))
    })
}

/// Neighbouring parts put together; the tree cuts one wall into several.
fn joined(parts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (from, to) in parts {
        match out.last_mut() {
            Some(last) if *from - last.1 < 1e-5 => last.1 = *to,
            _ => out.push((*from, *to)),
        }
    }
    out
}

fn kind_of(brush: &Brush, placed: &Placed, texture: &str) -> Kind {
    let glass = GLASS.contains(&brush.material.unwrap_or(0));
    match placed.mode {
        mode if FADED_MODES.contains(&mode) && placed.amt <= 15 => Kind::Unseen,
        mode if FADED_MODES.contains(&mode) && placed.amt < 250 => Kind::Glass,
        ALPHA_MODE if texture.starts_with('{') => Kind::Grate,
        _ if brush.class == "func_breakable" && glass => Kind::Glass,
        _ => Kind::Solid,
    }
}

#[cfg(test)]
#[path = "crossing_tests.rs"]
mod tests;
