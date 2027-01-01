//! Parsers, mappers, and other utilities for reading data structures in Day of Defeat demo files.

#![warn(missing_docs)]

use nom::{
    IResult, Parser,
    branch::alt,
    bytes::complete::{tag, take, take_until},
    combinator::{all_consuming, eof, fail, map_opt, opt, success},
    error::context,
    multi::{length_count, many0},
    number::complete::{le_f32, le_i8, le_i16, le_i32, le_u8, le_u16},
    sequence::terminated,
};
use std::convert::Infallible;
use std::str::from_utf8;
use std::time::Duration;

pub mod brush_pieces;
pub mod le;
pub mod map_entities;
pub mod map_sounds;
pub mod server_info;

#[cfg(test)]
mod tests;

/// Why a user message could not be parsed.
pub enum Error {
    /// The message bytes did not match the layout of the message named.
    ParserError,
}

/// Version of Day of Defeat that was used to record the demo.
pub enum Version {
    /// Day of Defeat 1.0.
    V1_0,
    /// Day of Defeat 1.1.
    V1_1,
    /// Day of Defeat 1.1b.
    V1_1b,
    /// Day of Defeat 1.1c.
    V1_1c,
    /// Day of Defeat 1.2.
    V1_2,
    /// Day of Defeat 1.3.
    V1_3,
}

/// Kinds of messages registered by the mod.
#[derive(Debug)]
pub enum UserMessage {
    /// [`AmmoPickup`]: Sent when the POV picks up ammo so the HUD can show an ammo icon.
    #[deprecated(
        note = "This is registered as a message, but never sent. The mod does not show anything on \
        screen when a client picks up ammo."
    )]
    AmmoPickup(AmmoPickup),
    /// [`AmmoShort`]: Sent when the remaining ammo for the POV's current weapon has changed.
    AmmoShort(AmmoShort),
    /// [`AmmoX`]: Sent when the remaining ammo for the POV's current weapon has changed.
    AmmoX(AmmoX),
    /// [`BloodPuff`]: Sent when a blood sprite should be rendered.
    BloodPuff(BloodPuff),
    /// [`CameraView`]: Carries the name of a camera entity; the client handles it in `CHudDoDCommon`, and what it does with it is not known here.
    CameraView(CameraView),
    /// [`CancelProg`]: Sent when objective capture is interrupted.
    CancelProg(CancelProg),
    /// [`CapMsg`]: Sent when an objective is captured by a player so that a message can be displayed to clients.
    CapMsg(CapMsg),
    /// [`ClanTimer`]: Sent when the countdown to a clan match begins.
    ClanTimer(ClanTimer),
    /// [`ClCorpse`]: Sent when the client should spawn a corpse at a given location.
    ClCorpse(ClCorpse),
    /// The [`ClientAreas`] message; its purpose is not documented.
    ClientAreas(ClientAreas),
    /// The [`CurMarker`] message; its purpose is not documented.
    CurMarker(CurMarker),
    /// [`CurWeapon`]: Sent when the state of a [Weapon] changes.
    CurWeapon(CurWeapon),
    /// [`DeathMsg`]: Sent when a player kills another player to rerender the HUD.
    DeathMsg(DeathMsg),
    /// [`Frags`]: Sent when a player's frag total has updated.
    Frags(Frags),
    /// The [`GameRules`] message; its purpose is not documented.
    GameRules(GameRules),
    /// [`HandSignal`]: Sent when a player should play a hand signal animation.
    HandSignal(HandSignal),
    /// [`Health`]: Sent when the POV's health changes to rerender the HUD.
    Health(Health),
    /// [`HideWeapon`]: Sent when the POV's weapon should be holstered or removed from holster.
    HideWeapon(HideWeapon),
    /// [`Hltv`]: Sent to spectators with a player's health: `BYTE player, BYTE health | 0x80`, player 0 meaning everyone (`docs/goldsrc_player_info.md`).
    Hltv(Hltv),
    /// [`HudText`]: Sent when the HUD should print a line of text.
    HudText(HudText),
    /// [`InitHUD`]: Sent when the POV joins the game to prepare their HUD.
    InitHUD(InitHUD),
    /// The [`InitObj`] message; its purpose is not documented.
    InitObj(InitObj),
    /// The [`MapMarker`] message; its purpose is not documented.
    MapMarker(MapMarker),
    /// [`Motd`]: Sent when the POV connects to the server so it can render the MOTD window.
    Motd(Motd),
    /// [`ObjScore`]: Sent when a player's objective score changes.
    ObjScore(ObjScore),
    /// The [`Object`] message; its purpose is not documented.
    Object(Object),
    /// [`PClass`]: Sent when player class changes.
    PClass(PClass),
    /// The [`PShoot`] message; its purpose is not documented.
    PShoot(PShoot),
    /// [`PStatus`]: Sent with a player's status. Only 0 (the player spawned) is known to occur in demos; other values are unknown.
    PStatus(PStatus),
    /// [`PTeam`]: Sent when a player joins a team.
    PTeam(PTeam),
    /// [`PlayersIn`]: Sent when one or more players enter a capture area to rerender the HUD.
    PlayersIn(PlayersIn),
    /// [`ReloadDone`]: Sent when the POV has completed a reload.
    ReloadDone(ReloadDone),
    /// [`ReqState`]: Carries no data; what it is for is not known.
    ReqState(ReqState),
    /// [`ResetHUD`]: Sent when the POV spawns to reset their HUD state for the new life.
    ResetHUD(ResetHUD),
    /// The [`ResetSens`] message; its purpose is not documented.
    ResetSens(ResetSens),
    /// The [`RoundState`] message; its purpose is not documented.
    RoundState(RoundState),
    /// [`SayText`]: Sent when a player sends a message in chat.
    SayText(SayText),
    /// [`Scope`]: Sent when the POV looks through a scope of a weapon.
    Scope(Scope),
    /// [`ScoreInfo`]: Possibly deprecated and replaced by [ScoreShort].
    ScoreInfo(ScoreInfo),
    /// [`ScoreInfoLong`]: Intended to be sent when the values in a [ScoreInfo] would overflow, but [ScoreInfoLong].
    ScoreInfoLong(ScoreInfoLong),
    /// The [`ScoreShort`] message; its purpose is not documented.
    ScoreShort(ScoreShort),
    /// [`ScreenFade`]: Sent when the screen should fade to a color.
    ScreenFade(ScreenFade),
    /// [`ScreenShake`]: Sent when the POV should render a screen shake animation, such as after a grenade explosion.
    ScreenShake(ScreenShake),
    /// [`ServerName`]: Sent when the client connects to a server.
    ServerName(ServerName),
    /// [`SetFOV`]: Sent when the POV's field of view changes.
    SetFOV(SetFOV),
    /// The [`SetObj`] message; its purpose is not documented.
    SetObj(SetObj),
    /// The [`ShowMenu`] message; its purpose is not documented.
    ShowMenu(ShowMenu),
    /// [`Spectator`]: Sent when a player's spectator state changes.
    Spectator(Spectator),
    /// [`StartProg`]: Sent when objective capture progress has started.
    StartProg(StartProg),
    /// The [`StartProgF`] message; its purpose is not documented.
    StartProgF(StartProgF),
    /// The [`StatusValue`] message; its purpose is not documented.
    StatusValue(StatusValue),
    /// [`TeamScore`]: Sent when a team scores points either by objective or tick.
    TeamScore(TeamScore),
    /// [`TextMsg`]: Sent when the server prints a localized or plain text message to a client.
    TextMsg(TextMsg),
    /// [`TimeLeft`]: Sent in response to a `timeleft` command from the client.
    TimeLeft(TimeLeft),
    /// The [`TimerStatus`] message; its purpose is not documented.
    TimerStatus(TimerStatus),
    /// [`UseSound`]: Sent in response to a `use` command from the client.
    UseSound(UseSound),
    /// [`VGUIMenu`]: Sent when the POV needs to render a VGUI menu?
    VGUIMenu(VGUIMenu),
    /// [`VoiceMask`]: Sent to say which players' voices a client may hear.
    VoiceMask(VoiceMask),
    /// [`WaveStatus`]: Sent when the state of the reinforcements timer changes.
    WaveStatus(WaveStatus),
    /// [`WaveTime`]: Sent when the reinforcements timer's should be set to a value.
    WaveTime(WaveTime),
    /// [`WeaponList`]: Sent when the client should be updated with a list of known weapons.
    WeaponList(WeaponList),
    /// [`WeapPickup`]: Sent when the client picks up a weapon so the HUD can show a weapon icon.
    #[deprecated(
        note = "This is registered as a message, but never sent. The mod does not show anything on \
        screen when a client picks up a weapon."
    )]
    WeapPickup(WeapPickup),
    /// The [`Weather`] message; its purpose is not documented.
    Weather(Weather),
    /// [`YouDied`]: Sent when the POV dies.
    YouDied(YouDied),
}

