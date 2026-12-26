//! Tests of the wall and corner verdicts, on maps built from boxes.

use super::*;
use crate::maps::box_map::{BRICK, Block, RAILING, block, map_bytes, map_of};
use crate::maps::bsp;
use crate::maps::bsp_entities::parse_entity_text;
use crate::shared::paths::mod_dir;
use crate::test_support::Scratch;

const EYES: [f32; 3] = [0.0, 0.0, 22.0];
const VICTIM: [f32; 3] = [300.0, 0.0, 0.0];

/// A shot from `EYES` with its hole at `hole`.
fn shot(holes: &[[f32; 3]]) -> BulletPath {
    BulletPath {
        eyes: EYES,
        victim_eyes: 22.0,
        holes: holes.to_vec(),
        ..BulletPath::default()
    }
}

fn judged(world: Vec<Block>, path: &BulletPath) -> Option<Through> {
    let map = WallMap::new(map_of(&[world]), &[]);
    judge(&map.at(path, None), path, VICTIM)
}

/// A wall 10 thick and 100 in front of the eyes, up to `to` on the left.
fn wall_to(to: f32) -> Block {
    block([100.0, -200.0, -100.0], [110.0, to, 200.0], BRICK)
}

/// The hole a straight shot leaves on the wall's far side.
const HOLE: [f32; 3] = [110.0, 0.0, 14.0];

#[test]
fn a_wall_is_one_from_16_units_to_its_edge_and_a_corner_before() {
    assert_eq!(
        judged(vec![wall_to(200.0)], &shot(&[HOLE])),
        Some(Through::Wall)
    );
    assert_eq!(
        judged(vec![wall_to(14.0)], &shot(&[HOLE])),
        Some(Through::Wall)
    );
    assert_eq!(
        judged(vec![wall_to(10.0)], &shot(&[HOLE])),
        Some(Through::Corner)
    );
}

#[test]
fn one_wall_hole_is_enough() {
    // The second hole is on a crate's edge behind the wall.
    let crate_edge = block([200.0, -50.0, -100.0], [210.0, 3.0, 200.0], BRICK);
    let holes = [[210.0, 0.0, 10.0], HOLE];
    let world = vec![wall_to(200.0), crate_edge];
    assert_eq!(judged(world, &shot(&holes)), Some(Through::Wall));
}

#[test]
fn a_victim_in_plain_view_was_not_shot_through_anything() {
    // A beam across the victim's middle: head, chest and feet show around it.
    let post = block([100.0, -2.0, -100.0], [110.0, 2.0, 200.0], BRICK);
    assert_eq!(judged(vec![post], &shot(&[HOLE])), None);
}

#[test]
fn a_low_victim_is_looked_for_low() {
    // Hides a prone victim whole, and a standing one up to the chest.
    let sandbags = block([280.0, -200.0, -100.0], [284.0, 200.0, 3.0], BRICK);
    let hole = [284.0, 0.0, 2.5];
    let with = |victim_eyes: f32| BulletPath {
        victim_eyes,
        ..shot(&[hole])
    };
    let points = |eyes: f32| body_points(EYES, VICTIM, eyes);
    assert_eq!(points(22.0).len(), 9);
    assert_eq!(points(22.0)[0], [300.0, 0.0, 28.0]);
    assert_eq!(points(18.0)[0], [300.0, 0.0, 22.0]);
    assert_eq!(points(-6.0)[0], [300.0, 0.0, -2.0]);
    assert_eq!(judged(vec![sandbags], &with(-6.0)), Some(Through::Corner));
    assert_eq!(judged(vec![sandbags], &with(22.0)), None);
}

#[test]
fn a_door_is_a_wall_6_units_from_its_edge() {
    let away = block([900.0, 0.0, 0.0], [901.0, 1.0, 1.0], BRICK);
    let judged = |class: &str, edge: f32| {
        let door = block([100.0, -100.0, -100.0], [104.0, edge, 200.0], BRICK);
        let text = format!("{{\n\"model\" \"*1\"\n\"classname\" \"{class}\"\n}}\n");
        let entities = parse_entity_text(&text).expect("the entities");
        let map = WallMap::new(map_of(&[vec![away], vec![door]]), &entities);
        let path = shot(&[[104.0, 0.0, 14.0]]);
        judge(&map.at(&path, None), &path, VICTIM)
    };
    assert_eq!(judged("func_door_rotating", 9.0), Some(Through::Wall));
    assert_eq!(judged("func_wall", 9.0), Some(Through::Corner));
}

