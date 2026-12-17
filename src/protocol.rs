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

#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn distance(self, other: Vec3) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    pub fn horizontal_distance(self, other: Vec3) -> f32 {
        let dx = self.x - other.x;
        let dz = self.z - other.z;
        (dx * dx + dz * dz).sqrt()
    }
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
    pub velocity: Vec3,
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
    /// Echo of the local state index the server is acknowledging.
    pub local_state_idx: u8,
    pub server_state_idx: u8,
    pub pos: Vec3,
    pub climbing: bool,
    /// Primary weapon rounds in the magazine (live 1.2 `SyncMeOut.rounds`).
    pub rounds: u8,
    /// Primary weapon reserve ammo (live 1.2 `SyncMeOut.store`).
    pub store: u8,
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

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct KotcState {
    pub stage: u8,
    pub zone_idx: u8,
    pub team_capturing: u8,
    pub capture_progress: u16,
    pub num_capturing: u8,
}

#[derive(Debug, Clone)]
pub struct MetaGameState {
    pub team1: u16,
    pub team2: u16,
    pub spatula_pos: Vec3,
    pub controlled_by: u8,
    pub controlled_by_team: u8,
    /// King of the Coop capture state, present only in KOTC games.
    pub kotc: Option<KotcState>,
}

#[derive(Debug, Clone)]
pub struct HitMeHardBoiled {
    pub shield: u8,
    pub hp: u8,
    pub dx: f32,
    pub dz: f32,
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
    /// Character/loadout class index (0..6), called `selectedGun` in the client.
    pub class_idx: u8,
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
#[derive(Debug, Clone, serde::Serialize)]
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
    Melee {
        player_id: u8,
    },
    SwitchTeam {
        player_id: u8,
        team: u8,
    },
    SyncThem(SyncThem),
    SyncMe(SyncMe),
    Die(Die),
    BeginShellStreak {
        player_id: u8,
        streak: u8,
    },
    EndShellStreak {
        player_id: u8,
        streak: u8,
    },
    Reload {
        player_id: u8,
    },
    UpdateBalance {
        balance: u32,
    },
    HitMeHardBoiled(HitMeHardBoiled),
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
    /// Server asks the private-game owner to send its `gameOptions`.
    RequestGameOptions,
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
        CommCode::Melee => r.u8().map(|player_id| Packet::Melee { player_id }),
        CommCode::SwitchTeam => {
            let player_id = r.u8()?;
            let team = r.u8()?;
            Ok(Packet::SwitchTeam { player_id, team })
        }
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
        CommCode::BeginShellStreak => {
            let player_id = r.u8()?;
            let streak = r.u8()?;
            Ok(Packet::BeginShellStreak { player_id, streak })
        }
        CommCode::EndShellStreak => {
            let player_id = r.u8()?;
            let streak = r.u8()?;
            Ok(Packet::EndShellStreak { player_id, streak })
        }
        CommCode::Reload => r.u8().map(|player_id| Packet::Reload { player_id }),
        CommCode::UpdateBalance => r.u32().map(|balance| Packet::UpdateBalance { balance }),
        CommCode::HitMeHardBoiled => {
            let shield = r.u8()?;
            let hp = r.u8()?;
            let dx = r.float()?;
            let dz = r.float()?;
            Ok(Packet::HitMeHardBoiled(HitMeHardBoiled {
                shield,
                hp,
                dx,
                dz,
            }))
        }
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
        CommCode::RequestGameOptions => Ok(Packet::RequestGameOptions),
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
        velocity: parse_vec3(r)?,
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
        local_state_idx: r.u8()?,
        server_state_idx: r.u8()?,
        pos: parse_vec3(r)?,
        climbing: r.u8()? != 0,
        rounds: r.u8()?,
        store: r.u8()?,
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
        // FFA: the older client does not read any fields from this packet.
        Some(0) => Ok(Packet::MetaGameState(MetaGameState {
            team1: 0,
            team2: 0,
            spatula_pos: Vec3::default(),
            controlled_by: 0,
            controlled_by_team: 0,
            kotc: None,
        })),
        // Teams: two u16 team scores.
        Some(1) => Ok(Packet::MetaGameState(MetaGameState {
            team1: r.u16()?,
            team2: r.u16()?,
            spatula_pos: Vec3::default(),
            controlled_by: 0,
            controlled_by_team: 0,
            kotc: None,
        })),
        // Spatula (2): team scores + spatula position + carrier ids (12 payload bytes).
        // Live frames are 13 or 14 bytes total: some have a following 0x2f packet.
        Some(2) => {
            let team1 = r.u16()?;
            let team2 = r.u16()?;
            let spatula_pos = parse_vec3(r)?;
            let controlled_by = r.u8()?;
            let controlled_by_team = r.u8()?;
            Ok(Packet::MetaGameState(MetaGameState {
                team1,
                team2,
                spatula_pos,
                controlled_by,
                controlled_by_team,
                kotc: None,
            }))
        }
        // King of the Coop: capture state + two team scores (older 1.x layout).
        Some(3) => {
            let kotc = KotcState {
                stage: r.u8()?,
                zone_idx: r.u8()?,
                team_capturing: r.u8()?,
                capture_progress: r.u16()?,
                num_capturing: r.u8()?,
            };
            Ok(Packet::MetaGameState(MetaGameState {
                team1: r.u8()? as u16,
                team2: r.u8()? as u16,
                spatula_pos: Vec3::default(),
                controlled_by: 0,
                controlled_by_team: 0,
                kotc: Some(kotc),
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
        class_idx: r.u8()?,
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
    fn decodes_request_game_options_as_single_byte_packet() {
        let mut decoder = Decoder::new();
        let out = decoder.decode_frame(&[0x12, 0x05]);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 2);
        assert!(matches!(out.packets[0], Packet::RequestGameOptions));
        assert!(matches!(out.packets[1], Packet::Ping));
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
        // 12-byte Spatula payload followed by a lone 0x2f (clientReady) byte.
        let out = decoder.decode_frame(&hex("35 02 00 02 00 0c 01 fe 04 bb 05 ff ff 2f"));
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 2);
        match &out.packets[0] {
            Packet::MetaGameState(m) => {
                assert_eq!(m.team1, 2);
                assert_eq!(m.team2, 2);
                assert!((m.spatula_pos.x - 1.046875).abs() < 0.001);
                assert_eq!(m.controlled_by, 255);
                assert_eq!(m.controlled_by_team, 255);
                assert!(m.kotc.is_none());
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        assert!(matches!(out.packets[1], Packet::ClientReady));

        // Live 1.2 also sends the same payload without the trailing 0x2f byte.
        let out = decoder.decode_frame(&hex("35 03 00 00 00 2e 09 00 02 6e 09 01 02"));
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 1);
        match &out.packets[0] {
            Packet::MetaGameState(m) => {
                assert_eq!(m.team1, 3);
                assert_eq!(m.team2, 0);
                assert_eq!(m.controlled_by, 1);
                assert_eq!(m.controlled_by_team, 2);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn decodes_live_sync_me_ack_with_rounds_and_store() {
        let frame = hex("36 09 00 c4 80 12 00 04 80 03 00 1e f0");
        assert_eq!(frame.len(), 13);
        let out = Decoder::new().decode_frame(&frame);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        match &out.packets[0] {
            Packet::SyncMe(s) => {
                assert_eq!(s.player_id, 9);
                assert_eq!(s.local_state_idx, 0);
                assert_eq!(s.server_state_idx, 196);
                assert!((s.pos.x - 18.5).abs() < 0.001);
                assert!((s.pos.y - 4.0).abs() < 0.001);
                assert!((s.pos.z - 3.5).abs() < 0.001);
                assert!(!s.climbing);
                assert_eq!(s.rounds, 30);
                assert_eq!(s.store, 240);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn decodes_live_melee_grenade_streak_and_balance_packets() {
        let mut decoder = Decoder::new();
        let mut frame = Vec::new();
        frame.extend_from_slice(&hex("18 0e")); // melee player 14
        frame.extend_from_slice(&hex("19 00 fc 07 36 03 37 11 4a 00 f8 ff ef ff")); // grenade
        frame.extend_from_slice(&hex("26 01 08")); // beginShellStreak player 1 streak 8
        frame.extend_from_slice(&hex("27 0f 01")); // endShellStreak player 15 streak 1
        frame.extend_from_slice(&hex("2a 78 56 34 12")); // updateBalance 5000000000? 0x12345678
        let out = decoder.decode_frame(&frame);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 5);
        assert!(matches!(out.packets[0], Packet::Melee { player_id: 14 }));
        match &out.packets[1] {
            Packet::ThrowGrenade(g) => {
                assert_eq!(g.player_id, 0);
                assert!((g.origin.x - 7.984375).abs() < 0.001);
                assert!((g.origin.z - 17.214844).abs() < 0.001);
                assert!((g.velocity.x - 0.2890625).abs() < 0.001);
                assert!((g.velocity.z + 0.06640625).abs() < 0.001);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        assert!(matches!(
            out.packets[2],
            Packet::BeginShellStreak {
                player_id: 1,
                streak: 8
            }
        ));
        assert!(matches!(
            out.packets[3],
            Packet::EndShellStreak {
                player_id: 15,
                streak: 1
            }
        ));
        assert!(matches!(
            out.packets[4],
            Packet::UpdateBalance {
                balance: 0x1234_5678
            }
        ));
    }

    #[test]
    fn decodes_live_swap_team_chat_pause_and_hardboiled() {
        let mut decoder = Decoder::new();
        let mut frame = Vec::new();
        frame.extend_from_slice(&hex("00 05 01")); // swapWeapon player 5 weapon 1
        frame.extend_from_slice(&hex("0d 05 02")); // switchTeam player 5 team 2
        frame.extend_from_slice(&hex("0f 07")); // pause player 7
        let mut chat = Writer::new();
        chat.u8(CommCode::Chat as u8);
        chat.u8(12);
        chat.u8(12);
        chat.string("turn off stat");
        frame.extend_from_slice(&chat.into_bytes());
        frame.extend_from_slice(&hex("3a 64 5a 80 00 00 00")); // hitMeHardBoiled shield 100, hp 90, dx 0.5, dz 0.0
        let out = decoder.decode_frame(&frame);
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        assert_eq!(out.packets.len(), 5);
        assert!(matches!(
            out.packets[0],
            Packet::SwapWeapon {
                player_id: 5,
                weapon_idx: 1
            }
        ));
        assert!(matches!(
            out.packets[1],
            Packet::SwitchTeam {
                player_id: 5,
                team: 2
            }
        ));
        assert!(matches!(out.packets[2], Packet::Pause { player_id: 7 }));
        match &out.packets[3] {
            Packet::Chat(c) => {
                assert_eq!(c.player_id, 12);
                assert_eq!(c.flags, 12);
                assert_eq!(c.text, "turn off stat");
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        match &out.packets[4] {
            Packet::HitMeHardBoiled(h) => {
                assert_eq!(h.shield, 100);
                assert_eq!(h.hp, 90);
                assert!((h.dx - 0.5).abs() < 0.001);
                assert!(h.dz.abs() < 0.001);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn decodes_team_and_kotc_meta_states() {
        let mut decoder = Decoder::new();
        let joined_teams = hex("13 01 01 01 10 12 00 00 00");
        assert!(decoder.decode_frame(&joined_teams).error.is_none());
        let out = decoder.decode_frame(&hex("35 05 00 03 00"));
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        match &out.packets[0] {
            Packet::MetaGameState(m) => {
                assert_eq!(m.team1, 5);
                assert_eq!(m.team2, 3);
                assert!(m.kotc.is_none());
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        let mut decoder = Decoder::new();
        let joined_kotc = hex("13 02 02 03 10 12 00 00 00");
        assert!(decoder.decode_frame(&joined_kotc).error.is_none());
        // stage 2, zone 1, teamCapturing 2, progress 1500 (0x05dc), numCapturing 3, scores 4 and 5
        let out = decoder.decode_frame(&hex("35 02 01 02 dc 05 03 04 05"));
        assert!(out.error.is_none(), "unexpected error: {:?}", out.error);
        match &out.packets[0] {
            Packet::MetaGameState(m) => {
                let k = m.kotc.expect("kotc state");
                assert_eq!(k.stage, 2);
                assert_eq!(k.zone_idx, 1);
                assert_eq!(k.team_capturing, 2);
                assert_eq!(k.capture_progress, 1500);
                assert_eq!(k.num_capturing, 3);
                assert_eq!(m.team1, 4);
                assert_eq!(m.team2, 5);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }
}
