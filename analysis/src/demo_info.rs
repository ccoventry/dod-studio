//! What a demo's header and frames say about the recording itself, as opposed
//! to the match inside it.

use crate::{camera_data, integrity};
use dem::{
    bit::BitSliceCast,
    types::{Demo, EngineMessage, FrameData, MessageData, NetMessage},
};

/// What a demo's header, directory and server info say about it.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct DemoInfo {
    /// Version of the demo protocol used to encode the demo.
    pub demo_protocol: i32,

    /// Name of the map the demo was recorded on.
    pub map_name: String,

    /// Version of the network protocol used during the game.
    pub network_protocol: i32,

    /// Playback time of the demo in seconds.
    pub playback_time: f32,

    /// Total frames in the demo playback.
    pub playback_frames: i32,

    /// Game directory / mod name.
    pub game_directory: String,

    /// Type of demo: "HLTV" or "POV"
    pub demo_type: String,

    /// Map checksum / CRC.
    pub map_checksum: u32,

    /// The map's checksum as the first `svc_serverinfo` carries it, unscrambled
    /// (`dod::server_info`), read only when the header's is 0: an HLTV demo
    /// zeroes the header's, and this is the build it was recorded on (#1539).
    /// `None` for a demo whose header has one, one with no readable server
    /// info, and an analysis cached before it was read.
    #[serde(default)]
    pub server_info_map_checksum: Option<u32>,

    /// The most entities any one snapshot carries (`svc_packetentities` or
    /// `svc_deltapacketentities`). The pre-Anniversary engine closes to the
    /// desktop at the first snapshot over 256 (#207), so this says before a
    /// capture whether a demo can play there. `None` in an analysis cached
    /// before it was counted.
    #[serde(default)]
    pub peak_packet_entities: Option<u32>,

    /// Where the demo stopped being read, when a frame partway through does
    /// not parse (#811), or at the end of the frames of a file cut off right
    /// after a whole frame, whose directory is lost (#1983): the analysis
    /// covers everything before it. `None` for a demo that reads to the end,
    /// and in an analysis cached before this was noted (a damaged demo had no
    /// analysis then). A file cut on a frame edge and cached before #1983 has
    /// `None` too; native's analyzer cache takes such an entry for a miss.
    #[serde(default)]
    pub damage: Option<DemoDamage>,

    /// Where a recorder's connection stall stops `viewdemo` outside DoD Studio,
    /// on its clock, in seconds (#2297): see
    /// [`server_frames`](crate::server_frames), which `goldsrc-hooks` puts
    /// right while the demo plays. `None` for a demo with no such place, an
    /// HLTV demo, and an analysis cached before it was looked for.
    #[serde(default)]
    pub stall_stop_secs: Option<f32>,

    /// No playback frame carries a view (#920): a file rebuilt from server
    /// traffic, whose kill feed and scoreboard play while the camera stays
    /// frozen at the map origin. See [`camera_data`].
    #[serde(default)]
    pub no_camera_data: bool,
}

/// [`DemoDamage::cut_off`]'s reason. It is saved in the analysis cache and
/// told apart by these words, which earlier builds wrote with more after
/// them, so [`DemoDamage::is_cut_off`] reads only the start.
const CUT_OFF_REASON: &str = "the file was cut off before its end";

/// Whether the tolerant parse's `reason` for stopping is the file's end
/// coming partway through a frame (`dem-patch`'s words), not a gap before it.
pub(crate) fn ends_at_the_file_end(reason: &str) -> bool {
    reason == "the file ends partway through a frame"
        || reason.contains("runs past the end of the file")
}

/// Where a damaged demo stopped being read, and why (#811).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DemoDamage {
    /// The `viewdemo` clock (the last `SvcTime`) at the last frame read, in
    /// seconds: the analysis covers the demo up to here.
    pub read_up_to_secs: f32,
    /// Index of the first frame that does not parse, counting every frame of
    /// every directory entry from 0.
    pub frame_index: usize,
    /// Where that frame starts in the file.
    pub byte_offset: u64,
    /// What was not read, from there to the end of the frames.
    pub bytes_unread: u64,
    /// Why the frame does not parse, in words.
    pub reason: String,
}

impl DemoDamage {
    pub(crate) fn new(demo: &Demo, damage: dem::demo_parser::ParseDamage) -> Self {
        Self {
            read_up_to_secs: last_svc_time(demo)
                .or(damage.last_frame_time)
                .filter(|t| t.is_finite() && *t >= 0.0)
                .unwrap_or(0.0),
            frame_index: damage.frame_index,
            byte_offset: damage.byte_offset as u64,
            bytes_unread: damage.bytes_unread as u64,
            reason: damage.reason,
        }
    }

