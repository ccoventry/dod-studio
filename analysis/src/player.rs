use crate::{AnalyzerEvent, AnalyzerState, kill::KillStreak, mortality::MortalityChange};
use dem::types::EngineMessage;
use dod::{Class, Team, Weapon};
use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::hash::{Hash, Hasher};

/// A player's id within one demo: the SteamID64 when the demo has one, else a stand-in made from the player's slot.
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlayerGlobalId(String);

impl Display for PlayerGlobalId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

/// The SteamID64 in a player's global id, when it is one: a 17-digit number.
/// A demo with no SteamIDs (a bot's, a LAN server's) falls back to
/// `PLAYER_<n>` or `CONNECTION_<n>` ids, which name nobody outside it.
pub fn steam_id_of(id: &str) -> Option<String> {
    (id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

/// One player of a demo and what they did.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Player {
    /// The player's id.
    pub id: PlayerGlobalId,
    /// Whether the player is connected.
    pub connection: Connection,
    /// The player's last name.
    pub name: String,
    /// The player's current team.
    pub team: Option<Team>,
    /// The player's current class.
    pub class: Option<Class>,
    /// Points, kills and deaths over the whole demo, reconnects included.
    pub stats: (i32, i32, i32),
    /// Points, kills and deaths since the player's latest connection.
    pub session_stats: (i32, i32, i32),
    /// Points, kills and deaths from earlier connections.
    pub accumulated_stats: (i32, i32, i32),
    /// Set when the player reconnects, so the next stats update decides whether the counters restarted.
    pub needs_reconnect_sync: bool,
    /// Whether the first stats update has been seen.
    pub stats_seeded: bool,
    /// Whether the player had already scored when the demo began.
    pub has_pre_demo_activity: bool,
    /// Whether the player's counters restarted, which means they reconnected.
    pub has_reconnected: bool,
    /// The player's kill streaks.
    pub kill_streaks: Vec<KillStreak>,
    /// Kills and teamkills per weapon.
    pub weapon_breakdown: HashMap<Weapon, (u32, u32)>,
    /// When the player lived and died.
    pub mortality: Vec<MortalityChange>,

    /// Objective points: the sum of this player's `ObjScore` *increments*
    /// since the match went live. Unlike `stats.0`, which the same message
    /// overwrites, a counter reset cannot lose any.
    #[serde(default)]
    pub obj_points: u32,

    /// Flag captures credited to this player, co-cappers included
    /// (`objective.rs`).
    #[serde(default)]
    pub cap_credits: u32,

    /// Enemy capture attempts this player stopped by killing a capper just
    /// before the `CancelProg` (`objective.rs`, #192).
    #[serde(default)]
    pub cap_breaks: u32,

    /// Kills of a teammate, resolved against both teams at the moment of the
    /// kill.
    #[serde(default)]
    pub teamkills: u32,

    /// Deaths with no other player to credit: killed by the world, or by
    /// themselves.
    #[serde(default)]
    pub suicides: u32,

    /// How far the player moved while the demo could see them, alive
    /// (`travel.rs`, #448).
    #[serde(default)]
    pub travel: crate::travel::Travel,
}

impl Hash for Player {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state)
    }
}

impl PartialEq for Player {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Player {}

impl Player {
    fn new(id: PlayerGlobalId) -> Self {
        Self {
            connection: Connection::Disconnected,
            name: String::new(),
            id,
            team: None,
            class: None,
            stats: (0, 0, 0),
            session_stats: (0, 0, 0),
            accumulated_stats: (0, 0, 0),
            needs_reconnect_sync: false,
            stats_seeded: false,
            has_pre_demo_activity: false,
            has_reconnected: false,
            kill_streaks: vec![],
            weapon_breakdown: HashMap::new(),
            mortality: vec![],
            obj_points: 0,
            cap_credits: 0,
            cap_breaks: 0,
            teamkills: 0,
            suicides: 0,
            travel: Default::default(),
        }
    }

    fn with_connection(&mut self, connection: Connection) -> &mut Self {
        self.connection = connection;
        self
    }

    fn with_name(&mut self, name: impl ToString) -> &mut Self {
        self.name = name.to_string();
        self
    }

    fn with_team(&mut self, team: Option<Team>) -> &mut Self {
        self.team = team;
        self
    }

    /// Records the scoreboard values `score`, `kills` and `deaths`, folding in the earlier connection when the counters restarted.
    pub fn update_session_stats(&mut self, score: i32, kills: i32, deaths: i32) {
        let new_stats = (score, kills, deaths);
        if !self.stats_seeded {
            self.stats_seeded = true;
            if score > 0 || kills > 0 || deaths > 0 {
                self.has_pre_demo_activity = true;
            }
        }
        if self.needs_reconnect_sync {
            self.needs_reconnect_sync = false;
            // Detect if stats were reset (drop detected in kills or deaths)
            if kills < self.session_stats.1 || deaths < self.session_stats.2 {
                self.accumulated_stats.0 += self.session_stats.0;
                self.accumulated_stats.1 += self.session_stats.1;
                self.accumulated_stats.2 += self.session_stats.2;
                self.has_reconnected = true;
            }
        }

        self.session_stats = new_stats;
        self.stats = (
            self.accumulated_stats.0 + self.session_stats.0,
            self.accumulated_stats.1 + self.session_stats.1,
            self.accumulated_stats.2 + self.session_stats.2,
        );
    }

