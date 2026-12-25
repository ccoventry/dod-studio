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
//! the same low six bits. [`repoint_old_names`] makes every old name in
//! `Core.dll`'s table lead there. When that packet never reached the recorder,
//! the newest recorded one before it stands in: it was sent a moment earlier,
//! and the update still lists everything that changed after the lost packet.
//!
//! Names less than 64 back are the server's own and are never touched. Nor is
//! an HLTV demo's: the HLTV proxy that wrote it keeps every packet
//! (`World::GetFrameBySeqNr`), so an old name there is the one it built on.

use dem::bit::BitSliceCast;
use dem::types::EngineMessage;

/// How many packets the server keeps for a client (`SV_UPDATE_BACKUP`).
pub const SERVER_FRAMES: u32 = 64;

/// `Core.dll`'s `Server::m_SeqNrMap`: for each low byte of a packet's
/// sequence number, the demo player's own number for the last such packet. The
/// demo player numbers packets from 1 in the order it reads them; 0 is none.
pub type FrameTable = [u32; 256];

/// Makes every name 64 or more packets behind `sequence` in `table` lead to
/// the packet the server really had in that slot when it built `sequence`, or
/// the newest one recorded before that. Call it before the packet's messages
/// are read. A name whose slot saw no newer packet keeps what it has.
pub fn repoint_old_names(table: &mut FrameTable, sequence: u32) {
    let slot = |back: u32| (sequence.wrapping_sub(back) & 0xff) as usize;
    // For each distance under 64, the newest packet at least that far back. The
    // demo player's numbers only grow, so the newest is the largest, and an
    // entry left from a lost packet (256 or more back) loses to any since.
    let mut newest = [0u32; SERVER_FRAMES as usize];
    let mut so_far = 0;
    for back in (1..SERVER_FRAMES).rev() {
        so_far = so_far.max(table[slot(back)]);
        newest[back as usize] = so_far;
    }
    // 64 back is the slot `sequence` itself went into: the server compared the
    // packet with itself and listed nothing, so the one before it is nearest.
    newest[0] = so_far;
    for back in SERVER_FRAMES..=0xff {
        let entry = &mut table[slot(back)];
        *entry = (*entry).max(newest[(back % SERVER_FRAMES) as usize]);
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
    repoints: bool,
}

impl ViewdemoWorld {
    /// `Core.dll` as it ships.
    pub fn stock() -> Self {
        Self {
            table: [0; 256],
            packets: vec![Vec::new()],
            repoints: false,
        }
    }

    /// `Core.dll` with [`repoint_old_names`] run before each packet.
    pub fn repointed() -> Self {
        Self {
            repoints: true,
            ..Self::stock()
        }
    }

    /// Call once per network frame, before its messages.
    pub fn begin_packet(&mut self, sequence: u32) {
        if self.repoints {
            repoint_old_names(&mut self.table, sequence);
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
        self.table[(sequence & 0xff) as usize] = self.packets.len() as u32;
        self.packets.push(entities);
        Some(Built {
            declared: declared as usize,
            held,
        })
    }

    /// The entity numbers of the packet a name leads to now.
    pub fn named(&self, name: u8) -> &[u16] {
        &self.packets[self.table[usize::from(name)] as usize]
    }
}

#[cfg(test)]
#[path = "server_frames_tests.rs"]
mod tests;
