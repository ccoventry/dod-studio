//! Tests of what a bullet went through, on maps built from boxes.

use super::*;
use native::maps::bsp_entities::parse_entity_text;

/// A box of the map: its corners and its texture's place in `TEXTURES`.
type Block = ([f32; 3], [f32; 3], usize);
const TEXTURES: [&str; 3] = ["brick", "{railing", "window"];
const BRICK: usize = 0;
const RAILING: usize = 1;
const WINDOW: usize = 2;

/// A map file whose model 0 is the world and each other one a brush entity.
fn map_of(models: &[Vec<Block>]) -> Bsp {
    let (mut planes, mut nodes, mut faces) = (Vec::new(), Vec::new(), Vec::new());
    let (mut corners, mut edges, mut surfedges) = (Vec::new(), Vec::new(), Vec::new());
    let mut heads = Vec::new();
    // An edge can't be named by 0: its sign says which way it runs.
    edges.extend([0u8; 4]);
    for blocks in models {
        let first_node = nodes.len() / 24;
        let first_face = faces.len() / 20;
        for (index, (low, high, texture)) in blocks.iter().enumerate() {
            let next = match index + 1 == blocks.len() {
                true => -1,
                false => (nodes.len() / 24 + 6) as i16,
            };
            for side in 0..6 {
                let (axis, top) = (side % 3, side < 3);
                let mut normal = [0f32; 3];
                normal[axis] = 1.0;
                let at = if top { high[axis] } else { low[axis] };
                let plane = (planes.len() / 20) as u32;
                for value in normal.iter().chain([&at]) {
                    planes.extend(value.to_le_bytes());
                }
                planes.extend([0; 4]);
                let inside = match side {
                    5 => -2,
                    _ => (nodes.len() / 24 + 1) as i16,
                };
                let children = if top { [next, inside] } else { [inside, next] };
                nodes.extend(plane.to_le_bytes());
                nodes.extend(children.iter().flat_map(|c| c.to_le_bytes()));
                nodes.extend([0; 16]);
                faces.extend((plane as u16).to_le_bytes());
                faces.extend(u16::from(!top).to_le_bytes());
                faces.extend(((surfedges.len() / 4) as i32).to_le_bytes());
                faces.extend(4u16.to_le_bytes());
                faces.extend((*texture as u16).to_le_bytes());
                faces.extend([0; 8]);
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let first = (corners.len() / 12) as u16;
                for (a, b) in [(low, low), (high, low), (high, high), (low, high)] {
                    let mut corner = [0f32; 3];
                    (corner[axis], corner[u], corner[v]) = (at, a[u], b[v]);
                    corners.extend(corner.iter().flat_map(|c| c.to_le_bytes()));
                }
                for step in 0..4 {
                    surfedges.extend(((edges.len() / 4) as i32).to_le_bytes());
                    edges.extend((first + step).to_le_bytes());
                    edges.extend((first + (step + 1) % 4).to_le_bytes());
                }
            }
        }
        heads.push((
            first_node as i32,
            first_face as i32,
            blocks.len() as i32 * 6,
        ));
    }
    let mut models = Vec::new();
    for (head, first_face, faces) in heads {
        models.extend([0; 36]);
        models.extend(head.to_le_bytes());
        models.extend([0; 16]);
        models.extend(first_face.to_le_bytes());
        models.extend(faces.to_le_bytes());
    }
    let leaf = |contents: i32| [&contents.to_le_bytes()[..], &[0; 24]].concat();
    let mut textures = (TEXTURES.len() as i32).to_le_bytes().to_vec();
    for index in 0..TEXTURES.len() {
        textures.extend(((4 + TEXTURES.len() * 4 + index * 40) as i32).to_le_bytes());
    }
    for name in TEXTURES {
        let mut header = name.as_bytes().to_vec();
        header.resize(40, 0);
        textures.extend(header);
    }
    let texinfo = |miptex: usize| [&[0; 32][..], &(miptex as i32).to_le_bytes(), &[0; 4]].concat();
    let mut lumps = vec![Vec::new(); 15];
    lumps[1] = planes;
    lumps[2] = textures;
    lumps[3] = corners;
    lumps[5] = nodes;
    lumps[6] = (0..TEXTURES.len()).flat_map(texinfo).collect();
    lumps[7] = faces;
    lumps[10] = [leaf(-1), leaf(CONTENTS_SOLID)].concat();
    lumps[12] = edges;
    lumps[13] = surfedges;
    lumps[14] = models;
    let mut bytes = 30i32.to_le_bytes().to_vec();
    let mut at = 4 + 15 * 8;
    for lump in &lumps {
        bytes.extend((at as i32).to_le_bytes());
        bytes.extend((lump.len() as i32).to_le_bytes());
        at += lump.len();
    }
    bytes.extend(lumps.concat());
    Bsp::parse(&bytes).expect("the built map")
}

