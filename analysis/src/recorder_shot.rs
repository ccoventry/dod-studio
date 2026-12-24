//! The shot behind each kill the recording player made in a POV demo: whether
//! they were looking through a scope, and how long the gun was quiet around
//! it (#621). It is what the noscope and one-bullet tags on a highlight's card
//! are told from (`studio/src/highlight_tags.js`, which holds the cutoffs).
//!
//! Only a POV demo has it, and only for its recorder: an HLTV demo carries
//! nobody's ammo or zoom.
//!
//! - **Which round.** `CurWeapon` comes for each round fired, and the round
//!   that killed comes in the same packet as its `DeathMsg`, or within
//!   [`ROUND_AFTER_KILL`] of it: 0 to 46 ms over the seven gun kills the two
//!   checked-in demos' recorders made. The rest of the clip's history says how
//!   long the gun was quiet before and after, so pairing waits for the demo's
//!   end.
//! - **Which zoom.** `fov` in `svc_clientdata` is the server's own word (the
//!   `Scope` message only says it changed, and drifts once one is missed). It
//!   is read where the fire key went down, not at the kill: by then a bolt
//!   rifle may already have left its scope.

use crate::entity_replay::{ClientDataReplay, EntityFields, field_f32};
use crate::wire_index::wire_slot;
use crate::{AnalyzerEvent, AnalyzerState};
use dem::types::{Delta, EngineMessage, FrameData};
use dod::{UserMessage, Weapon};
use std::collections::VecDeque;

/// `usercmd.buttons`: the fire key.
const IN_ATTACK: u16 = 1 << 0;
/// How long before a kill its fire key press can be, in seconds.
const PRESS_WINDOW: f32 = 0.6;
/// How far before a kill the round that made it can be reported, in seconds.
const ROUND_BEFORE_KILL: f32 = 0.05;
/// How far after it, in seconds: the packet after next, on a slow server.
const ROUND_AFTER_KILL: f32 = 0.1;
/// The longest quiet kept, in seconds: past this, longer says nothing more.
const QUIET_CAP: f32 = 10.0;
/// A `CurWeapon` clip that is no count (a knife's).
const NO_CLIP: u8 = 255;
/// A field of view under this is zoomed: 90 is the game's own.
const ZOOMED_BELOW: f32 = 89.0;

/// What the recorder's own frames say about a kill they made.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RecorderShot {
    /// Looking through a scope when they fired; `None` before the demo has
    /// said what they see.
    pub zoomed: Option<bool>,
    /// Seconds since the round before from the same gun, at most
    /// 10. 0 when the demo reports two rounds at once. `None` when
    /// the round that killed isn't in the demo: a knife, a grenade, a rocket.
    pub quiet_before: Option<f32>,
    /// Seconds until the next round from it, the same way. The demo's end
    /// counts as quiet.
    pub quiet_after: Option<f32>,
}

/// The recorder's field of view, from `svc_clientdata`.
#[derive(Clone, Copy, Debug, Default)]
struct Fov(f32);

impl EntityFields for Fov {
    fn apply(&mut self, delta: &Delta) {
        for (key, value) in delta {
            if key.as_bytes() == b"fov\0"
                && let Some(fov) = field_f32(value)
            {
                self.0 = fov;
            }
        }
    }
}

/// One `CurWeapon` that took rounds off a clip.
#[derive(Clone, Debug)]
struct Round {
    at: f32,
    weapon: Weapon,
    count: u8,
}

/// A recorder's kill waiting for the demo's end.
#[derive(Clone, Debug)]
struct Pending {
    /// Its index in `kill_positions`.
    kill: usize,
    at: f32,
    zoomed: Option<bool>,
}

/// Working state behind `KillPosition::shot`. Never serialized.
#[derive(Debug, Default)]
pub(crate) struct ShotTracker {
    fov: ClientDataReplay<Fov>,
    /// What the recorder saw at each recent frame, oldest first.
    zoom: VecDeque<(f32, Option<bool>)>,
    /// When the fire key last went down, and whether it still is.
    pressed_at: Option<f32>,
    held: bool,
    clip: Option<(Weapon, u8)>,
    rounds: Vec<Round>,
    pending: Vec<Pending>,
}