/// The side a player is on.
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Team {
    /// The Allied team.
    Allies,
    /// The Axis team.
    Axis,
    /// Players watching without playing.
    Spectators,
    /// A player who has not picked a team yet.
    Unassigned,
    /// The British team (Allies using British classes).
    British,
}

impl Team {
    /// Whether this is a side of the match, not the spectators or nobody's.
    pub fn is_playing(&self) -> bool {
        matches!(self, Team::Allies | Team::British | Team::Axis)
    }
}

/// A player class, as the mod numbers them.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Class {
    /// The Axis Mortar class.
    AxisMortar,
    /// The Bazooka class.
    Bazooka,
    /// The British Mortar class.
    BritishMortar,
    /// The British Rifleman class.
    BritishRifleman,
    /// The Fg42 Zielfernrohr class.
    Fg42Zielfernrohr,
    /// The Fg42 Zweibein class.
    Fg42Zweibein,
    /// The Grenadier class.
    Grenadier,
    /// The Gunner class.
    Gunner,
    /// The MG34 Schutze class.
    MG34Schutze,
    /// The MG42 Schutze class.
    MG42Schutze,
    /// The Machine Gunner class.
    MachineGunner,
    /// The Marksman class.
    Marksman,
    /// The Master Sergeant class.
    MasterSergeant,
    /// The Mortar class.
    Mortar,
    /// The Panzerschreck class.
    Panzerschreck,
    /// A random class, picked by the server.
    Random,
    /// The Rifleman class.
    Rifleman,
    /// The Rocket Infantry class.
    RocketInfantry,
    /// The Scharfschutze class.
    Scharfschutze,
    /// The Sergeant class.
    Sergeant,
    /// The Sergeant Major class.
    SergeantMajor,
    /// The Sniper class.
    Sniper,
    /// The Staff Sergeant class.
    StaffSergeant,
    /// The Stosstruppe class.
    Stosstruppe,
    /// The Sturmtruppe class.
    Sturmtruppe,
    /// The Support Infantry class.
    SupportInfantry,
    /// The Unteroffizer class.
    Unteroffizer,
    /// No class chosen yet.
    Unassigned,
}

impl Class {
    /// Whether this is one of the British classes.
    pub fn is_british(&self) -> bool {
        matches!(
            self,
            Class::BritishRifleman
                | Class::SergeantMajor
                | Class::Marksman
                | Class::Gunner
                | Class::RocketInfantry
                | Class::BritishMortar
        )
    }
}

/// A weapon id as used in [`DeathMsg`], [`CurWeapon`] and [`WeaponList`].
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Weapon {
    /// A weapon id this crate does not know.
    Unknown = 0,
    /// The US Kabar combat knife.
    Kabar = 1,
    /// The German knife.
    GermanKnife = 2,
    /// The US M1911 pistol.
    M1911 = 3,
    /// The German Luger pistol.
    Luger = 4,
    /// The US M1 Garand rifle.
    Garand = 5,
    /// The German scoped Kar98k sniper rifle.
    ScopedK98 = 6,
    /// The US Thompson submachine gun.
    Thompson = 7,
    /// The German StG 44 assault rifle.
    Stg44 = 8,
    /// The US Springfield sniper rifle.
    Springfield = 9,
    /// The German Kar98k rifle.
    K98 = 10,
    /// The US Browning Automatic Rifle.
    Bar = 11,
    /// The German MP40 submachine gun.
    Mp40 = 12,
    /// The US Mk II hand grenade.
    Mk2Grenade = 13,
    /// The German stick grenade.
    StickGrenade = 14,
    // 15 ? Something related to grenades...
    // 16 ? Something related to grenades...
    /// The German MG42 machine gun.
    Mg42 = 17,
    /// The US Browning .30 cal machine gun.
    Browning30Cal = 18,
    /// A spade (melee). Its models are `v_spade`, `p_spade` and `w_spade`; the game files and docs here do not say which side carries it.
    Spade = 19,
    /// The US M1 Carbine.
    M1Carbine = 20,
    /// The German MG34 machine gun.
    Mg34 = 21,
    /// The US M3 Grease Gun.
    GreaseGun = 22,
    /// The German FG42 rifle.
    Fg42 = 23,
    /// The German K43 rifle.
    K43 = 24,
    /// The British Lee-Enfield rifle.
    LeeEnfield = 25,
    /// The British Sten submachine gun.
    Sten = 26,
    /// The British Bren light machine gun.
    Bren = 27,
    /// The British Webley revolver.
    Webley = 28,
    /// The US Bazooka.
    Bazooka = 29,
    /// The German Panzerschreck.
    Panzerschreck = 30,
    /// The British PIAT.
    Piat = 31,
    /// The mortar.
    Mortar = 32,
    // 33 ?
    // 34 ?
    /// The German FG42 with its scope.
    ScopedFg42 = 35,
    /// The US M1A1 Carbine (folding stock).
    M1A1Carbine = 36,
    /// The Kar98k bayonet.
    K98Bayonet = 37,
    /// The British scoped Lee-Enfield sniper rifle.
    ScopedLeeEnfield = 38,
    /// The British Mills bomb grenade.
    MillsBomb = 39,
    /// The British knife.
    BritishKnife = 40,
    // 41 ?
    /// A rifle butt-stroke, one id shared by the Garand and the K43.
    ButtStock = 42, // Same id for Garand/K43
    /// The Lee-Enfield bayonet.
    EnfieldBayonet = 43,
}

impl Weapon {
    /// A hand grenade of any nation.
    pub fn is_grenade(&self) -> bool {
        matches!(
            self,
            Self::MillsBomb | Self::Mk2Grenade | Self::StickGrenade
        )
    }

    /// A rocket launcher: its round can kill after its shooter has died.
    pub fn is_rocket(&self) -> bool {
        matches!(self, Self::Bazooka | Self::Panzerschreck | Self::Piat)
    }

    /// A weapon whose shot flies on its own, grenades and rockets, so its
    /// kill can come after its shooter's death (#664, #1091).
    pub fn is_projectile(&self) -> bool {
        self.is_grenade() || self.is_rocket()
    }

    /// A blade, a spade or a rifle's butt.
    pub fn is_melee(&self) -> bool {
        matches!(
            self,
            Self::Kabar
                | Self::GermanKnife
                | Self::BritishKnife
                | Self::Spade
                | Self::K98Bayonet
                | Self::EnfieldBayonet
                | Self::ButtStock
        )
    }

    /// A gun: its kill is a bullet's.
    pub fn fires_bullets(&self) -> bool {
        !self.is_projectile() && !self.is_melee() && !matches!(self, Self::Mortar | Self::Unknown)
    }
}

/// Ammunition used by a [Weapon].
#[derive(Debug)]
pub enum Ammo {
    /// An ammo id this crate does not know.
    Unknown,

    /// Ammo for melee weapons or weapons with infinite ammo.
    ///
    /// Used by:
    ///
    /// - [Weapon::GermanKnife]
    /// - [Weapon::Kabar]
    Infinite,

    /// Ammo for submachine gun and light auto weapons.
    ///
    /// Used by:
    ///
    /// - [Weapon::GreaseGun]
    /// - [Weapon::Mp40]
    /// - [Weapon::Sten]
    /// - [Weapon::Thompson]
    Smg,

    /// Ammo for secondary or tertiary rifle weapons.
    ///
    /// Used by:
    ///
    /// - [Weapon::M1Carbine]
    /// - [Weapon::M1A1Carbine]
    /// - [Weapon::K43]
    /// - [Weapon::Mg34]
    AltRifle,

    /// Ammo for primary rifle and some sniper rifle weapons.
    ///
    /// Used by:
    ///
    /// - [Weapon::Garand]
    /// - [Weapon::LeeEnfield]
    /// - [Weapon::K98]
    /// - [Weapon::ScopedK98]
    /// - [Weapon::ScopedLeeEnfield]
    Rifle,