    /// Sets the kill count to `frags`, keeping score and deaths.
    pub fn update_frags(&mut self, frags: i32) {
        let score = self.session_stats.0;
        let deaths = self.session_stats.2;
        self.update_session_stats(score, frags, deaths);
    }

    /// Sets the points to `score`, keeping kills and deaths.
    pub fn update_obj_score(&mut self, score: i32) {
        let frags = self.session_stats.1;
        let deaths = self.session_stats.2;
        self.update_session_stats(score, frags, deaths);
    }

    /// A connected player with the id and name a test needs.
    #[cfg(test)]
    pub fn new_mock(client_id: u8, name: &str) -> Self {
        Self {
            id: PlayerGlobalId(format!("STEAM_0:0:12345:{}", name)),
            connection: Connection::Connected { client_id },
            name: name.to_string(),
            team: None,
            class: None,
            stats: (0, 0, 0),
            session_stats: (0, 0, 0),
            accumulated_stats: (0, 0, 0),
            needs_reconnect_sync: false,
            stats_seeded: false,
            has_pre_demo_activity: false,
            has_reconnected: false,
            kill_streaks: vec![],
            weapon_breakdown: HashMap::new(),
            mortality: vec![],
            obj_points: 0,
            cap_credits: 0,
            cap_breaks: 0,
            teamkills: 0,
            suicides: 0,
            travel: Default::default(),
        }
    }
}

/// A SteamID in the `STEAM_0:X:Y` form.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SteamId(String);

impl Display for SteamId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<&PlayerGlobalId> for SteamId {
    type Error = std::num::ParseIntError;

    fn try_from(value: &PlayerGlobalId) -> Result<Self, Self::Error> {
        // Standard SteamID64 to SteamID conversion formula
        // Reference: https://developer.valvesoftware.com/wiki/SteamID
        let id64 = value.to_string().parse::<u64>()?;
        let universe = 0; // Public

        let account_id = id64 - 76561197960265728;
        let server_id = if account_id % 2 == 0 { 0 } else { 1 };
        let account_id = (account_id - server_id) / 2;

        let steam_id = format!("STEAM_{}:{}:{}", universe, server_id, account_id);

        Ok(SteamId(steam_id))
    }
}

/// Represents whether a [Player] is connected to the server.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Connection {
    /// Player is currently connected to the server.
    Connected {
        /// Identifier assigned by the server that represents the [Player]'s connection.
        client_id: u8,
    },

    /// The player has left the server.
    Disconnected,
}

