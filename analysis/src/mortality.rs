use crate::{AnalyzerEvent, AnalyzerState, Player, time::GameTime};
use dod::UserMessage;
use std::time::Duration;

/// Represents whether something is alive.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Mortality {
    /// Alive.
    Alive,
    /// Dead.
    Dead,
}

/// Something that lives and dies in a demo, with its history of changes.
pub trait MortalityState {
    /// Invoked when the [Mortality] state has changed.
    fn mortality_changed(&mut self, change: MortalityChange);

    /// Returns a history of when the [Mortality] state has changed.
    fn mortality_changes(&self) -> impl Iterator<Item = &MortalityChange>;

    /// Returns true if the object is alive.
    fn is_alive(&self) -> bool {
        self.mortality()
            .map(|mortality| matches!(mortality, Mortality::Alive))
            .unwrap_or(false)
    }

    /// Returns true if the object is dead.
    fn is_dead(&self) -> bool {
        self.mortality()
            .map(|mortality| matches!(mortality, Mortality::Dead))
            .unwrap_or(false)
    }

    /// Returns the current [Mortality] state.
    fn mortality(&self) -> Option<&Mortality> {
        self.mortality_changes()
            .last()
            .map(|change| change.mortality())
    }

    /// How long each life lasted, in order. A death stamped before its spawn
    /// is left out: [`MortalityState::invalid_lifespans`] counts those, for a
    /// caller to report where its user can see it (#1998).
    fn lifespans(&self) -> Vec<Duration> {
        tally_lives(self.mortality_changes()).lifespans
    }

    /// How many lives ended with a death stamped before their spawn, and so
    /// are left out of [`MortalityState::lifespans`].
    fn invalid_lifespans(&self) -> usize {
        tally_lives(self.mortality_changes()).invalid
    }

    /// The shortest life, or zero when there was none.
    fn min_lifespan(&self) -> Duration {
        let lifespans = self.lifespans();
        let duration = lifespans.iter().min().unwrap_or(&Duration::ZERO);

        *duration
    }

    /// The longest life, or zero when there was none.
    fn max_lifespan(&self) -> Duration {
        let lifespans = self.lifespans();
        let duration = lifespans.iter().max().unwrap_or(&Duration::ZERO);

        *duration
    }

    /// The average life, or zero when there was none.
    fn avg_lifespan(&self) -> Duration {
        let lifespans = self.lifespans();
        let num_spawns = lifespans.len();
        let living_time: Duration = lifespans.iter().sum();

        if living_time.is_zero() || num_spawns == 0 {
            return Duration::ZERO;
        }

        living_time / num_spawns as u32
    }
}

/// Each life's length, and how many lives could not be measured.
#[derive(Default)]
struct Lives {
    lifespans: Vec<Duration>,
    invalid: usize,
}

/// Pairs each death with the spawn before it. A second spawn before a death
/// keeps the first; a death with no spawn before it starts no life. The
/// library prints nothing: it runs inside Studio and the wasm web analyzer,
/// where stderr reaches no window or log (#1998).
fn tally_lives<'a>(changes: impl Iterator<Item = &'a MortalityChange>) -> Lives {
    let mut lives = Lives::default();
    let mut spawn_time: Option<&GameTime> = None;
    for change in changes {
        match change.mortality() {
            Mortality::Alive => {
                if spawn_time.is_none() {
                    spawn_time = Some(change.time());
                }
            }
            Mortality::Dead => {
                if let Some(spawn) = spawn_time.take() {
                    // Out-of-order timestamps would panic a plain subtraction.
                    match change
                        .time()
                        .viewdemo_offset
                        .checked_sub(spawn.viewdemo_offset)
                    {
                        Some(lifespan) => lives.lifespans.push(lifespan),
                        None => lives.invalid += 1,
                    }
                }
            }
        }
    }
    lives
}

/// Timed event when an object's [Mortality] has changed.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct MortalityChange(GameTime, Mortality);

impl MortalityChange {
    /// Records that the state became `mortality` at `time`.
    pub fn new(time: GameTime, mortality: Mortality) -> Self {
        Self(time, mortality)
    }

    /// When the state changed.
    pub fn time(&self) -> &GameTime {
        &self.0
    }

    /// The state it changed to.
    pub fn mortality(&self) -> &Mortality {
        &self.1
    }
}

impl MortalityState for Player {
    fn mortality_changed(&mut self, change: MortalityChange) {
        self.mortality.push(change);
    }

    fn mortality_changes(&self) -> impl Iterator<Item = &MortalityChange> {
        self.mortality.iter()
    }
}

