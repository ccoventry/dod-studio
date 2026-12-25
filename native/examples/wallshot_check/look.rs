//! `--look`: text pictures of the solid a known clip's bullet went through, to
//! see why the check reads its edge where it does.

use super::crossing::{
    CrossMap, Crossing, GAP_STEPS, Kind, Live, Point, across, dot, moved, toward,
};

/// Units between two characters, and how many there are to either side.
const CELL: f32 = 4.0;
const CELLS: i32 = 16;
/// How far the killer's view looks past the solid.
const BEHIND: f32 = 400.0;

fn grid(title: &str, cell: impl Fn(f32, f32) -> char) {
    println!("  {title}");
    for row in (-CELLS..=CELLS).rev() {
        let line: String = (-CELLS..=CELLS)
            .map(|column| match (row, column) {
                (0, 0) => 'X',
                _ => cell(column as f32 * CELL, row as f32 * CELL),
            })
            .collect();
        println!("    {line}");
    }
}

/// The three pictures of the solid at `hole`. `X` is the bullet's own line.
pub fn look(map: &CrossMap, live: &Live, eyes: Point, hole: Point) {
    let Some(found) = map.crossed(live, eyes, hole) else {
        return println!("  look: nothing there, eyes {eyes:.1?}, hole {hole:.1?}");
    };
    let Crossing { from, to, .. } = found.crossing;
    let (way, length) = toward(eyes, hole);
    let (right, up) = across(way);
    println!("  look: eyes {eyes:.1?}, hole {hole:.1?}");
    println!(
        "  look: way {way:.3?}, hole at {length:.0}, solid {from:.1}-{to:.1}, gap {:?}, {}",
        found.gap, found.label
    );
    for side in map.sides(live, eyes, way, &found.crossing) {
        println!("  a side looks along {side:.3?}");
    }
    for (name, along) in [("right", right), ("up", up)] {
        for by in [-12.0, -8.0, -4.0, 0.0, 4.0, 8.0, 12.0] {
            let shift = |p: Point| moved(p, along, by);
            let (start, end) = (shift(eyes), shift(moved(eyes, way, to + BEHIND)));
            let on: Vec<String> = map
                .crossings(live, start, end)
                .into_iter()
                .filter(|c| c.to > from - 64.0)
                .map(|c| format!("{:.1}-{:.1} {:?} *{}", c.from, c.to, c.kind, c.model))
                .collect();
            println!("  {by:>3} {name}: {}", on.join(", "));
        }
    }
    let hiding = |a: Point, b: Point| {
        let mut on = map.crossings(live, a, b);
        on.retain(|c| matches!(c.kind, Kind::Solid | Kind::Unseen));
        on
    };
    println!("  each way to the side, in units from 4 before the solid:");
    // Each way to the side, what the check's own steps meet until one is open.
    for normal in map.sides(live, eyes, way, &found.crossing) {
        let (right, up) = across(normal);
        for turn in 0..16 {
            let angle = turn as f32 / 16.0 * std::f32::consts::TAU;
            let along = moved(right.map(|x| x * angle.cos()), up, angle.sin());
            let mut met: Vec<String> = Vec::new();
            let mut last = String::new();
            let mut open = None;
            for step in GAP_STEPS {
                let shift = |by: f32| moved(moved(eyes, way, by), along, step as f32);
                let on = hiding(shift(from - 4.0), shift(to + 4.0));
                if on.is_empty() {
                    open = Some(step);
                    break;
                }
                let what =
                    |c: &Crossing| format!("*{} {:.0}-{:.0} {:?}", c.model, c.from, c.to, c.kind);
                let on: Vec<String> = on.iter().map(what).collect();
                let on = on.join(" and ");
                if on != last {
                    met.push(format!("from {step}: {on}"));
                    last = on;
                }
            }
            println!("  along {along:.2?}: open at {open:?}, {}", met.join("; "));
        }
    }
    let [near, _] = map.sides(live, eyes, way, &found.crossing);
    let entry = moved(eyes, way, from);
    grid(
        "beside the bullet, along the near side: # solid as long, + less than half of it, u undrawn, . open or see-through",
        |x, y| {
            let off = moved(right.map(|r| r * x), up, y);
            let off = moved(off, way, -dot(off, near) / dot(way, near));
            let shift = |by: f32| moved(moved(eyes, way, by), off, 1.0);
            let on = hiding(shift(from - 4.0), shift(to + 4.0));
            let long: f32 = on.iter().map(|c| c.to - c.from).sum();
            match on.first() {
                None => '.',
                Some(_) if on.iter().all(|c| c.kind == Kind::Unseen) => 'u',
                Some(_) if long * 2.0 < to - from => '+',
                Some(_) => '#',
            }
        },
    );
    grid(
        "as the killer sees it, by the near side's plane: # on it, < before it, 1 up to 10 units behind it, 2 up to 20 and so on, . further or see-through",
        |x, y| {
            let at = moved(moved(entry, right, x), up, y);
            let (way, _) = toward(eyes, at);
            let plane = dot(moved(entry, eyes, -1.0), near) / dot(way, near);
            let mut on = hiding(eyes, moved(eyes, way, from + BEHIND));
            on.retain(|c| c.kind == Kind::Solid);
            match on.first().map(|c| c.from - plane) {
                None => '.',
                Some(by) if by < -5.0 => '<',
                Some(by) if by < 5.0 => '#',
                Some(by) => char::from_digit((by / 10.0) as u32 + 1, 10).unwrap_or('.'),
            }
        },
    );
    let middle = moved(eyes, way, (from + to) / 2.0);
    let (ahead, _) = toward([0.0; 3], [way[0], way[1], 0.0]);
    grid(
        "from above at the bullet's height, its way up the page: # solid, u undrawn, . open or see-through",
        |x, y| {
            let at = moved(moved(middle, ahead, y), right, x);
            let on = hiding(at, moved(at, [0.0, 0.0, 1.0], 0.1));
            match on.iter().find(|c| c.kind == Kind::Solid).or(on.first()) {
                None => '.',
                Some(c) if c.kind == Kind::Unseen => 'u',
                Some(_) => '#',
            }
        },
    );
}