    /// Ammo for pistol sidearms.
    ///
    /// Used by:
    ///
    /// - [Weapon::Luger]
    /// - [Weapon::M1911]
    /// - [Weapon::Webley]
    Pistol,

    /// Ammo for [Weapon::Springfield].
    Springfield,

    /// Ammo for heavy auto weapons.
    ///
    /// Used by:
    ///
    /// - [Weapon::Bar]
    /// - [Weapon::Bren]
    /// - [Weapon::Fg42]
    /// - [Weapon::ScopedFg42]
    /// - [Weapon::Stg44]
    Heavy,

    /// Ammo for [Weapon::Mg42].
    Mg42,

    /// Ammo for [Weapon::Browning30Cal].
    Browning30Cal,

    /// Ammo for grenades.
    ///
    /// Used by:
    ///
    /// - [Weapon::Mk2Grenade]
    /// - [Weapon::MillsBomb]
    /// - [Weapon::StickGrenade]
    Grenade,

    /// Ammo for rocket launchers.
    ///
    /// Used by:
    ///
    /// - [Weapon::Bazooka]
    /// - [Weapon::Panzerschreck]
    /// - [Weapon::Piat]
    Rocket,
}

/// Sent when the POV picks up ammo so the HUD can show an ammo icon.
#[derive(Debug)]
pub struct AmmoPickup {}

/// Sent when the remaining ammo for the POV's current weapon has changed.
///
/// This is only used when the amount would overflow an [AmmoX] message.
#[derive(Debug)]
pub struct AmmoShort {
    /// The ammo type that changed.
    pub ammo: Ammo,
    /// The new amount left.
    pub amount: u16,
}

/// Sent when the remaining ammo for the POV's current weapon has changed.
#[derive(Debug)]
pub struct AmmoX {
    /// The ammo type that changed.
    pub ammo: Ammo,
    /// The new amount left.
    pub amount: u8,
}

/// Sent when a blood sprite should be rendered.
#[derive(Debug)]
pub struct BloodPuff(pub (i16, i16, i16));

/// Carries the name of a camera entity; the client handles it in `CHudDoDCommon`, and what it does with it is not known here.
#[derive(Debug)]
pub struct CameraView {
    /// The camera entity's name.
    pub target_name: String,
}

/// Sent when objective capture is interrupted.
#[derive(Debug)]
pub struct CancelProg {
    /// Index of the capture area whose capture stopped.
    pub area_index: u8,
    _unk2: u8,
}

/// Sent when an objective is captured by a player so that a message can be displayed to clients.
#[derive(Debug)]
pub struct CapMsg {
    /// Client index of the player.
    pub client_index: u8,

    /// Name of the objective captured.
    pub point_name: String,

    /// Team associated with the player.
    pub team: Team,
}

/// Sent when the countdown to a clan match begins.
///
/// Value is equivalent to the `mp_clan_timer` CVAR.
#[derive(Debug)]
pub struct ClanTimer(pub Duration);

/// Sent when the client should spawn a corpse at a given location.
#[derive(Debug)]
pub struct ClCorpse {
    /// Path of the corpse model.
    pub model_name: String,
    /// Where the corpse lies, in map units.
    pub origin: (i16, i16, i16),
    /// Which way the corpse faces, as three angles.
    pub angle: (i8, i8, i8),
    /// Animation sequence the corpse plays.
    pub animation_sequence: u8,
    /// Model body group of the corpse.
    pub body: u16,
    /// Team of the player the corpse belonged to.
    pub team: Team,
}

/// - Frequency: unknown trigger; often in POV, once in HLTV
/// - Length: variable; often 2
/// - Values:
///
/// ```text
///     CAreaCapture::area_SendStatus = {m_iAreaIndex, -1, sz_HudIcon}
///     CAreaCapture::area_SetIndex = {m_iAreaIndex, -1, sz_HudIcon}
///     CBasePlayer::HandleSignals = {m_iCapAreaIconIndex, 0}
///     CBasePlayer::HandleSignals = {m_iObjectAreaIndex, 0}
///     CBasePlayer::SetClientAreaIcon = {int, bool}
///     CBreakable::area_SendStatus = {m_iAreaIndex, -1, sz_HudIcon}
///     CBreakable::area_SetIndex = {m_iAreaIndex, -1, sz_HudIcon}
///     CDoDTeamPlay::LevelChangeResets = {0, 2}
///     CObjectCapture::area_SendStatus = {m_iAreaIndex, -1, sz_HudIcon}
///     CObjectCapture::area_SetIndex = {m_iAreaIndex, -1, sz_HudIcon}
/// ```
///
/// What the status byte means, from `dod.so` and `client.so` (#1132): the
/// message goes to one player (`MSG_ONE`), so a POV demo carries it for its
/// recorder alone and an HLTV demo only the icons and the reset.
#[derive(Debug)]
pub struct ClientAreas {
    /// Index of the area icon the status applies to.
    pub icon_index: u8,
    /// What happened with the area.
    pub status: ClientAreaStatus,
    /// Name of the HUD icon when the status is [`ClientAreaStatus::Icon`], otherwise none.
    pub hud_icon: Option<String>,
}

/// The second byte of [ClientAreas].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientAreaStatus {
    /// 0: the player left the area (`HandleSignals`).
    Left,
    /// 1: the player is touching an area their team can capture, sent on
    /// every touch while they stand in it (`SetClientAreaIcon`).
    Inside,
    /// 2: every area is cleared, at a round reset (`LevelChangeResets`).
    ClearAll,
    /// 255 (-1 as a byte): the area's HUD icon name follows.
    Icon,
    /// Any other value.
    Other(u8),
}

impl From<u8> for ClientAreaStatus {
    fn from(value: u8) -> Self {
        match value {
            0 => Self::Left,
            1 => Self::Inside,
            2 => Self::ClearAll,
            255 => Self::Icon,
            other => Self::Other(other),
        }
    }
}

/// - Length: 1
#[derive(Debug)]
pub struct CurMarker {
    /// The map marker the player cycled to (`NextMapMarker` / `PrevMapMarker`).
    pub marker_id: u8,
}

/// Sent when the state of a [Weapon] changes.
#[derive(Debug)]
pub struct CurWeapon {
    /// Indicates whether the weapon is actively selected.
    ///
    /// Selecting a different weapon emits 2 [CurWeapon] for the previous and next weapons, with
    /// `is_active` set to `false` and `true` respectively.
    pub is_active: bool,

    /// A [Weapon] initialized by a [WeaponList].
    pub weapon: Weapon,

    /// Amount of [Ammo] remaining.
    ///
    /// Firing the current [Weapon] emits a [CurWeapon] for each bullet.
    pub clip_ammo: u8,
}

/// Sent when a player kills another player to rerender the HUD.
#[derive(Debug)]
pub struct DeathMsg {
    /// Client index of the killer, or 0 if the death was a suicide.
    pub killer_client_index: u8,

    /// Client index of the victim.
    pub victim_client_index: u8,

    /// Weapon that was used to kill the victim.
    pub weapon: Weapon,
}

/// Sent when a player's frag total has updated.
#[derive(Debug)]
pub struct Frags {
    /// Client index of the player.
    pub client_index: u8,

    /// New total number of frags by the player.
    pub frags: i16,
}

/// - Frequency: 1 each spawn in POV; 1 on connection in HLTV?
/// - Length: 2
/// - Value: likely bitfields = {allies_rules, axis_rules}
///
///  struct gameplay_rules_t // sizeof=0x30
///  {                                       // XREF: CDoDTeamPlay/r
///                                          // CDoDDetect/r
///      bool m_bAlliesInfiniteLives;
///      bool m_bAxisInfiniteLives;
///      bool m_bAlliesArePara;
///      bool m_bAxisArePara;
///      bool m_bAlliesAreBrit;
#[derive(Debug)]
pub struct GameRules {
    _unk1: u8,
    _unk2: u8,
}

/// Sent when a player should play a hand signal animation.
#[derive(Debug)]
pub struct HandSignal {
    /// Client index of the player.
    pub client_index: u8,

    /// Animation sequence to play.
    pub animation_id: u8,
}

/// Sent when the POV's health changes to rerender the HUD.
///
/// - Length: 1
/// - Value: 0 - 100
#[derive(Debug)]
pub struct Health(pub u8);

