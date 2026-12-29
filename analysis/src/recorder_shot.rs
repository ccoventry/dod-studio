//! The shot behind each kill the recording player made in a POV demo: whether
//! they were looking through a scope, how long the gun was quiet around it,
//! and how the view turned into it (#621). It is what the noscope, one-bullet
//! and flick tags on a highlight's card are told from
//! (`studio/src/highlight_tags.js`, which holds the cutoffs).
//!
//! Only a POV demo has it, and only for its recorder: an HLTV demo carries
//! nobody's ammo or zoom, and its proxy's slot can be a player's too.
//!
//! - **Which round.** `CurWeapon` comes for each round fired, and the round
//!   that killed comes in the same packet as its `DeathMsg`, or within
//!   [`ROUND_AFTER_KILL`] of it: 0 to 46 ms over the seven gun kills the two
//!   checked-in demos' recorders made. The rest of the clip's history says how
//!   long the gun was quiet before and after, so pairing waits for the demo's
//!   end.
//! - **Which zoom.** `fov` in `svc_clientdata` is the server's own word (the
//!   `Scope` message only says it changed, and drifts once one is missed). A
//!   kill counts as zoomed when any frame from the fire key going down (or
//!   [`LOOK_BACK`] before the kill, if that is earlier) to the one after the
//!   kill was: at the press the server's word is a round trip
//!   old (a quickscope), and by the kill a bolt rifle may have left its scope.
//! - **Which turn.** The view is read up to the fire key going down, the frame
//!   the player's own screen fired on ([`crate::view_turn`]). Without a press
//!   in time it is read up to the last round before the kill, or the kill. An
//!   automatic's press starts a burst, so its turn is the first round's, not
//!   that of the round that killed.

use crate::entity_replay::{ClientDataReplay, EntityFields, field_f32};
use crate::view_turn::{LONGER_WINDOW, MOST_VIEWS, ViewTrack, ViewTurn};
use crate::wire_index::wire_slot;
use crate::{AnalyzerEvent, AnalyzerState};
use dem::types::{Delta, EngineMessage, FrameData};
use dod::{UserMessage, Weapon};
use std::collections::VecDeque;

/// `usercmd.buttons`: the fire key.
const IN_ATTACK: u16 = 1 << 0;
/// How long before a kill its fire key press can be, in seconds.
const PRESS_WINDOW: f32 = 0.6;
/// How far before a kill its shot is looked for at least, in seconds: more
/// than a round trip, for a press that isn't the one that fired (the key held
/// through a bolt, or pressed again before the kill was reported).
const LOOK_BACK: f32 = 0.15;
/// How far before a kill the round that made it can be reported, in seconds.
const ROUND_BEFORE_KILL: f32 = 0.05;
/// How far after it, in seconds: the packet after next, on a slow server.
const ROUND_AFTER_KILL: f32 = 0.1;
/// The longest quiet kept, in seconds: past this, longer says nothing more.
const QUIET_CAP: f32 = 10.0;
/// How long a frame's view is kept, in seconds: a kill's press can be
/// [`PRESS_WINDOW`] back, and the turn is looked for from before that.
const VIEWS_KEPT: f32 = PRESS_WINDOW + LONGER_WINDOW + 0.05;
/// A `CurWeapon` clip that is no count (a knife's).
const NO_CLIP: u8 = 255;
/// A field of view under this is zoomed: 90 is the game's own.
const ZOOMED_BELOW: f32 = 89.0;

/// What the recorder's own frames say about a kill they made.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RecorderShot {
    /// Looking through a scope as they fired; `None` when the demo hasn't
    /// said what they saw.
    pub zoomed: Option<bool>,
    /// Seconds since the round before from the same gun, at most
    /// 10. 0 when the demo reports two rounds at once. `None` when
    /// the round that killed isn't in the demo: a knife, a grenade, a rocket.
    pub quiet_before: Option<f32>,
    /// Seconds until the next round from it, the same way. The demo's end
    /// counts as quiet.
    pub quiet_after: Option<f32>,
    /// How the view turned into the shot.
    pub turn: Option<ViewTurn>,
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
    left: u8,
}

impl Round {
    /// Whether the gun was taken away rather than fired: over 153 POV demos a
    /// drop of more than one was only ever that, at a round's end
    /// (`goldsrc-hooks/src/pov_recorder_shots.rs`).
    fn is_gun_taken(&self) -> bool {
        self.count > 1 && self.left == 0
    }
}

/// A recorder's kill waiting for the demo's end.
#[derive(Clone, Debug)]
struct Pending {
    /// Its index in `kill_positions`.
    kill: usize,
    at: f32,
    /// Where its shot is looked for from.
    from: f32,
    /// Set at the frame after the kill, once the kill's own packet is in.
    zoomed: Option<bool>,
    settled: bool,
    turn: Option<ViewTurn>,
}