impl ShotTracker {
    fn frame(&mut self, at: f32, buttons: u16) {
        let zoomed = self
            .fov
            .current()
            .map(|Fov(fov)| *fov > 0.0 && *fov < ZOOMED_BELOW);
        self.zoom.push_back((at, zoomed));
        while self
            .zoom
            .front()
            .is_some_and(|(t, _)| at - t > PRESS_WINDOW)
        {
            self.zoom.pop_front();
        }
        let held = buttons & IN_ATTACK != 0;
        if held && !self.held {
            self.pressed_at = Some(at);
        }
        self.held = held;
    }

    /// The zoom at the press that made a kill at `at`, or at the kill when
    /// there was none in time (a held trigger).
    fn zoom_of_kill(&self, at: f32) -> Option<bool> {
        let fired = self
            .pressed_at
            .filter(|pressed| at - pressed <= PRESS_WINDOW)
            .unwrap_or(at);
        self.zoom
            .iter()
            .rev()
            .find(|(t, _)| *t <= fired)
            .and_then(|(_, zoomed)| *zoomed)
    }

    fn cur_weapon(&mut self, at: f32, weapon: &Weapon, clip: u8) {
        if let Some((held, before)) = &self.clip
            && held == weapon
            && *before != NO_CLIP
            && clip < *before
        {
            self.rounds.push(Round {
                at,
                weapon: weapon.clone(),
                count: before - clip,
            });
        }
        self.clip = Some((weapon.clone(), clip));
    }

    /// How long `weapon` was quiet before and after the round that made a
    /// kill at `at`, or `None` when no round of it was reported then.
    fn quiet_around(&self, at: f32, weapon: &Weapon) -> Option<(f32, f32)> {
        let of_gun: Vec<&Round> = self.rounds.iter().filter(|r| r.weapon == *weapon).collect();
        let (index, round) = of_gun
            .iter()
            .enumerate()
            .filter(|(_, r)| (-ROUND_BEFORE_KILL..=ROUND_AFTER_KILL).contains(&(r.at - at)))
            .min_by(|(_, a), (_, b)| (a.at - at).abs().total_cmp(&(b.at - at).abs()))?;
        if round.count > 1 {
            return Some((0.0, 0.0));
        }
        let gap = |other: Option<&&Round>| {
            other.map_or(QUIET_CAP, |r| (r.at - round.at).abs().min(QUIET_CAP))
        };
        let before = index.checked_sub(1).and_then(|i| of_gun.get(i));
        Some((gap(before), gap(of_gun.get(index + 1))))
    }
}

/// To the millisecond, which is all a frame time holds.
fn to_ms(secs: f32) -> f32 {
    (secs * 1000.0).round() / 1000.0
}

