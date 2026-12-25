//! Which packet a server really built an entity update on, when the packet
//! the update names is one the server no longer had (part of #2297).
//!
//! ## The fault
//!
//! `svc_deltapacketentities` and `svc_clientdata` name the packet they build
//! on by the low byte of its sequence number. The server takes that packet
//! from a ring of 64 (`client->frames[delta_sequence & 63]`,
//! `SV_CreatePacketEntities` and `SV_WriteClientdataToMessage` in ReHLDS's
//! reconstruction) and never checks its age. Normally the named packet is a
//! few back. When the recorder's acknowledgements stall for 64 packets or
//! more, the slot has been written again, so the update is built on the
//! *newer* packet in that slot and still names the old one.
//!
//! - **`playdemo` and the live game** throw away an update that names a packet
//!   63 or more back (`CL_FlushEntityPacket`, `entity_replay`).
//! - **`viewdemo`** doesn't. `Core.dll`'s `Server` keeps 256 packets by low
//!   byte, finds the old one and builds on it. The result can hold fewer
//!   entities than the update declares, and the demo player then sends the
//!   game that many blank ones: "Server disconnected", or
//!   "svc_bad" under `dem_forcehltv 1`.
//!
//! `solifotw-greetz1` stops at 5:35:53 this way: eight updates (88001 to
//! 88019) name packet 87935, whose slot had held 87999 since. They declare 54
//! entities; built on 87935 they hold 47, and on 87998 (87999 was lost) 54.
//! Of 438 POV files from 35 recorders, 8 hold such updates and only this one
//! comes up short (`docs/goldsrc_viewdemo.md` §2).
//!
//! ## The way back
//!
//! The slot says which packet it was: the newest one before the update with
//! the same low six bits. [`PacketHistory::repoint`] makes every old name in
//! `Core.dll`'s table lead there. When that packet never reached the
//! recorder, the newest recorded one before it stands in. The update lists
//! what changed after the lost packet, not what changed in it: a player can
//! be off by that packet's movement, and an entity that entered in it and
//! hasn't changed since is still missing, which `goldsrc-hooks`'
//! `demo_old_updates` then keeps from stopping the demo.
//!
//! A name 1 to 63 back always leads where `Core.dll` itself has it, so a
//! demo with no older name builds exactly as before. In a stall of 256 packets
//! one names itself, and gets the packet before it. An HLTV demo's names are
//! left alone: the proxy that wrote it finds the packet it builds on by
//! its whole number, and sends a full update when it no longer has it
//! (`World::WriteFrame`), so a name there is always right.

use std::collections::VecDeque;

use dem::bit::BitSliceCast;
use dem::types::{Demo, EngineMessage, FrameData, MessageData, NetMessage};

/// How many packets the server keeps for a client (`SV_UPDATE_BACKUP`). A
/// server for one player keeps 8; a stall there is left as it is.
pub const SERVER_FRAMES: u32 = 64;

/// `Core.dll`'s `Server::m_SeqNrMap`: for each low byte of a packet's
/// sequence number, the demo player's own number for the last such packet. The
/// demo player numbers packets from 1 in the order it reads them; 0 is none.
pub type FrameTable = [u32; 256];

/// The packets the demo player has read, newest last, so an old name can be
/// led to the one the server used.
#[derive(Clone, Debug)]
pub struct PacketHistory {
    /// Each packet's sequence number and the demo player's own number for it.
    read: VecDeque<(u32, u32)>,
    /// The table as the demo player alone would have it: what every name 1
    /// to 63 back keeps.
    own: FrameTable,
    /// The packet handed over last, and where its own name led: `None` before
    /// the first.
    handed_over: Option<(u32, u32)>,
}

impl Default for PacketHistory {
    fn default() -> Self {
        Self {
            read: VecDeque::new(),
            own: [0; 256],
            handed_over: None,
        }
    }
}

