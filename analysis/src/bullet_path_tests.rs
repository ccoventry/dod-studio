//! Tests of what is kept for the map: stances, moved doors, broken things.

use super::*;
use crate::entity_replay::tests::{changes, delta, full};
use crate::travel::tests::server_info;
use dem::types::{Resource, SvcResourceList, SvcTempEntity};
use dem::{nbit_num, nbit_str};

const DOOR: u16 = 40;
const SHUTTER: u16 = 41;
const CRATE: u16 = 42;
const LATE: u16 = 43;

/// The demo's own list: models 10 to 13 are `*1` to `*4`, and 9 is no brush.
fn resources() -> EngineMessage {
    let model = |index: usize, name: &str| Resource {
        type_: nbit_num!(MODEL, 4),
        name: nbit_str!(name),
        index: nbit_num!(index, 12),
        size: nbit_num!(0, 24),
        flags: nbit_num!(0, 3),
        md5_hash: None,
        has_extra_info: false,
        extra_info: None,
    };
    let names = [
        (9, "models/x.mdl\0"),
        (10, "*1\0"),
        (11, "*2\0"),
        (12, "*3\0"),
        (13, "*4\0"),
    ];
    EngineMessage::SvcResourceList(SvcResourceList {
        resource_count: nbit_num!(names.len(), 12),
        resources: names.map(|(index, name)| model(index, name)).to_vec(),
        consistencies: Vec::new(),
    })
}

fn thing(model_index: i32, origin: [f32; 3], yaw: f32) -> Delta {
    let mut fields = delta(&[
        ("origin[0]", origin[0]),
        ("origin[1]", origin[1]),
        ("origin[2]", origin[2]),
        ("angles[1]", yaw),
    ]);
    let model = (
        "modelindex\0".to_string(),
        model_index.to_le_bytes().to_vec(),
    );
    fields.extend([model]);
    fields
}

/// A tracker with a door, a shutter and a crate sent at 10 s, in packet 1.
fn started(is_hltv: bool) -> BrushTracker {
    let mut tracker = BrushTracker::new(is_hltv);
    tracker.apply(&server_info(12));
    tracker.apply(&resources());
    let still = |model: i32| thing(model, [0.0; 3], 0.0);
    let all = [(DOOR, still(10)), (SHUTTER, still(11)), (CRATE, still(12))];
    tracker.begin_frame(1, 10.0, 1);
    tracker.apply(&full(&all));
    tracker
}

/// Packet `sequence` at `now`, with what changed since the one before.
fn packet(tracker: &mut BrushTracker, sequence: i32, now: f32, change: &[(u16, Option<Delta>)]) {
    tracker.begin_frame(sequence, now, sequence as usize);
    tracker.apply(&changes(sequence - 1, change));
}

/// `TE_BREAKMODEL` with this middle and size.
fn break_message(middle: [f32; 3], size: [f32; 3]) -> EngineMessage {
    let coords = middle.into_iter().chain(size);
    let mut payload: Vec<u8> = coords
        .flat_map(|c| ((c * 8.0) as i16).to_le_bytes())
        .collect();
    payload.extend([0; 12]);
    EngineMessage::SvcTempEntity(SvcTempEntity {
        entity_type: 108,
        entity: TempEntity::TeBreakModel(payload),
    })
}

fn gone_models(tracker: &BrushTracker) -> Vec<u32> {
    tracker.gone().iter().map(|g| g.model).collect()
}

#[test]
fn eyes_follow_the_stance_and_the_recorders_own_height() {
    let mut stance = Stance::default();
    assert_eq!(stance.eyes(), 22.0);
    stance.apply(b"usehull\0", &1i32.to_le_bytes());
    assert_eq!(stance.eyes(), 18.0);
    stance.apply(b"gaitsequence\0", &15i32.to_le_bytes());
    assert_eq!(stance.eyes(), -6.0);
    stance.apply(b"gaitsequence\0", &4i32.to_le_bytes());
    assert_eq!(stance.eyes(), 18.0);
    stance.apply(b"view_ofs[2]\0", &12.5f32.to_le_bytes());
    assert_eq!(stance.eyes(), 12.5);
}

#[test]
fn a_door_is_kept_only_while_it_is_away_from_the_maps_zero() {
    let mut tracker = started(false);
    assert_eq!(tracker.moved(), []);
    let turned = thing(10, [100.0, 0.0, 0.0], 90.0);
    packet(&mut tracker, 2, 10.1, &[(DOOR, Some(turned))]);
    let open = MovedBrush {
        model: 1,
        origin: [100.0, 0.0, 0.0],
        yaw: 90.0,
    };
    assert_eq!(tracker.moved(), [open]);
    let closed = thing(10, [0.0; 3], 0.0);
    packet(&mut tracker, 3, 10.2, &[(DOOR, Some(closed))]);
    assert_eq!(tracker.moved(), []);
    // A model that is no brush of the map says nothing about it.
    let other = thing(9, [5.0; 3], 0.0);
    packet(&mut tracker, 4, 10.3, &[(CRATE, Some(other))]);
    assert_eq!(tracker.moved(), []);
}