    /// A demo whose every frame reads but whose directory is lost (#1983): cut
    /// off right after a whole frame: viewdemo plays it up to the cut, the
    /// console's playdemo refuses it. The
    /// damage is where its frames end, `frames_end` bytes into the file (the
    /// file's end, or the directory's offset when the cut went through the
    /// directory), with nothing unread.
    pub(crate) fn cut_off(demo: &Demo, frames_end: usize) -> Self {
        Self {
            read_up_to_secs: last_svc_time(demo)
                .filter(|t| t.is_finite() && *t >= 0.0)
                .unwrap_or(0.0),
            frame_index: demo.directory.entries.iter().map(|e| e.frames.len()).sum(),
            byte_offset: frames_end as u64,
            bytes_unread: 0,
            reason: CUT_OFF_REASON.to_string(),
        }
    }

    /// This damage, for a file that has also lost its directory (#1983): a
    /// file cut off partway through a frame. Its reason says it was cut off,
    /// not only where the frames stop reading.
    pub(crate) fn of_a_cut_off_file(self) -> Self {
        Self {
            reason: CUT_OFF_REASON.to_string(),
            ..self
        }
    }

    /// Whether the file was cut off before its end and lost its directory
    /// (#1983): `viewdemo` plays it up to the cut, `playdemo` refuses it.
    pub fn is_cut_off(&self) -> bool {
        self.reason.starts_with(CUT_OFF_REASON)
    }

    /// "read up to 2:05", on the `viewdemo` clock.
    pub fn read_up_to_text(&self) -> String {
        format!("read up to {}", self.read_up_to_clock())
    }

    /// Where reading stopped as "2:05", on the `viewdemo` clock.
    pub fn read_up_to_clock(&self) -> String {
        integrity::clock(self.read_up_to_secs)
    }

    /// One line for a person: "Damaged demo: read up to 2:05, the rest
    /// (14.2 MB) does not parse.", or for a file cut off before its end
    /// "Damaged demo: cut off at 2:05. It plays up to there. Repair it if it
    /// won't open from the game's console."
    pub fn summary(&self) -> String {
        if self.is_cut_off() {
            return format!(
                "Damaged demo: cut off at {}. It plays up to there. Repair it if it won't open from the game's console.",
                self.read_up_to_clock()
            );
        }
        format!(
            "Damaged demo: {}, the rest ({}) does not parse.",
            self.read_up_to_text(),
            size_text(self.bytes_unread)
        )
    }
}

/// A byte count as "14.2 MB" or "312 KB".
fn size_text(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", bytes.div_ceil(1 << 10))
    }
}

/// The last `SvcTime` in the demo: the `viewdemo` clock where it ends.
fn last_svc_time(demo: &Demo) -> Option<f32> {
    let frames = demo
        .directory
        .entries
        .iter()
        .rev()
        .flat_map(|e| e.frames.iter().rev());
    for frame in frames {
        let FrameData::NetworkMessage(box_type) = &frame.frame_data else {
            continue;
        };
        let MessageData::Parsed(msgs) = &box_type.1.messages else {
            continue;
        };
        let time = msgs.iter().rev().find_map(|m| match m {
            NetMessage::EngineMessage(e) => match &**e {
                EngineMessage::SvcTime(t) => Some(t.time),
                _ => None,
            },
            _ => None,
        });
        if time.is_some() {
            return time;
        }
    }
    None
}

/// The first `svc_serverinfo` in `demo`'s frames, which every demo opens with.
fn first_server_info(demo: &Demo) -> Option<&dem::types::SvcServerInfo> {
    demo.directory
        .entries
        .iter()
        .flat_map(|entry| entry.frames.iter())
        .filter_map(|frame| match &frame.frame_data {
            FrameData::NetworkMessage(box_type) => match &box_type.1.messages {
                MessageData::Parsed(msgs) => Some(msgs),
                _ => None,
            },
            _ => None,
        })
        .flatten()
        .find_map(|msg| match msg {
            NetMessage::EngineMessage(eng_msg) => match &**eng_msg {
                EngineMessage::SvcServerInfo(info) => Some(info),
                _ => None,
            },
            _ => None,
        })
}

/// The build `demo`'s map was recorded on, from its server info, when the
/// header does not say (`DemoInfo::server_info_map_checksum`).
fn server_info_map_checksum(demo: &Demo) -> Option<u32> {
    if demo.header.map_checksum != 0 {
        return None;
    }
    let info = first_server_info(demo)?;
    let checksum =
        dod::server_info::unscramble_map_checksum(info.map_checksum as u32, info.player_index);
    (checksum != 0).then_some(checksum)
}

