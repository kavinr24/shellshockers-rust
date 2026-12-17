//! Live game world model.
//!
//! The world is built only from server packets. It keeps player rows, ammo,
//! items, shots, mode state and a short event feed. The game loop, terminal HUD
//! and JSON snapshot all read the same structure.

use crate::protocol::{self, AddPlayer, GameJoined, GameOptions, KotcState, Packet, Vec3};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

const MAX_FEED: usize = 24;
const MAX_SHOTS: usize = 48;
const MAX_EXPLOSIONS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponSpec {
    pub class_idx: u8,
    pub name: &'static str,
    pub capacity: u8,
    pub store_max: u8,
    pub pickup: u8,
}

pub const PRIMARY_WEAPONS: [WeaponSpec; 7] = [
    WeaponSpec {
        class_idx: 0,
        name: "EggK-47",
        capacity: 30,
        store_max: 240,
        pickup: 30,
    },
    WeaponSpec {
        class_idx: 1,
        name: "Scrambler",
        capacity: 2,
        store_max: 24,
        pickup: 8,
    },
    WeaponSpec {
        class_idx: 2,
        name: "Free Ranger",
        capacity: 15,
        store_max: 60,
        pickup: 15,
    },
    WeaponSpec {
        class_idx: 3,
        name: "Cluck 9mm",
        capacity: 15,
        store_max: 60,
        pickup: 15,
    },
    WeaponSpec {
        class_idx: 4,
        name: "RPEGG",
        capacity: 1,
        store_max: 3,
        pickup: 1,
    },
    WeaponSpec {
        class_idx: 5,
        name: "Whipper",
        capacity: 40,
        store_max: 200,
        pickup: 40,
    },
    WeaponSpec {
        class_idx: 6,
        name: "Crackshot",
        capacity: 1,
        store_max: 12,
        pickup: 4,
    },
];

pub const SECONDARY_WEAPON: WeaponSpec = WeaponSpec {
    class_idx: 3,
    name: "Cluck 9mm",
    capacity: 15,
    store_max: 60,
    pickup: 15,
};

pub fn primary_weapon(class_idx: u8) -> &'static WeaponSpec {
    &PRIMARY_WEAPONS[(class_idx as usize).min(PRIMARY_WEAPONS.len() - 1)]
}

