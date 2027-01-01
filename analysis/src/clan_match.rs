use crate::mortality::{Mortality, MortalityChange};
use crate::{AnalyzerEvent, AnalyzerState, round::Round, time::GameTime};
use dod::{RoundState, UserMessage};
use std::time::Duration;

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum ClanMatchDetection {
    #[default]
    WaitingForReset,
    WaitingForNormal {
        reset_time: GameTime,
    },
    MatchIsLive,
}

pub fn use_clan_match_detection_updates(
    max_normal_duration_from_reset: Duration,
    state: &mut AnalyzerState,
    event: &AnalyzerEvent,
) {
    // WaveTime carries mp_clan_respawntime, a CVAR that is only set to a
    // non-zero value in clan-match server configs. Seeing it with duration > 0
    // at any point — including mid-demo after joining a live match — is a
    // definitive clan-match signal that doesn't depend on the Reset→Start
    // sequence being present in the recording.
    if let AnalyzerEvent::UserMessage(UserMessage::WaveTime(wave_time)) = event
        && wave_time.0 > Duration::ZERO
    {
        state.clan_match_detected = true;
    }

    match (&state.clan_match_detection, event) {
        // ClanTimer fires when the countdown to a clan match begins. Observing
        // it before the match is live (WaitingForReset or WaitingForNormal) is
        // definitive proof this is a clan match, even if the Reset→Start
        // sequence is never completed in this recording. The state machine is
        // left unchanged so it can still transition normally when Reset arrives.
        (
            ClanMatchDetection::WaitingForReset | ClanMatchDetection::WaitingForNormal { .. },
            AnalyzerEvent::UserMessage(UserMessage::ClanTimer(_)),
        ) => {
            state.clan_match_detected = true;
        }

        // A reset may be the match going live. A newer one starts the wait
        // over: a warm-up round's own reset can come seconds before the
        // match's, and the wait it began would run out between the match's
        // reset and its start.
        (
            ClanMatchDetection::WaitingForReset | ClanMatchDetection::WaitingForNormal { .. },
            AnalyzerEvent::UserMessage(UserMessage::RoundState(RoundState::Reset)),
        ) => {
            state.clan_match_detection = ClanMatchDetection::WaitingForNormal {
                reset_time: state.current_time.clone(),
            };
        }

        // Players are scoreless after a reset; we infer the match is live
        (
            ClanMatchDetection::WaitingForNormal { reset_time },
            AnalyzerEvent::UserMessage(UserMessage::RoundState(RoundState::Start)),
        ) if state
            .players
            .iter()
            .filter(|player| matches!(player.connection, crate::Connection::Connected { .. }))
            .all(|player| matches!(player.session_stats, (0, _, _))) =>
        {
            state.rounds.clear();
            state.rounds.push(Round::Active {
                allies_kills: 0,
                axis_kills: 0,
                start_time: reset_time.clone(),
            });

            state.team_scores.reset();
            // Warm-up kills go with the warm-up, like the weapon breakdown.
            state.kill_positions.clear();
            state.objectives.clear_match_totals();
            crate::travel::clear_all(state);

            for player in state.players.iter_mut() {
                player.kill_streaks.clear();
                player.weapon_breakdown.clear();
                player.stats = (0, 0, 0);
                player.session_stats = (0, 0, 0);
                player.accumulated_stats = (0, 0, 0);
                player.needs_reconnect_sync = false;
                player.stats_seeded = true;
                player.has_pre_demo_activity = false;
                player.has_reconnected = false;
                player.obj_points = 0;
                player.cap_credits = 0;
                player.cap_breaks = 0;
                player.teamkills = 0;
                player.suicides = 0;

                player.mortality.clear();
                // Only those still on the server spawn at go-live: one who
                // left in the warm-up gets no life to the end of the demo
                // (#2364).
                if matches!(player.connection, crate::Connection::Connected { .. }) {
                    player.mortality.push(MortalityChange::new(
                        state.current_time.clone(),
                        Mortality::Alive,
                    ));
                }
            }

            // The scoreboard-zeroing Reset→Start sequence is the definitive
            // signal that a clan match just went live.
            state.match_start_witnessed = true;
            state.match_start_tick = Some(state.current_time.frame_index as i32);
            state.clan_match_detected = true;
            state.clan_match_detection = ClanMatchDetection::MatchIsLive;
        }

        // Too much time passed since the round reset. We infer that detector is stuck.
        (ClanMatchDetection::WaitingForNormal { reset_time }, _)
            if &state.current_time - reset_time > max_normal_duration_from_reset =>
        {
            state.clan_match_detection = ClanMatchDetection::WaitingForReset;
        }

        // Match is already live, but we observed a ClanTimer. We infer that match is restarting.
        (
            ClanMatchDetection::MatchIsLive,
            AnalyzerEvent::UserMessage(UserMessage::ClanTimer(_)),
        ) => state.clan_match_detection = ClanMatchDetection::WaitingForReset,

        _ => {}
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Connection, Player, mortality::MortalityState};

    fn round(state: &mut AnalyzerState, round: RoundState) {
        use_clan_match_detection_updates(
            Duration::from_secs(30),
            state,
            &AnalyzerEvent::UserMessage(UserMessage::RoundState(round)),
        );
    }

    #[test]
    fn a_player_who_left_in_the_warm_up_does_not_spawn_at_go_live() {
        let mut state = AnalyzerState::default();
        state.players.push(Player::new_mock(0, "stayed"));
        let mut left = Player::new_mock(1, "left");
        left.connection = Connection::Disconnected;
        state.players.push(left);
        round(&mut state, RoundState::Reset);
        round(&mut state, RoundState::Start);
        assert!(state.match_start_witnessed);
        assert!(state.players[0].is_alive());
        assert_eq!(state.players[1].mortality(), None);
    }

    /// A warm-up round's reset, then the match's reset and start: the start is
    /// more than the 30 s wait after the first reset, 5 s after the second.
    #[test]
    fn the_match_goes_live_after_a_warm_up_reset_shortly_before() {
        let mut state = AnalyzerState::default();
        let mut player = Player::new_mock(0, "player");
        player.update_session_stats(3, 0, 0);
        state.players.push(player);
        let mut at = |state: &mut AnalyzerState, secs: u64, message: Option<RoundState>| {
            state.current_time.viewdemo_offset = Duration::from_secs(secs);
            // Time passing is what ends a wait.
            let tick = dem::types::EngineMessage::SvcTime(dem::types::SvcTime {
                time: secs as f32,
            });
            use_clan_match_detection_updates(
                Duration::from_secs(30),
                state,
                &AnalyzerEvent::EngineMessage(&tick),
            );
            if let Some(message) = message {
                round(state, message);
            }
        };
        at(&mut state, 50, Some(RoundState::Reset));
        at(&mut state, 55, Some(RoundState::Start));
        assert!(!state.match_start_witnessed, "a player has points");
        at(&mut state, 77, Some(RoundState::Reset));
        state.players[0].update_session_stats(0, 0, 0);
        at(&mut state, 81, None);
        at(&mut state, 82, Some(RoundState::Start));
        assert!(state.match_start_witnessed);
        let [Round::Active { start_time, .. }] = state.rounds.as_slice() else {
            panic!("{:?}", state.rounds);
        };
        assert_eq!(start_time.viewdemo_offset, Duration::from_secs(77));
    }
}
