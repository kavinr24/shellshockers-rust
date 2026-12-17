//! Playable terminal mode: raw keyboard input, HUD, radar, scoreboard and chat.

use crate::control::{KEY_BACK, KEY_FORWARD, KEY_JUMP, KEY_LEFT, KEY_RIGHT, KEY_SCOPE};
use crate::game::GameStats;
use crate::input::{ImmediateAction, PlayerInput};
use crate::prediction::LocalPredictor;
use crate::world::{Player, World, game_mode_name, primary_weapon};
use anyhow::{Context, Result};
use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::queue;
use crossterm::style::ResetColor;
use crossterm::terminal::{
    self, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use std::io::{IsTerminal, Write};
use std::time::Duration;

const HELP1: &str = "WASD move  Space jump  V scope  J fire  R reload  E swap  Q nade  F melee";
const HELP2: &str = "Arrows look  T respawn  P pause  Enter chat  Esc quit";
const RADAR_RANGE: f32 = 22.0;
const CHAT_MAX_CHARS: usize = 80;

#[derive(Debug, Default)]
pub struct ChatState {
    pub active: bool,
    pub buffer: String,
}

impl ChatState {
    pub fn line(&self) -> String {
        format!("Say: {}_", self.buffer)
    }
}

/// Interactive terminal screen. Drop restores the user's terminal.
pub struct TerminalUi {
    out: std::io::Stdout,
    #[cfg(unix)]
    pushed_kbd: bool,
}

impl TerminalUi {
    pub fn enter() -> Result<Self> {
        if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            anyhow::bail!("--play needs an interactive terminal (stdin and stdout must be a TTY)");
        }
        enable_raw_mode().context("failed to enable raw terminal mode")?;
        let mut out = std::io::stdout();
        if let Err(err) = execute!(out, EnterAlternateScreen, Hide) {
            let _ = disable_raw_mode();
            return Err(err).context("failed to enter alternate screen");
        }
        #[cfg(unix)]
        let pushed_kbd = execute!(
            out,
            event::PushKeyboardEnhancementFlags(
                event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | event::KeyboardEnhancementFlags::REPORT_EVENT_TYPES
            )
        )
        .is_ok();
        #[cfg(unix)]
        {
            Ok(Self { out, pushed_kbd })
        }
        #[cfg(not(unix))]
        {
            Ok(Self { out })
        }
    }

    pub fn draw(&mut self, frame: &str) -> Result<()> {
        queue!(self.out, MoveTo(0, 0))?;
        self.out.write_all(frame.as_bytes())?;
        self.out.flush()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_game(
        &mut self,
        world: &World,
        input: &PlayerInput,
        stats: &GameStats,
        predictor: &LocalPredictor,
        joined: bool,
        chat: &ChatState,
        hint: &str,
    ) -> Result<()> {
        let (cols, rows) = terminal::size().unwrap_or((80, 24));
        let frame = render_frame(
            cols, rows, world, input, stats, predictor, joined, chat, hint,
        );
        self.draw(&frame)
    }
}

impl Drop for TerminalUi {
    fn drop(&mut self) {
        #[cfg(unix)]
        if self.pushed_kbd {
            let _ = execute!(self.out, event::PopKeyboardEnhancementFlags);
        }
        let _ = execute!(self.out, Show, LeaveAlternateScreen, ResetColor);
        let _ = disable_raw_mode();
    }
}

/// Read all pending terminal events and update input/chat state.
/// Returns true when the user wants to quit.
pub fn poll_terminal(
    input: &mut PlayerInput,
    chat: &mut ChatState,
    world: &mut World,
) -> Result<bool> {
    let mut quit = false;
    while event::poll(Duration::ZERO).context("failed to poll terminal events")? {
        match event::read().context("failed to read terminal event")? {
            Event::Key(key) => {
                if handle_key(key, input, chat, world) {
                    quit = true;
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
    Ok(quit)
}

/// Apply one key event. Returns true on quit (Esc or Ctrl+C).
pub fn handle_key(
    key: KeyEvent,
    input: &mut PlayerInput,
    chat: &mut ChatState,
    world: &mut World,
) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
        return true;
    }
    if key.kind == KeyEventKind::Release {
        if !chat.active {
            match key.code {
                KeyCode::Char('w') | KeyCode::Char('W') => input.set_key(KEY_FORWARD, false),
                KeyCode::Char('s') | KeyCode::Char('S') => input.set_key(KEY_BACK, false),
                KeyCode::Char('a') | KeyCode::Char('A') => input.set_key(KEY_LEFT, false),
                KeyCode::Char('d') | KeyCode::Char('D') => input.set_key(KEY_RIGHT, false),
                KeyCode::Char(' ') => input.set_key(KEY_JUMP, false),
                KeyCode::Char('v') | KeyCode::Char('V') => input.set_key(KEY_SCOPE, false),
                KeyCode::Char('j') | KeyCode::Char('J') => input.set_fire(false),
                _ => {}
            }
        }
        return false;
    }
    if alt {
        return false;
    }

    if chat.active {
        match key.code {
            KeyCode::Enter => {
                let text = chat.buffer.trim().to_string();
                chat.active = false;
                chat.buffer.clear();
                if !text.is_empty() {
                    world.push_feed("chat", format!("You: {text}"));
                    input.queue(ImmediateAction::Chat(text));
                }
            }
            KeyCode::Esc => {
                chat.active = false;
                chat.buffer.clear();
            }
            KeyCode::Backspace => {
                chat.buffer.pop();
            }
            KeyCode::Char(c) if !ctrl && !c.is_control() => {
                if chat.buffer.chars().count() < CHAT_MAX_CHARS {
                    chat.buffer.push(c);
                }
            }
            _ => {}
        }
        return false;
    }

    let is_press = key.kind == KeyEventKind::Press;
    let alive = world.local_alive();
    let joined = world.joined.is_some();
    match key.code {
        KeyCode::Esc => return true,
        KeyCode::Char('w') | KeyCode::Char('W') if alive => input.set_key(KEY_FORWARD, true),
        KeyCode::Char('s') | KeyCode::Char('S') if alive => input.set_key(KEY_BACK, true),
        KeyCode::Char('a') | KeyCode::Char('A') if alive => input.set_key(KEY_LEFT, true),
        KeyCode::Char('d') | KeyCode::Char('D') if alive => input.set_key(KEY_RIGHT, true),
        KeyCode::Char('v') | KeyCode::Char('V') if alive => input.set_key(KEY_SCOPE, true),
        KeyCode::Char('j') | KeyCode::Char('J') if alive => input.set_fire(true),
        KeyCode::Left if alive => input.turn(-0.10, 0.0),
        KeyCode::Right if alive => input.turn(0.10, 0.0),
        KeyCode::Up if alive => input.turn(0.0, 0.05),
        KeyCode::Down if alive => input.turn(0.0, -0.05),
        KeyCode::Char(' ') => {
            if alive {
                input.set_key(KEY_JUMP, true);
            } else if is_press && joined {
                input.queue(ImmediateAction::Respawn);
            }
        }
        KeyCode::Char('t') | KeyCode::Char('T') if is_press => {
            if joined && !alive {
                input.queue(ImmediateAction::Respawn);
            }
        }
        KeyCode::Enter if is_press => {
            if alive {
                input.clear_held();
                chat.active = true;
                chat.buffer.clear();
            } else if joined {
                input.queue(ImmediateAction::Respawn);
            }
        }
        KeyCode::Char('r') | KeyCode::Char('R') if is_press => {
            if alive {
                input.queue(ImmediateAction::Reload);
            }
        }
        KeyCode::Char('e') | KeyCode::Char('E') if is_press => {
            if alive {
                let target = world
                    .pending_swap
                    .as_ref()
                    .map(|pending| 1u8.saturating_sub(pending.slot.min(1)))
                    .unwrap_or_else(|| {
                        1u8.saturating_sub(world.local().map(|p| p.active_slot.min(1)).unwrap_or(0))
                    });
                input.queue(ImmediateAction::SwapWeapon(target));
            }
        }
        KeyCode::Char('q') | KeyCode::Char('Q') if is_press => {
            if alive && world.local().is_some_and(|p| p.grenades > 0) {
                input.queue(ImmediateAction::ThrowGrenade(1.0));
            }
        }
        KeyCode::Char('f') | KeyCode::Char('F') if is_press => {
            if alive {
                input.queue(ImmediateAction::Melee);
            }
        }
        KeyCode::Char('p') | KeyCode::Char('P') if is_press => {
            if alive {
                input.queue(ImmediateAction::Pause);
            }
        }
        _ => {}
    }
    false
}

/// Render a full-screen frame. Every returned line is padded to `cols` chars.
#[allow(clippy::too_many_arguments)]
pub fn render_frame(
    cols: u16,
    rows: u16,
    world: &World,
    input: &PlayerInput,
    stats: &GameStats,
    predictor: &LocalPredictor,
    joined: bool,
    chat: &ChatState,
    hint: &str,
) -> String {
    let cols = cols.max(20) as usize;
    let rows = rows.max(8) as usize;
    let mode = world
        .game_mode()
        .map(game_mode_name)
        .unwrap_or("connecting");
    let map = world
        .map_idx()
        .map(|idx| match world.map_info() {
            Some(info) => format!("#{} {}", idx, info.name),
            None => format!("#{}", idx),
        })
        .unwrap_or_else(|| "#-".to_string());
    let limit = world.joined.as_ref().map(|j| j.player_limit).unwrap_or(0);
    let rtt = stats
        .last_rtt_ms
        .map(|ms| format!("{ms}ms"))
        .unwrap_or_else(|| "n/a".to_string());
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "SHELL SHOCKERS (terminal) | {} | map {} | score {}-{} | players {}/{} | rtt {} | pkts {} | err {}",
        mode,
        map,
        world.team1,
        world.team2,
        world.players.len(),
        limit,
        rtt,
        stats.packets_decoded,
        stats.decode_errors
    ));

    match world.local() {
        Some(local) => {
            let team = match local.team {
                1 => "Blue",
                2 => "Red",
                _ => "-",
            };
            let hp = if local.shield > 0 {
                format!("HP {}+{}", local.hp, local.shield)
            } else {
                format!("HP {}", local.hp)
            };
            let state = if local.alive && local.playing {
                "ALIVE"
            } else {
                "DEAD"
            };
            let ammo = local.active_ammo();
            lines.push(format!(
                "YOU #{} {} [{}] {} {} | {} {}/{} | nades {} | K/D {}/{} | streak {}",
                local.id,
                local.display_name(),
                team,
                hp,
                state,
                local.active_weapon_name(),
                ammo.rounds,
                ammo.store,
                local.grenades,
                local.kills,
                local.deaths,
                local.streak
            ));
            let pos = if predictor.initialized {
                predictor.predicted
            } else {
                local.pos
            };
            lines.push(format!(
                "pos ({:.1},{:.1},{:.1})  yaw {:.2}  pitch {:.2}  slot {}  predErr {:.2}  snaps {}  syncSent {}  actions {}",
                pos.x,
                pos.y,
                pos.z,
                input.yaw,
                input.pitch,
                local.active_slot.min(1),
                if predictor.initialized {
                    predictor.last_error
                } else {
                    0.0
                },
                stats.prediction_snaps,
                stats.sync_sent,
                stats.actions_sent
            ));
        }
        None => {
            lines.push("YOU: waiting for own player row...".to_string());
            lines.push(format!(
                "yaw {:.2}  pitch {:.2}  syncSent {}  actions {}",
                input.yaw, input.pitch, stats.sync_sent, stats.actions_sent
            ));
        }
    }

    let available = rows.saturating_sub(6);
    let radar_h = if available >= 9 {
        ((available * 2) / 3)
            .clamp(6, 15)
            .min(available.saturating_sub(3))
    } else {
        available
    };
    let feed_h = available.saturating_sub(radar_h);

    let center = if predictor.initialized {
        predictor.predicted
    } else {
        world.local_pos()
    };
    let left_w = ((cols * 52) / 100).clamp(30, 56).min(cols);
    let mut right_w = cols.saturating_sub(left_w + 1);
    let use_panel = right_w >= 12;
    if !use_panel {
        right_w = 0;
    }
    let radar = radar_lines(world, center, radar_h, left_w);
    let panel = if use_panel {
        panel_lines(world, center, right_w, radar_h)
    } else {
        Vec::new()
    };
    for row in 0..radar_h {
        let left = radar.get(row).cloned().unwrap_or_default();
        let mut line = fit_line(&left, left_w);
        if use_panel {
            let right = panel.get(row).cloned().unwrap_or_default();
            line.push(' ');
            line.push_str(&fit_line(&right, right_w));
        }
        lines.push(line);
    }

    let feed: Vec<String> = world
        .feed
        .iter()
        .rev()
        .take(feed_h)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|entry| entry.text.clone())
        .collect();
    for row in 0..feed_h {
        lines.push(feed.get(row).cloned().unwrap_or_default());
    }

    lines.push(HELP1.to_string());
    lines.push(HELP2.to_string());
    if chat.active {
        lines.push(chat.line());
    } else if !joined {
        lines.push("Connecting... waiting for gameJoined".to_string());
    } else if !world.local_alive() {
        lines.push("You are down. Press T or Space to respawn.".to_string());
    } else {
        lines.push(hint.to_string());
    }

    lines.resize(rows, String::new());
    lines.truncate(rows);
    lines
        .iter()
        .map(|line| fit_line(line, cols))
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn radar_lines(
    world: &World,
    center: crate::protocol::Vec3,
    height: usize,
    width: usize,
) -> Vec<String> {
    if height < 3 || width < 5 {
        return Vec::new();
    }
    let inner_h = height - 2;
    let inner_w = width - 2;
    if inner_h == 0 || inner_w < 3 {
        return Vec::new();
    }
    let mut grid = vec![vec![' '; inner_w]; inner_h];
    let cx = (inner_w as f32 - 1.0) / 2.0;
    let cy = (inner_h as f32 - 1.0) / 2.0;
    let scale_x = (inner_w as f32 - 1.0) / 2.0 / RADAR_RANGE;
    let scale_y = (inner_h as f32 - 1.0) / 2.0 / RADAR_RANGE;
    let cell = |dx: f32, dz: f32| -> Option<(usize, usize)> {
        let x = (cx + dx * scale_x).round() as isize;
        let y = (cy + dz * scale_y).round() as isize;
        if x >= 0 && y >= 0 && (x as usize) < inner_w && (y as usize) < inner_h {
            Some((x as usize, y as usize))
        } else {
            None
        }
    };

    for item in world.items.values() {
        if let Some((x, y)) = cell(item.pos.x - center.x, item.pos.z - center.z) {
            grid[y][x] = '*';
        }
    }

    let mode = world.game_mode().unwrap_or(0);
    let local = world.local();
    let local_id = local.map(|p| p.id);
    let local_team = local.map(|p| p.team).unwrap_or(0);
    for player in world.players.values() {
        if Some(player.id) == local_id {
            continue;
        }
        let Some((x, y)) = cell(player.pos.x - center.x, player.pos.z - center.z) else {
            continue;
        };
        let carrying = world
            .spatula
            .as_ref()
            .is_some_and(|s| s.controlled_by == player.id);
        let ch = if !player.alive || !player.playing {
            'x'
        } else if carrying {
            'S'
        } else if mode != 0 && local_team != 0 && player.team == local_team {
            'T'
        } else {
            'E'
        };
        grid[y][x] = ch;
    }
    if local_id.is_some() {
        let x = cx.round() as usize;
        let y = cy.round() as usize;
        if x < inner_w && y < inner_h {
            grid[y][x] = '@';
        }
    }

    let mut top: Vec<char> = vec!['-'; inner_w];
    let label = " RADAR 22u ";
    if inner_w >= label.len() + 4 {
        for (i, ch) in label.chars().enumerate() {
            top[i + 2] = ch;
        }
    }
    let border_top = format!("+{}+", top.into_iter().collect::<String>());
    let border_bottom = format!("+{}+", "-".repeat(inner_w));
    let mut out = Vec::with_capacity(height);
    out.push(border_top);
    for row in grid {
        out.push(format!("|{}|", row.into_iter().collect::<String>()));
    }
    out.push(border_bottom);
    out
}

fn panel_lines(
    world: &World,
    center: crate::protocol::Vec3,
    width: usize,
    height: usize,
) -> Vec<String> {
    if height == 0 {
        return Vec::new();
    }
    let mode = world.game_mode().unwrap_or(0);
    let limit = world.joined.as_ref().map(|j| j.player_limit).unwrap_or(0);
    let mut out = Vec::new();
    out.push(format!(
        "PLAYERS {}/{}  (K/D/streak, distance)",
        world.players.len(),
        limit
    ));
    let objective = objective_lines(world, width);
    let reserved = if height >= 5 {
        objective.len().min(2).min(height.saturating_sub(2))
    } else {
        0
    };
    let max_players = height.saturating_sub(1 + reserved);
    let mut sorted: Vec<&Player> = world.players.values().collect();
    sorted.sort_by(|a, b| {
        b.kills
            .cmp(&a.kills)
            .then(a.deaths.cmp(&b.deaths))
            .then(a.id.cmp(&b.id))
    });
    let mut chosen: Vec<&Player> = sorted.iter().take(max_players).copied().collect();
    if let Some(local_id) = world.me {
        if !chosen.iter().any(|p| p.id == local_id) && max_players > 0 {
            if let Some(local) = world.players.get(&local_id) {
                if chosen.len() == max_players {
                    chosen.pop();
                }
                chosen.push(local);
            }
        }
    }
    for player in chosen {
        let mark = if Some(player.id) == world.me {
            '>'
        } else {
            ' '
        };
        let team = if mode == 0 {
            ' '
        } else {
            match player.team {
                1 => 'B',
                2 => 'R',
                _ => '?',
            }
        };
        let dist = ((player.pos.x - center.x).powi(2) + (player.pos.z - center.z).powi(2)).sqrt();
        let name: String = player.display_name().chars().take(12).collect();
        let class = primary_weapon(player.class_idx).name;
        let line = format!(
            "{}{}{} {:<12} {:<10} {:>2}/{:<2} s{:<2} {:>3.0}m",
            mark,
            team,
            if player.alive && player.playing {
                ' '
            } else {
                'x'
            },
            name,
            class,
            player.kills,
            player.deaths,
            player.streak,
            dist
        );
        out.push(line);
    }
    let target_before_objective = height.saturating_sub(reserved);
    while out.len() < target_before_objective {
        out.push(String::new());
    }
    for line in objective.into_iter().take(reserved) {
        out.push(line);
    }
    out.resize(height, String::new());
    out.truncate(height);
    out
}

fn objective_lines(world: &World, _width: usize) -> Vec<String> {
    match world.game_mode() {
        Some(2) => {
            if let Some(spatula) = &world.spatula {
                if spatula.controlled_by == 255 {
                    vec![format!(
                        "SPATULA FREE @ ({:.0},{:.0},{:.0})",
                        spatula.pos.x, spatula.pos.y, spatula.pos.z
                    )]
                } else {
                    let team = match spatula.controlled_by_team {
                        1 => "Blue",
                        2 => "Red",
                        _ => "-",
                    };
                    vec![format!(
                        "SPATULA {} ({}) @ ({:.0},{:.0},{:.0})",
                        world.player_name(spatula.controlled_by),
                        team,
                        spatula.pos.x,
                        spatula.pos.y,
                        spatula.pos.z
                    )]
                }
            } else {
                Vec::new()
            }
        }
        Some(3) => world
            .kotc
            .as_ref()
            .map(|k| {
                vec![format!(
                    "KOTC zone {} stage {} cap {}% ({} on point)",
                    k.zone_idx, k.stage, k.capture_progress, k.num_capturing
                )]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Trim/pad to exactly `cols` display chars and replace control chars.
fn fit_line(text: &str, cols: usize) -> String {
    let mut out = String::with_capacity(cols);
    for ch in text.chars() {
        if out.chars().count() >= cols {
            break;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    let len = out.chars().count();
    if len < cols {
        out.push_str(&" ".repeat(cols - len));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::KEY_FIRE;
    use crate::protocol::{AddPlayer, Die, GameJoined, Packet, SyncMe, Vec3};
    use crate::world::Ammo;

    fn key(code: KeyCode, kind: KeyEventKind) -> KeyEvent {
        KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind)
    }

    fn press(ch: char) -> KeyEvent {
        key(KeyCode::Char(ch), KeyEventKind::Press)
    }

    fn release(ch: char) -> KeyEvent {
        key(KeyCode::Char(ch), KeyEventKind::Release)
    }

    fn add_player(id: u8, name: &str, team: u8) -> AddPlayer {
        AddPlayer {
            id,
            unique_id: format!("testplayer0000{id:02}"),
            name: name.to_string(),
            safe_name: name.to_string(),
            class_idx: 0,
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
                x: 4.0,
                y: 3.0,
                z: 2.0,
            },
            vel: Vec3::default(),
            yaw: 0.0,
            pitch: 0.0,
            score: 0,
            kills: 1,
            deaths: 0,
            streak: 1,
            total_kills: 1,
            total_deaths: 0,
            best_streak: 1,
            best_overall_streak: 1,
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

    fn playable_world() -> World {
        let mut world = World::new();
        world.apply(&Packet::GameJoined(GameJoined {
            player_id: 7,
            team: 1,
            game_mode: 2,
            map_idx: 28,
            player_limit: 18,
            is_owner: false,
            is_private: false,
            unused: 0,
        }));
        let mut me = add_player(7, "Hero", 1);
        me.kills = 2;
        me.deaths = 1;
        me.pos = Vec3 {
            x: 6.5,
            y: 3.0,
            z: 9.5,
        };
        world.apply(&Packet::AddPlayer(me));
        world.apply(&Packet::AddPlayer(add_player(3, "Rival", 2)));
        world.apply(&Packet::Respawn(crate::protocol::Respawn {
            player_id: 7,
            seed: 1,
            pos: Vec3 {
                x: 6.5,
                y: 3.0,
                z: 9.5,
            },
            primary_rounds: 24,
            primary_store: 200,
            secondary_rounds: 15,
            secondary_store: 60,
            grenades: 3,
        }));
        world
    }

    #[test]
    fn movement_fire_and_look_keys_update_input() {
        let mut world = playable_world();
        let mut input = PlayerInput::new(0.0, 0.0);
        let mut chat = ChatState::default();

        assert!(!handle_key(press('w'), &mut input, &mut chat, &mut world));
        assert!(!handle_key(press('d'), &mut input, &mut chat, &mut world));
        assert!(!handle_key(press('j'), &mut input, &mut chat, &mut world));
        let sample = input.outgoing_sample(0xdc32);
        assert_ne!(sample.keys & KEY_FORWARD, 0);
        assert_ne!(sample.keys & KEY_RIGHT, 0);
        assert_ne!(sample.keys & KEY_FIRE, 0);
        assert_eq!(sample.shots, 1);

        handle_key(release('w'), &mut input, &mut chat, &mut world);
        handle_key(release('j'), &mut input, &mut chat, &mut world);
        let sample = input.outgoing_sample(0xdc32);
        assert_eq!(sample.keys & KEY_FORWARD, 0);
        assert_eq!(sample.shots, 0);

        handle_key(press('v'), &mut input, &mut chat, &mut world);
        assert_ne!(input.keys() & KEY_SCOPE, 0);
        handle_key(release('v'), &mut input, &mut chat, &mut world);
        assert_eq!(input.keys() & KEY_SCOPE, 0);

        let before = input.yaw;
        handle_key(
            key(KeyCode::Right, KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert!(input.yaw > before);
        handle_key(
            key(KeyCode::Up, KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert!(input.pitch > 0.0);
    }

    #[test]
    fn one_shot_keys_queue_live_actions() {
        let mut world = playable_world();
        let mut input = PlayerInput::default();
        let mut chat = ChatState::default();

        handle_key(press('r'), &mut input, &mut chat, &mut world);
        assert_eq!(input.take_actions(), vec![ImmediateAction::Reload]);

        handle_key(press('e'), &mut input, &mut chat, &mut world);
        assert_eq!(input.take_actions(), vec![ImmediateAction::SwapWeapon(1)]);

        handle_key(press('q'), &mut input, &mut chat, &mut world);
        assert_eq!(
            input.take_actions(),
            vec![ImmediateAction::ThrowGrenade(1.0)]
        );

        handle_key(press('f'), &mut input, &mut chat, &mut world);
        assert_eq!(input.take_actions(), vec![ImmediateAction::Melee]);

        handle_key(press('p'), &mut input, &mut chat, &mut world);
        assert_eq!(input.take_actions(), vec![ImmediateAction::Pause]);

        // Key repeat must not send another one-shot action.
        handle_key(press('r'), &mut input, &mut chat, &mut world);
        input.take_actions();
        handle_key(
            key(KeyCode::Char('r'), KeyEventKind::Repeat),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert!(input.take_actions().is_empty());
    }

    #[test]
    fn dead_player_respawns_and_chat_sends_text() {
        let mut world = playable_world();
        let mut input = PlayerInput::default();
        let mut chat = ChatState::default();
        world.apply(&Packet::Die(Die {
            killed_id: 7,
            killer_id: 3,
            a: 0,
            b: 0,
            damage_cause: 1,
        }));
        assert!(!world.local_alive());

        handle_key(press('t'), &mut input, &mut chat, &mut world);
        assert_eq!(input.take_actions(), vec![ImmediateAction::Respawn]);
        handle_key(
            key(KeyCode::Char(' '), KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert_eq!(input.take_actions(), vec![ImmediateAction::Respawn]);

        // Make the player alive again, then open chat.
        world.apply(&Packet::Respawn(crate::protocol::Respawn {
            player_id: 7,
            seed: 2,
            pos: Vec3::default(),
            primary_rounds: 30,
            primary_store: 240,
            secondary_rounds: 15,
            secondary_store: 60,
            grenades: 3,
        }));
        handle_key(press('w'), &mut input, &mut chat, &mut world);
        handle_key(
            key(KeyCode::Enter, KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert!(chat.active);
        assert_eq!(input.keys(), 0);
        for ch in "gg".chars() {
            handle_key(press(ch), &mut input, &mut chat, &mut world);
        }
        assert_eq!(chat.buffer, "gg");
        handle_key(press('x'), &mut input, &mut chat, &mut world);
        handle_key(
            key(KeyCode::Backspace, KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert_eq!(chat.buffer, "gg");
        handle_key(
            key(KeyCode::Enter, KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world,
        );
        assert!(!chat.active);
        assert_eq!(
            input.take_actions(),
            vec![ImmediateAction::Chat("gg".to_string())]
        );
        assert!(world.feed.iter().any(|line| line.text == "You: gg"));

        let ctrl_c = KeyEvent::new_with_kind(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
            KeyEventKind::Press,
        );
        assert!(handle_key(ctrl_c, &mut input, &mut chat, &mut world));
        assert!(handle_key(
            key(KeyCode::Esc, KeyEventKind::Press),
            &mut input,
            &mut chat,
            &mut world
        ));
    }

    #[test]
    fn renders_full_frame_with_hud_radar_and_panel() {
        let mut world = playable_world();
        world.apply(&Packet::MetaGameState(crate::protocol::MetaGameState {
            team1: 3,
            team2: 4,
            spatula_pos: Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            controlled_by: 255,
            controlled_by_team: 255,
            kotc: None,
        }));
        world.apply(&Packet::SyncMe(SyncMe {
            player_id: 7,
            local_state_idx: 3,
            server_state_idx: 10,
            pos: Vec3 {
                x: 6.5,
                y: 3.0,
                z: 9.5,
            },
            climbing: false,
            rounds: 18,
            store: 200,
        }));
        let mut input = PlayerInput::new(0.0, 0.0);
        input.set_key(KEY_FORWARD, true);
        let mut stats = GameStats::default();
        stats.last_rtt_ms = Some(42);
        stats.packets_decoded = 123;
        let mut predictor = LocalPredictor::default();
        predictor.reset(Vec3 {
            x: 6.5,
            y: 3.0,
            z: 9.5,
        });
        let chat = ChatState::default();
        let frame = render_frame(
            96,
            28,
            &world,
            &input,
            &stats,
            &predictor,
            true,
            &chat,
            "Enter = chat",
        );
        let lines: Vec<&str> = frame.split("\r\n").collect();
        assert_eq!(lines.len(), 28);
        assert!(lines.iter().all(|line| line.chars().count() == 96));
        assert!(frame.contains("SHELL SHOCKERS (terminal)"));
        assert!(frame.contains("YOU #7 Hero [Blue] HP 100 ALIVE | EggK-47 18/200"));
        assert!(frame.contains("Spatula | map #28 Dirt Eggsmas | score 3-4"));
        assert!(frame.contains("RADAR 22u"));
        assert!(frame.contains("PLAYERS 2/18"));
        assert!(frame.contains("Hero"));
        assert!(frame.contains("Rival"));
        assert!(frame.contains("SPATULA FREE"));
        assert!(frame.contains("Enter = chat"));

        let mut chat = ChatState::default();
        chat.active = true;
        chat.buffer = "gg".to_string();
        let frame = render_frame(96, 28, &world, &input, &stats, &predictor, true, &chat, "");
        assert!(frame.contains("Say: gg_"));

        // Control characters from names/chat must not reach the terminal raw.
        world.push_feed("chat", "bad\u{1b}[31mname");
        let frame = render_frame(96, 28, &world, &input, &stats, &predictor, true, &chat, "");
        assert!(!frame.contains('\u{1b}'));
    }

    #[test]
    fn world_ammo_fixture_matches_reload_swap_test() {
        let mut world = playable_world();
        world.apply(&Packet::SwapWeapon {
            player_id: 7,
            weapon_idx: 1,
        });
        assert_eq!(world.local().unwrap().active_slot, 1);
        assert_eq!(
            world.local().unwrap().ammo[0],
            Ammo {
                rounds: 24,
                store: 200
            }
        );
    }
}
