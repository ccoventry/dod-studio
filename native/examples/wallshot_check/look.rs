//! `--look`: text pictures of the solid a known clip's bullet went through, to
//! see why the check reads its edge where it does.

use super::crossing::{CrossMap, Crossing, Kind, Live, Point, across, moved, toward};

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
        return println!("  look: nothing there");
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
        let hides = |c: &Crossing| matches!(c.kind, Kind::Solid | Kind::Unseen);
        let mut on = map.crossings(live, a, b);
        on.retain(hides);
        on
    };
    grid(
        "beside the bullet, along its way: # solid as long, + less than half of it, u undrawn, . open",
        |x, y| {
            let shift = |by: f32| moved(moved(moved(eyes, way, by), right, x), up, y);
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
        "as the killer sees it: # this solid's front, < nearer, 1-9 tens of units behind, . further",
        |x, y| {
            let at = moved(moved(moved(eyes, way, from), right, x), up, y);
            let (way, _) = toward(eyes, at);
            let first = hiding(eyes, moved(eyes, way, from + BEHIND));
            match first.first().map(|c| c.from - from) {
                None => '.',
                Some(by) if by < -10.0 => '<',
                Some(by) if by < 10.0 => '#',
                Some(by) => char::from_digit((by / 10.0) as u32, 10).unwrap_or('.'),
            }
        },
    );
    let middle = moved(eyes, way, (from + to) / 2.0);
    let ahead = [way[0], way[1], 0.0];
    grid(
        "from above at the bullet's height, its way up the page: # solid, u undrawn, . open",
        |x, y| {
            let at = moved(moved(middle, ahead, y), right, x);
            let on = hiding(at, moved(at, [0.0, 0.0, 1.0], 0.1));
            match on.first() {
                None => '.',
                Some(c) if c.kind == Kind::Unseen => 'u',
                Some(_) => '#',
            }
        },
    );
}
