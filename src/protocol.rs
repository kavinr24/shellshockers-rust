#![allow(dead_code)] // decoded packet structs mirror the full wire layout
//! Shell Shockers game-socket protocol: opcodes, packet layouts and stacked-frame decoding.
//!
//! Layouts were verified against live traffic and the client's own `shellshock.js`.
//! See `shell-rust-obsidian/10 Architecture/Network Protocol.md`.

use anyhow::{Result, anyhow, bail};

use crate::buffer::Reader;

macro_rules! define_comm_codes {
    ($($name:ident = $value:expr => $label:literal),+ $(,)?) => {
        /// Game-socket opcode (`CommCode` in the client).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub enum CommCode {
            $($name = $value),+
        }

        impl CommCode {
            pub fn from_u8(value: u8) -> Option<Self> {
                match value {
                    $($value => Some(Self::$name),)+
                    _ => None,
                }
            }

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$name => $label),+
                }
            }
        }
    };
}

define_comm_codes! {
    SwapWeapon = 0 => "swapWeapon",
    JoinGame = 1 => "joinGame",
    RefreshGameState = 2 => "refreshGameState",
    SpawnItem = 3 => "spawnItem",
    ObserveGame = 4 => "observeGame",
    Ping = 5 => "ping",
    BootPlayer = 6 => "bootPlayer",
    BanPlayer = 7 => "banPlayer",
    LoginRequired = 8 => "loginRequired",
    GameLocked = 9 => "gameLocked",
    ReportPlayer = 10 => "reportPlayer",
    Banned = 11 => "banned",
    CreatePrivateGame = 12 => "createPrivateGame",
    SwitchTeam = 13 => "switchTeam",
    ChangeCharacter = 14 => "changeCharacter",
    Pause = 15 => "pause",
    GameOptions = 16 => "gameOptions",
    GameAction = 17 => "gameAction",
    RequestGameOptions = 18 => "requestGameOptions",
    GameJoined = 19 => "gameJoined",
    SocketReady = 20 => "socketReady",
    AddPlayer = 21 => "addPlayer",
    RemovePlayer = 22 => "removePlayer",
    Fire = 23 => "fire",
    Melee = 24 => "melee",
    ThrowGrenade = 25 => "throwGrenade",
    Info = 26 => "info",
    EventModifier = 27 => "eventModifier",
    HitThem = 28 => "hitThem",
    HitMe = 29 => "hitMe",
    CollectItem = 30 => "collectItem",
    ChlgPlayerRerollInGame = 31 => "chlgPlayerRerollInGame",
    PlayerInGameReward = 32 => "playerInGameReward",
    PlayerRewards = 33 => "playerRewards",
    Chat = 34 => "chat",
    SyncThem = 35 => "syncThem",
    SyncAmmo = 36 => "syncAmmo",
    Die = 37 => "die",
    BeginShellStreak = 38 => "beginShellStreak",
    EndShellStreak = 39 => "endShellStreak",
    StartReload = 40 => "startReload",
    Announcement = 41 => "announcement",
    UpdateBalance = 42 => "updateBalance",
    Reload = 43 => "reload",
    Respawn = 44 => "respawn",
    RespawnDenied = 45 => "respawnDenied",
    Pong = 46 => "pong",
    ClientReady = 47 => "clientReady",
    RequestRespawn = 48 => "requestRespawn",
    JoinPublicGame = 49 => "joinPublicGame",
    JoinPrivateGame = 50 => "joinPrivateGame",
    SwitchTeamFail = 51 => "switchTeamFail",
    ExpireUpgrade = 52 => "expireUpgrade",
    MetaGameState = 53 => "metaGameState",
    SyncMe = 54 => "syncMe",
    Explode = 55 => "explode",
    KeepAlive = 56 => "keepAlive",
    MusicInfo = 57 => "musicInfo",
    HitMeHardBoiled = 58 => "hitMeHardBoiled",
    PlayerInfo = 59 => "playerInfo",
    ChallengeCompleted = 60 => "challengeCompleted",
    EggOrgGameStats = 61 => "eggOrgGameStats",
    NameChecked = 62 => "nameChecked",
    FriendRequestByUniqueId = 63 => "friendRequestByUniqueId",
}