fn block(low: [f32; 3], high: [f32; 3], texture: usize) -> Block {
    (low, high, texture)
}

/// The only brush entity as a demo sends it.
fn with(placed: Placed) -> Live {
    Live {
        placed: HashMap::from([(1, placed)]),
        ..Live::default()
    }
}

const EYES: Point = [0.0, 0.0, 0.0];

/// A wall 10 thick, 400 wide and 200 high, 100 in front of the eyes.
fn wall() -> Block {
    block([100.0, -200.0, -100.0], [110.0, 200.0, 100.0], BRICK)
}

/// What the only brush entity, 4 thick and 100 in front of the eyes, reads as.
fn entity(keys: &str, texture: usize) -> Crossed {
    let pane = block([100.0, -50.0, -50.0], [104.0, 50.0, 50.0], texture);
    let away = block([900.0, 0.0, 0.0], [901.0, 1.0, 1.0], BRICK);
    let bsp = map_of(&[vec![away], vec![pane]]);
    let entities =
        parse_entity_text(&format!("{{\n\"model\" \"*1\"\n{keys}\n}}\n")).expect("the entities");
    let map = CrossMap::new(&bsp, &entities);
    map.crossed(&Live::default(), EYES, [104.0, 0.0, 0.0])
        .expect("the entity")
}

#[test]
fn a_wall_is_found_with_its_thickness_and_texture() {
    let bsp = map_of(&[vec![wall()]]);
    let map = CrossMap::new(&bsp, &[]);
    let found = map
        .crossed(&Live::default(), EYES, [110.0, 0.0, 0.0])
        .expect("the wall");
    assert!((found.crossing.from - 100.0).abs() < 0.01, "{found:?}");
    assert!((found.crossing.to - 110.0).abs() < 0.01, "{found:?}");
    assert_eq!(found.crossing.kind, Kind::Solid);
    assert_eq!(found.label, "world brick");
    assert_eq!(found.gap, None);
    assert!(map.hidden(&Live::default(), EYES, [200.0, 0.0, 0.0]));
}

#[test]
fn the_wall_the_hole_is_on_is_taken_not_one_before_it() {
    let nearer = block([40.0, -200.0, -100.0], [42.0, 200.0, 100.0], BRICK);
    let bsp = map_of(&[vec![nearer, wall()]]);
    let map = CrossMap::new(&bsp, &[]);
    let found = |x: f32| {
        map.crossed(&Live::default(), EYES, [x, 0.0, 0.0])
            .map(|c| c.crossing.from.round())
    };
    assert_eq!(found(42.0), Some(40.0));
    assert_eq!(found(110.0), Some(100.0));
    assert_eq!(found(75.0), None);
}

#[test]
fn the_gap_is_how_far_the_edge_is() {
    let bsp = map_of(&[vec![wall()]]);
    let map = CrossMap::new(&bsp, &[]);
    // 195 to the side the wall ends 5 further on.
    let gap = |y: f32, z: f32| {
        let eyes = [0.0, y, z];
        let found = map.crossed(&Live::default(), eyes, [110.0, y, z]);
        found.expect("the wall").gap
    };
    assert_eq!(gap(195.0, 0.0), Some(6));
    assert_eq!(gap(0.0, 98.5), Some(2));
    assert_eq!(gap(-150.0, 0.0), Some(64));
    assert_eq!(gap(0.0, 0.0), None);
}