/// Sent when the POV's weapon should be holstered or removed from holster.
///
/// - Length: 1
/// - Value: 9 after YouDied; 0 otherwise
#[derive(Debug)]
// Only the library build reports these fields as unread; the test build does not, so an unconditional expect would be unfulfilled there.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wire-format fields parsed to keep the message layout; no caller reads them yet"
    )
)]
pub struct HideWeapon {
    flags: u8,
}

/// Sent to spectators with a player's health: `BYTE player, BYTE health | 0x80`, player 0 meaning everyone (`docs/goldsrc_player_info.md`).
#[derive(Debug)]
// Only the library build reports these fields as unread; the test build does not, so an unconditional expect would be unfulfilled there.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wire-format fields parsed to keep the message layout; no caller reads them yet"
    )
)]
pub struct Hltv {
    client_id: u8,
    flags: u8,
}

/// Sent when the HUD should print a line of text.
#[derive(Debug)]
pub struct HudText {
    /// The text to show.
    pub text: String,
    /// A style byte the message carries; its meaning is not known.
    pub init_hud_style: u8,
}

/// Sent when the POV joins the game to prepare their HUD.
///
/// - Frequency: 1 on connection
/// - Length: 0
#[derive(Debug)]
pub struct InitHUD {}

/// One capture objective as listed in an [`InitObj`].
#[derive(Debug)]
pub struct Objective {
    /// Entity index of the objective.
    pub entity_index: u16,
    /// Index of the capture area the objective belongs to.
    pub area_index: u8,
    /// Team that owns the objective, or none while neutral.
    pub team: Option<Team>, // u8
    /// Read as `! (spawnflags & 1)` by the parser; what it stands for is not known.
    pub _unk1: u8,
    /// HUD icon index while the objective is neutral.
    pub neutral_icon_index: u8,
    /// HUD icon index while the Allies own the objective.
    pub allies_icon_index: u8,
    /// HUD icon index while the Axis own the objective.
    pub axis_icon_index: u8,
    /// Where the objective sits on the map, in map units.
    pub origin: (i16, i16),
}

/// - Length: varies
#[derive(Debug)]
pub struct InitObj {
    /// Every objective of the map.
    pub objectives: Vec<Objective>,
}

/// - Length: 6
#[derive(Debug)]
pub struct MapMarker {}

/// Sent when the POV connects to the server so it can render the MOTD window.
#[derive(Debug)]
pub struct Motd {
    /// True if there are no more MOTD messages following this one, false otherwise.
    pub is_terminal: bool,
    /// The message text.
    pub text: String,
}

/// Sent when a player's objective score changes.
#[derive(Debug)]
pub struct ObjScore {
    /// Client index of the player.
    pub client_index: u8,

    /// Amount of points the player has accrued.
    pub score: i16,
}

/// - Length: varies
#[derive(Debug)]
pub struct Object {}

/// Sent when player class changes.
#[derive(Debug)]
pub struct PClass {
    /// Client index of the player that changed class.
    pub client_index: u8,

    /// Identifier for the class chosen by the player.
    pub class: Class,
}

/// - Length: varies
///
/// ```txt
///   (*((void (__cdecl **)(_DWORD))&gTankSpread.has_disconnected + 48))(this->m_iGroupId);
///   (*((void (__cdecl **)(int))&gTankSpread.has_disconnected + 48))(this->m_iState);
///   if ( this->m_iState == 1 )
///   {
///     (*((void (__cdecl **)(_DWORD))&gTankSpread.has_disconnected + 53))(LODWORD(this->m_vShootDir.x));
///     (*((void (__cdecl **)(_DWORD))&gTankSpread.has_disconnected + 53))(LODWORD(this->m_vShootDir.y));
///     (*((void (__cdecl **)(_DWORD))&gTankSpread.has_disconnected + 53))(LODWORD(this->m_vShootDir.z));
///   }
/// ```
#[derive(Debug)]
pub struct PShoot {}

/// Sent with a player's status. Only 0 (the player spawned) is known to occur in demos; other values are unknown.
#[derive(Debug)]
pub struct PStatus {
    /// Client index of the updated player.
    pub client_index: u8,

    /// The status: 0 means the player spawned.
    pub status: u8,
}

/// Sent when a player joins a team.
#[derive(Debug)]
pub struct PTeam {
    /// Client index of the player.
    pub client_index: u8,

    /// Identifier for the team that was joined.
    pub team: Team,
}

/// Sent when one or more players enter a capture area to rerender the HUD.
#[derive(Debug)]
pub struct PlayersIn {
    /// Index of the objective that players are inside.
    ///
    /// Can be correlated to the area index of an [Objective] sent in an [InitObj] message.
    pub area_index: u8,

    /// Team that the players inside the objective are members of.
    pub team: Team,

    /// Number of players that are in the objective area.
    pub players_inside_area: u8,

    /// Number of players required to start capturing the objective.
    pub required_players_to_capture: u8,
}

/// Sent when the POV has completed a reload.
///
/// Reloading a weapon will emit:
///
/// - [ReloadDone] to indicate that the reload animation has finished
/// - [AmmoX] to indicate how many bullets the player has left
/// - [CurWeapon] to indicate the new size of the current clip
#[derive(Debug)]
pub struct ReloadDone {}

/// Carries no data; what it is for is not known.
#[derive(Debug)]
pub struct ReqState {}

/// Sent when the POV spawns to reset their HUD state for the new life.
///
/// - Frequency: 1 on each spawn
/// - Length: 0
#[derive(Debug)]
pub struct ResetHUD {}

/// - Length: 0
#[derive(Debug)]
pub struct ResetSens {}

/// Sent when the round state changes.
#[derive(Debug)]
pub enum RoundState {
    /// Round is being initialized or reset.
    ///
    /// During a clan match, a [RoundState::Reset] will send players back to spawn and reinitialize
    /// objective state. Players are frozen and unable to move in this state until transitioning
    /// into [RoundState::Start].
    Reset = 0,

    /// Round is starting.
    ///
    /// A [RoundState::Start] marks the end of freeze time that was initiated by a [RoundState::Reset],
    /// allowing the players to move again.
    Start = 1,

    /// Allies team has won the round.
    ///
    /// This starts a brief post-round period before transitioning into [RoundState::Reset] and then
    /// [RoundState::Start].
    AlliesWin = 3,

    /// Axis team has won the round.
    ///
    /// This starts a brief post-round period before transitioning into [RoundState::Reset] and then
    /// [RoundState::Start].
    AxisWin = 4,

    /// Round time has expired with no winner.
    Draw = 5,
}

/// Sent when a player sends a message in chat.
#[derive(Debug)]
pub struct SayText {
    /// Client index of the player that sent the message.
    pub client_index: u8,

    /// Message sent by the player.
    pub text: String,
}

/// Sent when the POV looks through a scope of a weapon.
///
/// - Length: 1
/// - Value:
///
/// ```text
///     CBasePlayerWeapon::ZoomIn = m_iId
///     CBasePlayerWeapon::ZoomOut = 0
///     CDoDTeamPlay::UpdateData
/// ```
#[derive(Debug)]
pub struct Scope {}

/// Possibly deprecated and replaced by [ScoreShort].
///
/// CDoDTeamPlay::InitHUD
/// CDoDTeamPlay::UpdateData
#[derive(Debug)]
pub struct ScoreInfo {
    /// Client index of the player.
    pub client_index: u8,
    /// The player's objective points.
    pub points: i8,
    /// The player's kills.
    pub kills: i8,
    /// The player's deaths.
    pub deaths: i8,
    /// The player's class.
    pub class: Class,
    /// The player's team.
    pub team: Team,
}

/// Intended to be sent when the values in a [ScoreInfo] would overflow, but [ScoreInfoLong].
///
/// - Length: 10
#[derive(Debug)]
pub struct ScoreInfoLong {
    /// Client index of the player.
    pub client_index: u8,
    /// The player's score.
    pub score: i16,
    /// The player's frags.
    pub frags: i16,
    /// The player's deaths.
    pub deaths: i16,
    /// The player's class.
    pub class: Class,
    /// The player's team.
    pub team: Team,
}

/// - Length: 8
#[derive(Debug)]
pub struct ScoreShort {
    /// Client index of the player.
    pub client_index: u8,
    /// The player's score.
    pub score: i16,
    /// The player's kills.
    pub kills: i16,
    /// The player's deaths.
    pub deaths: i16,
}