/// Live 1.2 servers put this byte in front of some `addPlayer` records (code 62 in the JS enum).
pub const ADD_PLAYER_MARKER: u8 = 0x3e;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct GameJoined {
    pub player_id: u8,
    pub team: u8,
    pub game_mode: u8,
    pub map_idx: u8,
    pub player_limit: u8,
    pub is_owner: bool,
    pub is_private: bool,
    pub unused: u8,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AddPlayer {
    pub id: u8,
    pub unique_id: String,
    pub name: String,
    pub safe_name: String,
    pub class_idx: u8,
    pub team: u8,
    pub primary: u16,
    pub secondary: u16,
    pub shell_color: u8,
    pub hat: u16,
    pub stamp: u16,
    pub stamp_x: i8,
    pub stamp_y: i8,
    pub grenade: u16,
    pub melee: u16,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub score: u32,
    pub kills: u16,
    pub deaths: u16,
    pub streak: u16,
    pub total_kills: u32,
    pub total_deaths: u32,
    pub best_streak: u16,
    pub best_overall_streak: u16,
    pub shield: u8,
    pub hp: u8,
    pub playing: bool,
    pub weapon_idx: u8,
    pub control_keys: u8,
    pub upgrade_product_id: u8,
    pub active_shell_streaks: u8,
    pub social: String,
    pub hide_badge: u8,
    pub map_idx: u8,
    pub is_private: bool,
    pub game_mode: u8,
}

#[derive(Debug, Clone)]
pub struct SpawnItem {
    pub id: u16,
    pub kind: u8,
    pub pos: Vec3,
}

#[derive(Debug, Clone)]
pub struct Fire {
    pub player_id: u8,
    pub origin: Vec3,
    pub dir: Vec3,
}

#[derive(Debug, Clone)]
pub struct ThrowGrenade {
    pub player_id: u8,
    pub origin: Vec3,
    pub dir: Vec3,
}

#[derive(Debug, Clone, Copy)]
pub struct SyncSample {
    pub control_keys: u8,
    /// Live 1.2 XOR keymask paired with `control_keys` (W=0x70, S=0x90, A=0x09, D=0x07).
    pub keymask: u8,
    pub yaw: f32,
    pub pitch: f32,
    pub scale: u8,
}

#[derive(Debug, Clone)]
pub struct SyncThem {
    pub player_id: u8,
    pub pos: Vec3,
    pub climbing: bool,
    pub samples: [SyncSample; 3],
}

#[derive(Debug, Clone)]
pub struct SyncMe {
    pub player_id: u8,
    pub a: u8,
    pub server_state_idx: u8,
    pub pos: Vec3,
    pub climbing: bool,
    pub b: u8,
    pub c: u8,
}

#[derive(Debug, Clone)]
pub struct Die {
    pub killed_id: u8,
    pub killer_id: u8,
    pub a: u8,
    pub b: u8,
    pub damage_cause: u8,
}

#[derive(Debug, Clone)]
pub struct Respawn {
    pub player_id: u8,
    pub seed: u16,
    pub pos: Vec3,
    pub primary_rounds: u8,
    pub primary_store: u8,
    pub secondary_rounds: u8,
    pub secondary_store: u8,
    pub grenades: u8,
}

#[derive(Debug, Clone)]
pub struct MetaGameState {
    pub team1: u16,
    pub team2: u16,
    pub spatula_pos: Vec3,
    pub controlled_by: u8,
    pub controlled_by_team: u8,
    pub extra: u8,
}

#[derive(Debug, Clone)]
pub struct Explode {
    pub item_type: u8,
    pub item: u16,
    pub pos: Vec3,
    pub damage: u8,
    pub radius: f32,
}

#[derive(Debug, Clone)]
pub struct CollectItem {
    pub player_id: u8,
    pub kind: u8,
    pub apply_to_weapon: u8,
    pub id: u16,
}

#[derive(Debug, Clone)]
pub struct ChangeCharacter {
    pub player_id: u8,
    pub weapon_idx: u8,
    pub primary: u16,
    pub secondary: u16,
    pub shell_color: u8,
    pub hat: u16,
    pub stamp: u16,
    pub grenade: u16,
    pub melee: u16,
    pub stamp_x: i8,
    pub stamp_y: i8,
}

#[derive(Debug, Clone)]
pub struct Chat {
    pub player_id: u8,
    pub flags: u8,
    pub text: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct GameOptions {
    pub gravity: u8,
    pub damage: u8,
    pub health_regen: u8,
    pub flags: u8,
    pub weapons_disabled: [u8; 7],
}

#[derive(Debug, Clone)]
pub enum Packet {
    /// Zero-payload marker byte (live 1.2 uses `0x3e` before some `addPlayer` records).
    Marker(u8),
    SocketReady,
    GameJoined(GameJoined),
    AddPlayer(AddPlayer),
    RemovePlayer {
        player_id: u8,
    },
    SwapWeapon {
        player_id: u8,
        weapon_idx: u8,
    },
    SpawnItem(SpawnItem),
    Fire(Fire),
    HitThem {
        player_id: u8,
        hp: u8,
    },
    HitMe {
        hp: u8,
        dx: f32,
        dz: f32,
    },
    ThrowGrenade(ThrowGrenade),
    SyncThem(SyncThem),
    SyncMe(SyncMe),
    Die(Die),
    Reload {
        player_id: u8,
    },
    Respawn(Respawn),
    MetaGameState(MetaGameState),
    Explode(Explode),
    CollectItem(CollectItem),
    ChangeCharacter(ChangeCharacter),
    Pause {
        player_id: u8,
    },
    RespawnDenied,
    GameAction {
        action: u8,
    },
    Chat(Chat),
    GameOptions(GameOptions),
    MusicInfo(String),
    Ping,
    EventModifier,
    ClientReady,
    Pong,
    KeepAlive,
    PlayerInfo {
        player_id: u8,
        db_id: String,
        ip: String,
    },
    ChallengeCompleted {
        player_id: u8,
        challenge_id: u8,
    },
}

#[derive(Debug, Clone)]
pub struct DecodeError {
    pub offset: usize,
    pub code: u8,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct DecodeOutcome {
    pub packets: Vec<Packet>,
    pub error: Option<DecodeError>,
}

/// Stateful decoder for server binary frames.
#[derive(Debug, Default)]
pub struct Decoder {
    game_mode: Option<u8>,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn game_mode(&self) -> Option<u8> {
        self.game_mode
    }

    /// Decode one WebSocket binary frame. Stops at the first unknown/broken
    /// packet and reports it in `error`; packets before it are still returned.
    pub fn decode_frame(&mut self, data: &[u8]) -> DecodeOutcome {
        let mut reader = Reader::new(data);
        let mut packets = Vec::new();
        let mut error = None;

        while !reader.is_empty() {
            let offset = reader.pos();
            let code = match reader.u8() {
                Ok(c) => c,
                Err(e) => {
                    error = Some(DecodeError {
                        offset,
                        code: 0,
                        message: e.to_string(),
                    });
                    break;
                }
            };

            // `0x3e` is a zero-byte marker in live 1.2 traffic (seen before addPlayer).
            if code == ADD_PLAYER_MARKER {
                packets.push(Packet::Marker(code));
                continue;
            }

            let Some(kind) = CommCode::from_u8(code) else {
                error = Some(DecodeError {
                    offset,
                    code,
                    message: format!("unknown opcode {code}"),
                });
                break;
            };

            let parsed = decode_one(kind, &mut reader, self.game_mode);

            match parsed {
                Ok(packet) => {
                    if let Packet::GameJoined(joined) = &packet {
                        self.game_mode = Some(joined.game_mode);
                    }
                    packets.push(packet);
                }
                Err(e) => {
                    error = Some(DecodeError {
                        offset,
                        code,
                        message: e.to_string(),
                    });
                    break;
                }
            }
        }

        DecodeOutcome { packets, error }
    }
}

fn decode_one(kind: CommCode, r: &mut Reader, game_mode: Option<u8>) -> Result<Packet> {
    match kind {
        CommCode::SocketReady => Ok(Packet::SocketReady),
        CommCode::SwapWeapon => {
            let player_id = r.u8()?;
            let weapon_idx = r.u8()?;
            Ok(Packet::SwapWeapon {
                player_id,
                weapon_idx,
            })
        }
        CommCode::GameJoined => parse_game_joined(r),
        CommCode::AddPlayer => parse_add_player(r),
        CommCode::RemovePlayer => r.u8().map(|player_id| Packet::RemovePlayer { player_id }),
        CommCode::SpawnItem => parse_spawn_item(r),
        CommCode::Fire => parse_fire(r),
        CommCode::ThrowGrenade => parse_throw_grenade(r),
        CommCode::HitThem => {
            let player_id = r.u8()?;
            let hp = r.u8()?;
            Ok(Packet::HitThem { player_id, hp })
        }
        CommCode::HitMe => {
            let hp = r.u8()?;
            let dx = r.float()?;
            let dz = r.float()?;
            Ok(Packet::HitMe { hp, dx, dz })
        }
        CommCode::SyncThem => parse_sync_them(r),
        CommCode::SyncMe => parse_sync_me(r),
        CommCode::Die => parse_die(r),
        CommCode::Reload => r.u8().map(|player_id| Packet::Reload { player_id }),
        CommCode::Respawn => parse_respawn(r),
        CommCode::MetaGameState => parse_meta_game_state(r, game_mode),
        CommCode::Explode => parse_explode(r),
        CommCode::CollectItem => parse_collect_item(r),
        CommCode::ChangeCharacter => parse_change_character(r),
        CommCode::Pause => r.u8().map(|player_id| Packet::Pause { player_id }),
        CommCode::RespawnDenied => Ok(Packet::RespawnDenied),
        CommCode::GameAction => r.u8().map(|action| Packet::GameAction { action }),
        CommCode::Chat => parse_chat(r),
        CommCode::GameOptions => parse_game_options(r),
        CommCode::MusicInfo => r.long_string().map(Packet::MusicInfo),
        CommCode::Ping => Ok(Packet::Ping),
        CommCode::EventModifier => Ok(Packet::EventModifier),
        CommCode::ClientReady => Ok(Packet::ClientReady),
        CommCode::Pong => Ok(Packet::Pong),
        CommCode::KeepAlive => Ok(Packet::KeepAlive),
        CommCode::PlayerInfo => {
            let player_id = r.u8()?;
            let db_id = r.string()?;
            let ip = r.string()?;
            Ok(Packet::PlayerInfo {
                player_id,
                db_id,
                ip,
            })
        }
        CommCode::ChallengeCompleted => {
            let player_id = r.u8()?;
            let challenge_id = r.u8()?;
            Ok(Packet::ChallengeCompleted {
                player_id,
                challenge_id,
            })
        }
        other => Err(anyhow!(
            "no decoder for opcode {} ({})",
            kind as u8,
            other.name()
        )),
    }
}

fn parse_game_joined(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::GameJoined(GameJoined {
        player_id: r.u8()?,
        team: r.u8()?,
        game_mode: r.u8()?,
        map_idx: r.u8()?,
        player_limit: r.u8()?,
        is_owner: r.u8()? != 0,
        is_private: r.u8()? != 0,
        unused: r.u8()?,
    }))
}

fn parse_vec3(r: &mut Reader) -> Result<Vec3> {
    Ok(Vec3 {
        x: r.float()?,
        y: r.float()?,
        z: r.float()?,
    })
}

fn parse_add_player(r: &mut Reader) -> Result<Packet> {
    let id = r.u8()?;
    let unique_id = r.string()?;
    let name = r.string()?;
    let safe_name = r.string()?;
    let class_idx = r.u8()?;
    let team = r.u8()?;
    let primary = r.u16()?;
    let secondary = r.u16()?;
    let shell_color = r.u8()?;
    let hat = r.u16()?;
    let stamp = r.u16()?;
    let stamp_x = r.i8()?;
    let stamp_y = r.i8()?;
    let grenade = r.u16()?;
    let melee = r.u16()?;
    let pos = parse_vec3(r)?;
    let vel = parse_vec3(r)?;
    let yaw = r.rad_u()?;
    let pitch = r.rad()?;
    let score = r.u32()?;
    let kills = r.u16()?;
    let deaths = r.u16()?;
    let streak = r.u16()?;
    let total_kills = r.u32()?;
    let total_deaths = r.u32()?;
    let best_streak = r.u16()?;
    let best_overall_streak = r.u16()?;
    let shield = r.u8()?;
    let hp = r.u8()?;
    let playing = r.u8()? != 0;
    let weapon_idx = r.u8()?;
    let control_keys = r.u8()?;
    let upgrade_product_id = r.u8()?;
    let active_shell_streaks = r.u8()?;
    let social = r.long_string()?;
    let hide_badge = r.u8()?;
    let map_idx = r.u8()?;
    let is_private = r.u8()? != 0;
    let game_mode = r.u8()?;

    Ok(Packet::AddPlayer(AddPlayer {
        id,
        unique_id,
        name,
        safe_name,
        class_idx,
        team,
        primary,
        secondary,
        shell_color,
        hat,
        stamp,
        stamp_x,
        stamp_y,
        grenade,
        melee,
        pos,
        vel,
        yaw,
        pitch,
        score,
        kills,
        deaths,
        streak,
        total_kills,
        total_deaths,
        best_streak,
        best_overall_streak,
        shield,
        hp,
        playing,
        weapon_idx,
        control_keys,
        upgrade_product_id,
        active_shell_streaks,
        social,
        hide_badge,
        map_idx,
        is_private,
        game_mode,
    }))
}

fn parse_spawn_item(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::SpawnItem(SpawnItem {
        id: r.u16()?,
        kind: r.u8()?,
        pos: parse_vec3(r)?,
    }))
}

fn parse_fire(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::Fire(Fire {
        player_id: r.u8()?,
        origin: parse_vec3(r)?,
        dir: parse_vec3(r)?,
    }))
}