#[test]
fn a_slanted_shot_through_a_thin_walls_middle_is_far_from_its_edge() {
    let thin = block([100.0, -500.0, -400.0], [104.0, 500.0, 400.0], BRICK);
    let bsp = map_of(&[vec![thin]]);
    let map = CrossMap::new(&bsp, &[]);
    for degrees in [0.0f32, 30.0, 45.0, 60.0, 75.0] {
        let slant = degrees.to_radians().tan();
        let eyes = [0.0, -100.0 * slant, 0.0];
        let hole = [104.0, 4.0 * slant, 0.0];
        let found = map.crossed(&Live::default(), eyes, hole).expect("the wall");
        assert_eq!(found.gap, None, "{degrees} degrees");
        // Leaving 3 from its end it is near the edge at any angle.
        let along = |p: Point| [p[0], p[1] + 497.0 - 4.0 * slant, p[2]];
        let found = map
            .crossed(&Live::default(), along(eyes), along(hole))
            .expect("the wall's end");
        assert!(
            found.gap.is_some_and(|g| g <= 6),
            "{degrees} degrees: {:?}",
            found.gap
        );
    }
}

#[test]
fn a_hole_on_a_solids_front_is_no_bullet_through_it() {
    let bsp = map_of(&[vec![wall()]]);
    let map = CrossMap::new(&bsp, &[]);
    for x in [99.5, 100.0, 100.5] {
        let found = map.crossed(&Live::default(), EYES, [x, 0.0, 0.0]);
        assert!(found.is_none(), "{x}: {found:?}");
    }
}

#[test]
fn a_shot_across_a_walls_corner_is_near_the_edge_on_either_side() {
    // Goes in 5 from the corner at 100, -200 and out 5 along the other side.
    let bsp = map_of(&[vec![block(
        [100.0, -200.0, -100.0],
        [300.0, 200.0, 100.0],
        BRICK,
    )]]);
    let map = CrossMap::new(&bsp, &[]);
    let found = map
        .crossed(&Live::default(), [0.0, -95.0, 0.0], [105.0, -200.0, 0.0])
        .expect("the corner");
    assert!((found.crossing.to - found.crossing.from - 7.07).abs() < 0.1);
    assert_eq!(found.gap, Some(4));
}

#[test]
fn a_door_frame_ends_at_the_open_doorway_and_not_at_a_closed_door() {
    let left = block([100.0, -200.0, -100.0], [110.0, 0.0, 100.0], BRICK);
    let right = block([100.0, 48.0, -100.0], [110.0, 200.0, 100.0], BRICK);
    let door = block([103.0, 0.0, -100.0], [107.0, 48.0, 100.0], BRICK);
    let bsp = map_of(&[vec![left, right], vec![door]]);
    let text = "{\n\"model\" \"*1\"\n\"classname\" \"func_door_rotating\"\n}\n";
    let entities = parse_entity_text(text).expect("the entities");
    let map = CrossMap::new(&bsp, &entities);
    let gap = |live: &Live| {
        let found = map.crossed(live, [0.0, -5.0, 0.0], [110.0, -5.0, 0.0]);
        found.expect("the frame").gap
    };
    assert_eq!(gap(&Live::default()), None);
    let open = Placed {
        origin: [0.0, 1000.0, 0.0],
        yaw: 0.0,
        mode: 0,
        amt: 0,
    };
    assert_eq!(gap(&with(open)), Some(6));
}