/// The most entities in any one snapshot of `demo` (#207).
fn peak_packet_entities(demo: &Demo) -> u32 {
    let mut peak = 0;
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(box_type) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &box_type.1.messages else {
                continue;
            };
            for msg in msgs {
                let NetMessage::EngineMessage(eng_msg) = msg else {
                    continue;
                };
                let count = match &**eng_msg {
                    EngineMessage::SvcPacketEntities(pe) => pe.entity_count.to_u32(),
                    EngineMessage::SvcDeltaPacketEntities(pe) => pe.entity_count.to_u32(),
                    _ => continue,
                };
                peak = peak.max(count);
            }
        }
    }
    peak
}

impl From<&Demo> for DemoInfo {
    fn from(value: &Demo) -> Self {
        let map_name = value
            .header
            .map_name
            .to_str()
            .map(|s| s.trim_end_matches('\x00'))
            .unwrap_or("unknown")
            .to_string();

        let game_directory = value
            .header
            .game_directory
            .to_str()
            .map(|s| s.trim_end_matches('\x00'))
            .unwrap_or("unknown")
            .to_string();

        let playback_time = playback_time(value);

        let playback_frames = value
            .directory
            .entries
            .iter()
            .map(|e| e.frames.len() as i32)
            .sum::<i32>();

        let demo_type = if is_hltv_demo(value) {
            "HLTV".to_string()
        } else {
            "POV".to_string()
        };

        Self {
            demo_protocol: value.header.demo_protocol,
            map_name,
            network_protocol: value.header.network_protocol,
            playback_time,
            playback_frames,
            game_directory,
            demo_type,
            map_checksum: value.header.map_checksum,
            server_info_map_checksum: server_info_map_checksum(value),
            peak_packet_entities: Some(peak_packet_entities(value)),
            damage: None,
            stall_stop_secs: crate::server_frames::stall_stop_secs(value),
            no_camera_data: camera_data::camera_frames(value).is_missing(),
        }
    }
}

/// The demo's playback length in seconds: its playback entries' track times,
/// summed. The LOADING entry's is left out: it is the server's clock, 0 in
/// every game-written demo, but a recovered one can carry the loading time
/// (1335 s ahead of a 1345 s playback in two salvage outputs, #1555).
/// A directory that gives none takes the length from the frames instead:
/// each playback entry's last frame time, which is what the engine writes as
/// that entry's track time (1887.04 s both ways on a 2004 HLTV demo,
/// 2205.08 s and 1503.61 s on two 2026 ones).
/// HLAE's demo tools write every track time as 0 (#1541), which left such a
/// demo with no length and the capture scanner with a guessed tick rate.
fn playback_time(demo: &Demo) -> f32 {
    let entries = &demo.directory.entries;
    let directory: f32 = entries
        .iter()
        .filter(|e| e.type_ == PLAYBACK_ENTRY)
        .map(|e| e.track_time)
        .sum();
    if directory.is_finite() && directory > 0.0 {
        return directory;
    }
    entries
        .iter()
        .filter(|e| e.type_ == PLAYBACK_ENTRY)
        .filter_map(|e| e.frames.last().map(|f| f.time))
        .filter(|t| t.is_finite() && *t > 0.0)
        .sum()
}

/// A directory entry's type for playback frames (`DEMO_NORMAL`). The LOADING
/// entry (0) sits on the server's clock, and HLAE's demo tools add an entry
/// of type 2 holding garbage (#1541); neither counts.
const PLAYBACK_ENTRY: i32 = 1;

/// Whether `demo` is an HLTV proxy's recording: it carries a message only
/// one has ([`is_hltv_message`]).
pub(crate) fn is_hltv_demo(demo: &Demo) -> bool {
    demo.directory.entries.iter().any(|entry| {
        entry.frames.iter().any(|frame| {
            let FrameData::NetworkMessage(box_type) = &frame.frame_data else {
                return false;
            };
            let MessageData::Parsed(msgs) = &box_type.1.messages else {
                return false;
            };
            msgs.iter().any(
                |msg| matches!(msg, NetMessage::EngineMessage(eng_msg) if is_hltv_message(eng_msg)),
            )
        })
    })
}