fn parse_throw_grenade(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::ThrowGrenade(ThrowGrenade {
        player_id: r.u8()?,
        origin: parse_vec3(r)?,
        dir: parse_vec3(r)?,
    }))
}

fn parse_sync_them(r: &mut Reader) -> Result<Packet> {
    let player_id = r.u8()?;
    let pos = parse_vec3(r)?;
    let climbing = r.u8()? != 0;
    let mut samples = [SyncSample {
        control_keys: 0,
        keymask: 0,
        yaw: 0.0,
        pitch: 0.0,
        scale: 0,
    }; 3];
    for sample in &mut samples {
        *sample = SyncSample {
            control_keys: r.u8()?,
            keymask: r.u8()?,
            yaw: r.rad_u()?,
            pitch: r.rad()?,
            scale: r.u8()?,
        };
    }
    Ok(Packet::SyncThem(SyncThem {
        player_id,
        pos,
        climbing,
        samples,
    }))
}

fn parse_sync_me(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::SyncMe(SyncMe {
        player_id: r.u8()?,
        a: r.u8()?,
        server_state_idx: r.u8()?,
        pos: parse_vec3(r)?,
        climbing: r.u8()? != 0,
        b: r.u8()?,
        c: r.u8()?,
    }))
}

fn parse_die(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::Die(Die {
        killed_id: r.u8()?,
        killer_id: r.u8()?,
        a: r.u8()?,
        b: r.u8()?,
        damage_cause: r.u8()?,
    }))
}

