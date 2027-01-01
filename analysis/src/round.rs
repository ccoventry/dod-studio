use crate::time::GameTime;
use crate::{AnalyzerEvent, AnalyzerState};
use dod::{RoundState, Team, UserMessage};
use std::time::Duration;

/// One round of a match.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Round {
    /// A round that has started and not ended.
    Active {
        /// Kills by the Allies so far.
        allies_kills: u32,
        /// Kills by the Axis so far.
        axis_kills: u32,
        /// When the round started.
        start_time: GameTime,
    },

    /// A round that ended.
    Completed {
        /// When the round started.
        start_time: GameTime,
        /// When the round ended.
        end_time: GameTime,
        /// The winning team and its kills, or none when no team won.
        winner_stats: Option<(Team, u32)>,
    },
}

impl AnalyzerState {
    /// Where on the server's clock (`viewdemo_offset`) the recording began:
    /// zero when the frames carry no time to tell it by.
    ///
    /// Each time kept has both clocks, and the server's less the recording's
    /// own (`real_offset`) is that moment. In a POV demo a pause stops the
    /// server's clock while the recording runs on, and a round replayed from
    /// before the recording has the clock of that earlier moment: both only
    /// come out lower, so the highest is right. A time recorded in the first
    /// second tells nothing: the frame that closes an older Studio's repair is
    /// at 0 s with the server's clock of the end. `recordingBegan` in Studio's
    /// `analyzer_report_logic.js` is the same rule.
    pub fn recording_began(&self) -> Duration {
        /// No real demo plays under a second: its frames carry no time.
        const MIN_PLAYBACK: Duration = Duration::from_secs(1);

        let rounds = self.rounds.iter().flat_map(|round| match round {
            Round::Active { start_time, .. } => [Some(start_time), None],
            Round::Completed {
                start_time,
                end_time,
                ..
            } => [Some(start_time), Some(end_time)],
        });
        std::iter::once(&self.current_time)
            .chain(self.chat_messages.iter().map(|m| &m.time))
            .chain(self.team_scores.iter().map(|(time, _, _)| time))
            .chain(rounds.flatten())
            .filter(|t| t.real_offset >= MIN_PLAYBACK)
            .map(|t| t.viewdemo_offset.saturating_sub(t.real_offset))
            .max()
            .unwrap_or_default()
    }
}

/// Where the stretch from `start` to `end` starts on the server's clock, and
/// how long it is. What came before `began` ([`AnalyzerState::recording_began`])
/// isn't in the recording and doesn't count: the first round's own start is 0,
/// or the moment the recorder joined.
pub fn clock_span(start: &GameTime, end: &GameTime, began: Duration) -> (Duration, Duration) {
    let end = end.viewdemo_offset;
    let start = start.viewdemo_offset.max(began).min(end);
    (start, end - start)
}