/// Sent when the screen should fade to a color.
#[derive(Debug)]
// Only the library build reports these fields as unread; the test build does not, so an unconditional expect would be unfulfilled there.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wire-format fields parsed to keep the message layout; no caller reads them yet"
    )
)]
pub struct ScreenFade {
    duration: u16,  // Sometimes in 1<<12, usually not
    hold_time: u16, // Sometimes in 1<<12, usually not
    flags: u16,
    color: (u8, u8, u8, u8),
}

/// Sent when the POV should render a screen shake animation, such as after a grenade explosion.
#[derive(Debug)]
// Only the library build reports these fields as unread; the test build does not, so an unconditional expect would be unfulfilled there.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wire-format fields parsed to keep the message layout; no caller reads them yet"
    )
)]
pub struct ScreenShake {
    amplitude: u16,
    duration: Duration,
    frequency: u16,
}

/// Sent when the client connects to a server.
#[derive(Debug)]
pub struct ServerName(pub String);

/// Sent when the POV's field of view changes.
#[derive(Debug)]
pub struct SetFOV(pub u8);

/// - Length: 3
/// - Value: (0..4, 0..2, 0)
#[derive(Debug)]
pub struct SetObj {
    /// Index of the capture area.
    pub area_index: u8,
    /// Team that owns the area, or none while neutral.
    pub team: Option<Team>,
}

/// - Length: varies
#[derive(Debug)]
pub struct ShowMenu {}

/// Sent when a player's spectator state changes.
#[derive(Debug)]
pub struct Spectator {
    /// Client index of the player.
    pub client_index: u8,

    /// True if the player joined spectators, false if the player left spectators.
    pub is_spectator: bool,
}

/// Sent when objective capture progress has started.
#[derive(Debug)]
pub struct StartProg {
    /// Index of the capture area being captured.
    pub area_index: u8,
    /// Team capturing the area.
    pub team: Team,
    /// How long the capture takes.
    pub cap_duration: Duration, // u16
}

/// - Length: 6
#[derive(Debug)]
pub struct StartProgF {
    /// Index of the capture area being captured.
    pub area_index: u8,
    /// Team capturing the area.
    pub team: Team,
    /// How long the capture takes.
    pub cap_duration: Duration, // f32 -> WRITE_COORD -> u16 -> f32 -> Duration
}

/// - Value: 0..100 (health?)
#[derive(Debug)]
pub struct StatusValue(pub u8);

/// Sent when a team scores points either by objective or tick.
///
/// - Length: 3
#[derive(Debug)]
pub struct TeamScore {
    /// The team the score belongs to.
    pub team: Team,
    /// The team's new score.
    pub score: u16,
}

/// Sent when the server prints a localized or plain text message to a client.
#[derive(Debug)]
pub struct TextMsg {
    /// Where the text is shown (console, chat or center of the screen).
    pub destination: u8,
    /// The text, or a localization key such as `#Game_...`.
    pub text: String,
    /// Value filling the first `%s` of the text.
    pub arg1: Option<String>,
    /// Value filling the second `%s` of the text.
    pub arg2: Option<String>,
    /// Value filling the third `%s` of the text.
    pub arg3: Option<String>,
    /// Value filling the fourth `%s` of the text.
    pub arg4: Option<String>,
}

/// Sent in response to a `timeleft` command from the client.
#[derive(Debug)]
pub struct TimeLeft(pub Duration);

/// - Length: 3
#[derive(Debug)]
pub struct TimerStatus {}

/// Sent in response to a `use` command from the client.
#[derive(Debug)]
pub struct UseSound {
    /// Indicates whether an entity is in range.
    ///
    /// When true, the client plays a different sound.
    pub is_entity_in_sphere: bool,
}

/// Sent when the POV needs to render a VGUI menu?
///
/// - Length: 5
#[derive(Debug)]
pub struct VGUIMenu {}

/// Sent to say which players' voices a client may hear.
#[derive(Debug)]
// Only the library build reports these fields as unread; the test build does not, so an unconditional expect would be unfulfilled there.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wire-format fields parsed to keep the message layout; no caller reads them yet"
    )
)]
pub struct VoiceMask {
    audible_players: i32,
    banned_players: i32,
}

/// Sent when the state of the reinforcements timer changes.
#[derive(Debug)]
pub struct WaveStatus(pub u8);

/// Sent when the reinforcements timer's should be set to a value.
///
/// - Value: 0 or `mp_clan_respawntime`
#[derive(Debug)]
pub struct WaveTime(pub Duration); // u8

/// Sent when the client should be updated with a list of known weapons.
#[derive(Debug)]
pub struct WeaponList {
    /// Ammo type of the primary fire.
    pub primary_ammo: Ammo,
    /// Most primary ammo the weapon can carry.
    pub primary_ammo_max: u8,
    /// Ammo type of the secondary fire.
    pub secondary_ammo: Ammo,
    /// Most secondary ammo the weapon can carry.
    pub secondary_ammo_max: u8,
    /// Weapon selection slot on the HUD.
    pub slot: u8,
    /// Position of the weapon inside its slot.
    pub position_in_slot: u8,
    /// The weapon this entry describes.
    pub weapon: Weapon, // possible u16?
    _unk1: u8,
    _unk2: u8,
    /// Rounds one clip holds.
    pub clip_size: u8,
}

/// Sent when the client picks up a weapon so the HUD can show a weapon icon.
#[derive(Debug)]
pub struct WeapPickup {}

/// - Length: 2
#[derive(Debug)]
pub struct Weather {}

/// Sent when the POV dies.
///
/// - Length: 1
#[derive(Debug)]
pub struct YouDied {}

fn wrapped_string<T>(i: &[u8], f: fn(String) -> T) -> IResult<&[u8], T> {
    all_consuming(many0(le_u8))
        .map(|bytes| f(lossy(&bytes)))
        .parse(i)
}

fn null_string(i: &[u8]) -> IResult<&[u8], String> {
    alt((
        tag("\x00").map(|_| vec![]),
        terminated(take_until("\x00"), tag("\x00")).map(Vec::from),
    ))
    .map(|bytes| lossy(&bytes))
    .parse(i)
}

/// Text as the game wrote it. Player names and chat in an old game's code page
/// are not UTF-8, and a name can be cut inside a letter: the odd bytes are
/// replaced rather than the whole message refused.
fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn class(i: &[u8]) -> IResult<&[u8], Class> {
    le_u8
        .map_res(|value| match value {
            0 => Ok(Class::Unassigned),
            1 => Ok(Class::Rifleman),
            2 => Ok(Class::StaffSergeant),
            3 => Ok(Class::MasterSergeant),
            4 => Ok(Class::Sergeant),
            5 => Ok(Class::Sniper),
            6 => Ok(Class::SupportInfantry),
            7 => Ok(Class::MachineGunner),
            8 => Ok(Class::Bazooka),
            9 => Ok(Class::Mortar),
            10 => Ok(Class::Grenadier),
            11 => Ok(Class::Stosstruppe),
            12 => Ok(Class::Unteroffizer),
            13 => Ok(Class::Sturmtruppe),
            14 => Ok(Class::Scharfschutze),
            15 => Ok(Class::Fg42Zweibein),
            16 => Ok(Class::Fg42Zielfernrohr),
            17 => Ok(Class::MG34Schutze),
            18 => Ok(Class::MG42Schutze),
            19 => Ok(Class::Panzerschreck),
            20 => Ok(Class::AxisMortar),
            21 => Ok(Class::BritishRifleman),
            22 => Ok(Class::SergeantMajor),
            23 => Ok(Class::Marksman),
            24 => Ok(Class::Gunner),
            25 => Ok(Class::RocketInfantry),
            26 => Ok(Class::BritishMortar),
            27 => Ok(Class::Random),
            _ => Err(()),
        })
        .parse(i)
}

fn team(i: &[u8]) -> IResult<&[u8], Team> {
    le_u8
        .map_res(|value| match value {
            0 => Ok(Team::Unassigned),
            1 => Ok(Team::Allies),
            2 => Ok(Team::Axis),
            3 => Ok(Team::Spectators),
            _ => Err(()),
        })
        .parse(i)
}