pub fn with_mortality_detection(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    if let AnalyzerEvent::Finalization = event {
        state.players.iter_mut().for_each(|player| {
            // Alive players need to be killed to get their final lifespans
            if player.is_alive() {
                player.mortality_changed(MortalityChange::new(
                    state.current_time.clone(),
                    Mortality::Dead,
                ));
            }
        });

        return;
    };

    let mortality_change = match event {
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death_msg)) => {
            Some((death_msg.victim_client_index, Mortality::Dead))
        }

        // Status 0 is a spawn. It is the only status the demos surveyed for
        // #1591 carry in a `PStatus` (`examples/pstatus_status_probe.rs`);
        // DoD's client reads 1 as dead, which is no spawn.
        AnalyzerEvent::UserMessage(UserMessage::PStatus(p_status)) if p_status.status == 0 => {
            Some((p_status.client_index, Mortality::Alive))
        }

        _ => None,
    };

    mortality_change.and_then(|(client_index, mortality)| {
        let current_time = state.current_time.clone();
        let player = state.find_player_by_wire_index_mut(client_index)?;

        if player.mortality() != Some(&mortality) {
            player.mortality_changed(MortalityChange(current_time, mortality));
        }

        Some(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p_status(state: &mut AnalyzerState, player: u8, status: u8) {
        let Ok(msg) = UserMessage::new(b"PStatus", &[player, status]) else {
            panic!("PStatus did not parse");
        };
        with_mortality_detection(state, &AnalyzerEvent::UserMessage(msg));
    }

    #[test]
    fn only_a_status_0_p_status_is_a_spawn() {
        let mut state = AnalyzerState::default();
        state.players.push(Player::new_mock(0, "a"));
        p_status(&mut state, 1, 1);
        assert_eq!(state.players[0].mortality(), None);
        p_status(&mut state, 1, 0);
        assert!(state.players[0].is_alive());
    }

    fn change_at(player: &mut Player, seconds: u64, mortality: Mortality) {
        let time = GameTime {
            viewdemo_offset: Duration::from_secs(seconds),
            ..GameTime::default()
        };
        player.mortality_changed(MortalityChange::new(time, mortality));
    }

    #[test]
    fn a_death_stamped_before_its_spawn_is_counted_and_left_out_of_the_lifespans() {
        let mut player = Player::new_mock(0, "a");
        change_at(&mut player, 10, Mortality::Alive);
        change_at(&mut player, 5, Mortality::Dead);
        change_at(&mut player, 20, Mortality::Alive);
        change_at(&mut player, 30, Mortality::Dead);
        assert_eq!(player.lifespans(), vec![Duration::from_secs(10)]);
        assert_eq!(player.invalid_lifespans(), 1);
    }

    #[test]
    fn lives_in_order_count_no_invalid_lifespans() {
        let mut player = Player::new_mock(0, "a");
        change_at(&mut player, 10, Mortality::Alive);
        change_at(&mut player, 15, Mortality::Dead);
        assert_eq!(player.lifespans(), vec![Duration::from_secs(5)]);
        assert_eq!(player.invalid_lifespans(), 0);
    }

    #[test]
    fn a_second_spawn_before_a_death_keeps_the_first() {
        let mut player = Player::new_mock(0, "a");
        change_at(&mut player, 10, Mortality::Alive);
        change_at(&mut player, 12, Mortality::Alive);
        change_at(&mut player, 20, Mortality::Dead);
        assert_eq!(player.lifespans(), vec![Duration::from_secs(10)]);
        assert_eq!(player.invalid_lifespans(), 0);
    }

    #[test]
    fn a_death_with_no_spawn_starts_no_life() {
        let mut player = Player::new_mock(0, "a");
        change_at(&mut player, 5, Mortality::Dead);
        change_at(&mut player, 10, Mortality::Alive);
        change_at(&mut player, 15, Mortality::Dead);
        assert_eq!(player.lifespans(), vec![Duration::from_secs(5)]);
        assert_eq!(player.invalid_lifespans(), 0);
    }

    #[test]
    fn a_second_death_in_a_row_ends_no_second_life() {
        let mut player = Player::new_mock(0, "a");
        change_at(&mut player, 10, Mortality::Alive);
        change_at(&mut player, 15, Mortality::Dead);
        change_at(&mut player, 18, Mortality::Dead);
        change_at(&mut player, 20, Mortality::Alive);
        change_at(&mut player, 30, Mortality::Dead);
        assert_eq!(
            player.lifespans(),
            vec![Duration::from_secs(5), Duration::from_secs(10)]
        );
        assert_eq!(player.invalid_lifespans(), 0);
    }

    #[test]
    fn a_life_with_no_death_yet_has_no_lifespan() {
        let mut player = Player::new_mock(0, "a");
        change_at(&mut player, 10, Mortality::Alive);
        change_at(&mut player, 15, Mortality::Dead);
        change_at(&mut player, 20, Mortality::Alive);
        assert_eq!(player.lifespans(), vec![Duration::from_secs(5)]);
        assert_eq!(player.invalid_lifespans(), 0);
    }
}