/// Follows the recorder's fire key, zoom and clip, and on `Finalization` sets
/// `shot` on every kill they made. Runs after `use_position_updates`, which
/// pushes the kill.
pub fn use_recorder_shot_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    let now = state.current_time.real_offset.as_secs_f32();
    match event {
        AnalyzerEvent::Frame(frame) => {
            if let FrameData::NetworkMessage(bt) = &frame.frame_data {
                state
                    .shots
                    .fov
                    .begin_frame(bt.1.sequence_info.incoming_sequence);
                state.shots.frame(now, bt.1.info.usercmd.buttons);
            }
        }
        // A new signon: the snapshots `fov` is a delta against start over.
        AnalyzerEvent::EngineMessage(EngineMessage::SvcServerInfo(_)) => {
            state.shots.fov = ClientDataReplay::default();
        }
        AnalyzerEvent::EngineMessage(message @ EngineMessage::SvcClientData(_)) => {
            state.shots.fov.apply(message);
        }
        AnalyzerEvent::UserMessage(UserMessage::CurWeapon(msg)) if msg.is_active => {
            state.shots.cur_weapon(now, &msg.weapon, msg.clip_ammo);
        }
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death)) => {
            // `use_position_updates` keeps no kill without a victim.
            let by_recorder = state.pov_player_index.is_some()
                && wire_slot(death.killer_client_index) == state.pov_player_index
                && death.victim_client_index != death.killer_client_index
                && death.victim_client_index != 0;
            if by_recorder && let Some(kill) = state.kill_positions.len().checked_sub(1) {
                let zoomed = state.shots.zoom_of_kill(now);
                state.shots.pending.push(Pending {
                    kill,
                    at: now,
                    zoomed,
                });
            }
        }
        AnalyzerEvent::Finalization => {
            for pending in std::mem::take(&mut state.shots.pending) {
                let Some(kill) = state.kill_positions.get_mut(pending.kill) else {
                    continue;
                };
                let quiet = state.shots.quiet_around(pending.at, &kill.weapon);
                kill.shot = Some(RecorderShot {
                    zoomed: pending.zoomed,
                    quiet_before: quiet.map(|(before, _)| to_ms(before)),
                    quiet_after: quiet.map(|(_, after)| to_ms(after)),
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tracker that saw `rounds`: (seconds, clip left) of one gun.
    fn fired(weapon: Weapon, clips: &[(f32, u8)]) -> ShotTracker {
        let mut shots = ShotTracker::default();
        for (at, clip) in clips {
            shots.cur_weapon(*at, &weapon, *clip);
        }
        shots
    }

    #[test]
    fn a_lone_round_is_quiet_on_both_sides() {
        let shots = fired(Weapon::Bar, &[(1.0, 20), (5.0, 19), (50.0, 18), (53.0, 17)]);
        assert_eq!(shots.quiet_around(50.0, &Weapon::Bar), Some((10.0, 3.0)));
        // The last round before the demo ends has nothing after it.
        assert_eq!(shots.quiet_around(53.0, &Weapon::Bar), Some((3.0, 10.0)));
    }

    #[test]
    fn a_burst_is_not() {
        let shots = fired(Weapon::Stg44, &[(1.0, 30), (2.0, 29), (2.1, 28), (2.2, 27)]);
        let (before, after) = shots.quiet_around(2.1, &Weapon::Stg44).unwrap();
        assert!((before - 0.1).abs() < 0.001 && (after - 0.1).abs() < 0.001);
    }

    #[test]
    fn the_round_can_come_a_packet_after_its_kill_but_not_later() {
        let shots = fired(Weapon::Garand, &[(1.0, 8), (4.046, 7)]);
        assert!(shots.quiet_around(4.0, &Weapon::Garand).is_some());
        assert!(shots.quiet_around(3.8, &Weapon::Garand).is_none());
        assert!(shots.quiet_around(4.2, &Weapon::Garand).is_none());
        assert!(shots.quiet_around(4.0, &Weapon::K98).is_none());
    }

    #[test]
    fn two_rounds_in_one_report_are_not_one_bullet() {
        let shots = fired(Weapon::Mg42, &[(1.0, 250), (9.0, 248)]);
        assert_eq!(shots.quiet_around(9.0, &Weapon::Mg42), Some((0.0, 0.0)));
    }

    #[test]
    fn a_reload_a_switch_and_a_knife_fire_nothing() {
        let mut shots = fired(Weapon::K98, &[(1.0, 2), (2.0, 5)]);
        shots.cur_weapon(3.0, &Weapon::GermanKnife, NO_CLIP);
        shots.cur_weapon(4.0, &Weapon::K98, 4);
        assert!(shots.rounds.is_empty());
    }

    #[test]
    fn the_zoom_is_read_where_the_fire_key_went_down() {
        let mut shots = ShotTracker {
            zoom: VecDeque::from([(1.0, Some(true)), (1.1, Some(true)), (1.2, Some(false))]),
            ..Default::default()
        };
        // No press in time: what they saw at the kill.
        assert_eq!(shots.zoom_of_kill(1.25), Some(false));
        shots.pressed_at = Some(1.1);
        assert_eq!(shots.zoom_of_kill(1.25), Some(true));
        assert_eq!(shots.zoom_of_kill(9.0), Some(false));
        assert_eq!(ShotTracker::default().zoom_of_kill(1.0), None);
    }

    #[test]
    fn a_held_fire_key_is_one_press() {
        let mut shots = ShotTracker::default();
        for (at, buttons) in [(1.0, 0), (1.1, IN_ATTACK), (1.2, IN_ATTACK), (1.3, 0)] {
            shots.frame(at, buttons);
        }
        assert_eq!(shots.pressed_at, Some(1.1));
    }
}