#[test]
fn an_hltv_demo_loses_only_what_is_gone_for_a_while() {
    let mut tracker = started(true);
    packet(&mut tracker, 2, 20.0, &[(SHUTTER, None)]);
    assert!(gone_models(&tracker).is_empty());
    packet(&mut tracker, 3, 20.2, &[]);
    assert!(gone_models(&tracker).is_empty());
    packet(&mut tracker, 4, 20.3, &[]);
    let shutter = GoneBrush {
        model: 2,
        broke: None,
    };
    assert_eq!(tracker.gone(), [shutter]);
    // Sent again, it is whole.
    let back = thing(11, [0.0; 3], 0.0);
    packet(&mut tracker, 5, 30.0, &[(SHUTTER, Some(back))]);
    assert!(gone_models(&tracker).is_empty());
}

#[test]
fn a_players_demo_loses_only_what_the_server_says_broke() {
    let (middle, size) = ([1.5, -2.0, 30.0], [6.0, 80.0, 90.0]);
    let mut tracker = started(false);
    // Out of view, and nothing broke.
    packet(&mut tracker, 2, 20.0, &[(CRATE, None)]);
    packet(&mut tracker, 3, 25.0, &[]);
    assert!(gone_models(&tracker).is_empty());
    // The message comes before the snapshot that lacks it.
    tracker.begin_frame(4, 30.0, 4);
    tracker.apply(&break_message(middle, size));
    tracker.apply(&changes(3, &[(SHUTTER, None)]));
    assert!(gone_models(&tracker).is_empty());
    packet(&mut tracker, 5, 30.3, &[]);
    let shutter = GoneBrush {
        model: 2,
        broke: Some((middle, size)),
    };
    assert_eq!(tracker.gone(), [shutter]);
    // Seen again, it never broke or is whole again.
    let back = thing(11, [0.0; 3], 0.0);
    packet(&mut tracker, 6, 40.0, &[(SHUTTER, Some(back))]);
    assert!(gone_models(&tracker).is_empty());
}

#[test]
fn a_break_message_after_the_snapshot_counts_too() {
    let mut tracker = started(false);
    packet(&mut tracker, 2, 20.0, &[(DOOR, None), (SHUTTER, None)]);
    tracker.begin_frame(3, 20.1, 3);
    tracker.apply(&break_message([0.0; 3], [1.0; 3]));
    packet(&mut tracker, 4, 21.0, &[]);
    // Either could be it: the map tells by the size.
    let mut models = gone_models(&tracker);
    models.sort_unstable();
    assert_eq!(models, [1, 2]);
    // What leaves long after a break has nothing to do with it.
    packet(&mut tracker, 5, 25.0, &[(CRATE, None)]);
    packet(&mut tracker, 6, 26.0, &[]);
    assert_eq!(gone_models(&tracker).len(), 2);
}

#[test]
fn what_broke_before_the_clock_restarts_stays_broken() {
    let mut tracker = started(true);
    packet(&mut tracker, 2, 20.0, &[(SHUTTER, None)]);
    packet(&mut tracker, 3, 0.5, &[]);
    assert_eq!(gone_models(&tracker), [2]);
}

#[test]
fn an_hltv_demo_keeps_when_each_brush_was_first_sent() {
    for is_hltv in [true, false] {
        let mut tracker = started(is_hltv);
        // The crate leaves and comes back: the first time counts.
        packet(&mut tracker, 2, 20.0, &[(CRATE, None)]);
        let back = thing(12, [0.0; 3], 0.0);
        let late = thing(13, [0.0; 3], 0.0);
        let change = [(CRATE, Some(back)), (LATE, Some(late))];
        packet(&mut tracker, 3, 30.0, &change);
        let mut state = AnalyzerState {
            brushes: tracker,
            ..AnalyzerState::default()
        };
        use_brush_updates(&mut state, &AnalyzerEvent::Finalization);
        let sent = is_hltv.then(|| vec![(1, 1), (2, 1), (3, 1), (4, 3)]);
        assert_eq!(state.sent_brushes, sent);
    }
}

#[test]
fn a_brushs_first_frame_is_the_demos_own_frame_count() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/dodstudio_benchmark_anzio.dem"
    ))
    .expect("the benchmark demo");
    let demo = dem::open_demo_from_bytes(&bytes).expect("the parsed demo");
    let mut frames = demo.directory.entries.iter().flat_map(|e| &e.frames);
    let packet = frames
        .find(|f| matches!(f.frame_data, FrameData::NetworkMessage(_)))
        .expect("a packet");
    let mut tracker = BrushTracker::new(true);
    tracker.apply(&server_info(12));
    tracker.apply(&resources());
    let mut state = AnalyzerState {
        brushes: tracker,
        frame_index: 77,
        ..AnalyzerState::default()
    };
    let door = full(&[(DOOR, thing(10, [0.0; 3], 0.0))]);
    use_brush_updates(&mut state, &AnalyzerEvent::Frame(packet));
    use_brush_updates(&mut state, &AnalyzerEvent::EngineMessage(&door));
    use_brush_updates(&mut state, &AnalyzerEvent::Finalization);
    assert_eq!(state.sent_brushes, Some(vec![(1, 77)]));
}

#[test]
fn a_new_map_forgets_the_old_ones_brushes() {
    let mut tracker = started(true);
    packet(&mut tracker, 2, 20.0, &[(SHUTTER, None)]);
    tracker.apply(&server_info(12));
    tracker.begin_frame(1, 30.0, 1);
    assert!(tracker.gone().is_empty() && tracker.sent.is_empty() && tracker.is_hltv);
}