#[test]
fn railings_and_holes_in_nothing_are_no_wallshot() {
    let rail = block([100.0, -200.0, -100.0], [104.0, 200.0, 200.0], RAILING);
    let away = block([900.0, 0.0, 0.0], [901.0, 1.0, 1.0], BRICK);
    let text = "{\n\"model\" \"*1\"\n\"classname\" \"func_wall\"\n\"rendermode\" \"4\"\n}\n";
    let entities = parse_entity_text(text).expect("the entities");
    let map = WallMap::new(map_of(&[vec![away], vec![rail]]), &entities);
    let path = shot(&[[104.0, 0.0, 14.0]]);
    assert_eq!(judge(&map.at(&path, None), &path, VICTIM), None);
    assert_eq!(judged(vec![away], &shot(&[HOLE])), None);
}

#[test]
fn a_verdict_is_one_lowercase_word() {
    let both = [Some(Through::Wall), Some(Through::Corner), None];
    let json = serde_json::to_value(both).expect("json");
    assert_eq!(json, serde_json::json!(["wall", "corner", null]));
}

/// A demo file of `dod_x` whose header says build `checksum`.
fn write_demo(root: &Path, name: &str, checksum: u32) -> PathBuf {
    let mut header = vec![0u8; crate::patch::DEMO_HEADER_SIZE];
    header[..8].copy_from_slice(b"HLDEMO\0\0");
    header[16..21].copy_from_slice(b"dod_x");
    header[536..540].copy_from_slice(&checksum.to_le_bytes());
    let path = root.join(name);
    std::fs::write(&path, &header).expect("the demo");
    path
}

#[test]
fn a_demo_is_judged_by_its_own_build_of_the_map_alone() {
    let root = Scratch::new(format_args!("wall_check"));
    let maps_dir = mod_dir(&root).join("maps");
    std::fs::create_dir_all(&maps_dir).expect("the maps folder");
    let map_file = maps_dir.join("dod_x.bsp");
    let bytes = map_bytes(&[vec![wall_to(200.0)]]);
    std::fs::write(&map_file, &bytes).expect("the map");
    let build = bsp::map_checksum(&bytes).expect("its build");

    // A real demo's one wallshot, put in front of the wall.
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/dodstudio_benchmark_anzio.dem"
    );
    let bytes = std::fs::read(fixture).expect("the benchmark demo");
    let mut analysis = Analysis::try_from_bytes(&bytes).expect("its analysis");
    let mut kills = analysis.state.kill_positions.iter_mut();
    let kill = kills.find(|k| k.wallshot.is_some()).expect("a wallshot");
    kill.wallshot = Some(Box::new(shot(&[HOLE])));
    kill.victim_origin = Some(VICTIM);
    let kill = kill.clone();

    let demo = write_demo(&root, "right.dem", build);
    let maps = WallMaps::new(Some(&root.join("hl.exe")));
    let map = maps.of(&demo, &analysis).expect("the map");
    assert_eq!(map.through(&analysis, &kill), Some(Through::Wall));

    // The map's breakable shutter in place of the wall: HLTV demos are sent
    // every entity, so before it is sent it is broken.
    let frame = kill.time.frame_index;
    let judged = |first_sent: Option<usize>| {
        let away = block([900.0, 0.0, 0.0], [901.0, 1.0, 1.0], BRICK);
        let text = "{\n\"model\" \"*1\"\n\"classname\" \"func_breakable\"\n\"material\" \"1\"\n}\n";
        let entities = parse_entity_text(text).expect("the entities");
        let map = WallMap::new(map_of(&[vec![away], vec![wall_to(200.0)]]), &entities);
        let mut analysis = Analysis::default();
        analysis.state.sent_brushes = Some(first_sent.iter().map(|at| (1, *at)).collect());
        map.through(&analysis, &kill)
    };
    assert_eq!(judged(Some(frame - 1)), Some(Through::Wall));
    let same_packet = judged(Some(frame));
    assert_eq!(same_packet, Some(Through::Wall), "sent with the kill");
    assert_eq!(judged(Some(frame + 1)), None, "sent only later");
    assert_eq!(judged(None), None, "never sent");

    let other = write_demo(&root, "other.dem", build + 1);
    assert!(maps.of(&other, &analysis).is_none(), "another build");
    assert!(
        maps.of(&demo, &Analysis::default()).is_none(),
        "no wallshot"
    );
    assert!(
        WallMaps::new(None).of(&demo, &analysis).is_none(),
        "no game"
    );
    // Read once: the next demo of the map gets the same one.
    std::fs::remove_file(&map_file).expect("removing the map");
    let again = maps.of(&demo, &analysis).expect("the map again");
    assert!(Arc::ptr_eq(&map, &again));
}