pub fn use_player_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    let svc_update_user_info = match event {
        AnalyzerEvent::EngineMessage(EngineMessage::SvcUpdateUserInfo(msg)) => Some(msg),
        _ => None,
    };

    if let Some(svc_update_user_info) = svc_update_user_info {
        // The slot's occupant may be about to change: what was walked so far
        // is theirs.
        crate::travel::settle(state, svc_update_user_info.index);
        // A name from an old game's code page, or one the game cut at 31 bytes
        // inside a letter, is not UTF-8: its odd bytes are replaced. Dropping
        // the whole line would read as the player leaving.
        let info = &svc_update_user_info.user_info.0;
        let end = info.iter().position(|&b| b == 0).unwrap_or(info.len());
        let text = String::from_utf8_lossy(&info[..end]);
        let fields = text
            .trim_matches('\\')
            .split("\\")
            .collect::<Vec<_>>()
            .as_chunks::<2>()
            .0
            .iter()
            .fold(HashMap::new(), |mut map, [key, value]| {
                map.insert(*key, *value);

                map
            });

        // Missing fields indicates that the user has disconnected, so we only update their
        // connection status and preserve the last known details.
        if fields.is_empty() {
            let player = state.find_player_by_client_index_mut(svc_update_user_info.index);

            if let Some(disconnected_player) = player {
                disconnected_player.connection = Connection::Disconnected;
                disconnected_player.needs_reconnect_sync = true;
                return;
            }
        }

        // HLTV clients have this field set to 1. We can skip them because whatever slot it occupies
        // will never be referenced by game events, unless someone else takes that slot.
        if let Some(&"1") = fields.get("*hltv") {
            if let Some(name) = fields.get("name") {
                state.hltv_name = Some(name.to_string());
            }
            return;
        }

        // An old HLTV demo can say 0 for everyone, which names nobody (#2273).
        let own_id = |key| fields.get(key).filter(|id| !matches!(**id, "" | "0"));
        let id = own_id("*sid")
            .map(|s| s.to_string())
            .or_else(|| {
                // When present, *fid still seems unique to players across demos. Can it be mapped
                // to a SteamID64?
                //
                // ("93",      76561197960269086, "STEAM_0:0:1679"),  // Las1k
                // ("117",     76561197960269100, "STEAM_0:0:1686"),  // Money-B
                // ("100",     76561197960269104, "STEAM_0:0:1688"),  // scrd?
                // ("2761379", 76561197960366973, "STEAM_0:1:50622"), // jdub
                own_id("*fid").map(|fid| format!("PLAYER_{fid}"))
            })
            .or_else(|| Some(format!("CONNECTION_{}", svc_update_user_info.id)))
            .map(PlayerGlobalId)
            .unwrap_or_else(|| {
                panic!(
                    "Could not resolve a global id for player {} in slot {}",
                    svc_update_user_info.id, svc_update_user_info.index
                )
            });

        let player_name = fields
            .get("name")
            .map(|x| x.to_string())
            .unwrap_or(format!("Player {}", svc_update_user_info.id));

        // Make sure a record of this player exists first
        if state.find_player_by_id(&id).is_none() {
            let insert_id = id.clone();
            let new_player = Player::new(insert_id);

            state.players.push(new_player);
        };

        // Flush any existing player from this slot
        if let Some(player_in_slot) =
            state.find_player_by_client_index_mut(svc_update_user_info.index)
        {
            player_in_slot.with_connection(Connection::Disconnected);
            player_in_slot.needs_reconnect_sync = true;
        }

        // Find the player from the message, and assign it to the slot
        if let Some(player) = state.find_player_by_id_mut(&id) {
            player
                .with_connection(Connection::Connected {
                    client_id: svc_update_user_info.index,
                })
                .with_name(player_name)
                .with_team(
                    fields
                        .get("team")
                        .and_then(|team| Team::try_from(*team).ok()),
                );
            player.needs_reconnect_sync = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids_of(user_infos: &[&str]) -> Vec<String> {
        let mut state = AnalyzerState::default();
        for (slot, user_info) in (0u8..).zip(user_infos) {
            let message = EngineMessage::SvcUpdateUserInfo(dem::types::SvcUpdateUserInfo {
                index: slot,
                id: u32::from(slot) + 40,
                user_info: dem::types::ByteString(format!("{user_info}\0").into_bytes()),
                cd_key_hash: dem::types::ByteString(vec![0; 16]),
            });
            use_player_updates(&mut state, &AnalyzerEvent::EngineMessage(&message));
        }
        state.players.iter().map(|p| p.id.0.clone()).collect()
    }

    /// #2273: an old HLTV demo gives every player a `*fid` of 0, and two of
    /// them were one player with both their kills. A `*sid` of 0 names nobody
    /// either.
    #[test]
    fn players_whose_fid_or_sid_is_0_are_told_apart() {
        assert_eq!(
            ids_of(&[
                "\\name\\a\\*fid\\0",
                "\\name\\b\\*fid\\0",
                "\\name\\c\\*fid\\93",
                "\\name\\d\\*sid\\0",
                "\\name\\e\\*sid\\0\\*fid\\100",
                "\\name\\f\\*sid\\76561197960269086\\*fid\\0",
            ]),
            [
                "CONNECTION_40",
                "CONNECTION_41",
                "PLAYER_93",
                "CONNECTION_43",
                "PLAYER_100",
                "76561197960269086"
            ]
        );
    }

    fn user_info(state: &mut AnalyzerState, slot: u8, id: u32, user_info: &[u8]) {
        let message = EngineMessage::SvcUpdateUserInfo(dem::types::SvcUpdateUserInfo {
            index: slot,
            id,
            user_info: dem::types::ByteString([user_info, b"\0"].concat()),
            cd_key_hash: dem::types::ByteString(vec![0; 16]),
        });
        use_player_updates(state, &AnalyzerEvent::EngineMessage(&message));
    }

    /// A name typed in an old game's code page, or one the game cut at its
    /// 31 bytes inside a letter, is no UTF-8. The player is still in the game.
    #[test]
    fn a_player_whose_name_is_not_utf8_is_still_connected_under_their_own_id() {
        let mut state = AnalyzerState::default();
        let renamed = b"\\name\\Andr\xe9\\*sid\\76561197960269086\\team\\axis";
        user_info(
            &mut state,
            3,
            40,
            b"\\name\\Andre\\*sid\\76561197960269086\\team\\axis",
        );
        user_info(&mut state, 3, 40, renamed);
        user_info(&mut state, 3, 40, renamed);
        let [player] = state.players.as_slice() else {
            panic!("{:?}", state.players);
        };
        assert_eq!(player.id.0, "76561197960269086");
        assert_eq!(player.name, "Andr\u{fffd}");
        assert_eq!(player.team, Some(Team::Axis));
        assert!(matches!(
            player.connection,
            Connection::Connected { client_id: 3 }
        ));
    }
}