pub fn use_rounds_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    match event {
        AnalyzerEvent::Initialization => {
            if state.rounds.is_empty() {
                state.rounds.push(Round::Active {
                    allies_kills: 0,
                    axis_kills: 0,
                    start_time: state.current_time.clone(),
                });
            }
        }

        AnalyzerEvent::Finalization => {
            // A demo that ends between a win and the next reset has no round
            // left open: its last one stays as it ended.
            if let Some(last) = state.rounds.last_mut()
                && let Round::Active { start_time, .. } = last
            {
                *last = Round::Completed {
                    start_time: start_time.clone(),
                    end_time: state.current_time.clone(),
                    winner_stats: None,
                };
            }
        }

        AnalyzerEvent::UserMessage(UserMessage::RoundState(round_state)) => {
            match round_state {
                RoundState::Reset => {
                    state.rounds.push(Round::Active {
                        allies_kills: 0,
                        axis_kills: 0,
                        start_time: state.current_time.clone(),
                    });
                }

                RoundState::AlliesWin | RoundState::AxisWin | RoundState::Draw => {
                    if let Some(last_round) = state.rounds.last()
                        && matches!(last_round, Round::Active { .. })
                        && let Some(Round::Active {
                            start_time,
                            allies_kills,
                            axis_kills,
                        }) = state.rounds.pop()
                    {
                        let winner_stats = match round_state {
                            RoundState::AlliesWin => {
                                let team = if state.allies_are_british {
                                    Team::British
                                } else {
                                    Team::Allies
                                };
                                Some((team, allies_kills))
                            }
                            RoundState::AxisWin => Some((Team::Axis, axis_kills)),
                            _ => None,
                        };

                        let completed_round = Round::Completed {
                            start_time,
                            end_time: state.current_time.clone(),
                            winner_stats,
                        };

                        state.rounds.push(completed_round);
                    }
                }

                _ => {}
            };
        }

        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death_msg)) => {
            let killer = if death_msg.killer_client_index > 0 {
                state.find_player_by_wire_index(death_msg.killer_client_index)
            } else {
                None
            };
            let victim = state.find_player_by_wire_index(death_msg.victim_client_index);

            let kill_info = match (killer, victim) {
                (Some(killer), Some(victim)) => Some((
                    killer.team.clone(),
                    killer.team.is_some() && killer.team == victim.team,
                )),
                _ => None,
            };

            if let (
                Some(Round::Active {
                    allies_kills,
                    axis_kills,
                    ..
                }),
                Some((team, is_teamkill)),
            ) = (state.rounds.last_mut(), kill_info)
            {
                if is_teamkill {
                    return;
                }

                if let Some(Team::Allies) | Some(Team::British) = team {
                    *allies_kills += 1;
                } else if let Some(Team::Axis) = team {
                    *axis_kills += 1;
                }
            }
        }

        _ => {}
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rounds_after(states: Vec<RoundState>) -> Vec<Option<(Team, u32)>> {
        let mut state = AnalyzerState::default();
        use_rounds_updates(&mut state, &AnalyzerEvent::Initialization);
        for round_state in states {
            let message = UserMessage::RoundState(round_state);
            use_rounds_updates(&mut state, &AnalyzerEvent::UserMessage(message));
        }
        use_rounds_updates(&mut state, &AnalyzerEvent::Finalization);
        let ended = state.rounds.into_iter().map(|round| match round {
            Round::Completed { winner_stats, .. } => winner_stats,
            Round::Active { .. } => panic!("a round is still open"),
        });
        ended.collect()
    }

    #[test]
    fn a_demo_that_ends_after_a_win_keeps_its_last_round() {
        assert_eq!(
            rounds_after(vec![RoundState::AlliesWin]),
            [Some((Team::Allies, 0))]
        );
    }

    #[test]
    fn a_demo_that_ends_in_a_round_closes_it_with_no_winner() {
        assert_eq!(
            rounds_after(vec![RoundState::AlliesWin, RoundState::Reset]),
            [Some((Team::Allies, 0)), None]
        );
    }

    /// A draw has no winner, as a round the recording was cut off in.
    #[test]
    fn a_demo_that_ends_after_a_draw_did_not_end_early() {
        let ended_early = |last: Option<RoundState>| {
            let mut state = AnalyzerState::default();
            let run = |state: &mut AnalyzerState, event: AnalyzerEvent| {
                state.current_time.frame_index += 1;
                use_rounds_updates(state, &event);
                crate::finalization::use_general_finalization(state, &event);
            };
            run(&mut state, AnalyzerEvent::Initialization);
            if let Some(last) = last {
                let message = UserMessage::RoundState(last);
                run(&mut state, AnalyzerEvent::UserMessage(message));
            }
            run(&mut state, AnalyzerEvent::Finalization);
            state.ended_early
        };
        assert!(ended_early(None));
        assert!(!ended_early(Some(RoundState::Draw)));
    }
}