#[test]
fn an_open_door_is_hit_where_it_stands() {
    // Hinged at 100, 0: closed it runs along y, open along x.
    let door = block([-2.0, 0.0, -50.0], [2.0, 48.0, 50.0], BRICK);
    let away = block([900.0, 0.0, 0.0], [901.0, 1.0, 1.0], BRICK);
    let bsp = map_of(&[vec![away], vec![door]]);
    let text =
        "{\n\"model\" \"*1\"\n\"classname\" \"func_door_rotating\"\n\"origin\" \"100 0 0\"\n}\n";
    let entities = parse_entity_text(text).expect("the entities");
    let map = CrossMap::new(&bsp, &entities);
    let at = |yaw: f32| Placed {
        origin: [100.0, 0.0, 0.0],
        yaw,
        mode: 0,
        amt: 0,
    };
    let hidden = |live: &Live, from: Point, to: Point| map.hidden(live, from, to);
    let through = ([0.0, 20.0, 0.0], [200.0, 20.0, 0.0]);
    assert!(hidden(&Live::default(), through.0, through.1));
    assert!(!hidden(&with(at(-90.0)), through.0, through.1));
    // Turned by -90 its far end is at 148, 0.
    let beside = ([140.0, -100.0, 0.0], [140.0, 100.0, 0.0]);
    assert!(hidden(&with(at(-90.0)), beside.0, beside.1));
    assert!(!hidden(&Live::default(), beside.0, beside.1));
    let found = map
        .crossed(&with(at(-90.0)), beside.0, [140.0, 2.0, 0.0])
        .expect("the open door");
    assert!(found.label.ends_with("brick"), "{}", found.label);
}

#[test]
fn glass_and_railings_are_told_from_walls() {
    let kind = |keys: &str, texture: usize| entity(keys, texture).crossing.kind;
    let class = |name: &str| format!("\"classname\" \"{name}\"");
    let with = |name: &str, more: &str| format!("{}\n{more}", class(name));
    assert_eq!(kind(&class("func_wall"), BRICK), Kind::Solid);
    assert_eq!(kind(&class("func_breakable"), WINDOW), Kind::Glass);
    let wood = with("func_breakable", "\"material\" \"1\"");
    assert_eq!(kind(&wood, WINDOW), Kind::Solid);
    let see_through = with("func_wall", "\"rendermode\" \"2\"\n\"renderamt\" \"90\"");
    assert_eq!(kind(&see_through, WINDOW), Kind::Glass);
    let clip = with("func_wall", "\"rendermode\" \"2\"\n\"renderamt\" \"0\"");
    assert_eq!(kind(&clip, WINDOW), Kind::Unseen);
    let cut_out = with("func_wall", "\"rendermode\" \"4\"\n\"renderamt\" \"255\"");
    assert_eq!(kind(&cut_out, RAILING), Kind::Grate);
    // The same entity can hold a tree's trunk beside a railing.
    assert_eq!(kind(&cut_out, BRICK), Kind::Solid);
    assert_eq!(kind(&class("func_wall"), RAILING), Kind::Solid);
}

#[test]
fn a_railing_hides_nobody() {
    let rail = block([100.0, -50.0, -50.0], [104.0, 50.0, 50.0], RAILING);
    let away = block([900.0, 0.0, 0.0], [901.0, 1.0, 1.0], BRICK);
    let bsp = map_of(&[vec![away], vec![rail]]);
    let text = "{\n\"model\" \"*1\"\n\"classname\" \"func_wall\"\n\"rendermode\" \"4\"\n}\n";
    let entities = parse_entity_text(text).expect("the entities");
    let map = CrossMap::new(&bsp, &entities);
    assert!(!map.hidden(&Live::default(), EYES, [200.0, 0.0, 0.0]));
    assert_eq!(
        map.crossings(&Live::default(), EYES, [200.0, 0.0, 0.0])
            .len(),
        1
    );
}

