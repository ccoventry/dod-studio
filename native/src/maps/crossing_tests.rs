//! Tests of what a bullet went through, on maps built from boxes.

use super::*;
use crate::maps::box_map::{BRICK, Block, RAILING, WINDOW, block, map_of};
use crate::maps::bsp_entities::parse_entity_text;
use analysis::MovedBrush;

/// A kill with nothing moved or broken.
fn whole() -> BulletPath {
    BulletPath::default()
}

/// A kill with the only brush entity somewhere else.
fn with(origin: Point, yaw: f32) -> BulletPath {
    BulletPath {
        moved: vec![MovedBrush {
            model: 1,
            origin,
            yaw,
        }],
        ..whole()
    }
}

/// A kill after the only brush entity was shot out.
fn after(broke: Option<(Point, Point)>) -> BulletPath {
    BulletPath {
        gone: vec![GoneBrush { model: 1, broke }],
        ..whole()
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
    let map = WallMap::new(bsp, &entities);
    let scene = map.at(&whole(), None);
    scene.crossed(EYES, [104.0, 0.0, 0.0]).expect("the entity")
}

#[test]
fn a_wall_is_found_with_its_thickness_and_texture() {
    let bsp = map_of(&[vec![wall()]]);
    let map = WallMap::new(bsp, &[]);
    let scene = map.at(&whole(), None);
    let found = scene.crossed(EYES, [110.0, 0.0, 0.0]).expect("the wall");
    assert!((found.crossing.from - 100.0).abs() < 0.01, "{found:?}");
    assert!((found.crossing.to - 110.0).abs() < 0.01, "{found:?}");
    assert_eq!(found.crossing.kind, Kind::Solid);
    assert!(!found.is_door);
    assert_eq!(found.gap, None);
    assert!(scene.hidden(EYES, [200.0, 0.0, 0.0]));
}

#[test]
fn the_wall_the_hole_is_on_is_taken_not_one_before_it() {
    let nearer = block([40.0, -200.0, -100.0], [42.0, 200.0, 100.0], BRICK);
    let bsp = map_of(&[vec![nearer, wall()]]);
    let map = WallMap::new(bsp, &[]);
    let scene = map.at(&whole(), None);
    let found = |x: f32| {
        scene
            .crossed(EYES, [x, 0.0, 0.0])
            .map(|c| c.crossing.from.round())
    };
    assert_eq!(found(42.0), Some(40.0));
    assert_eq!(found(110.0), Some(100.0));
    assert_eq!(found(75.0), None);
}

#[test]
fn the_gap_is_how_far_the_edge_is() {
    let bsp = map_of(&[vec![wall()]]);
    let map = WallMap::new(bsp, &[]);
    let scene = map.at(&whole(), None);
    // 195 to the side the wall ends 5 further on.
    let gap = |y: f32, z: f32| {
        let eyes = [0.0, y, z];
        let found = scene.crossed(eyes, [110.0, y, z]);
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
    let map = WallMap::new(bsp, &[]);
    let scene = map.at(&whole(), None);
    for degrees in [0.0f32, 30.0, 45.0, 60.0, 75.0] {
        let slant = degrees.to_radians().tan();
        let eyes = [0.0, -100.0 * slant, 0.0];
        let hole = [104.0, 4.0 * slant, 0.0];
        let found = scene.crossed(eyes, hole).expect("the wall");
        assert_eq!(found.gap, None, "{degrees} degrees");
        // Leaving 3 from its end it is near the edge at any angle.
        let along = |p: Point| [p[0], p[1] + 497.0 - 4.0 * slant, p[2]];
        let found = scene
            .crossed(along(eyes), along(hole))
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
    let map = WallMap::new(bsp, &[]);
    let scene = map.at(&whole(), None);
    for x in [99.5, 100.0, 100.5] {
        let found = scene.crossed(EYES, [x, 0.0, 0.0]);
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
    let map = WallMap::new(bsp, &[]);
    let scene = map.at(&whole(), None);
    let found = scene
        .crossed([0.0, -95.0, 0.0], [105.0, -200.0, 0.0])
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
    let map = WallMap::new(bsp, &entities);
    let gap = |path: &BulletPath| {
        let scene = map.at(path, None);
        let found = scene.crossed([0.0, -5.0, 0.0], [110.0, -5.0, 0.0]);
        found.expect("the frame").gap
    };
    assert_eq!(gap(&whole()), None);
    assert_eq!(gap(&with([0.0, 1000.0, 0.0], 0.0)), Some(6));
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
    let map = WallMap::new(bsp, &entities);
    let open = with([100.0, 0.0, 0.0], -90.0);
    let hidden = |path: &BulletPath, from: Point, to: Point| map.at(path, None).hidden(from, to);
    let through = ([0.0, 20.0, 0.0], [200.0, 20.0, 0.0]);
    assert!(hidden(&whole(), through.0, through.1));
    assert!(!hidden(&open, through.0, through.1));
    // Turned by -90 its far end is at 148, 0.
    let beside = ([140.0, -100.0, 0.0], [140.0, 100.0, 0.0]);
    assert!(hidden(&open, beside.0, beside.1));
    assert!(!hidden(&whole(), beside.0, beside.1));
    let scene = map.at(&open, None);
    let found = scene.crossed(beside.0, [140.0, 2.0, 0.0]);
    let found = found.expect("the open door");
    assert!(found.is_door && found.crossing.kind == Kind::Solid);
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
    let map = WallMap::new(bsp, &entities);
    let scene = map.at(&whole(), None);
    assert!(!scene.hidden(EYES, [200.0, 0.0, 0.0]));
    assert_eq!(scene.crossings(EYES, [200.0, 0.0, 0.0]).len(), 1);
}

#[test]
fn a_corner_with_more_wall_right_behind_it_is_no_edge() {
    // The front block ends 8 beside the bullet; the one behind it goes on.
    let front = block([100.0, -200.0, -100.0], [123.0, 8.0, 100.0], BRICK);
    let behind = block([107.0, 8.0, -100.0], [123.0, 200.0, 100.0], BRICK);
    let gap = |blocks: Vec<Block>| {
        let bsp = map_of(&[blocks]);
        let map = WallMap::new(bsp, &[]);
        let scene = map.at(&whole(), None);
        let found = scene.crossed(EYES, [123.0, 0.0, 0.0]);
        found.expect("the front block").gap
    };
    assert_eq!(gap(vec![front]), Some(8));
    assert_eq!(gap(vec![front, behind]), None);
}

/// A sill up to -1, and a shutter of this class that closes the window above.
fn window(class: &str) -> WallMap {
    let sill = block([100.0, -200.0, -100.0], [116.0, 200.0, -1.0], BRICK);
    let shutter = block([106.0, -40.0, -1.0], [110.0, 40.0, 90.0], BRICK);
    let text = format!("{{\n\"model\" \"*1\"\n\"classname\" \"{class}\"\n\"material\" \"1\"\n}}\n");
    let entities = parse_entity_text(&text).expect("the entities");
    WallMap::new(map_of(&[vec![sill], vec![shutter]]), &entities)
}

/// How far a shot just under the window is from the sill's edge.
fn sill_gap(class: &str, path: &BulletPath, sent: Option<&[u32]>) -> Option<u32> {
    let map = window(class);
    let scene = map.at(path, sent);
    let found = scene.crossed([0.0, 0.0, -2.0], [116.0, 0.0, -2.0]);
    found.expect("the sill").gap
}

#[test]
fn a_shot_out_shutter_is_no_wall() {
    assert_eq!(sill_gap("func_breakable", &whole(), None), Some(48));
    // The server has it 1 larger to each side.
    let (spot, size) = ([108.0, 0.0, 44.5], [6.0, 82.0, 93.0]);
    let broken = after(Some((spot, size)));
    assert_eq!(sill_gap("func_breakable", &broken, None), Some(1));
    // Something else broke, or this is nothing that breaks.
    let other = after(Some(([108.0, 60.0, 44.5], size)));
    assert_eq!(sill_gap("func_breakable", &other, None), Some(48));
    let larger = after(Some((spot, [6.0, 90.0, 93.0])));
    assert_eq!(sill_gap("func_breakable", &larger, None), Some(48));
    assert_eq!(sill_gap("func_wall", &broken, None), Some(48));
}

#[test]
fn an_hltv_demo_lacks_only_what_is_gone() {
    let sent: Option<&[u32]> = Some(&[1]);
    assert_eq!(sill_gap("func_breakable", &whole(), sent), Some(48));
    assert_eq!(sill_gap("func_breakable", &after(None), sent), Some(1));
    assert_eq!(sill_gap("func_wall", &after(None), sent), Some(1));
    // Never sent, a breakable had broken before the recording began. Anything
    // else stays where the map puts it.
    assert_eq!(sill_gap("func_breakable", &whole(), Some(&[])), Some(1));
    assert_eq!(sill_gap("func_wall", &whole(), Some(&[])), Some(48));
}

#[test]
fn a_model_that_claims_more_faces_than_the_file_has_is_read_to_the_end() {
    let shutter = block([106.0, -40.0, -1.0], [110.0, 40.0, 90.0], BRICK);
    let mut bsp = map_of(&[vec![wall()], vec![shutter]]);
    let (low, high) = bounds(&bsp, 1).expect("its corners");
    assert_eq!((low, high), ([106.0, -40.0, -1.0], [110.0, 40.0, 90.0]));
    bsp.models[1].num_faces = i32::MAX;
    assert_eq!(bounds(&bsp, 1), Some((low, high)));
    assert_eq!(face_range(&bsp, &bsp.models[1]), Some(6..12));
    bsp.models[1].first_face = i32::MAX;
    assert_eq!(bounds(&bsp, 1), None);
}