fn weapon(i: &[u8]) -> IResult<&[u8], Weapon> {
    le_u8
        .map(|value| match value {
            1 => Weapon::Kabar,
            2 => Weapon::GermanKnife,
            3 => Weapon::M1911,
            4 => Weapon::Luger,
            5 => Weapon::Garand,
            6 => Weapon::ScopedK98,
            7 => Weapon::Thompson,
            8 => Weapon::Stg44,
            9 => Weapon::Springfield,
            10 => Weapon::K98,
            11 => Weapon::Bar,
            12 => Weapon::Mp40,
            13 => Weapon::Mk2Grenade,
            14 => Weapon::StickGrenade,
            17 => Weapon::Mg42,
            18 => Weapon::Browning30Cal,
            19 => Weapon::Spade,
            20 => Weapon::M1Carbine,
            21 => Weapon::Mg34,
            22 => Weapon::GreaseGun,
            23 => Weapon::Fg42,
            24 => Weapon::K43,
            25 => Weapon::LeeEnfield,
            26 => Weapon::Sten,
            27 => Weapon::Bren,
            28 => Weapon::Webley,
            29 => Weapon::Bazooka,
            30 => Weapon::Panzerschreck,
            31 => Weapon::Piat,
            32 => Weapon::Mortar,
            35 => Weapon::ScopedFg42,
            36 => Weapon::M1A1Carbine,
            37 => Weapon::K98Bayonet,
            38 => Weapon::ScopedLeeEnfield,
            39 => Weapon::MillsBomb,
            40 => Weapon::BritishKnife,
            42 => Weapon::ButtStock,
            43 => Weapon::EnfieldBayonet,
            _ => Weapon::Unknown,
        })
        .parse(i)
}

fn ammo(i: &[u8]) -> IResult<&[u8], Ammo> {
    le_u8
        .map_res(|value| match value {
            1 => Ok::<Ammo, Infallible>(Ammo::Smg),
            2 => Ok(Ammo::AltRifle),
            3 => Ok(Ammo::Rifle),
            4 => Ok(Ammo::Pistol),
            5 => Ok(Ammo::Springfield),
            6 => Ok(Ammo::Heavy),
            7 => Ok(Ammo::Mg42),
            8 => Ok(Ammo::Browning30Cal),
            9 => Ok(Ammo::Rocket),
            u8::MAX => Ok(Ammo::Infinite),
            _ => Ok(Ammo::Unknown),
        })
        .parse(i)
}

impl UserMessage {
    /// Decodes the user message named `msg_name` from its payload `msg_data`.
    ///
    /// Returns [`Error::ParserError`] when the name is not valid text, the message is unknown, or the payload does not fit the message's layout.
    #[expect(
        deprecated,
        reason = "the two messages the mod registers but never sends are still decoded here"
    )]
    pub fn new<'a>(msg_name: &'a [u8], msg_data: &'a [u8]) -> Result<UserMessage, Error> {
        let msg_name = from_utf8(msg_name).map_err(|_| Error::ParserError)?;
        let msg_name = msg_name.trim_end_matches('\x00');
        let i = msg_data;

        let (_, message) = match msg_name {
            "AmmoPickup" => ammo_pickup.map(Self::AmmoPickup).parse(i),
            "AmmoShort" => ammo_short.map(Self::AmmoShort).parse(i),
            "AmmoX" => ammox.map(Self::AmmoX).parse(i),
            "BloodPuff" => blood_puff.map(Self::BloodPuff).parse(i),
            "CameraView" => camera_view.map(Self::CameraView).parse(i),
            "CancelProg" => cancel_prog.map(Self::CancelProg).parse(i),
            "CapMsg" => cap_msg.map(Self::CapMsg).parse(i),
            "ClCorpse" => cl_corpse.map(Self::ClCorpse).parse(i),
            "ClanTimer" => clan_timer.map(Self::ClanTimer).parse(i),
            "ClientAreas" => client_areas.map(Self::ClientAreas).parse(i),
            "CurMarker" => cur_marker.map(Self::CurMarker).parse(i),
            "CurWeapon" => cur_weapon.map(Self::CurWeapon).parse(i),
            "DeathMsg" => death_msg.map(Self::DeathMsg).parse(i),
            "Frags" => frags.map(Self::Frags).parse(i),
            "GameRules" => game_rules.map(Self::GameRules).parse(i),
            "HandSignal" => hand_signal.map(Self::HandSignal).parse(i),
            "Health" => health.map(Self::Health).parse(i),
            "HideWeapon" => hide_weapon.map(Self::HideWeapon).parse(i),
            "HLTV" => hltv.map(Self::Hltv).parse(i),
            "HudText" => hud_text.map(Self::HudText).parse(i),
            "InitHUD" => init_hud.map(Self::InitHUD).parse(i),
            "InitObj" => init_obj.map(Self::InitObj).parse(i),
            "MapMarker" => map_marker.map(Self::MapMarker).parse(i),
            "MOTD" => motd.map(Self::Motd).parse(i),
            "ObjScore" => obj_score.map(Self::ObjScore).parse(i),
            "Object" => object.map(Self::Object).parse(i),
            "PClass" => p_class.map(Self::PClass).parse(i),
            "PShoot" => p_shoot.map(Self::PShoot).parse(i),
            "PStatus" => p_status.map(Self::PStatus).parse(i),
            "PTeam" => p_team.map(Self::PTeam).parse(i),
            "PlayersIn" => players_in.map(Self::PlayersIn).parse(i),
            "ReloadDone" => reload_done.map(Self::ReloadDone).parse(i),
            "ReqState" => req_state.map(Self::ReqState).parse(i),
            "ResetHUD" => reset_hud.map(Self::ResetHUD).parse(i),
            "ResetSens" => reset_sens.map(Self::ResetSens).parse(i),
            "RoundState" => round_state.map(Self::RoundState).parse(i),
            "SayText" => say_text.map(Self::SayText).parse(i),
            "Scope" => scope.map(Self::Scope).parse(i),
            "ScoreInfo" => score_info.map(Self::ScoreInfo).parse(i),
            "ScoreInfoLong" => score_info_long.map(Self::ScoreInfoLong).parse(i),
            "ScoreShort" => score_short.map(Self::ScoreShort).parse(i),
            "ScreenFade" => screen_fade.map(Self::ScreenFade).parse(i),
            "ScreenShake" => screen_shake.map(Self::ScreenShake).parse(i),
            "ServerName" => server_name.map(Self::ServerName).parse(i),
            "SetFOV" => set_fov.map(Self::SetFOV).parse(i),
            "SetObj" => set_obj.map(Self::SetObj).parse(i),
            "ShowMenu" => show_menu.map(Self::ShowMenu).parse(i),
            "Spectator" => spectator.map(Self::Spectator).parse(i),
            "StartProg" => start_prog.map(Self::StartProg).parse(i),
            "StartProgF" => start_prog_f.map(Self::StartProgF).parse(i),
            "StatusValue" => status_value.map(Self::StatusValue).parse(i),
            "TeamScore" => team_score.map(Self::TeamScore).parse(i),
            "TextMsg" => text_msg.map(Self::TextMsg).parse(i),
            "TimeLeft" => time_left.map(Self::TimeLeft).parse(i),
            "TimerStatus" => timer_status.map(Self::TimerStatus).parse(i),
            "UseSound" => use_sound.map(Self::UseSound).parse(i),
            "VGUIMenu" => vgui_menu.map(Self::VGUIMenu).parse(i),
            "VoiceMask" => voice_mask.map(Self::VoiceMask).parse(i),
            "WaveStatus" => wave_status.map(Self::WaveStatus).parse(i),
            "WaveTime" => wave_time.map(Self::WaveTime).parse(i),
            "WeaponList" => weapon_list.map(Self::WeaponList).parse(i),
            "WeapPickup" => weap_pickup.map(Self::WeapPickup).parse(i),
            "Weather" => weather.map(Self::Weather).parse(i),
            "YouDied" => you_died.map(Self::YouDied).parse(i),
            _ => context("Unknown message", fail::<&[u8], UserMessage, _>()).parse(i),
        }
        .map_err(|_| Error::ParserError)?;

        Ok(message)
    }
}

impl TryFrom<&str> for Team {
    type Error = ();

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "allies" => Ok(Team::Allies),
            "axis" => Ok(Team::Axis),
            "spectators" => Ok(Team::Spectators),
            "unassigned" => Ok(Team::Unassigned),
            "british" | "brit" => Ok(Team::British),
            _ => Err(()),
        }
    }
}

fn ammo_short(i: &[u8]) -> IResult<&[u8], AmmoShort> {
    all_consuming((ammo, le_u16))
        .map(|(ammo, amount)| AmmoShort { ammo, amount })
        .parse(i)
}