impl PacketHistory {
    /// Makes every name 64 or more packets behind `sequence` in `table`, and
    /// its own (256 behind), lead to the packet the server really had in that slot when it built
    /// `sequence`, or the newest one recorded before that. Call it for every
    /// packet, in order, before its messages are read.
    pub fn repoint(&mut self, table: &mut FrameTable, sequence: u32) {
        self.note_stored(table);
        *table = self.own;
        let mut candidates = self.read.iter().rev().peekable();
        for in_slot in 0..SERVER_FRAMES {
            let least_back = slot_packets_back(SERVER_FRAMES + in_slot);
            while candidates
                .next_if(|(read, _)| sequence.wrapping_sub(*read) < least_back)
                .is_some()
            {}
            let Some(&&(_, number)) = candidates.peek() else {
                break;
            };
            for back in (SERVER_FRAMES + in_slot..=0xff).step_by(SERVER_FRAMES as usize) {
                table[low_byte(sequence.wrapping_sub(back))] = number;
            }
        }
        // In a stall of 256 packets a packet names itself: 256 back, the same
        // slot as 64.
        if let Some(&(_, newest)) = self.read.back() {
            table[low_byte(sequence)] = newest;
        }
        self.handed_over = Some((sequence, table[low_byte(sequence)]));
    }

    /// Notes the packet handed over last, now that the demo player has stored
    /// it (one without entities it never stores). The packets read before are
    /// forgotten once the demo player has cleared its table (the next demo) or
    /// started its numbers over without clearing it (a new map after an
    /// intermission).
    fn note_stored(&mut self, table: &FrameTable) {
        let Some((sequence, led_to)) = self.handed_over else {
            self.own = *table;
            return;
        };
        let number = table[low_byte(sequence)];
        let is_stored = number != led_to && number != 0;
        if let Some(&(last_sequence, last)) = self.read.back() {
            let is_cleared = table[low_byte(last_sequence)] < last;
            if is_cleared {
                self.own = *table;
            }
            if is_cleared || (is_stored && number <= last) {
                self.read.clear();
            }
        }
        if number != led_to {
            self.own[low_byte(sequence)] = number;
        }
        if !is_stored {
            return;
        }
        // One more than fits under 64 back, for a loss longer than that.
        if self.read.len() > SERVER_FRAMES as usize {
            self.read.pop_front();
        }
        self.read.push_back((sequence, number));
    }
}

/// A sequence number's place in a [`FrameTable`].
fn low_byte(sequence: u32) -> usize {
    (sequence & 0xff) as usize
}

/// How many packets back the packet a name `back` packets behind leads to was
/// sent, at the latest: the newest one in the same slot of the server's ring.
/// 64 back is the slot the naming packet itself went into: the server compared
/// it with itself and listed nothing, so the packet before it is nearest.
pub(crate) fn slot_packets_back(back: u32) -> u32 {
    if back < SERVER_FRAMES {
        back
    } else {
        (back % SERVER_FRAMES).max(1)
    }
}

/// How many packets back from `sequence` an update's name is (0 to 255).
pub fn packets_back(sequence: u32, name: u8) -> u32 {
    sequence.wrapping_sub(u32::from(name)) & 0xff
}

/// What an update declares, and what building it gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Built {
    /// The entity count the update declares.
    pub declared: usize,
    /// The entities it holds once built. `viewdemo` stops where this is lower.
    pub held: usize,
}

/// The entity sets `viewdemo` builds from a demo's updates, the way
/// `Core.dll` does: by the low byte of the name, whatever its age.
#[derive(Clone, Debug)]
pub struct ViewdemoWorld {
    table: FrameTable,
    /// Each packet's entity numbers, sorted, by the demo player's own number.
    packets: Vec<Vec<u16>>,
    /// `None` as `Core.dll` ships.
    history: Option<PacketHistory>,
}

impl ViewdemoWorld {
    /// `Core.dll` as it ships.
    pub fn stock() -> Self {
        Self {
            table: [0; 256],
            packets: vec![Vec::new()],
            history: None,
        }
    }

    /// `Core.dll` with [`PacketHistory::repoint`] run before each packet.
    pub fn repointed() -> Self {
        Self {
            history: Some(PacketHistory::default()),
            ..Self::stock()
        }
    }

    /// Call once per network frame, before its messages.
    pub fn begin_packet(&mut self, sequence: u32) {
        if let Some(history) = &mut self.history {
            history.repoint(&mut self.table, sequence);
        }
    }