/// Working state behind `KillPosition::shot`. Never serialized.
#[derive(Debug, Default)]
pub(crate) struct ShotTracker {
    fov: ClientDataReplay<Fov>,
    /// What the recorder saw at each recent frame, oldest first.
    zoom: VecDeque<(f32, Option<bool>)>,
    /// Where their view pointed.
    views: ViewTrack,
    /// When the fire key last went down, and whether it still is.
    pressed_at: Option<f32>,
    held: bool,
    clip: Option<(Weapon, u8)>,
    rounds: Vec<Round>,
    pending: Vec<Pending>,
    /// An HLTV proxy recorded the demo: nothing here is about a player.
    hltv: bool,
}

impl ShotTracker {
    fn frame(&mut self, at: f32, buttons: u16) {
        let zoomed = self
            .fov
            .current()
            .map(|Fov(fov)| *fov > 0.0 && *fov < ZOOMED_BELOW);
        // The clock stepped back (a new signon): nothing before says when.
        if self.zoom.back().is_some_and(|(last, _)| at < *last) {
            self.zoom.clear();
            self.pressed_at = None;
        }
        self.zoom.push_back((at, zoomed));
        self.settle();
        while self.zoom.len() > MOST_VIEWS
            || self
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

    /// The recorder's view pointed at `angles`, a pitch and a yaw.
    fn look(&mut self, at: f32, angles: [f32; 2]) {
        let fov = self.fov.current().map_or(0.0, |Fov(fov)| *fov);
        self.views.push(at, angles, fov, VIEWS_KEPT);
    }

    /// The recorder killed `kill` at `at`.
    fn killed(&mut self, kill: usize, at: f32) {
        let pressed = self
            .pressed_at
            .filter(|pressed| at - pressed <= PRESS_WINDOW);
        // For a fire key held longer than that: the round reported last.
        let round = self
            .rounds
            .last()
            .map(|round| round.at)
            .filter(|fired| (0.0..=PRESS_WINDOW).contains(&(at - fired)));
        self.pending.push(Pending {
            turn: self.views.turn_into(pressed.or(round).unwrap_or(at)),
            kill,
            at,
            from: pressed.unwrap_or(at).min(at - LOOK_BACK),
            zoomed: None,
            settled: false,
        });
    }

    /// Settles the zoom of the kills since the last frame: whether any frame
    /// from the shot on was zoomed, `None` when the demo hasn't said.
    fn settle(&mut self) {
        let zoom = &self.zoom;
        for kill in self.pending.iter_mut().rev().take_while(|k| !k.settled) {
            kill.zoomed = zoom
                .iter()
                .filter(|(t, _)| *t >= kill.from)
                .filter_map(|(_, zoomed)| *zoomed)
                .reduce(|a, b| a || b);
            kill.settled = true;
        }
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
                left: clip,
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
        let before = of_gun[..index].iter().rev().find(|r| !r.is_gun_taken());
        let after = of_gun[index + 1..].iter().find(|r| !r.is_gun_taken());
        Some((gap(before), gap(after)))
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
                let angles = &bt.1.info.refparams.cl_viewangles;
                state.shots.look(
                    now,
                    [0, 1].map(|axis| angles.get(axis).copied().unwrap_or_default()),
                );
            }
        }
        // A new signon: the snapshots `fov` is a delta against start over.
        AnalyzerEvent::EngineMessage(EngineMessage::SvcServerInfo(_)) => {
            state.shots.fov = ClientDataReplay::default();
        }
        AnalyzerEvent::EngineMessage(message) if crate::is_hltv_message(message) => {
            state.shots.hltv = true;
        }
        AnalyzerEvent::EngineMessage(message @ EngineMessage::SvcClientData(_)) => {
            state.shots.fov.apply(message);
        }
        AnalyzerEvent::UserMessage(UserMessage::CurWeapon(msg)) if msg.is_active => {
            state.shots.cur_weapon(now, &msg.weapon, msg.clip_ammo);
        }
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death)) => {
            // `use_position_updates` keeps no kill without a victim.
            let by_recorder = !state.shots.hltv
                && state.pov_player_index.is_some()
                && wire_slot(death.killer_client_index) == state.pov_player_index
                && death.victim_client_index != death.killer_client_index
                && death.victim_client_index != 0;
            if by_recorder && let Some(kill) = state.kill_positions.len().checked_sub(1) {
                state.shots.killed(kill, now);
            }
        }
        AnalyzerEvent::Finalization => {
            // A kill in the demo's last packet, whose zoom no frame has read.
            state.shots.frame(now, 0);
            for pending in std::mem::take(&mut state.shots.pending) {
                let Some(kill) = state.kill_positions.get_mut(pending.kill) else {
                    continue;
                };
                let quiet = state.shots.quiet_around(pending.at, &kill.weapon);
                kill.shot = Some(RecorderShot {
                    zoomed: pending.zoomed,
                    quiet_before: quiet.map(|(before, _)| to_ms(before)),
                    quiet_after: quiet.map(|(_, after)| to_ms(after)),
                    turn: pending.turn,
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
    fn a_gun_taken_away_is_no_round() {
        let shots = fired(
            Weapon::Bar,
            &[(1.0, 20), (2.0, 0), (3.0, 20), (9.0, 19), (9.5, 0)],
        );
        assert_eq!(shots.quiet_around(9.0, &Weapon::Bar), Some((10.0, 10.0)));
    }

    #[test]
    fn two_rounds_reported_at_once_are_no_quiet() {
        let shots = fired(Weapon::Bar, &[(1.0, 20), (9.0, 19), (9.5, 17)]);
        assert_eq!(shots.quiet_around(9.0, &Weapon::Bar), Some((10.0, 0.5)));
    }

    #[test]
    fn zoomed_anywhere_from_the_shot_to_the_frame_after_the_kill_is_zoomed() {
        // A kill at 2.2, the fire key last pressed at `pressed_at`.
        let zoomed = |frames: &[(f32, Option<bool>)], pressed_at| {
            let mut shots = ShotTracker {
                zoom: frames.iter().copied().collect(),
                pressed_at,
                ..Default::default()
            };
            shots.killed(0, 2.2);
            shots.settle();
            shots.pending[0].zoomed
        };
        let (no, yes) = (Some(false), Some(true));
        // Scoped at the press, out of it by the kill.
        let left = [(1.8, yes), (1.9, no), (2.1, no), (2.2, no)];
        assert_eq!(zoomed(&left, Some(1.8)), yes);
        // Out of it well before the press: a noscope.
        assert_eq!(zoomed(&left, Some(2.1)), no);
        // A quickscope the server hadn't answered yet at the press, or not
        // before the kill's own packet.
        let quick = [(2.1, no), (2.2, yes)];
        assert_eq!(zoomed(&quick, Some(2.1)), yes);
        assert_eq!(zoomed(&[(2.2, no), (2.23, yes)], Some(2.1)), yes);
        // The press is long past (held through the bolt), or came after the
        // shot: the last moments before the kill still count.
        let bolt = [(2.0, yes), (2.1, yes), (2.2, no)];
        assert_eq!(zoomed(&bolt, Some(0.1)), yes);
        assert_eq!(zoomed(&bolt, Some(2.2)), yes);
        assert_eq!(zoomed(&bolt, None), yes);
        assert_eq!(zoomed(&[(2.2, None)], None), None);
        assert_eq!(zoomed(&[], None), None);
    }

    #[test]
    fn the_turn_is_read_up_to_the_press_or_the_round_or_the_kill() {
        // The view turns 10 degrees every 0.1 s, so the turn's end says when.
        let turned = |pressed_at, rounds: &[(f32, u8)]| {
            let mut shots = fired(Weapon::K98, rounds);
            shots.pressed_at = pressed_at;
            for frame in 0..=20 {
                let at = frame as f32 / 10.0;
                let yaw = if at > 1.75 { 0.0 } else { at * 100.0 };
                shots.views.push(at, [0.0, yaw], 90.0, VIEWS_KEPT);
            }
            shots.killed(0, 2.0);
            shots.pending[0].turn.unwrap().degrees
        };
        // Up to 1.7 the last 0.25 s hold two steps; then the view snaps back.
        assert_eq!(turned(Some(1.7), &[]), 20.0);
        assert_eq!(turned(None, &[(0.5, 5), (1.7, 4)]), 20.0);
        assert!(turned(Some(1.8), &[(0.5, 5), (1.7, 4)]) > 150.0);
        // A press and a round long past say nothing about this kill.
        assert_eq!(turned(Some(1.0), &[(0.5, 5), (1.0, 4)]), 0.0);
    }

    #[test]
    fn a_kill_is_settled_once() {
        let mut shots = ShotTracker::default();
        shots.killed(0, 1.0);
        shots.zoom.push_back((1.0, Some(false)));
        shots.settle();
        shots.zoom.push_back((1.1, Some(true)));
        shots.killed(1, 1.1);
        shots.settle();
        let zoomed: Vec<_> = shots.pending.iter().map(|k| k.zoomed).collect();
        assert_eq!(zoomed, [Some(false), Some(true)]);
    }

    #[test]
    fn the_field_of_view_comes_from_the_clientdata_deltas() {
        use crate::entity_replay::tests::delta;
        use crate::position::tests::client_data;
        let mut state = AnalyzerState::default();
        let mut see = |sequence, against, fields: &[(&str, f32)]| {
            state.shots.fov.begin_frame(sequence);
            let message = client_data(against, delta(fields));
            use_recorder_shot_updates(&mut state, &AnalyzerEvent::EngineMessage(&message));
            state.shots.frame(sequence as f32, 0);
            state.shots.zoom.back().and_then(|(_, zoomed)| *zoomed)
        };
        assert_eq!(see(1, None, &[("fov", 90.0)]), Some(false));
        assert_eq!(see(2, Some(1), &[("fov", 20.0)]), Some(true));
        // Only what changed is sent.
        assert_eq!(see(3, Some(2), &[("origin[0]", 1.0)]), Some(true));
        assert_eq!(see(4, Some(3), &[("fov", 90.0)]), Some(false));
        assert_eq!(see(5, Some(4), &[("fov", 20.0)]), Some(true));
        // A new signon: nothing to be a delta against, so nothing known.
        let signon = crate::travel::tests::server_info(32);
        use_recorder_shot_updates(&mut state, &AnalyzerEvent::EngineMessage(&signon));
        state.shots.fov.begin_frame(6);
        let stale = client_data(Some(5), delta(&[("origin[0]", 1.0)]));
        use_recorder_shot_updates(&mut state, &AnalyzerEvent::EngineMessage(&stale));
        assert!(state.shots.fov.current().is_none());
    }

    #[test]
    fn a_turn_through_a_scope_is_scaled_by_the_servers_zoom() {
        use crate::entity_replay::tests::delta;
        use crate::position::tests::client_data;
        let turned = |fov| {
            let mut state = AnalyzerState::default();
            state.shots.fov.begin_frame(1);
            let message = client_data(None, delta(&[("fov", fov)]));
            use_recorder_shot_updates(&mut state, &AnalyzerEvent::EngineMessage(&message));
            state.shots.look(1.0, [0.0, 0.0]);
            state.shots.look(1.1, [0.0, 6.0]);
            state.shots.killed(0, 1.1);
            state.shots.pending[0].turn.unwrap().degrees
        };
        assert_eq!(turned(90.0), 6.0);
        assert_eq!(turned(20.0), 27.0);
    }

    #[test]
    fn a_clock_that_steps_back_forgets_the_zoom_before_it() {
        let mut shots = ShotTracker {
            zoom: VecDeque::from([(100.0, Some(true))]),
            pressed_at: Some(100.0),
            ..Default::default()
        };
        shots.frame(1.0, 0);
        shots.killed(0, 1.0);
        shots.frame(1.1, 0);
        assert_eq!(shots.pending[0].zoomed, None);
    }

    #[test]
    fn a_kill_in_the_last_packet_reads_that_packets_zoom() {
        use crate::entity_replay::tests::delta;
        use crate::position::tests::client_data;
        let mut state = AnalyzerState::default();
        for fov in [90.0, 20.0] {
            state.shots.frame(0.0, 0);
            let message = client_data(None, delta(&[("fov", fov)]));
            use_recorder_shot_updates(&mut state, &AnalyzerEvent::EngineMessage(&message));
        }
        crate::position::tests::death(&mut state, 1, 2, Weapon::Springfield);
        state.shots.killed(0, 0.0);
        use_recorder_shot_updates(&mut state, &AnalyzerEvent::Finalization);
        assert_eq!(state.kill_positions[0].shot.unwrap().zoomed, Some(true));
    }

    #[test]
    fn an_hltv_demo_has_no_recorder_to_ask() {
        let kill = |hltv| {
            let mut state = AnalyzerState {
                pov_player_index: Some(0),
                ..Default::default()
            };
            if hltv {
                let message = EngineMessage::SvcHltv(dem::types::SvcHltv { mode: 0 });
                use_recorder_shot_updates(&mut state, &AnalyzerEvent::EngineMessage(&message));
            }
            crate::position::tests::death(&mut state, 1, 2, Weapon::Springfield);
            for event in [
                AnalyzerEvent::UserMessage(UserMessage::DeathMsg(dod::DeathMsg {
                    killer_client_index: 1,
                    victim_client_index: 2,
                    weapon: Weapon::Springfield,
                })),
                AnalyzerEvent::Finalization,
            ] {
                use_recorder_shot_updates(&mut state, &event);
            }
            state.kill_positions[0].shot
        };
        assert!(kill(false).is_some());
        assert!(kill(true).is_none());
    }

    #[test]
    fn a_clock_that_stands_still_keeps_no_endless_zoom() {
        let mut shots = ShotTracker::default();
        for _ in 0..MOST_VIEWS + 10 {
            shots.frame(1.0, 0);
        }
        assert_eq!(shots.zoom.len(), MOST_VIEWS);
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