fn ammox(i: &[u8]) -> IResult<&[u8], AmmoX> {
    all_consuming((ammo, le_u8))
        .map(|(ammo, amount)| AmmoX { ammo, amount })
        .parse(i)
}

fn blood_puff(i: &[u8]) -> IResult<&[u8], BloodPuff> {
    all_consuming((le_i16, le_i16, le_i16))
        .map(BloodPuff)
        .parse(i)
}

fn cancel_prog(i: &[u8]) -> IResult<&[u8], CancelProg> {
    all_consuming((le_u8, le_u8))
        .map(|(area_index, _unk2)| CancelProg { area_index, _unk2 })
        .parse(i)
}

fn cap_msg(i: &[u8]) -> IResult<&[u8], CapMsg> {
    all_consuming((le_u8, null_string, team))
        .map(|(client_index, point_name, team)| CapMsg {
            client_index,
            point_name,
            team,
        })
        .parse(i)
}

fn cl_corpse(i: &[u8]) -> IResult<&[u8], ClCorpse> {
    all_consuming((
        null_string,
        (le_i16, le_i16, le_i16),
        (le_i8, le_i8, le_i8),
        le_u8,
        le_u16,
        team,
    ))
    .map(
        |(model_name, origin, angle, animation_sequence, body, team)| ClCorpse {
            model_name,
            origin,
            angle,
            animation_sequence,
            body,
            team,
        },
    )
    .parse(i)
}

fn clan_timer(i: &[u8]) -> IResult<&[u8], ClanTimer> {
    le_u8
        .map(|clan_timer_seconds| {
            let duration = Duration::from_secs(clan_timer_seconds as u64);

            ClanTimer(duration)
        })
        .parse(i)
}

fn client_areas(i: &[u8]) -> IResult<&[u8], ClientAreas> {
    let (i, icon_index) = le_u8(i)?;
    let (i, flags) = le_u8(i)?;

    let (i, hud_icon) = match flags {
        255 => null_string.map(Some).parse(i)?,
        _ => success(None).parse(i)?,
    };

    Ok((
        i,
        ClientAreas {
            icon_index,
            status: ClientAreaStatus::from(flags),
            hud_icon,
        },
    ))
}

fn cur_weapon(i: &[u8]) -> IResult<&[u8], CurWeapon> {
    all_consuming((le_u8.map(|v| v != 0), weapon, le_u8))
        .map(|(is_active, weapon, clip_ammo)| CurWeapon {
            is_active,
            weapon,
            clip_ammo,
        })
        .parse(i)
}

fn death_msg(i: &[u8]) -> IResult<&[u8], DeathMsg> {
    all_consuming((le_u8, le_u8, weapon))
        .map(
            |(killer_client_index, victim_client_index, weapon)| DeathMsg {
                killer_client_index,
                victim_client_index,
                weapon,
            },
        )
        .parse(i)
}

fn frags(i: &[u8]) -> IResult<&[u8], Frags> {
    all_consuming((le_u8, le_i16))
        .map(|(client_index, frags)| Frags {
            client_index,
            frags,
        })
        .parse(i)
}

fn game_rules(i: &[u8]) -> IResult<&[u8], GameRules> {
    all_consuming((le_u8, le_u8))
        .map(|(_unk1, _unk2)| GameRules { _unk1, _unk2 })
        .parse(i)
}

fn hand_signal(i: &[u8]) -> IResult<&[u8], HandSignal> {
    all_consuming((le_u8, le_u8))
        .map(|(client_index, animation_id)| HandSignal {
            client_index,
            animation_id,
        })
        .parse(i)
}

fn health(i: &[u8]) -> IResult<&[u8], Health> {
    all_consuming(le_u8).map(Health).parse(i)
}

fn hide_weapon(i: &[u8]) -> IResult<&[u8], HideWeapon> {
    all_consuming(le_u8)
        .map(|flags| HideWeapon { flags })
        .parse(i)
}

fn hltv(i: &[u8]) -> IResult<&[u8], Hltv> {
    all_consuming((le_u8, le_u8))
        .map(|(_unk1, _unk2)| Hltv {
            client_id: _unk1,
            flags: _unk2,
        })
        .parse(i)
}

fn hud_text(i: &[u8]) -> IResult<&[u8], HudText> {
    all_consuming((null_string, le_u8))
        .map(|(text, init_hud_style)| HudText {
            text,
            init_hud_style,
        })
        .parse(i)
}

fn init_hud(i: &[u8]) -> IResult<&[u8], InitHUD> {
    eof.map(|_| InitHUD {}).parse(i)
}

fn init_obj(i: &[u8]) -> IResult<&[u8], InitObj> {
    let objective = |i| -> IResult<&[u8], Objective> {
        (
            le_u16,
            le_u8,
            // opt does not consume if the parser fails, find a better way to do this
            alt((team.map(Some), tag("\x00").map(|_| None))),
            le_u8,
            le_u8,
            le_u8,
            le_u8,
            (le_i16, le_i16),
        )
            .map(
                |(
                    entity_index,
                    area_index,
                    team,
                    _unk1,
                    neutral_icon_index,
                    allies_icon_index,
                    axis_icon_index,
                    origin,
                )| Objective {
                    entity_index,
                    area_index,
                    team,
                    _unk1, // ! (spawnflags & 1)
                    neutral_icon_index,
                    allies_icon_index,
                    axis_icon_index,
                    origin,
                },
            )
            .parse(i)
    };

    all_consuming(length_count(le_u8, objective))
        .map(|objectives| InitObj { objectives })
        .parse(i)
}

fn motd(i: &[u8]) -> IResult<&[u8], Motd> {
    all_consuming((
        le_u8.map(|v| v != 0),
        many0(le_u8).map(|bytes| lossy(&bytes)),
    ))
    .map(|(is_terminal, text)| Motd { is_terminal, text })
    .parse(i)
}

fn obj_score(i: &[u8]) -> IResult<&[u8], ObjScore> {
    all_consuming((le_u8, le_i16))
        .map(|(client_index, score)| ObjScore {
            client_index,
            score,
        })
        .parse(i)
}

fn p_class(i: &[u8]) -> IResult<&[u8], PClass> {
    all_consuming((le_u8, class))
        .map(|(client_index, class)| PClass {
            client_index,
            class,
        })
        .parse(i)
}

fn p_status(i: &[u8]) -> IResult<&[u8], PStatus> {
    all_consuming((le_u8, le_u8))
        .map(|(client_index, status)| PStatus {
            client_index,
            status,
        })
        .parse(i)
}

fn p_team(i: &[u8]) -> IResult<&[u8], PTeam> {
    all_consuming((le_u8, team))
        .map(|(client_index, team)| PTeam { client_index, team })
        .parse(i)
}

fn players_in(i: &[u8]) -> IResult<&[u8], PlayersIn> {
    all_consuming((le_u8, team, le_u8, le_u8))
        .map(
            |(area_index, team, players_inside_area, required_players_to_capture)| PlayersIn {
                area_index,
                team,
                players_inside_area,
                required_players_to_capture,
            },
        )
        .parse(i)
}

fn reload_done(i: &[u8]) -> IResult<&[u8], ReloadDone> {
    eof.map(|_| ReloadDone {}).parse(i)
}

fn req_state(i: &[u8]) -> IResult<&[u8], ReqState> {
    eof.map(|_| ReqState {}).parse(i)
}

fn reset_hud(i: &[u8]) -> IResult<&[u8], ResetHUD> {
    eof.map(|_| ResetHUD {}).parse(i)
}

fn reset_sens(i: &[u8]) -> IResult<&[u8], ResetSens> {
    eof.map(|_| ResetSens {}).parse(i)
}

fn round_state(i: &[u8]) -> IResult<&[u8], RoundState> {
    all_consuming(le_u8)
        .map_res(|team_id| match team_id {
            0 => Ok(RoundState::Reset),
            1 => Ok(RoundState::Start),
            3 => Ok(RoundState::AlliesWin),
            4 => Ok(RoundState::AxisWin),
            5 => Ok(RoundState::Draw),
            _ => Err(()),
        })
        .parse(i)
}

fn say_text(i: &[u8]) -> IResult<&[u8], SayText> {
    all_consuming((le_u8, null_string))
        .map(|(client_index, text)| SayText { client_index, text })
        .parse(i)
}

fn scope(i: &[u8]) -> IResult<&[u8], Scope> {
    all_consuming(le_u8).map(|_| Scope {}).parse(i)
}