fn parse_respawn(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::Respawn(Respawn {
        player_id: r.u8()?,
        seed: r.u16()?,
        pos: parse_vec3(r)?,
        primary_rounds: r.u8()?,
        primary_store: r.u8()?,
        secondary_rounds: r.u8()?,
        secondary_store: r.u8()?,
        grenades: r.u8()?,
    }))
}

fn parse_meta_game_state(r: &mut Reader, game_mode: Option<u8>) -> Result<Packet> {
    match game_mode {
        // Spatula (2): live 1.2 sends one extra trailing byte that older clients do not consume.
        Some(2) => {
            let team1 = r.u16()?;
            let team2 = r.u16()?;
            let spatula_pos = parse_vec3(r)?;
            let controlled_by = r.u8()?;
            let controlled_by_team = r.u8()?;
            let extra = r.u8()?;
            Ok(Packet::MetaGameState(MetaGameState {
                team1,
                team2,
                spatula_pos,
                controlled_by,
                controlled_by_team,
                extra,
            }))
        }
        other => bail!("unsupported metaGameState layout for game mode {other:?}"),
    }
}

fn parse_explode(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::Explode(Explode {
        item_type: r.u8()?,
        item: r.u16()?,
        pos: parse_vec3(r)?,
        damage: r.u8()?,
        radius: r.float()?,
    }))
}