/// A message only an HLTV proxy's recording carries: `svc_hltv`, or a
/// director command that drives the auto-director's camera.
///
/// Not *any* `svc_director` (#351): DoD Studio injects its own into a
/// patched copy of a POV demo, and those read as HLTV. Its injections are
/// only DRC_CMD_STUFFTEXT (0x0A) console commands, and DRC_CMD_MESSAGE (0x06)
/// bookmarks in a Launch Preview copy from before #2269; neither moves a
/// camera, so they don't count. The
/// same rule was worked out in `examples/hltv_shot_gap_probe.rs` (3f3663e).
pub(crate) fn is_hltv_message(message: &EngineMessage) -> bool {
    const DRC_CMD_MESSAGE: u8 = 0x06;
    const DRC_CMD_STUFFTEXT: u8 = 0x0A;
    match message {
        EngineMessage::SvcHltv(_) => true,
        EngineMessage::SvcDirector(d) => {
            d.command != DRC_CMD_MESSAGE && d.command != DRC_CMD_STUFFTEXT
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_demo() -> Demo {
        dem::open_demo_from_bytes(&crate::tests_fixture::fixture()).expect("ci_fixture.dem parses")
    }

    #[test]
    fn a_pov_demo_keeps_its_header_checksum_and_reads_no_server_info_one() {
        let info = DemoInfo::from(&fixture_demo());

        assert_eq!(info.map_checksum, 0x801b_771f);
        assert_eq!(info.server_info_map_checksum, None);
    }

    #[test]
    fn an_hltv_header_with_no_checksum_takes_the_builds_from_the_server_info() {
        // The fixture's server info is slot 2, scrambled; its header is the
        // same build. Zeroing the header makes it an HLTV demo's.
        let mut demo = fixture_demo();
        demo.header.map_checksum = 0;

        let info = DemoInfo::from(&demo);

        assert_eq!(info.map_checksum, 0);
        assert_eq!(info.server_info_map_checksum, Some(0x801b_771f));
    }

    #[test]
    fn the_parsed_server_info_and_the_byte_finder_give_the_same_build() {
        // The analyzer reads the first parsed SvcServerInfo; the map check
        // (native) finds it by shape in the file's first bytes. One file, one
        // answer.
        let bytes = crate::tests_fixture::fixture();
        let mut demo = fixture_demo();
        demo.header.map_checksum = 0;

        let parsed = DemoInfo::from(&demo).server_info_map_checksum;
        let found = dod::server_info::find_server_info(&bytes[..8 * 1024])
            .map(|stamp| stamp.map_checksum());

        assert_eq!(parsed, found);
        assert_eq!(parsed, Some(0x801b_771f));
    }

    #[test]
    fn a_demo_with_no_server_info_has_no_server_info_checksum() {
        let mut demo = fixture_demo();
        demo.header.map_checksum = 0;
        demo.directory.entries.clear();

        assert_eq!(DemoInfo::from(&demo).server_info_map_checksum, None);
    }

    #[test]
    fn the_playback_time_is_the_directorys() {
        let demo = fixture_demo();
        let directory: f32 = demo.directory.entries.iter().map(|e| e.track_time).sum();
        assert!(directory > 0.0);
        assert_eq!(playback_time(&demo), directory);
    }

    #[test]
    fn a_loading_entrys_track_time_is_not_playback_time() {
        // As two salvage outputs lay their directory out (#1555): a LOADING
        // entry with a track time of its own ahead of the playback entry.
        let mut demo = fixture_demo();
        let playback = playback_time(&demo);
        let mut loading = demo.directory.entries[0].clone();
        loading.type_ = 0;
        loading.track_time = 1335.19;
        loading.frames.clear();
        demo.directory.entries.insert(0, loading);

        assert_eq!(playback_time(&demo), playback);
        assert_eq!(DemoInfo::from(&demo).playback_time, playback);
    }

    #[test]
    fn the_playback_time_is_not_the_server_clock_the_demo_ends_on() {
        // The Analyzer's "Demo duration" row shows the playback time because
        // the last `svc_time` counts from the map's start: the fixture's
        // recording begins 303 s into the map, so that clock ends at 612 s
        // for 308.70 s of playback.
        let analysis = crate::Analysis::try_from_bytes(&crate::tests_fixture::fixture())
            .expect("ci_fixture.dem analyses");
        let length = analysis.demo_info.playback_time;
        let clock_end = analysis.state.current_time.viewdemo_offset.as_secs_f32();

        assert!((length - 308.70).abs() < 0.01, "playback {length}");
        assert!(clock_end - length > 300.0, "clock ends at {clock_end}");
    }

    #[test]
    fn a_directory_with_no_track_times_takes_the_playback_time_from_the_frames() {
        // As HLAE's demo tools leave a demo (#1541): every track time 0.
        let mut demo = fixture_demo();
        let directory: f32 = demo.directory.entries.iter().map(|e| e.track_time).sum();
        for entry in &mut demo.directory.entries {
            entry.track_time = 0.0;
        }
        let from_frames = playback_time(&demo);
        assert!(
            (from_frames - directory).abs() < 0.001,
            "{from_frames} against the directory's {directory}"
        );
        assert_eq!(DemoInfo::from(&demo).playback_time, from_frames);
    }
}