fn score_info(i: &[u8]) -> IResult<&[u8], ScoreInfo> {
    all_consuming((le_u8, le_i8, le_i8, le_i8, class, team, le_u8))
        .map(
            |(client_index, points, kills, deaths, class, team, _)| ScoreInfo {
                client_index,
                points,
                kills,
                deaths,
                class,
                team,
            },
        )
        .parse(i)
}

fn score_info_long(i: &[u8]) -> IResult<&[u8], ScoreInfoLong> {
    all_consuming((le_u8, le_i16, le_i16, le_i16, class, team, le_u8))
        .map(
            |(client_index, score, frags, deaths, class, team, _)| ScoreInfoLong {
                client_index,
                score,
                frags,
                deaths,
                class,
                team,
            },
        )
        .parse(i)
}

fn score_short(i: &[u8]) -> IResult<&[u8], ScoreShort> {
    all_consuming((le_u8, le_i16, le_i16, le_i16, le_u8))
        .map(|(client_index, score, kills, deaths, _)| ScoreShort {
            client_index,
            score,
            kills,
            deaths,
        })
        .parse(i)
}

fn screen_fade(i: &[u8]) -> IResult<&[u8], ScreenFade> {
    all_consuming((le_u16, le_u16, le_u16, (le_u8, le_u8, le_u8, le_u8)))
        .map(|(duration, hold_time, flags, (r, g, b, a))| ScreenFade {
            duration,
            hold_time,
            flags,
            color: (r, g, b, a),
        })
        .parse(i)
}

fn screen_shake(i: &[u8]) -> IResult<&[u8], ScreenShake> {
    all_consuming((
        le_u16.map(|a| a / 4096),
        le_u16
            .map(|a| a as f32 / 4096.)
            .map(Duration::from_secs_f32),
        le_u16.map(|a| a / 4096),
    ))
    .map(|(amplitude, duration, frequency)| ScreenShake {
        amplitude,
        duration,
        frequency,
    })
    .parse(i)
}

fn server_name(i: &[u8]) -> IResult<&[u8], ServerName> {
    wrapped_string(i, ServerName)
}

fn set_fov(i: &[u8]) -> IResult<&[u8], SetFOV> {
    all_consuming(le_u8).map(SetFOV).parse(i)
}

fn set_obj(i: &[u8]) -> IResult<&[u8], SetObj> {
    all_consuming((
        le_u8,
        alt((team.map(Some), tag("\x00").map(|_| None))),
        le_u8,
    ))
    .map(|(area_index, team, _)| SetObj { area_index, team })
    .parse(i)
}

fn spectator(i: &[u8]) -> IResult<&[u8], Spectator> {
    all_consuming((le_u8, le_u8.map(|v| v != 0)))
        .map(|(client_index, is_spectator)| Spectator {
            client_index,
            is_spectator,
        })
        .parse(i)
}

fn start_prog(i: &[u8]) -> IResult<&[u8], StartProg> {
    all_consuming((le_u8, team, le_u16.map(|v| Duration::from_secs(v as u64))))
        .map(|(area_index, team, cap_duration)| StartProg {
            area_index,
            team,
            cap_duration,
        })
        .parse(i)
}

fn status_value(i: &[u8]) -> IResult<&[u8], StatusValue> {
    all_consuming(le_u8).map(StatusValue).parse(i)
}

fn team_score(i: &[u8]) -> IResult<&[u8], TeamScore> {
    all_consuming((team, le_u16))
        .map(|(team, score)| TeamScore { team, score })
        .parse(i)
}

fn text_msg(i: &[u8]) -> IResult<&[u8], TextMsg> {
    let (i, text_msg) = all_consuming((
        le_u8,
        null_string,
        opt(null_string),
        opt(null_string),
        opt(null_string),
        opt(null_string),
    ))
    .map(|(destination, text, arg1, arg2, arg3, arg4)| TextMsg {
        destination,
        text,
        arg1,
        arg2,
        arg3,
        arg4,
    })
    .parse(i)?;

    Ok((i, text_msg))
}

fn time_left(i: &[u8]) -> IResult<&[u8], TimeLeft> {
    all_consuming(le_u16)
        .map(|x| Duration::from_secs(x as u64))
        .map(TimeLeft)
        .parse(i)
}

fn use_sound(i: &[u8]) -> IResult<&[u8], UseSound> {
    all_consuming(le_u8.map(|v| v != 0))
        .map(|is_entity_in_sphere| UseSound {
            is_entity_in_sphere,
        })
        .parse(i)
}

fn vgui_menu(i: &[u8]) -> IResult<&[u8], VGUIMenu> {
    context("VGUIMenu", fail()).parse(i)
}

fn voice_mask(i: &[u8]) -> IResult<&[u8], VoiceMask> {
    all_consuming((le_i32, le_i32))
        .map(|(audible_players, banned_players)| VoiceMask {
            audible_players,
            banned_players,
        })
        .parse(i)
}

fn wave_status(i: &[u8]) -> IResult<&[u8], WaveStatus> {
    all_consuming(le_u8).map(WaveStatus).parse(i)
}

fn wave_time(i: &[u8]) -> IResult<&[u8], WaveTime> {
    all_consuming(le_u8)
        .map(|seconds| {
            let duration = Duration::from_secs(seconds as u64);

            WaveTime(duration)
        })
        .parse(i)
}

fn weapon_list(i: &[u8]) -> IResult<&[u8], WeaponList> {
    all_consuming((
        ammo, le_u8, ammo, le_u8, le_u8, le_u8, weapon, le_u8, le_u8, le_u8,
    ))
    .map(
        |(
            primary_ammo,
            primary_ammo_max,
            secondary_ammo,
            secondary_ammo_max,
            slot,
            position_in_slot,
            weapon,
            _unk1,
            _unk2,
            clip_size,
        )| {
            WeaponList {
                primary_ammo,
                primary_ammo_max,
                secondary_ammo,
                secondary_ammo_max,
                slot,
                position_in_slot,
                weapon,
                _unk1,
                _unk2,
                clip_size,
            }
        },
    )
    .parse(i)
}

fn you_died(i: &[u8]) -> IResult<&[u8], YouDied> {
    all_consuming(take(1usize)).map(|_| YouDied {}).parse(i)
}

fn camera_view(i: &[u8]) -> IResult<&[u8], CameraView> {
    all_consuming(null_string)
        .map(|target_name| CameraView { target_name })
        .parse(i)
}

fn cur_marker(i: &[u8]) -> IResult<&[u8], CurMarker> {
    all_consuming(le_u8)
        .map(|marker_id| CurMarker { marker_id })
        .parse(i)
}

fn map_marker(i: &[u8]) -> IResult<&[u8], MapMarker> {
    all_consuming(take(6usize)).map(|_| MapMarker {}).parse(i)
}

fn object(i: &[u8]) -> IResult<&[u8], Object> {
    all_consuming(take(i.len())).map(|_| Object {}).parse(i)
}

fn p_shoot(i: &[u8]) -> IResult<&[u8], PShoot> {
    all_consuming(take(i.len())).map(|_| PShoot {}).parse(i)
}

fn show_menu(i: &[u8]) -> IResult<&[u8], ShowMenu> {
    all_consuming(take(i.len())).map(|_| ShowMenu {}).parse(i)
}

fn start_prog_f(i: &[u8]) -> IResult<&[u8], StartProgF> {
    // `try_`: a negative, NaN or huge f32 in a corrupt demo is a parse error,
    // not a panic (which aborts a release build, #225).
    let cap_duration = map_opt(le_f32, |s| Duration::try_from_secs_f32(s).ok());
    all_consuming((le_u8, team, cap_duration))
        .map(|(area_index, team, cap_duration)| StartProgF {
            area_index,
            team,
            cap_duration,
        })
        .parse(i)
}

fn timer_status(i: &[u8]) -> IResult<&[u8], TimerStatus> {
    all_consuming(take(3usize)).map(|_| TimerStatus {}).parse(i)
}

fn weather(i: &[u8]) -> IResult<&[u8], Weather> {
    all_consuming(take(2usize)).map(|_| Weather {}).parse(i)
}

fn ammo_pickup(i: &[u8]) -> IResult<&[u8], AmmoPickup> {
    all_consuming(take(i.len())).map(|_| AmmoPickup {}).parse(i)
}

fn weap_pickup(i: &[u8]) -> IResult<&[u8], WeapPickup> {
    all_consuming(take(i.len())).map(|_| WeapPickup {}).parse(i)
}