fn parse_collect_item(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::CollectItem(CollectItem {
        player_id: r.u8()?,
        kind: r.u8()?,
        apply_to_weapon: r.u8()?,
        id: r.u16()?,
    }))
}

fn parse_change_character(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::ChangeCharacter(ChangeCharacter {
        player_id: r.u8()?,
        weapon_idx: r.u8()?,
        primary: r.u16()?,
        secondary: r.u16()?,
        shell_color: r.u8()?,
        hat: r.u16()?,
        stamp: r.u16()?,
        grenade: r.u16()?,
        melee: r.u16()?,
        stamp_x: r.i8()?,
        stamp_y: r.i8()?,
    }))
}

fn parse_chat(r: &mut Reader) -> Result<Packet> {
    Ok(Packet::Chat(Chat {
        player_id: r.u8()?,
        flags: r.u8()?,
        text: r.string()?,
    }))
}

fn parse_game_options(r: &mut Reader) -> Result<Packet> {
    let gravity = r.u8()?;
    let damage = r.u8()?;
    let health_regen = r.u8()?;
    let flags = r.u8()?;
    let mut weapons_disabled = [0u8; 7];
    for slot in &mut weapons_disabled {
        *slot = r.u8()?;
    }
    Ok(Packet::GameOptions(GameOptions {
        gravity,
        damage,
        health_regen,
        flags,
        weapons_disabled,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Writer;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect()
    }

    #[test]
    fn decodes_game_joined_and_remembers_mode() {
        let frame = hex("13 0e 02 02 40 12 00 00 00");
        let mut decoder = Decoder::new();
        let out = decoder.decode_frame(&frame);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 1);
        match &out.packets[0] {
            Packet::GameJoined(g) => {
                assert_eq!(g.player_id, 14);
                assert_eq!(g.team, 2);
                assert_eq!(g.game_mode, 2);
                assert_eq!(g.map_idx, 64);
                assert_eq!(g.player_limit, 18);
                assert!(!g.is_owner);
                assert!(!g.is_private);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        assert_eq!(decoder.game_mode(), Some(2));
    }

    #[test]
    fn decodes_live_sync_them_fixture() {
        let frame = hex("23 08 f7 03 00 04 6f 16 00 a8 07 9b 6d 0a 99 63 64 \
             a8 07 cf 8d 0a 99 63 64 a4 09 cf 8d 0a 99 63 64");
        assert_eq!(frame.len(), 33);
        let mut decoder = Decoder::new();
        let out = decoder.decode_frame(&frame);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        match &out.packets[0] {
            Packet::SyncThem(s) => {
                assert_eq!(s.player_id, 8);
                assert!((s.pos.x - 3.96484375).abs() < 0.001);
                assert!((s.pos.y - 4.0).abs() < 0.001);
                assert!((s.pos.z - 22.43359375).abs() < 0.001);
                assert!(!s.climbing);
                assert_eq!(s.samples.len(), 3);
                assert_eq!(s.samples[0].control_keys, 0xa8);
                assert_eq!(s.samples[0].keymask, 0x07);
                assert!((s.samples[0].yaw - 0.325885).abs() < 0.001);
                assert!((s.samples[0].pitch + 0.029166).abs() < 0.001);
                assert_eq!(s.samples[0].scale, 0x64);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn decodes_stacked_frame_with_marker_add_player_and_spawn_item() {
        // Build an addPlayer payload matching the live layout.
        let mut add = Writer::new();
        add.u8(AddPlayerMarkerHelper::ID);
        add.string("dnq6z6oje7aa15pi");
        add.string("BlzLaw");
        add.string("YolkCaptain1");
        add.u8(0); // class
        add.u8(2); // team
        add.u16(3100); // primary
        add.u16(3000); // secondary
        add.u8(0); // color
        add.u16(1004); // hat
        add.u16(2004); // stamp
        add.i8(1);
        add.i8(-1);
        add.u16(16000); // grenade
        add.u16(15000); // melee
        add.float(9.5);
        add.float(4.25);
        add.float(22.5);
        add.float(0.0);
        add.float(0.0);
        add.float(0.0);
        add.rad_u(1.5);
        add.rad(0.25);
        add.u32(0);
        add.u16(0);
        add.u16(0);
        add.u16(0);
        add.u32(0);
        add.u32(0);
        add.u16(0);
        add.u16(0);
        add.u8(0); // shield
        add.u8(94); // hp
        add.u8(1); // playing
        add.u8(0); // weapon idx
        add.u8(9); // control keys
        add.u8(0);
        add.u8(0);
        add.long_string("null");
        add.u8(0); // hideBadge
        add.u8(64); // map idx
        add.u8(0); // private
        add.u8(2); // mode

        let mut frame = Vec::new();
        frame.extend_from_slice(&hex("13 0e 02 02 40 12 00 00 00")); // gameJoined
        frame.push(ADD_PLAYER_MARKER);
        frame.push(CommCode::AddPlayer as u8);
        frame.extend(add.into_bytes());
        // spawnItem code 3, id 75, type 0, x 12.5, y 4.0977, z 24.5
        frame.extend_from_slice(&hex("03 4b 00 00 80 0c 19 04 80 18"));

        let mut decoder = Decoder::new();
        let out = decoder.decode_frame(&frame);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 4);
        assert!(matches!(out.packets[0], Packet::GameJoined(_)));
        assert!(matches!(out.packets[1], Packet::Marker(0x3e)));
        match &out.packets[2] {
            Packet::AddPlayer(p) => {
                assert_eq!(p.id, 0);
                assert_eq!(p.unique_id, "dnq6z6oje7aa15pi");
                assert_eq!(p.name, "BlzLaw");
                assert_eq!(p.safe_name, "YolkCaptain1");
                assert_eq!(p.team, 2);
                assert_eq!(p.primary, 3100);
                assert_eq!(p.hat, 1004);
                assert_eq!(p.stamp_x, 1);
                assert_eq!(p.stamp_y, -1);
                assert_eq!(p.hp, 94);
                assert!(p.playing);
                assert_eq!(p.map_idx, 64);
                assert_eq!(p.game_mode, 2);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        match &out.packets[3] {
            Packet::SpawnItem(s) => {
                assert_eq!(s.id, 75);
                assert!((s.pos.x - 12.5).abs() < 0.001);
                assert!((s.pos.z - 24.5).abs() < 0.001);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    struct AddPlayerMarkerHelper;
    impl AddPlayerMarkerHelper {
        const ID: u8 = 0;
    }

    #[test]
    fn decodes_swap_weapon_and_challenge_completed() {
        let out = Decoder::new().decode_frame(&hex("00 09 01 3c 07 04"));
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 2);
        match &out.packets[0] {
            Packet::SwapWeapon {
                player_id,
                weapon_idx,
            } => {
                assert_eq!(*player_id, 9);
                assert_eq!(*weapon_idx, 1);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        match &out.packets[1] {
            Packet::ChallengeCompleted {
                player_id,
                challenge_id,
            } => {
                assert_eq!(*player_id, 7);
                assert_eq!(*challenge_id, 4);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn unknown_opcode_keeps_earlier_packets_and_reports_error() {
        let mut decoder = Decoder::new();
        let out = decoder.decode_frame(&[0x05, 0xfa, 0x00]);
        assert_eq!(out.packets.len(), 1);
        assert!(matches!(out.packets[0], Packet::Ping));
        let err = out.error.expect("should report unknown opcode");
        assert_eq!(err.code, 0xfa);
        assert_eq!(err.offset, 1);
    }

    #[test]
    fn decodes_live_meta_game_state_spatula() {
        let mut decoder = Decoder::new();
        let joined = decoder.decode_frame(&hex("13 0e 02 02 40 12 00 00 00"));
        assert!(joined.error.is_none());
        let out = decoder.decode_frame(&hex("35 02 00 02 00 0c 01 fe 04 bb 05 ff ff 2f"));
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        match &out.packets[0] {
            Packet::MetaGameState(m) => {
                assert_eq!(m.team1, 2);
                assert_eq!(m.team2, 2);
                assert!((m.spatula_pos.x - 1.046875).abs() < 0.001);
                assert_eq!(m.controlled_by, 255);
                assert_eq!(m.controlled_by_team, 255);
                assert_eq!(m.extra, 0x2f);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }
}