pub fn game_mode_name(mode: u8) -> &'static str {
    match mode {
        0 => "FFA",
        1 => "Teams",
        2 => "Spatula",
        3 => "King of the Coop",
        _ => "Unknown",
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Ammo {
    pub rounds: u8,
    pub store: u8,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Player {
    pub id: u8,
    pub unique_id: String,
    pub name: String,
    pub safe_name: String,
    pub class_idx: u8,
    pub team: u8,
    pub primary_item: u16,
    pub secondary_item: u16,
    pub shell_color: u8,
    pub hat_item: u16,
    pub stamp_item: u16,
    pub stamp_x: i8,
    pub stamp_y: i8,
    pub grenade_item: u16,
    pub melee_item: u16,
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
    pub alive: bool,
    pub active_slot: u8,
    pub control_keys: u8,
    pub last_keymask: u8,
    pub climbing: bool,
    pub scale: u8,
    pub shell_streaks: u8,
    pub ammo: [Ammo; 2],
    pub grenades: u8,
    pub map_idx: u8,
    pub game_mode: u8,
}

impl Player {
    pub fn from_add_player(p: &AddPlayer) -> Self {
        let primary = primary_weapon(p.class_idx);
        Self {
            id: p.id,
            unique_id: p.unique_id.clone(),
            name: p.name.clone(),
            safe_name: p.safe_name.clone(),
            class_idx: p.class_idx,
            team: p.team,
            primary_item: p.primary,
            secondary_item: p.secondary,
            shell_color: p.shell_color,
            hat_item: p.hat,
            stamp_item: p.stamp,
            stamp_x: p.stamp_x,
            stamp_y: p.stamp_y,
            grenade_item: p.grenade,
            melee_item: p.melee,
            pos: p.pos,
            vel: p.vel,
            yaw: p.yaw,
            pitch: p.pitch,
            score: p.score,
            kills: p.kills,
            deaths: p.deaths,
            streak: p.streak,
            total_kills: p.total_kills,
            total_deaths: p.total_deaths,
            best_streak: p.best_streak,
            best_overall_streak: p.best_overall_streak,
            shield: p.shield,
            hp: p.hp,
            playing: p.playing,
            alive: p.playing && p.hp > 0,
            active_slot: p.weapon_idx,
            control_keys: p.control_keys,
            last_keymask: 0,
            climbing: false,
            scale: 100,
            shell_streaks: p.active_shell_streaks,
            ammo: [
                Ammo {
                    rounds: primary.capacity,
                    store: primary.store_max,
                },
                Ammo {
                    rounds: SECONDARY_WEAPON.capacity,
                    store: SECONDARY_WEAPON.store_max,
                },
            ],
            grenades: 3,
            map_idx: p.map_idx,
            game_mode: p.game_mode,
        }
    }

    pub fn display_name(&self) -> String {
        if self.name.is_empty() {
            format!("#{}", self.id)
        } else {
            self.name.clone()
        }
    }

    pub fn active_ammo(&self) -> &Ammo {
        &self.ammo[self.active_slot.min(1) as usize]
    }

    pub fn active_weapon_name(&self) -> &'static str {
        if self.active_slot == 0 {
            primary_weapon(self.class_idx).name
        } else {
            SECONDARY_WEAPON.name
        }
    }

    pub fn reload_capacity(&self, slot: u8) -> u8 {
        if slot == 0 {
            primary_weapon(self.class_idx).capacity
        } else {
            SECONDARY_WEAPON.capacity
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WorldItem {
    pub id: u16,
    pub kind: u8,
    pub pos: Vec3,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tracer {
    pub player_id: u8,
    pub origin: Vec3,
    pub dir: Vec3,
    #[serde(skip)]
    pub born: Option<Instant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExplosionEvent {
    pub item_type: u8,
    pub item: u16,
    pub pos: Vec3,
    pub damage: u8,
    pub radius: f32,
    #[serde(skip)]
    pub born: Option<Instant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedEntry {
    pub seq: u64,
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct JoinedInfo {
    pub player_id: u8,
    pub team: u8,
    pub game_mode: u8,
    pub map_idx: u8,
    pub player_limit: u8,
    pub is_owner: bool,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
pub struct PendingSwap {
    pub slot: u8,
    /// Acks to wait before treating the new slot as active (server applies swap
    /// between sync frames and does not echo our own swapWeapon).
    pub acks_left: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpatulaState {
    pub pos: Vec3,
    pub controlled_by: u8,
    pub controlled_by_team: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct World {
    pub me: Option<u8>,
    pub joined: Option<JoinedInfo>,
    pub players: BTreeMap<u8, Player>,
    pub items: BTreeMap<u16, WorldItem>,
    pub shots: VecDeque<Tracer>,
    pub explosions: VecDeque<ExplosionEvent>,
    pub feed: VecDeque<FeedEntry>,
    pub seq: u64,
    pub team1: u16,
    pub team2: u16,
    pub spatula: Option<SpatulaState>,
    pub kotc: Option<KotcState>,
    pub options: Option<GameOptions>,
    pub game_action: Option<u8>,
    pub local_server_state_idx: u8,
    pub balance: Option<u32>,
    pub local_hits_taken: u32,
    pub local_shots_seen: u32,
    #[serde(skip)]
    pub pending_swap: Option<PendingSwap>,
}

impl Default for World {
    fn default() -> Self {
        Self {
            me: None,
            joined: None,
            players: BTreeMap::new(),
            items: BTreeMap::new(),
            shots: VecDeque::new(),
            explosions: VecDeque::new(),
            feed: VecDeque::new(),
            seq: 0,
            team1: 0,
            team2: 0,
            spatula: None,
            kotc: None,
            options: None,
            game_action: None,
            local_server_state_idx: 0,
            balance: None,
            local_hits_taken: 0,
            local_shots_seen: 0,
            pending_swap: None,
        }
    }
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn local(&self) -> Option<&Player> {
        self.me.and_then(|id| self.players.get(&id))
    }

    pub fn local_mut(&mut self) -> Option<&mut Player> {
        self.me.and_then(|id| self.players.get_mut(&id))
    }

    pub fn local_alive(&self) -> bool {
        self.local().is_some_and(|p| p.alive && p.playing)
    }

    pub fn local_pos(&self) -> Vec3 {
        self.local().map(|p| p.pos).unwrap_or_default()
    }

    /// Record a locally sent swapWeapon. The active slot switches after two
    /// server acks, matching live server timing.
    pub fn request_local_swap(&mut self, slot: u8) {
        let slot = slot.min(1);
        if self.local().is_some_and(|p| p.active_slot == slot) {
            self.pending_swap = None;
            return;
        }
        self.pending_swap = Some(PendingSwap { slot, acks_left: 2 });
    }

    pub fn player_name(&self, id: u8) -> String {
        self.players
            .get(&id)
            .map(Player::display_name)
            .unwrap_or_else(|| format!("#{id}"))
    }

    pub fn game_mode(&self) -> Option<u8> {
        self.joined.as_ref().map(|j| j.game_mode)
    }

    pub fn map_idx(&self) -> Option<u8> {
        self.joined.as_ref().map(|j| j.map_idx)
    }

    pub fn map_info(&self) -> Option<&'static crate::maps::MapInfo> {
        self.map_idx().and_then(crate::maps::map_info)
    }

    pub fn push_feed(&mut self, kind: &str, text: impl Into<String>) {
        self.seq += 1;
        self.feed.push_back(FeedEntry {
            seq: self.seq,
            kind: kind.to_string(),
            text: text.into(),
        });
        while self.feed.len() > MAX_FEED {
            self.feed.pop_front();
        }
    }

    fn ensure_player(&mut self, id: u8) -> &mut Player {
        let me = self.me;
        let joined = self.joined.clone();
        self.players.entry(id).or_insert_with(|| {
            let mut player = Player::default();
            player.id = id;
            player.name = format!("#{id}");
            player.safe_name = player.name.clone();
            player.hp = 100;
            player.playing = id == me.unwrap_or(u8::MAX);
            player.alive = player.playing;
            player.scale = 100;
            player.ammo = [
                Ammo {
                    rounds: primary_weapon(0).capacity,
                    store: primary_weapon(0).store_max,
                },
                Ammo {
                    rounds: SECONDARY_WEAPON.capacity,
                    store: SECONDARY_WEAPON.store_max,
                },
            ];
            player.grenades = 3;
            if let Some(joined) = &joined {
                player.map_idx = joined.map_idx;
                player.game_mode = joined.game_mode;
                if id == joined.player_id {
                    player.team = joined.team;
                }
            }
            player
        })
    }

    /// Apply one decoded server packet to the world.
    pub fn apply(&mut self, packet: &Packet) {
        match packet {
            Packet::GameJoined(g) => self.apply_game_joined(g),
            Packet::AddPlayer(p) => self.apply_add_player(p),
            Packet::RemovePlayer { player_id } => {
                if let Some(player) = self.players.remove(player_id) {
                    self.push_feed("system", format!("{} left", player.display_name()));
                }
            }
            Packet::SpawnItem(s) => {
                self.items.insert(
                    s.id,
                    WorldItem {
                        id: s.id,
                        kind: s.kind,
                        pos: s.pos,
                    },
                );
            }
            Packet::CollectItem(c) => {
                self.items.remove(&c.id);
                let name = self.player_name(c.player_id);
                self.push_feed(
                    "item",
                    format!("{name} picked up item {} (kind {})", c.id, c.kind),
                );
            }
            Packet::Fire(f) => {
                self.shots.push_back(Tracer {
                    player_id: f.player_id,
                    origin: f.origin,
                    dir: f.dir,
                    born: Some(Instant::now()),
                });
                while self.shots.len() > MAX_SHOTS {
                    self.shots.pop_front();
                }
                if self.me == Some(f.player_id) {
                    self.local_shots_seen += 1;
                }
                if self.me != Some(f.player_id) {
                    if let Some(player) = self.players.get_mut(&f.player_id) {
                        let slot = player.active_slot.min(1) as usize;
                        player.ammo[slot].rounds = player.ammo[slot].rounds.saturating_sub(1);
                    }
                }
            }
            Packet::ThrowGrenade(g) => {
                if let Some(player) = self.players.get_mut(&g.player_id) {
                    player.grenades = player.grenades.saturating_sub(1);
                }
            }
            Packet::Melee { .. } => {}
            Packet::SwitchTeam { player_id, team } => {
                let name = self.player_name(*player_id);
                if let Some(player) = self.players.get_mut(player_id) {
                    player.team = *team;
                    player.streak = 0;
                }
                if self.me == Some(*player_id) {
                    if let Some(joined) = &mut self.joined {
                        joined.team = *team;
                    }
                }
                self.push_feed("system", format!("{name} switched to team {team}"));
            }
            Packet::SyncThem(s) => {
                let sample = &s.samples[2];
                let player = self.ensure_player(s.player_id);
                player.pos = s.pos;
                player.climbing = s.climbing;
                player.control_keys = sample.control_keys;
                player.last_keymask = sample.keymask;
                player.yaw = sample.yaw;
                player.pitch = sample.pitch;
                player.scale = sample.scale;
            }
            Packet::SyncMe(s) => {
                self.local_server_state_idx = s.server_state_idx;
                let mut activate_slot = None;
                if let Some(pending) = self.pending_swap.as_mut() {
                    pending.acks_left = pending.acks_left.saturating_sub(1);
                    if pending.acks_left == 0 {
                        activate_slot = Some(pending.slot.min(1));
                    }
                }
                if activate_slot.is_some() {
                    self.pending_swap = None;
                }
                let player = self.ensure_player(s.player_id);
                if let Some(slot) = activate_slot {
                    player.active_slot = slot;
                }
                let slot = player.active_slot.min(1) as usize;
                player.pos = s.pos;
                player.climbing = s.climbing;
                // The live ack reports rounds/store for the active weapon slot.
                player.ammo[slot].rounds = s.rounds;
                player.ammo[slot].store = s.store;
            }
            Packet::Die(d) => self.apply_die(d),
            Packet::HitThem { player_id, hp } => {
                if let Some(player) = self.players.get_mut(player_id) {
                    player.hp = *hp;
                    if *hp == 0 {
                        player.alive = false;
                    }
                }
            }
            Packet::HitMe { hp, .. } => {
                self.local_hits_taken += 1;
                if let Some(player) = self.local_mut() {
                    player.hp = *hp;
                    if *hp == 0 {
                        player.alive = false;
                        player.playing = false;
                    }
                }
            }
            Packet::HitMeHardBoiled(h) => {
                self.local_hits_taken += 1;
                if let Some(player) = self.local_mut() {
                    player.shield = h.shield;
                    player.hp = h.hp;
                }
            }
            Packet::Reload { player_id } => {
                if let Some(player) = self.players.get_mut(player_id) {
                    let slot = player.active_slot.min(1) as usize;
                    let capacity = player.reload_capacity(slot as u8);
                    let needed = capacity.saturating_sub(player.ammo[slot].rounds);
                    let loaded = needed.min(player.ammo[slot].store);
                    player.ammo[slot].rounds += loaded;
                    player.ammo[slot].store -= loaded;
                }
            }
            Packet::Respawn(r) => {
                let me = self.me;
                {
                    let player = self.ensure_player(r.player_id);
                    player.pos = r.pos;
                    player.climbing = false;
                    player.playing = true;
                    player.alive = true;
                    player.hp = 100;
                    player.shield = 0;
                    player.active_slot = 0;
                    player.ammo[0] = Ammo {
                        rounds: r.primary_rounds,
                        store: r.primary_store,
                    };
                    player.ammo[1] = Ammo {
                        rounds: r.secondary_rounds,
                        store: r.secondary_store,
                    };
                    player.grenades = r.grenades;
                    player.shell_streaks = 0;
                    player.scale = 100;
                    if me == Some(r.player_id) {
                        self.local_server_state_idx = 0;
                    }
                    if me == Some(r.player_id) {
                        self.pending_swap = None;
                    }
                }
                let name = self.player_name(r.player_id);
                self.push_feed(
                    "respawn",
                    format!(
                        "{name} respawned with {}/{} + {}/{} ammo",
                        r.primary_rounds, r.primary_store, r.secondary_rounds, r.secondary_store
                    ),
                );
            }
            Packet::MetaGameState(m) => {
                self.team1 = m.team1;
                self.team2 = m.team2;
                match self.game_mode() {
                    Some(2) => {
                        self.spatula = Some(SpatulaState {
                            pos: m.spatula_pos,
                            controlled_by: m.controlled_by,
                            controlled_by_team: m.controlled_by_team,
                        });
                    }
                    Some(3) => {
                        self.kotc = m.kotc;
                    }
                    _ => {}
                }
            }
            Packet::Explode(e) => {
                if e.item != 0 {
                    self.items.remove(&e.item);
                }
                self.explosions.push_back(ExplosionEvent {
                    item_type: e.item_type,
                    item: e.item,
                    pos: e.pos,
                    damage: e.damage,
                    radius: e.radius,
                    born: Some(Instant::now()),
                });
                while self.explosions.len() > MAX_EXPLOSIONS {
                    self.explosions.pop_front();
                }
                self.push_feed(
                    "explode",
                    format!(
                        "Explosion (type {}, damage {}) at ({:.1}, {:.1}, {:.1})",
                        e.item_type, e.damage, e.pos.x, e.pos.y, e.pos.z
                    ),
                );
            }
            Packet::ChangeCharacter(c) => {
                if self.me == Some(c.player_id) {
                    self.pending_swap = None;
                }
                if let Some(player) = self.players.get_mut(&c.player_id) {
                    let primary = primary_weapon(c.class_idx);
                    player.class_idx = c.class_idx;
                    player.primary_item = c.primary;
                    player.secondary_item = c.secondary;
                    player.shell_color = c.shell_color;
                    player.hat_item = c.hat;
                    player.stamp_item = c.stamp;
                    player.grenade_item = c.grenade;
                    player.melee_item = c.melee;
                    player.stamp_x = c.stamp_x;
                    player.stamp_y = c.stamp_y;
                    player.active_slot = 0;
                    player.ammo = [
                        Ammo {
                            rounds: primary.capacity,
                            store: primary.store_max,
                        },
                        Ammo {
                            rounds: SECONDARY_WEAPON.capacity,
                            store: SECONDARY_WEAPON.store_max,
                        },
                    ];
                }
            }
            Packet::SwapWeapon {
                player_id,
                weapon_idx,
            } => {
                if self.me == Some(*player_id) {
                    self.pending_swap = None;
                }
                if let Some(player) = self.players.get_mut(player_id) {
                    player.active_slot = (*weapon_idx).min(1);
                }
            }
            Packet::BeginShellStreak { player_id, streak } => {
                let mut text = None;
                if let Some(player) = self.players.get_mut(player_id) {
                    player.shell_streaks |= *streak;
                    match *streak {
                        1 => {
                            player.shield = 100;
                            text = Some("Hard Boiled shield");
                        }
                        4 => {
                            player.grenades = 3;
                            let primary = primary_weapon(player.class_idx);
                            player.ammo[0] = Ammo {
                                rounds: primary.capacity,
                                store: primary.store_max,
                            };
                            player.ammo[1] = Ammo {
                                rounds: SECONDARY_WEAPON.capacity,
                                store: SECONDARY_WEAPON.store_max,
                            };
                            text = Some("Restock refill");
                        }
                        8 => {
                            player.hp = (player.hp as u16 + 100).min(200) as u8;
                            text = Some("OverHeal");
                        }
                        32 => {
                            player.scale = 50;
                            text = Some("MiniEgg");
                        }
                        2 => text = Some("EggBreaker"),
                        16 => text = Some("DoubleEggs"),
                        _ => {}
                    }
                }
                if let Some(label) = text {
                    let name = self.player_name(*player_id);
                    self.push_feed("streak", format!("{name}: {label}"));
                }
            }
            Packet::EndShellStreak { player_id, streak } => {
                if let Some(player) = self.players.get_mut(player_id) {
                    player.shell_streaks &= !*streak;
                    if *streak == 32 {
                        player.scale = 100;
                    }
                }
            }
            Packet::Pause { player_id } => {
                let name = self.player_name(*player_id);
                self.push_feed("system", format!("{name} paused"));
            }
            Packet::RespawnDenied => {
                self.push_feed("system", "Respawn was denied");
            }
            Packet::GameAction { action } => {
                self.game_action = Some(*action);
                match *action {
                    1 => {
                        self.team1 = 0;
                        self.team2 = 0;
                        for player in self.players.values_mut() {
                            player.streak = 0;
                        }
                        self.push_feed("system", "Game reset");
                    }
                    2 => self.push_feed("system", "Game paused by server"),
                    other => self.push_feed("system", format!("Game action {other}")),
                }
            }
            Packet::Chat(c) => {
                let name = self.player_name(c.player_id);
                self.push_feed("chat", format!("{name}: {}", c.text));
            }
            Packet::GameOptions(g) => {
                self.options = Some(g.clone());
            }
            Packet::UpdateBalance { balance } => {
                self.balance = Some(*balance);
            }
            Packet::PlayerInfo { .. }
            | Packet::ChallengeCompleted { .. }
            | Packet::RequestGameOptions
            | Packet::EventModifier
            | Packet::MusicInfo(_)
            | Packet::Ping
            | Packet::Pong
            | Packet::ClientReady
            | Packet::KeepAlive
            | Packet::SocketReady
            | Packet::Marker(_) => {}
        }
    }

    fn apply_game_joined(&mut self, g: &GameJoined) {
        self.me = Some(g.player_id);
        self.joined = Some(JoinedInfo {
            player_id: g.player_id,
            team: g.team,
            game_mode: g.game_mode,
            map_idx: g.map_idx,
            player_limit: g.player_limit,
            is_owner: g.is_owner,
            is_private: g.is_private,
        });
        let map_name = crate::maps::map_info(g.map_idx)
            .map(|m| m.name)
            .unwrap_or("Unknown map");
        self.push_feed(
            "system",
            format!(
                "Joined {} on {} (#{})",
                game_mode_name(g.game_mode),
                map_name,
                g.map_idx
            ),
        );
    }

    fn apply_add_player(&mut self, p: &AddPlayer) {
        let mut player = Player::from_add_player(p);
        if let Some(joined) = &self.joined {
            if self.me.is_none() && joined.player_id == p.id {
                self.me = Some(p.id);
            }
        }
        // Keep the live model's own position rows if a duplicate addPlayer arrives.
        if let Some(old) = self.players.get(&p.id) {
            player.ammo = old.ammo.clone();
            player.grenades = old.grenades;
            player.active_slot = old.active_slot;
            player.alive = old.alive && player.playing;
            player.hp = old.hp;
        }
        self.players.insert(p.id, player);
        let name = self.player_name(p.id);
        self.push_feed("system", format!("{name} joined"));
    }

    fn apply_die(&mut self, d: &protocol::Die) {
        let killer_name = self.player_name(d.killer_id);
        let victim_name = self.player_name(d.killed_id);
        if d.killer_id != d.killed_id && d.killer_id != 255 {
            if let Some(killer) = self.players.get_mut(&d.killer_id) {
                killer.kills = killer.kills.saturating_add(1);
                killer.streak = killer.streak.saturating_add(1);
            }
        }
        if let Some(victim) = self.players.get_mut(&d.killed_id) {
            victim.playing = false;
            victim.alive = false;
            victim.hp = 0;
            victim.shield = 0;
            victim.deaths = victim.deaths.saturating_add(1);
            victim.streak = 0;
            victim.scale = 100;
            victim.shell_streaks = 0;
        }
        if d.killer_id == d.killed_id || d.killer_id == 255 {
            self.push_feed("kill", format!("{victim_name} died"));
        } else {
            self.push_feed(
                "kill",
                format!(
                    "{killer_name} eliminated {victim_name} (cause {})",
                    d.damage_cause
                ),
            );
        }
    }

    /// Pretty JSON snapshot for debugging, tests and external tools.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        ChangeCharacter, Chat, Die, Fire, Respawn, SpawnItem, SyncMe, SyncSample, SyncThem,
        ThrowGrenade,
    };

    fn add_player(id: u8, name: &str, class_idx: u8, team: u8) -> AddPlayer {
        AddPlayer {
            id,
            unique_id: format!("testplayer0000{id:02}"),
            name: name.to_string(),
            safe_name: name.to_string(),
            class_idx,
            team,
            primary: 3100,
            secondary: 3000,
            shell_color: 0,
            hat: 1004,
            stamp: 2004,
            stamp_x: 0,
            stamp_y: 0,
            grenade: 16000,
            melee: 15000,
            pos: Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            vel: Vec3::default(),
            yaw: 0.0,
            pitch: 0.0,
            score: 0,
            kills: 0,
            deaths: 0,
            streak: 0,
            total_kills: 0,
            total_deaths: 0,
            best_streak: 0,
            best_overall_streak: 0,
            shield: 0,
            hp: 100,
            playing: true,
            weapon_idx: 0,
            control_keys: 0,
            upgrade_product_id: 0,
            active_shell_streaks: 0,
            social: String::new(),
            hide_badge: 0,
            map_idx: 28,
            is_private: false,
            game_mode: 2,
        }
    }

    fn joined(me: u8, mode: u8) -> Packet {
        Packet::GameJoined(GameJoined {
            player_id: me,
            team: 1,
            game_mode: mode,
            map_idx: 28,
            player_limit: 18,
            is_owner: false,
            is_private: false,
            unused: 0,
        })
    }

    fn sample(keys: u8, yaw: f32) -> SyncSample {
        SyncSample {
            control_keys: keys,
            keymask: 0x70,
            yaw,
            pitch: 0.1,
            scale: 100,
        }
    }

    #[test]
    fn joins_and_tracks_players_ammo_and_position() {
        let mut world = World::new();
        world.apply(&joined(7, 2));
        world.apply(&Packet::AddPlayer(add_player(7, "Tester", 0, 1)));
        world.apply(&Packet::AddPlayer(add_player(3, "Enemy", 1, 2)));
        assert_eq!(world.me, Some(7));
        assert_eq!(world.players.len(), 2);
        assert_eq!(world.local().unwrap().name, "Tester");
        assert_eq!(
            world.local().unwrap().ammo[0],
            Ammo {
                rounds: 30,
                store: 240
            }
        );
        assert_eq!(world.team1, 0);

        world.apply(&Packet::Respawn(Respawn {
            player_id: 7,
            seed: 42,
            pos: Vec3 {
                x: 6.5,
                y: 3.0,
                z: 9.5,
            },
            primary_rounds: 24,
            primary_store: 200,
            secondary_rounds: 15,
            secondary_store: 60,
            grenades: 2,
        }));
        assert!(world.local_alive());
        assert_eq!(world.local().unwrap().pos.z, 9.5);
        assert_eq!(
            world.local().unwrap().ammo[0],
            Ammo {
                rounds: 24,
                store: 200
            }
        );

        world.apply(&Packet::SyncMe(SyncMe {
            player_id: 7,
            local_state_idx: 6,
            server_state_idx: 210,
            pos: Vec3 {
                x: 6.5,
                y: 3.0,
                z: 9.26,
            },
            climbing: false,
            rounds: 23,
            store: 200,
        }));
        assert_eq!(world.local_server_state_idx, 210);
        assert!((world.local_pos().z - 9.26).abs() < 0.001);
        assert_eq!(world.local().unwrap().ammo[0].rounds, 23);

        let samples = [sample(1, 0.0), sample(1, 0.0), sample(1, 0.5)];
        world.apply(&Packet::SyncThem(SyncThem {
            player_id: 3,
            pos: Vec3 {
                x: 8.0,
                y: 4.0,
                z: 10.0,
            },
            climbing: true,
            samples,
        }));
        let enemy = &world.players[&3];
        assert_eq!(enemy.pos.x, 8.0);
        assert!(enemy.climbing);
        assert!((enemy.yaw - 0.5).abs() < 0.001);
        assert_eq!(enemy.control_keys, 1);
        assert_eq!(enemy.last_keymask, 0x70);
    }

    #[test]
    fn tracks_reload_swap_combat_streaks_and_feed() {
        let mut world = World::new();
        world.apply(&joined(0, 2));
        world.apply(&Packet::AddPlayer(add_player(0, "Hero", 0, 1)));
        world.apply(&Packet::AddPlayer(add_player(1, "Rival", 0, 2)));
        world.apply(&Packet::Respawn(Respawn {
            player_id: 0,
            seed: 0,
            pos: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            primary_rounds: 2,
            primary_store: 240,
            secondary_rounds: 15,
            secondary_store: 60,
            grenades: 3,
        }));

        world.apply(&Packet::Reload { player_id: 0 });
        assert_eq!(
            world.local().unwrap().ammo[0],
            Ammo {
                rounds: 30,
                store: 212
            }
        );

        world.apply(&Packet::SwapWeapon {
            player_id: 0,
            weapon_idx: 1,
        });
        assert_eq!(world.local().unwrap().active_slot, 1);
        world.apply(&Packet::Fire(Fire {
            player_id: 0,
            origin: Vec3::default(),
            dir: Vec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
        }));
        // Local ammo is driven by server SyncMe/Reload, not local Fire broadcasts.
        assert_eq!(world.local().unwrap().ammo[1].rounds, 15);
        assert_eq!(world.local_shots_seen, 1);

        world.apply(&Packet::SwapWeapon {
            player_id: 1,
            weapon_idx: 0,
        });
        world.apply(&Packet::Fire(Fire {
            player_id: 1,
            origin: Vec3::default(),
            dir: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        }));
        assert_eq!(world.players[&1].ammo[0].rounds, 29);

        world.apply(&Packet::Die(Die {
            killed_id: 1,
            killer_id: 0,
            a: 0,
            b: 0,
            damage_cause: 1,
        }));
        assert_eq!(world.players[&1].deaths, 1);
        assert!(!world.players[&1].alive);
        assert_eq!(world.local().unwrap().kills, 1);
        assert_eq!(world.local().unwrap().streak, 1);

        world.apply(&Packet::BeginShellStreak {
            player_id: 0,
            streak: 8,
        });
        assert_eq!(world.local().unwrap().hp, 200);
        assert_eq!(world.local().unwrap().shell_streaks & 8, 8);
        world.apply(&Packet::EndShellStreak {
            player_id: 0,
            streak: 8,
        });
        assert_eq!(world.local().unwrap().shell_streaks & 8, 0);

        world.apply(&Packet::BeginShellStreak {
            player_id: 0,
            streak: 32,
        });
        assert_eq!(world.local().unwrap().scale, 50);
        world.apply(&Packet::EndShellStreak {
            player_id: 0,
            streak: 32,
        });
        assert_eq!(world.local().unwrap().scale, 100);

        world.apply(&Packet::Chat(Chat {
            player_id: 1,
            flags: 0,
            text: "gg".to_string(),
        }));
        assert!(world.feed.iter().any(|line| line.text == "Rival: gg"));
        assert!(world.feed.iter().any(|line| line.kind == "kill"));
    }

    #[test]
    fn tracks_items_meta_spatula_and_change_character() {
        let mut world = World::new();
        world.apply(&joined(2, 2));
        world.apply(&Packet::AddPlayer(add_player(2, "Spat", 0, 2)));
        world.apply(&Packet::SpawnItem(SpawnItem {
            id: 75,
            kind: 0,
            pos: Vec3 {
                x: 12.5,
                y: 4.0,
                z: 24.5,
            },
        }));
        assert_eq!(world.items.len(), 1);
        world.apply(&Packet::MetaGameState(crate::protocol::MetaGameState {
            team1: 3,
            team2: 5,
            spatula_pos: Vec3 {
                x: 1.5,
                y: 4.0,
                z: 5.5,
            },
            controlled_by: 2,
            controlled_by_team: 2,
            kotc: None,
        }));
        assert_eq!(world.team1, 3);
        assert_eq!(world.team2, 5);
        assert_eq!(world.spatula.as_ref().unwrap().controlled_by, 2);

        world.apply(&Packet::ChangeCharacter(ChangeCharacter {
            player_id: 2,
            class_idx: 6,
            primary: 4500,
            secondary: 3000,
            shell_color: 3,
            hat: 1004,
            stamp: 2004,
            grenade: 16000,
            melee: 15000,
            stamp_x: 1,
            stamp_y: -1,
        }));
        assert_eq!(world.local().unwrap().class_idx, 6);
        assert_eq!(world.local().unwrap().active_weapon_name(), "Crackshot");
        assert_eq!(
            world.local().unwrap().ammo[0],
            Ammo {
                rounds: 1,
                store: 12
            }
        );

        world.apply(&Packet::CollectItem(crate::protocol::CollectItem {
            player_id: 2,
            kind: 1,
            apply_to_weapon: 0,
            id: 75,
        }));
        assert!(world.items.is_empty());

        world.apply(&Packet::ThrowGrenade(ThrowGrenade {
            player_id: 2,
            origin: Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            velocity: Vec3 {
                x: 0.1,
                y: 0.2,
                z: 0.3,
            },
        }));
        assert_eq!(world.local().unwrap().grenades, 2);
    }

    #[test]
    fn local_swap_switches_active_slot_after_two_acks() {
        let mut world = World::new();
        world.apply(&joined(7, 2));
        world.apply(&Packet::AddPlayer(add_player(7, "Swap", 0, 1)));
        world.apply(&Packet::Respawn(Respawn {
            player_id: 7,
            seed: 0,
            pos: Vec3::default(),
            primary_rounds: 18,
            primary_store: 240,
            secondary_rounds: 15,
            secondary_store: 60,
            grenades: 0,
        }));
        world.request_local_swap(1);
        assert_eq!(world.local().unwrap().active_slot, 0);

        // First ack still describes the old slot (primary 8/240).
        world.apply(&Packet::SyncMe(SyncMe {
            player_id: 7,
            local_state_idx: 3,
            server_state_idx: 20,
            pos: Vec3::default(),
            climbing: false,
            rounds: 8,
            store: 240,
        }));
        assert_eq!(world.local().unwrap().active_slot, 0);
        assert_eq!(
            world.local().unwrap().ammo[0],
            Ammo {
                rounds: 8,
                store: 240
            }
        );

        // Second ack describes the new slot (secondary 12/60).
        world.apply(&Packet::SyncMe(SyncMe {
            player_id: 7,
            local_state_idx: 6,
            server_state_idx: 30,
            pos: Vec3::default(),
            climbing: false,
            rounds: 12,
            store: 60,
        }));
        let local = world.local().unwrap();
        assert_eq!(local.active_slot, 1);
        assert_eq!(
            local.ammo[0],
            Ammo {
                rounds: 8,
                store: 240
            }
        );
        assert_eq!(
            local.ammo[1],
            Ammo {
                rounds: 12,
                store: 60
            }
        );
    }

    #[test]
    fn snapshot_is_valid_json_with_players_and_feed() {
        let mut world = World::new();
        world.apply(&joined(4, 1));
        world.apply(&Packet::AddPlayer(add_player(4, "Snap", 0, 1)));
        let json = world.to_json();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["me"], 4);
        assert_eq!(parsed["players"]["4"]["name"], "Snap");
        assert_eq!(parsed["joined"]["game_mode"], 1);
        assert!(parsed["feed"].as_array().is_some());
    }
}
