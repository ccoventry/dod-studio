use crate::{AnalyzerEvent, AnalyzerState, Connection, Player, time::GameTime};
use dem::types::EngineMessage;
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

    // `use_player_updates` has read this update already: a player it marked
    // gone, by a disconnect or another player taking the slot, has left.
    if let AnalyzerEvent::EngineMessage(EngineMessage::SvcUpdateUserInfo(_)) = event {
        end_lives_of_players_who_left(state);
        return;
    }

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

/// Ends the life of every player who is alive but no longer connected, at
/// the current time, and with it the life's kill streak, as a death ends
/// both. A player who leaves alive is no longer living in the demo, so the
/// time away is no part of that life, and the spawn after a rejoin starts a
/// new one (#2364): the kills on either side of the time away are two
/// highlights, not one. This ends the life only: a death is counted from the
/// scoreboard, not from mortality.
fn end_lives_of_players_who_left(state: &mut AnalyzerState) {
    let now = &state.current_time;
    for player in state
        .players
        .iter_mut()
        .filter(|player| matches!(player.connection, Connection::Disconnected))
        .filter(|player| player.is_alive())
    {
        player.mortality_changed(MortalityChange::new(now.clone(), Mortality::Dead));
        crate::kill::end_kill_streak(player);
    }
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

    fn at(state: &mut AnalyzerState, seconds: u64) {
        state.current_time.viewdemo_offset = Duration::from_secs(seconds);
    }

    /// A user-info update through the analyzers in `run_analyzers`' order:
    /// the player list first, then mortality.
    fn user_info(state: &mut AnalyzerState, slot: u8, user_info: &str) {
        let message = EngineMessage::SvcUpdateUserInfo(dem::types::SvcUpdateUserInfo {
            index: slot,
            id: 1,
            user_info: dem::types::ByteString(format!("{user_info}\0").into_bytes()),
            cd_key_hash: dem::types::ByteString(vec![0; 16]),
        });
        let event = AnalyzerEvent::EngineMessage(&message);
        crate::player::use_player_updates(state, &event);
        with_mortality_detection(state, &event);
    }

    /// `id` joins (or is sent again) in `slot` as `name`.
    fn join(state: &mut AnalyzerState, slot: u8, id: u8, name: &str) {
        user_info(
            state,
            slot,
            &format!("\\name\\{name}\\*sid\\7656119800000000{id}"),
        );
    }

    /// The engine's disconnect: an update for the slot with no fields.
    fn leave(state: &mut AnalyzerState, slot: u8) {
        user_info(state, slot, "");
    }

    fn death(state: &mut AnalyzerState, killer: u8, victim: u8) {
        let Ok(msg) = UserMessage::new(b"DeathMsg", &[killer, victim, 10]) else {
            panic!("DeathMsg did not parse");
        };
        with_mortality_detection(state, &AnalyzerEvent::UserMessage(msg));
    }

    /// `killer` (wire index) kills `victim` with `weapon` (10 a Garand, 14 a
    /// stick grenade), through the analyzers in `run_analyzers`' order:
    /// mortality, then kill streaks.
    fn kill(state: &mut AnalyzerState, killer: u8, victim: u8, weapon: u8) {
        let Ok(msg) = UserMessage::new(b"DeathMsg", &[killer, victim, weapon]) else {
            panic!("DeathMsg did not parse");
        };
        let event = AnalyzerEvent::UserMessage(msg);
        crate::player::use_player_updates(state, &event);
        with_mortality_detection(state, &event);
        crate::kill::use_kill_streak_updates(state, &event);
    }

    /// Puts `a` with the Allies and `b` with the Axis, so a's kills of b are
    /// no team kills.
    fn on_teams(state: &mut AnalyzerState) {
        for player in &mut state.players {
            player.team = Some(if player.name == "a" {
                dod::Team::Allies
            } else {
                dod::Team::Axis
            });
        }
    }

    /// The kill count of each of `name`'s streaks that has kills.
    fn streaks_of(state: &AnalyzerState, name: &str) -> Vec<usize> {
        let Some(player) = state.players.iter().find(|p| p.name == name) else {
            panic!("no player {name}");
        };
        player
            .kill_streaks
            .iter()
            .map(|s| s.kills.len())
            .filter(|&kills| kills > 0)
            .collect()
    }

    /// A scores at 20 s, leaves alive at 30 s, rejoins into `rejoin_slot`
    /// at 90 s, spawns at 95 s and scores again at 100 s.
    fn kills_either_side_of_a_leave(rejoin_slot: u8) -> AnalyzerState {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        join(&mut state, 1, 2, "b");
        on_teams(&mut state);
        at(&mut state, 10);
        p_status(&mut state, 1, 0);
        at(&mut state, 20);
        kill(&mut state, 1, 2, 10);
        at(&mut state, 30);
        leave(&mut state, 0);
        at(&mut state, 90);
        join(&mut state, rejoin_slot, 1, "a");
        at(&mut state, 95);
        p_status(&mut state, rejoin_slot + 1, 0);
        at(&mut state, 100);
        kill(&mut state, rejoin_slot + 1, 2, 10);
        state
    }

    /// Leaving alive ends the kill streak with the life, as a death does, so
    /// the kills either side of the time away are two highlights (#2364).
    #[test]
    fn a_rejoin_into_the_same_slot_starts_a_new_kill_streak() {
        let state = kills_either_side_of_a_leave(0);
        assert_eq!(streaks_of(&state, "a"), [1, 1]);
    }

    /// A rejoin into another slot already started a streak of its own (the
    /// slot rule in `kill.rs`); ending the streak at the leave changes nothing.
    #[test]
    fn a_rejoin_into_another_slot_still_has_two_kill_streaks() {
        let state = kills_either_side_of_a_leave(2);
        assert_eq!(streaks_of(&state, "a"), [1, 1]);
    }

    /// A grenade kill landing just after a rejoin's spawn, and soon after
    /// the leave, is read against the life the leave ended (`kill.rs`'s
    /// projectile rule), not the one before the player's last death.
    #[test]
    fn a_grenade_kill_just_after_a_rejoin_joins_the_life_the_leave_ended() {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        join(&mut state, 1, 2, "b");
        on_teams(&mut state);
        at(&mut state, 5);
        p_status(&mut state, 1, 0);
        at(&mut state, 8);
        kill(&mut state, 2, 1, 10);
        at(&mut state, 10);
        p_status(&mut state, 1, 0);
        at(&mut state, 20);
        kill(&mut state, 1, 2, 10);
        at(&mut state, 30);
        leave(&mut state, 0);
        at(&mut state, 31);
        join(&mut state, 0, 1, "a");
        at(&mut state, 32);
        p_status(&mut state, 1, 0);
        at(&mut state, 33);
        kill(&mut state, 1, 2, 14);
        let Some(a) = state.players.iter().find(|p| p.name == "a") else {
            panic!("no player a");
        };
        let sizes: Vec<usize> = a.kill_streaks.iter().map(|s| s.kills.len()).collect();
        assert_eq!(sizes, [0, 2, 0], "{sizes:?}");
    }

    fn lifespans_of(state: &AnalyzerState, name: &str) -> Vec<Duration> {
        let Some(player) = state.players.iter().find(|p| p.name == name) else {
            panic!("no player {name}");
        };
        player.lifespans()
    }

    #[test]
    fn a_disconnect_while_alive_ends_the_life_and_the_rejoin_spawn_starts_another() {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        at(&mut state, 526);
        p_status(&mut state, 1, 0);
        at(&mut state, 543);
        leave(&mut state, 0);
        assert!(state.players[0].is_dead());
        at(&mut state, 560);
        join(&mut state, 0, 1, "a");
        at(&mut state, 570);
        p_status(&mut state, 1, 0);
        at(&mut state, 584);
        death(&mut state, 0, 1);
        assert_eq!(
            lifespans_of(&state, "a"),
            [Duration::from_secs(17), Duration::from_secs(14)]
        );
    }

    #[test]
    fn a_player_who_leaves_alive_for_good_lives_until_the_disconnect() {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        at(&mut state, 10);
        p_status(&mut state, 1, 0);
        at(&mut state, 25);
        leave(&mut state, 0);
        at(&mut state, 900);
        with_mortality_detection(&mut state, &AnalyzerEvent::Finalization);
        assert_eq!(lifespans_of(&state, "a"), [Duration::from_secs(15)]);
    }

    #[test]
    fn a_player_whose_slot_another_takes_while_alive_has_left() {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        at(&mut state, 10);
        p_status(&mut state, 1, 0);
        at(&mut state, 30);
        join(&mut state, 0, 2, "b");
        assert_eq!(lifespans_of(&state, "a"), [Duration::from_secs(20)]);
    }

    #[test]
    fn an_update_for_a_player_still_connected_keeps_the_life() {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        at(&mut state, 10);
        p_status(&mut state, 1, 0);
        // A name change sends the slot's user info again.
        at(&mut state, 20);
        join(&mut state, 0, 1, "a2");
        at(&mut state, 40);
        death(&mut state, 0, 1);
        assert_eq!(lifespans_of(&state, "a2"), [Duration::from_secs(30)]);
    }

    #[test]
    fn a_dead_player_who_leaves_gets_no_second_death() {
        let mut state = AnalyzerState::default();
        join(&mut state, 0, 1, "a");
        at(&mut state, 10);
        p_status(&mut state, 1, 0);
        at(&mut state, 20);
        death(&mut state, 0, 1);
        at(&mut state, 30);
        leave(&mut state, 0);
        assert_eq!(state.players[0].mortality.len(), 2);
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
