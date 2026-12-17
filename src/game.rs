//! Game server connection: binary handshake, ping loop, packet decoding and logging.

use crate::assets;
use crate::buffer::Writer;
use crate::collision::CollisionGrid;
use crate::control::{self, KEY_FORWARD, OutgoingSample};
use crate::live::{LiveStats, SharedLive};
use crate::input::{ImmediateAction, PlayerInput};
use crate::matchmaker::{GameFound, connect};
use crate::prediction::LocalPredictor;
use crate::protocol::{CommCode, Decoder, Packet};
use crate::script::ScriptRunner;
use crate::session::Session;
use crate::terminal::{self, ChatState, TerminalUi};
use crate::world::World;
use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

pub(crate) static LOGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

macro_rules! glog {
    ($($arg:tt)*) => {
        if crate::game::LOGGING.load(std::sync::atomic::Ordering::Relaxed) {
            println!($($arg)*);
        }
    };
}

macro_rules! gelog {
    ($($arg:tt)*) => {
        if crate::game::LOGGING.load(std::sync::atomic::Ordering::Relaxed) {
            eprintln!($($arg)*);
        }
    };
}

pub struct GameRunOptions {
    pub player_name: String,
    pub class_idx: u8,
    pub hide_badge: bool,
    /// Run time limit; None keeps playing until the user quits or the socket closes.
    pub duration: Option<Duration>,
    /// Interactive terminal mode: keyboard, HUD, radar, chat.
    pub play: bool,
    /// Respawn and send live `syncMe` movement packets.
    pub control: bool,
    /// Hold forward (`W`) while alive.
    pub move_forward: bool,
    pub yaw: f64,
    pub pitch: f64,
    pub dump_state: Option<PathBuf>,
    /// Timed input script; implies manual respawn control.
    pub script: Option<String>,
    /// Optional keepAlive send interval.
    pub keepalive: Option<Duration>,
    /// Present in 3D mode: shared world/input with the window.
    pub live: Option<SharedLive>,
    /// Cache folder for fetched map assets (manifest + map.glb).
    pub map_cache_dir: PathBuf,
}

#[derive(Debug, Default)]
pub struct GameStats {
    pub frames_received: u64,
    pub bytes_received: u64,
    pub packets_decoded: u64,
    pub players_seen: u64,
    pub sync_them: u64,
    pub fire: u64,
    pub hits: u64,
    pub deaths: u64,
    pub respawns: u64,
    pub chat: u64,
    pub spawn_items: u64,
    pub collects: u64,
    pub explosions: u64,
    pub grenades: u64,
    pub reloads: u64,
    pub pings: u64,
    pub sync_sent: u64,
    pub actions_sent: u64,
    pub keepalives_sent: u64,
    pub prediction_snaps: u64,
    pub last_prediction_error: f32,
    pub decode_errors: u64,
    pub last_rtt_ms: Option<u128>,
}

/// Build the wire frame and a short log label for a queued action.
pub fn action_frame(action: &ImmediateAction) -> (Vec<u8>, String) {
    match action {
        ImmediateAction::Respawn => (
            control::build_request_respawn(),
            "requestRespawn".to_string(),
        ),
        ImmediateAction::SwapWeapon(idx) => (
            control::build_swap_weapon(*idx),
            format!("swapWeapon({idx})"),
        ),
        ImmediateAction::Reload => (control::build_reload(), "reload".to_string()),
        ImmediateAction::ThrowGrenade(power) => (
            control::build_throw_grenade(*power),
            format!("throwGrenade(power={power:.2})"),
        ),
        ImmediateAction::Melee => (control::build_melee(), "melee".to_string()),
        ImmediateAction::Chat(text) => (control::build_chat(text), format!("chat({text:?})")),
        ImmediateAction::SwitchTeam => (control::build_switch_team(), "switchTeam".to_string()),
        ImmediateAction::Pause => (control::build_pause(), "pause".to_string()),
        ImmediateAction::ChangeCharacter(idx) => (
            control::build_change_character(*idx),
            format!("changeCharacter({idx})"),
        ),
        ImmediateAction::KeepAlive => (control::build_keep_alive(), "keepAlive".to_string()),
    }
}

pub fn game_url(found: &GameFound) -> String {
    let host = if found.subdomain.contains('.') {
        found.subdomain.clone()
    } else {
        format!("{}.shellshock.io", found.subdomain)
    };
    format!("wss://{host}/game/{}", found.id)
}

/// Browser share link for a live game (`<root>#<game id>`).
pub fn game_share_link(found: &GameFound) -> String {
    format!("https://shellshock.io/#{}", found.id)
}