#[test]
fn a_corner_with_more_wall_right_behind_it_is_no_edge() {
    // The front block ends 8 beside the bullet; the one behind it goes on.
    let front = block([100.0, -200.0, -100.0], [123.0, 8.0, 100.0], BRICK);
    let behind = block([107.0, 8.0, -100.0], [123.0, 200.0, 100.0], BRICK);
    let gap = |blocks: Vec<Block>| {
        let bsp = map_of(&[blocks]);
        let map = CrossMap::new(&bsp, &[]);
        let found = map.crossed(&Live::default(), EYES, [123.0, 0.0, 0.0]);
        found.expect("the front block").gap
    };
    assert_eq!(gap(vec![front]), Some(8));
    assert_eq!(gap(vec![front, behind]), None);
}

#[test]
fn a_shot_out_shutter_is_no_wall() {
    // A sill up to -1, and a shutter that closes the window above it.
    let sill = block([100.0, -200.0, -100.0], [116.0, 200.0, -1.0], BRICK);
    let shutter = block([106.0, -40.0, -1.0], [110.0, 40.0, 90.0], BRICK);
    let bsp = map_of(&[vec![sill], vec![shutter]]);
    let entities = |class: &str| {
        let text =
            format!("{{\n\"model\" \"*1\"\n\"classname\" \"{class}\"\n\"material\" \"1\"\n}}\n");
        parse_entity_text(&text).expect("the entities")
    };
    let gap = |class: &str, live: &Live| {
        let entities = entities(class);
        let map = CrossMap::new(&bsp, &entities);
        let found = map.crossed(live, [0.0, 0.0, -2.0], [116.0, 0.0, -2.0]);
        found.expect("the sill").gap
    };
    let whole = Live::default();
    assert_eq!(gap("func_breakable", &whole), Some(48));
    // The server has it 1 larger to each side.
    let break_of = |at: f32, spot: Point| Live {
        broken: vec![(at, spot, [6.0, 82.0, 93.0])],
        since: 50.0,
        ..Live::default()
    };
    let spot = [108.0, 0.0, 44.5];
    let broken = break_of(20.0, spot);
    assert_eq!(gap("func_breakable", &broken), Some(1));
    assert_eq!(gap("func_wall", &broken), Some(48));
    let other = break_of(20.0, [108.0, 60.0, 44.5]);
    assert_eq!(gap("func_breakable", &other), Some(48));
    // The kill's own bullet may have broken it.
    assert_eq!(gap("func_breakable", &break_of(50.1, spot)), Some(48));
    // Sent in the packet before the break, or whole again after it.
    let seen = |at: f32| Live {
        last_seen: HashMap::from([(1, at)]),
        ..broken.clone()
    };
    assert_eq!(gap("func_breakable", &seen(19.9)), Some(1));
    assert_eq!(gap("func_breakable", &seen(30.0)), Some(48));
}

#[test]
fn an_hltv_demo_lacks_only_what_is_gone() {
    let sill = block([100.0, -200.0, -100.0], [116.0, 200.0, -1.0], BRICK);
    let shutter = block([106.0, -40.0, -1.0], [110.0, 40.0, 90.0], BRICK);
    let bsp = map_of(&[vec![sill], vec![shutter]]);
    let missing = |class: &str, seen: Option<f32>, placed: bool| {
        let text = format!("{{\n\"model\" \"*1\"\n\"classname\" \"{class}\"\n}}\n");
        let entities = parse_entity_text(&text).expect("the entities");
        let place = Placed {
            origin: [0.0; 3],
            yaw: 0.0,
            mode: 0,
            amt: 0,
        };
        let live = Live {
            placed: placed.then_some((1, place)).into_iter().collect(),
            sent_all: true,
            last_seen: seen.map(|at| (1, at)).into_iter().collect(),
            since: 50.0,
            ..Live::default()
        };
        !CrossMap::new(&bsp, &entities).missing(&live).is_empty()
    };
    assert!(!missing("func_breakable", Some(60.0), true));
    assert!(missing("func_breakable", Some(20.0), false));
    assert!(!missing("func_breakable", Some(50.1), false));
    assert!(missing("func_breakable", None, false));
    assert!(missing("func_wall", Some(20.0), false));
    // Never sent and nothing that breaks: it stays where the map puts it.
    assert!(!missing("func_wall", None, false));
}