    /// Builds the packet `sequence` from its entity update; `None` for any
    /// other message, and for an update on a packet never seen.
    pub fn build(&mut self, sequence: u32, message: &EngineMessage) -> Option<Built> {
        let (declared, entities) = match message {
            EngineMessage::SvcPacketEntities(full) => {
                let mut listed: Vec<u16> =
                    full.entity_states.iter().map(|e| e.entity_index).collect();
                listed.sort_unstable();
                listed.dedup();
                (full.entity_count.to_u32(), listed)
            }
            EngineMessage::SvcDeltaPacketEntities(update) => {
                let base = self.table[usize::from(update.delta_sequence.to_u8())];
                if base == 0 {
                    return None;
                }
                let mut entities = self.packets[base as usize].clone();
                for listed in &update.entity_states {
                    match (
                        entities.binary_search(&listed.entity_index),
                        listed.remove_entity,
                    ) {
                        (Ok(at), true) => {
                            entities.remove(at);
                        }
                        (Err(at), false) => entities.insert(at, listed.entity_index),
                        _ => {}
                    }
                }
                (update.entity_count.to_u32(), entities)
            }
            _ => return None,
        };
        let held = entities.len();
        let number = self.packets.len() as u32;
        let replaced = std::mem::replace(&mut self.table[low_byte(sequence)], number);
        let replaced = match &self.history {
            Some(history) => history.own[low_byte(sequence)],
            None => replaced,
        };
        // No name leads to it any more: a long demo's packets don't pile up.
        if !self.table.contains(&replaced) {
            self.packets[replaced as usize] = Vec::new();
        }
        self.packets.push(entities);
        Some(Built {
            declared: declared as usize,
            held,
        })
    }
}

/// Every network packet of `demo` with its sequence number and messages.
pub(crate) fn packets(demo: &Demo) -> impl Iterator<Item = (u32, &[NetMessage])> {
    let frames = demo.directory.entries.iter().flat_map(|e| &e.frames);
    frames.filter_map(|frame| match &frame.frame_data {
        FrameData::NetworkMessage(packet) => match &packet.1.messages {
            MessageData::Parsed(messages) => Some((
                packet.1.sequence_info.incoming_sequence as u32,
                messages.as_slice(),
            )),
            _ => None,
        },
        _ => None,
    })
}

/// Where `viewdemo` stops in a POV demo without `goldsrc-hooks`' fix, on its
/// clock (the last `SvcTime`, seconds): the first update that comes up short of
/// the entities it declares, once one has named a packet the server no longer
/// had, or no packet with entities came for as long as that and it names one
/// from before. The one that names
/// it needn't be the short one: a stall of 256 packets or more wraps the
/// one-byte names, and an update in it can look recent.
/// `None` when none does, which is nearly every demo, and for an HLTV demo,
/// whose names are always right.
pub fn stall_stop_secs(demo: &Demo) -> Option<f32> {
    if crate::demo_info::is_hltv_demo(demo) {
        return None;
    }
    let mut world = ViewdemoWorld::stock();
    let mut clock = 0.0;
    let mut has_stalled = false;
    let mut last_stored = None;
    for (sequence, messages) in packets(demo) {
        for message in messages {
            let NetMessage::EngineMessage(message) = message else {
                continue;
            };
            match &**message {
                EngineMessage::SvcTime(time) => clock = time.time,
                EngineMessage::SvcDeltaPacketEntities(update) => {
                    let name = update.delta_sequence.to_u8();
                    // After a hole the name is of a packet in the hole: that is
                    // damage, not a stall.
                    let is_after_a_drop = last_stored.is_some_and(|last| {
                        sequence > last
                            && sequence - last >= SERVER_FRAMES
                            && packets_back(last, name) < SERVER_FRAMES
                    });
                    has_stalled |= packets_back(sequence, name) >= SERVER_FRAMES || is_after_a_drop;
                }
                _ => {}
            }
            let Some(built) = world.build(sequence, message) else {
                continue;
            };
            last_stored = Some(sequence);
            if has_stalled && built.held < built.declared {
                return Some(clock);
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "server_frames_tests.rs"]
mod tests;