/// Build the binary `joinGame` packet sent right after `socketReady`.
pub fn build_join_packet(
    found: &GameFound,
    session: &Session,
    player_name: &str,
    class_idx: u8,
    hide_badge: bool,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(CommCode::JoinGame as u8);
    w.string(&found.uuid);
    w.u8(u8::from(hide_badge));
    w.u8(class_idx);
    w.string(player_name);
    w.i32(session.session as i32);
    w.string(&session.session_id);
    w.string(&session.firebase_id);
    w.into_bytes()
}

pub async fn run_game(
    found: &GameFound,
    session: &Session,
    opts: GameRunOptions,
) -> Result<GameStats> {
    let play = opts.play;
    let live = opts.live.clone();
    let live3d = live.is_some();
    LOGGING.store(!(play || live3d), std::sync::atomic::Ordering::Relaxed);
    let mut term = if play {
        Some(TerminalUi::enter()?)
    } else {
        None
    };
    let mut chat = ChatState::default();
    let url = game_url(found);
    glog!("[game] connecting {url}");
    if let Some(shared) = &live {
        shared.lock().status = "Connecting to game server...".to_string();
    }
    let mut ws = tokio::time::timeout(Duration::from_secs(15), connect(&url))
        .await
        .context("timed out connecting to the game server")??;
    if let Some(shared) = &live {
        shared.lock().status = "Connected, joining game...".to_string();
    }

    let mut decoder = Decoder::new();
    let mut world = World::new();
    let mut stats = GameStats::default();
    let mut script = opts
        .script
        .as_deref()
        .map(ScriptRunner::parse)
        .transpose()?;
    let manual_respawn = script.is_some();
    if let Some(runner) = &script {
        glog!(
            "[game] loaded input script with {} steps",
            runner.remaining_steps()
        );
    }
    let mut input = PlayerInput::new(opts.yaw, opts.pitch);
    if opts.move_forward && script.is_none() {
        input.set_key(KEY_FORWARD, true);
    }
    let mut predictor = LocalPredictor::default();
    let mut players: HashMap<u8, String> = HashMap::new();
    let mut warned_codes: HashSet<u8> = HashSet::new();
    let mut join_sent = false;
    let mut joined = false;
    let mut ping_sent_at: Option<Instant> = None;
    let mut my_player_id: Option<u8> = None;
    let mut coords_key: Option<u16> = None;
    let mut alive = false;
    let mut local_state_idx: u8 = 0;
    let mut last_server_state_idx: u8 = 0;
    let mut pending_samples: Vec<OutgoingSample> = Vec::with_capacity(3);
    let mut last_respawn_request: Option<Instant> = None;
    let mut self_sync_logs: u64 = 0;
    let mut ack_logs: u64 = 0;
    let mut quit = false;

    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await; // consume the immediate first tick
    let mut sync_tick = tokio::time::interval(Duration::from_nanos(33_333_333));
    // Burst catches up late ticks so the average send rate stays 30 Hz and the
    // server sees the same movement speed as the render-thread prediction.
    sync_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    sync_tick.tick().await; // consume the immediate first tick
    let mut keepalive_tick =
        tokio::time::interval(opts.keepalive.unwrap_or(Duration::from_secs(15)));
    keepalive_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive_tick.tick().await; // consume the immediate first tick
    let mut ui_tick = tokio::time::interval(Duration::from_millis(16));
    ui_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ui_tick.tick().await; // consume the immediate first tick
    let deadline = opts.duration;
    let sleep = async move {
        match deadline {
            Some(duration) => tokio::time::sleep(duration).await,
            None => std::future::pending::<()>().await,
        }
    };
    tokio::pin!(sleep);
    let run_start = Instant::now();

    loop {
        tokio::select! {
            _ = &mut sleep => {
                glog!("[game] run duration reached, closing socket");
                let _ = ws.close(None).await;
                break;
            }
            _ = ui_tick.tick(), if play || live.is_some() => {
                if play {
                    if terminal::poll_terminal(&mut input, &mut chat, &mut world)? {
                        quit = true;
                    }
                    if quit {
                        let _ = ws.close(None).await;
                        break;
                    }
                    if let Some(ui) = term.as_mut() {
                        let hint = if joined && world.local_alive() {
                            "Enter = chat.  Hold J to fire.  Arrow keys look around."
                        } else {
                            ""
                        };
                        ui.draw_game(
                            &world,
                            &input,
                            &stats,
                            &predictor,
                            joined,
                            &chat,
                            hint,
                        )?;
                    }
                }
                if let Some(shared) = &live {
                    let requested_quit = {
                        let mut view = shared.lock();
                        view.joined = joined;
                        view.alive = alive;
                        view.my_player_id = my_player_id;
                        view.stats = LiveStats {
                            frames_received: stats.frames_received,
                            packets_decoded: stats.packets_decoded,
                            players_seen: stats.players_seen,
                            sync_sent: stats.sync_sent,
                            actions_sent: stats.actions_sent,
                            fire: stats.fire,
                            deaths: stats.deaths,
                            respawns: stats.respawns,
                            decode_errors: stats.decode_errors,
                            last_rtt_ms: stats.last_rtt_ms,
                            last_prediction_error: stats.last_prediction_error,
                            prediction_snaps: stats.prediction_snaps,
                        };
                        view.world = world.clone();
                        view.sequence += 1;
                        view.quit
                    };
                    if requested_quit {
                        quit = true;
                    }
                    if quit {
                        let _ = ws.close(None).await;
                        break;
                    }
                }
            }
            _ = sync_tick.tick(), if opts.control && joined => {
                if let Some(shared) = &live {
                    let mut view = shared.lock();
                    input = view.input.clone();
                    view.input.clear_actions();
                    if view.predictor.collision.is_none() {
                        let collision = view.collision.clone();
                        if collision.is_some() {
                            view.predictor.collision = collision;
                        }
                    }
                }
                if let Some(runner) = script.as_mut() {
                    runner.update(Instant::now(), &mut input);
                }
                for action in input.take_actions() {
                    let (frame, label) = action_frame(&action);
                    ws.send(Message::Binary(frame.into()))
                        .await
                        .with_context(|| format!("failed to send {label}"))?;
                    stats.actions_sent += 1;
                    if matches!(action, ImmediateAction::Respawn) {
                        last_respawn_request = Some(Instant::now());
                    }
                    // The server does not echo our own swapWeapon to us; update the
                    // local row so the next syncMe ack writes the active slot's ammo.
                    match action {
                        ImmediateAction::SwapWeapon(idx) => {
                            world.request_local_swap(idx);
                        }
                        ImmediateAction::ChangeCharacter(idx) => {
                            world.pending_swap = None;
                            if let Some(local) = world.local_mut() {
                                local.active_slot = 0;
                                local.class_idx = idx;
                            }
                        }
                        _ => {}
                    }
                    glog!("[game] action: sent {label}");
                }
                if alive {
                    if let Some(key) = coords_key {
                        if let Some(shared) = &live {
                            // The window already stepped prediction every frame;
                            // close this 30 Hz wire sample for ack mapping.
                            shared.lock().predictor.advance_sample();
                        } else {
                            predictor.step(1.0 / 30.0, input.yaw as f32, input.keys());
                        }
                        pending_samples.push(input.outgoing_sample(key));
                        if pending_samples.len() == 3 {
                            let samples = [
                                pending_samples[0].clone(),
                                pending_samples[1].clone(),
                                pending_samples[2].clone(),
                            ];
                            let frame = control::build_sync_me(
                                last_server_state_idx,
                                local_state_idx,
                                &samples,
                            );
                            ws.send(Message::Binary(frame.into()))
                                .await
                                .context("failed to send syncMe")?;
                            stats.sync_sent += 1;
                            local_state_idx = local_state_idx.wrapping_add(3);
                            pending_samples.clear();
                        }
                    }
                }
            }
            _ = keepalive_tick.tick(), if joined && opts.keepalive.is_some() => {
                ws.send(Message::Binary(control::build_keep_alive().into()))
                    .await
                    .context("failed to send keepAlive")?;
                stats.keepalives_sent += 1;
                if stats.keepalives_sent <= 3 {
                    glog!("[game] sent keepAlive #{}", stats.keepalives_sent);
                }
            }
            _ = tick.tick(), if joined => {
                ws.send(Message::Binary(vec![CommCode::Ping as u8].into()))
                    .await
                    .context("failed to send ping")?;
                ping_sent_at = Some(Instant::now());
                if opts.control
                    && !manual_respawn
                    && !play
                    && live.is_none()
                    && !alive
                    && last_respawn_request
                        .map_or(true, |t| t.elapsed() >= Duration::from_millis(950))
                {
                    ws.send(Message::Binary(control::build_request_respawn().into()))
                        .await
                        .context("failed to send requestRespawn")?;
                    last_respawn_request = Some(Instant::now());
                    glog!("[game] control: sent requestRespawn (retry)");
                }
            }
            message = ws.next() => {
                let Some(message) = message else {
                    glog!("[game] socket stream ended");
                    break;
                };
                let message = message.context("game WebSocket error")?;
                match message {
                    Message::Binary(bytes) => {
                        stats.frames_received += 1;
                        stats.bytes_received += bytes.len() as u64;
                        let outcome = decoder.decode_frame(&bytes);
                        stats.packets_decoded += outcome.packets.len() as u64;

                        for packet in outcome.packets {
                            world.apply(&packet);
                            match packet {
                                Packet::Marker(_) => {}
                                Packet::SocketReady => {
                                    if !join_sent {
                                        let join = build_join_packet(
                                            found,
                                            session,
                                            &opts.player_name,
                                            opts.class_idx,
                                            opts.hide_badge,
                                        );
                                        glog!(
                                            "[game] socketReady -> sending joinGame ({} bytes, name={:?}, class={})",
                                            join.len(),
                                            opts.player_name,
                                            opts.class_idx
                                        );
                                        ws.send(Message::Binary(join.into()))
                                            .await
                                            .context("failed to send joinGame")?;
                                        join_sent = true;
                                    }
                                }
                                Packet::GameJoined(g) => {
                                    let map_name = crate::maps::map_info(g.map_idx)
                                        .map(|m| m.name)
                                        .unwrap_or("unknown");
                                    glog!(
                                        "[game] gameJoined: player_id={} team={} mode={} map_idx={} map={:?} player_limit={} owner={} private={}",
                                        g.player_id, g.team, g.game_mode, g.map_idx, map_name, g.player_limit, g.is_owner, g.is_private
                                    );
                                    my_player_id = Some(g.player_id);
                                    ws.send(Message::Binary(vec![CommCode::ClientReady as u8].into()))
                                        .await
                                        .context("failed to send clientReady")?;
                                    ws.send(Message::Binary(vec![CommCode::EventModifier as u8].into()))
                                        .await
                                        .context("failed to send eventModifier")?;
                                    joined = true;
                                    tick.reset();
                                    glog!("[game] joined; sent clientReady + eventModifier; starting 1s ping loop");
                                    if let Some(shared) = &live {
                                        {
                                            let mut view = shared.lock();
                                            view.joined = true;
                                            view.map_idx = Some(g.map_idx);
                                            view.status = "Loading map...".to_string();
                                        }
                                        let shared_assets = shared.clone();
                                        let cache_dir = opts.map_cache_dir.clone();
                                        tokio::spawn(async move {
                                            match assets::ensure_map_assets(g.map_idx, &cache_dir).await {
                                                Ok(dir) => {
                                                    let collision = crate::mapdata::load_manifest_dir(&dir)
                                                        .ok()
                                                        .map(|manifest| Arc::new(CollisionGrid::from_manifest(&manifest)));
                                                    let mut view = shared_assets.lock();
                                                    view.map_dir = Some(dir);
                                                    view.collision = collision.clone();
                                                    if let Some(grid) = collision {
                                                        view.predictor.collision = Some(grid);
                                                    }
                                                    view.status = "Playing".to_string();
                                                }
                                                Err(err) => {
                                                    let mut view = shared_assets.lock();
                                                    view.map_error = Some(format!("{err:#}"));
                                                    view.status = "Map load failed".to_string();
                                                }
                                            }
                                        });
                                    }
                                    if opts.control {
                                        if manual_respawn {
                                            glog!(
                                                "[game] control: enabled as player #{}; waiting for script/player respawn",
                                                g.player_id
                                            );
                                        } else {
                                            ws.send(Message::Binary(control::build_request_respawn().into()))
                                                .await
                                                .context("failed to send requestRespawn")?;
                                            last_respawn_request = Some(Instant::now());
                                            glog!(
                                                "[game] control: enabled as player #{}; sent requestRespawn (yaw={:.2}, pitch={:.2}, move={})",
                                                g.player_id, opts.yaw, opts.pitch, opts.move_forward
                                            );
                                        }
                                    }
                                }
                                Packet::AddPlayer(p) => {
                                    stats.players_seen += 1;
                                    players.insert(p.id, p.name.clone());
                                    if my_player_id == Some(p.id) && opts.control && coords_key.is_none() {
                                        let key = control::coords_key(&p.unique_id);
                                        coords_key = Some(key);
                                        glog!(
                                            "[game] control: self unique_id={:?} -> coords key=0x{:04x}",
                                            p.unique_id, key
                                        );
                                    }
                                    glog!(
                                        "[game] + player #{} {:?} (safe={:?}) class={} team={} hp={} pos=({:.1},{:.1},{:.1}) map_idx={} mode={}",
                                        p.id, p.name, p.safe_name, p.class_idx, p.team, p.hp,
                                        p.pos.x, p.pos.y, p.pos.z, p.map_idx, p.game_mode
                                    );
                                }
                                Packet::RemovePlayer { player_id } => {
                                    if let Some(name) = players.remove(&player_id) {
                                        glog!("[game] - player #{player_id} {name:?} left");
                                    } else {
                                        glog!("[game] - player #{player_id} left");
                                    }
                                }
                                Packet::SwapWeapon {
                                    player_id,
                                    weapon_idx,
                                } => {
                                    glog!("[game] swapWeapon player={player_id} weapon={weapon_idx}");
                                }
                                Packet::SpawnItem(s) => {
                                    stats.spawn_items += 1;
                                    if stats.spawn_items <= 3 {
                                        glog!(
                                            "[game] spawnItem id={} kind={} pos=({:.1},{:.1},{:.1})",
                                            s.id, s.kind, s.pos.x, s.pos.y, s.pos.z
                                        );
                                    }
                                }
                                Packet::Fire(f) => {
                                    stats.fire += 1;
                                    if stats.fire <= 3 {
                                        glog!(
                                            "[game] fire player={} origin=({:.1},{:.1},{:.1}) dir=({:.2},{:.2},{:.2})",
                                            f.player_id, f.origin.x, f.origin.y, f.origin.z, f.dir.x, f.dir.y, f.dir.z
                                        );
                                    }
                                }
                                Packet::ThrowGrenade(g) => {
                                    stats.grenades += 1;
                                    glog!(
                                        "[game] throwGrenade player={} origin=({:.1},{:.1},{:.1}) vel=({:.2},{:.2},{:.2})",
                                        g.player_id, g.origin.x, g.origin.y, g.origin.z,
                                        g.velocity.x, g.velocity.y, g.velocity.z
                                    );
                                }
                                Packet::Melee { player_id } => {
                                    glog!("[game] melee player={player_id}");
                                }
                                Packet::SwitchTeam { player_id, team } => {
                                    glog!("[game] switchTeam player={player_id} team={team}");
                                }
                                Packet::BeginShellStreak { player_id, streak } => {
                                    glog!("[game] beginShellStreak player={player_id} streak={streak}");
                                }
                                Packet::EndShellStreak { player_id, streak } => {
                                    glog!("[game] endShellStreak player={player_id} streak={streak}");
                                }
                                Packet::UpdateBalance { balance } => {
                                    glog!("[game] updateBalance balance={balance}");
                                }
                                Packet::HitMeHardBoiled(h) => {
                                    glog!(
                                        "[game] hitMeHardBoiled shield={} hp={} knock=({:.2},{:.2})",
                                        h.shield, h.hp, h.dx, h.dz
                                    );
                                }
                                Packet::HitThem { player_id, hp } => {
                                    stats.hits += 1;
                                    if stats.hits <= 5 {
                                        glog!("[game] hitThem player={player_id} hp={hp}");
                                    }
                                }
                                Packet::HitMe { hp, dx, dz } => {
                                    glog!("[game] hitMe hp={hp} knock=({dx:.2},{dz:.2})");
                                }
                                Packet::SyncThem(s) => {
                                    stats.sync_them += 1;
                                    if stats.sync_them <= 2 {
                                        let sample = &s.samples[0];
                                        glog!(
                                            "[game] syncThem #{} player={} pos=({:.2},{:.2},{:.2}) climbing={} keys=0x{:02x} keymask=0x{:02x} yaw={:.2} pitch={:.2} scale={}",
                                            stats.sync_them, s.player_id, s.pos.x, s.pos.y, s.pos.z, s.climbing,
                                            sample.control_keys, sample.keymask, sample.yaw, sample.pitch, sample.scale
                                        );
                                    }
                                    if my_player_id == Some(s.player_id) {
                                        let sample = &s.samples[2];
                                        self_sync_logs += 1;
                                        if self_sync_logs <= 3 || self_sync_logs % 10 == 0 {
                                            glog!(
                                                "[game] self syncThem t={:.2} #{self_sync_logs} pos=({:.2},{:.2},{:.2}) climbing={} keys=0x{:02x} keymask=0x{:02x} yaw={:.2} pitch={:.2}",
                                                run_start.elapsed().as_secs_f32(), s.pos.x, s.pos.y, s.pos.z, s.climbing,
                                                sample.control_keys, sample.keymask, sample.yaw, sample.pitch
                                            );
                                        }
                                    }
                                }
                                Packet::SyncMe(s) => {
                                    if opts.control {
                                        last_server_state_idx = s.server_state_idx;
                                        let (pred_err, pred_snaps) = if let Some(shared) = &live {
                                            let mut view = shared.lock();
                                            view.predictor.reconcile(s.pos, Some(s.local_state_idx), false);
                                            (view.predictor.last_error, view.predictor.snaps)
                                        } else {
                                            predictor.reconcile(s.pos, Some(s.local_state_idx), false);
                                            (predictor.last_error, predictor.snaps)
                                        };
                                        stats.last_prediction_error = pred_err;
                                        stats.prediction_snaps = pred_snaps;
                                        ack_logs += 1;
                                        if ack_logs <= 3 || ack_logs % 10 == 0 {
                                            glog!(
                                                "[game] syncMe ack t={:.2} local={} server_idx={} pos=({:.2},{:.2},{:.2}) climbing={} ammo={}/{} predErr={:.2}",
                                                run_start.elapsed().as_secs_f32(), s.local_state_idx, s.server_state_idx, s.pos.x, s.pos.y, s.pos.z, s.climbing, s.rounds, s.store, pred_err
                                            );
                                        }
                                    } else {
                                        glog!(
                                            "[game] syncMe player={} state_idx={} pos=({:.2},{:.2},{:.2}) climbing={} ammo={}/{}",
                                            s.player_id, s.server_state_idx, s.pos.x, s.pos.y, s.pos.z, s.climbing, s.rounds, s.store
                                        );
                                    }
                                }
                                Packet::Die(d) => {
                                    stats.deaths += 1;
                                    glog!(
                                        "[game] die killed={} killer={} cause={} extra=({},{})",
                                        d.killed_id, d.killer_id, d.damage_cause, d.a, d.b
                                    );
                                    if my_player_id == Some(d.killed_id) {
                                        alive = false;
                                        pending_samples.clear();
                                        if play {
                                            input.clear_held();
                                        }
                                        if let Some(shared) = &live {
                                            shared.lock().input.clear_held();
                                        }
                                        if opts.control {
                                            if play {
                                                glog!("[game] play: local player died; waiting for T/Space respawn");
                                            } else if manual_respawn {
                                                glog!("[game] control: local player died; waiting for manual/script respawn");
                                            } else {
                                                glog!("[game] control: local player died; respawn retry active");
                                            }
                                        }
                                    }
                                }
                                Packet::Reload { player_id } => {
                                    stats.reloads += 1;
                                    if stats.reloads <= 5 {
                                        glog!("[game] reload player={player_id}");
                                    }
                                }
                                Packet::Respawn(r) => {
                                    stats.respawns += 1;
                                    glog!(
                                        "[game] respawn player={} pos=({:.1},{:.1},{:.1}) ammo={}/{}/{}/{} grenades={}",
                                        r.player_id, r.pos.x, r.pos.y, r.pos.z,
                                        r.primary_rounds, r.primary_store, r.secondary_rounds, r.secondary_store, r.grenades
                                    );
                                    if my_player_id == Some(r.player_id) {
                                        alive = true;
                                        local_state_idx = 0;
                                        last_server_state_idx = 0;
                                        pending_samples.clear();
                                        if let Some(shared) = &live {
                                            let mut view = shared.lock();
                                            view.predictor.reset(r.pos);
                                            if view.predictor.collision.is_none() {
                                                let collision = view.collision.clone();
                                                view.predictor.collision = collision;
                                            }
                                        } else {
                                            predictor.reset(r.pos);
                                        }
                                        self_sync_logs = 0;
                                        ack_logs = 0;
                                        if opts.control {
                                            if coords_key.is_some() {
                                                glog!(
                                                    "[game] control: respawned; starting 30 Hz syncMe (move={})",
                                                    opts.move_forward
                                                );
                                            } else {
                                                glog!("[game] control: respawned; waiting for own addPlayer unique_id key");
                                            }
                                        }
                                    }
                                }
                                Packet::MetaGameState(m) => {
                                    if let Some(k) = &m.kotc {
                                        glog!(
                                            "[game] metaGameState KOTC: stage={} zone={} capturing_team={} progress={} capturing={} scores={}/{}",
                                            k.stage, k.zone_idx, k.team_capturing, k.capture_progress, k.num_capturing, m.team1, m.team2
                                        );
                                    } else {
                                        glog!(
                                            "[game] metaGameState: team1={} team2={} spatula=({:.2},{:.2},{:.2}) controlled_by={} team={}",
                                            m.team1, m.team2, m.spatula_pos.x, m.spatula_pos.y, m.spatula_pos.z,
                                            m.controlled_by, m.controlled_by_team
                                        );
                                    }
                                }
                                Packet::Explode(e) => {
                                    stats.explosions += 1;
                                    glog!(
                                        "[game] explode type={} item={} pos=({:.1},{:.1},{:.1}) damage={} radius={:.2}",
                                        e.item_type, e.item, e.pos.x, e.pos.y, e.pos.z, e.damage, e.radius
                                    );
                                }
                                Packet::CollectItem(c) => {
                                    stats.collects += 1;
                                    if stats.collects <= 5 {
                                        glog!(
                                            "[game] collectItem player={} kind={} weapon={} item_id={}",
                                            c.player_id, c.kind, c.apply_to_weapon, c.id
                                        );
                                    }
                                }
                                Packet::ChangeCharacter(c) => {
                                    glog!(
                                        "[game] changeCharacter player={} class={} primary={} hat={} color={}",
                                        c.player_id, c.class_idx, c.primary, c.hat, c.shell_color
                                    );
                                }
                                Packet::Pause { player_id } => {
                                    glog!("[game] pause player={player_id}");
                                }
                                Packet::RespawnDenied => {
                                    glog!("[game] respawnDenied");
                                }
                                Packet::GameAction { action } => {
                                    glog!("[game] gameAction action={action}");
                                }
                                Packet::Chat(c) => {
                                    stats.chat += 1;
                                    glog!("[game] chat player={} flags={} {:?}", c.player_id, c.flags, c.text);
                                }
                                Packet::RequestGameOptions => {
                                    let frame = control::build_default_game_options();
                                    ws.send(Message::Binary(frame.into()))
                                        .await
                                        .context("failed to send gameOptions")?;
                                    glog!(
                                        "[game] requestGameOptions -> sent default gameOptions (gravity=4 damage=4 regen=4 flags=0)"
                                    );
                                }
                                Packet::GameOptions(g) => {
                                    glog!(
                                        "[game] gameOptions gravity={}/4 damage={}/4 regen={}/4 flags={} disabled={:?}",
                                        g.gravity, g.damage, g.health_regen, g.flags, g.weapons_disabled
                                    );
                                }
                                Packet::MusicInfo(text) => {
                                    glog!("[game] musicInfo ({} chars)", text.len());
                                }
                                Packet::PlayerInfo { player_id, db_id, ip } => {
                                    glog!("[game] playerInfo player={} db_id_len={} ip_len={}", player_id, db_id.len(), ip.len());
                                }
                                Packet::ChallengeCompleted {
                                    player_id,
                                    challenge_id,
                                } => {
                                    glog!("[game] challengeCompleted player={player_id} challenge={challenge_id}");
                                }
                                Packet::Ping => {
                                    stats.pings += 1;
                                    if let Some(sent_at) = ping_sent_at.take() {
                                        let rtt = sent_at.elapsed().as_millis();
                                        stats.last_rtt_ms = Some(rtt);
                                        if stats.pings <= 3 || stats.pings % 10 == 0 {
                                            glog!("[game] ping #{}, rtt={} ms", stats.pings, rtt);
                                        }
                                    }
                                }
                                Packet::EventModifier => {
                                    glog!("[game] eventModifier from server");
                                }
                                Packet::Pong | Packet::ClientReady | Packet::KeepAlive => {}
                            }
                        }

                        if let Some(err) = outcome.error {
                            stats.decode_errors += 1;
                            if warned_codes.insert(err.code) {
                                gelog!(
                                    "[game] decode stopped at offset {} (opcode 0x{:02x}): {}",
                                    err.offset, err.code, err.message
                                );
                            }
                        }
                    }
                    Message::Text(text) => {
                        glog!("[game] text frame: {}", text.chars().take(200).collect::<String>());
                    }
                    Message::Ping(payload) => {
                        ws.send(Message::Pong(payload)).await.context("failed to send pong")?;
                    }
                    Message::Close(frame) => {
                        if let Some(frame) = frame {
                            glog!("[game] server closed socket: code={} reason={:?}", u16::from(frame.code), frame.reason.to_string());
                        } else {
                            glog!("[game] server closed socket");
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
    }

    drop(term);
    let _ = quit;

    if let Some(shared) = &live {
        let mut view = shared.lock();
        view.joined = joined;
        view.alive = alive;
        view.world = world.clone();
        view.finished = true;
        if view.error.is_none() {
            view.status = "Disconnected".to_string();
        }
        view.sequence += 1;
    }

    if let Some(path) = &opts.dump_state {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("failed to create {}", parent.display()))?;
            }
        }
        std::fs::write(path, world.to_json())
            .with_context(|| format!("failed to write world snapshot {}", path.display()))?;
        glog!("[game] wrote world snapshot to {}", path.display());
    }

    glog!(
        "[game] summary: frames={} bytes={} packets={} players_seen={} syncThem={} syncSent={} actions={} keepAlives={} fire={} hits={} deaths={} respawns={} chat={} spawnItems={} collects={} explosions={} reloads={} pings={} predSnaps={} predErr={:.2} decodeErrors={} lastRttMs={:?}",
        stats.frames_received,
        stats.bytes_received,
        stats.packets_decoded,
        stats.players_seen,
        stats.sync_them,
        stats.sync_sent,
        stats.actions_sent,
        stats.keepalives_sent,
        stats.fire,
        stats.hits,
        stats.deaths,
        stats.respawns,
        stats.chat,
        stats.spawn_items,
        stats.collects,
        stats.explosions,
        stats.reloads,
        stats.pings,
        stats.prediction_snaps,
        stats.last_prediction_error,
        stats.decode_errors,
        stats.last_rtt_ms
    );

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Reader;

    fn test_session() -> Session {
        Session {
            id: Some(42),
            firebase_id: "firebase-id".to_string(),
            session_id: "0b64e045-2eb9-4459-a2e3-6ae284fb83d4".to_string(),
            session: 4_497_209,
            saved_at: None,
        }
    }

    fn test_game() -> GameFound {
        GameFound {
            region: "uswest".to_string(),
            subdomain: "egs-static-live-uswest-451s5eeo".to_string(),
            id: "cats-farm-keep".to_string(),
            uuid: "mrxjqww8sg1wsoel.45901e5338717dec".to_string(),
            private: false,
            noob_lobby: false,
        }
    }

    #[test]
    fn game_url_handles_plain_and_dotted_subdomains() {
        let mut found = test_game();
        assert_eq!(
            game_url(&found),
            "wss://egs-static-live-uswest-451s5eeo.shellshock.io/game/cats-farm-keep"
        );
        found.subdomain = "game.example.com".to_string();
        assert_eq!(
            game_url(&found),
            "wss://game.example.com/game/cats-farm-keep"
        );
    }

    #[test]
    fn share_link_uses_game_id() {
        assert_eq!(
            game_share_link(&test_game()),
            "https://shellshock.io/#cats-farm-keep"
        );
    }

    #[test]
    fn join_packet_matches_live_layout() {
        let bytes = build_join_packet(&test_game(), &test_session(), "NoobCluck2", 0, false);
        // 1 code + (1+66) uuid + 1 hideBadge + 1 class + (1+20) name + 4 session
        // + (1+72) sessionId + (1+22) "firebase-id"
        assert_eq!(bytes.len(), 1 + 67 + 2 + 21 + 4 + 73 + 23);
        assert_eq!(bytes.len(), 191);
        assert_eq!(bytes, {
            let mut expected = Vec::new();
            let mut w = Writer::new();
            w.u8(1);
            w.string("mrxjqww8sg1wsoel.45901e5338717dec");
            w.u8(0);
            w.u8(0);
            w.string("NoobCluck2");
            w.i32(4_497_209);
            w.string("0b64e045-2eb9-4459-a2e3-6ae284fb83d4");
            w.string("firebase-id");
            expected.extend(w.into_bytes());
            expected
        });

        let mut r = Reader::new(&bytes);
        assert_eq!(r.u8().unwrap(), CommCode::JoinGame as u8);
        assert_eq!(r.string().unwrap(), "mrxjqww8sg1wsoel.45901e5338717dec");
        assert_eq!(r.u8().unwrap(), 0);
        assert_eq!(r.u8().unwrap(), 0);
        assert_eq!(r.string().unwrap(), "NoobCluck2");
        assert_eq!(r.i32().unwrap(), 4_497_209);
        assert_eq!(r.string().unwrap(), "0b64e045-2eb9-4459-a2e3-6ae284fb83d4");
        assert_eq!(r.string().unwrap(), "firebase-id");
        assert!(r.is_empty());
    }

    #[test]
    fn action_frames_have_live_wire_bytes_and_labels() {
        assert_eq!(action_frame(&ImmediateAction::Respawn).0, vec![48]);
        assert_eq!(action_frame(&ImmediateAction::SwapWeapon(1)).0, vec![0, 1]);
        assert_eq!(action_frame(&ImmediateAction::Reload).0, vec![43]);
        assert_eq!(
            action_frame(&ImmediateAction::ThrowGrenade(0.0)).0,
            vec![25, 0, 0]
        );
        assert_eq!(action_frame(&ImmediateAction::Melee).0, vec![24]);
        assert_eq!(action_frame(&ImmediateAction::KeepAlive).0, vec![56]);
        assert!(
            action_frame(&ImmediateAction::Chat("gg".into()))
                .1
                .contains("chat")
        );
    }
}
