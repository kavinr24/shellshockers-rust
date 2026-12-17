//! Small timed command script for live action tests and demos.
//!
//! Commands are separated by `;` or newlines. A script drives a `PlayerInput`:
//!
//! `wait 1.5; respawn; wait 1; hold wd 0.8; fire 0.5; swap 1; grenade 0.5; melee`
//!
//! `hold` takes a key word (`w`, `a`, `s`, `d`, `jump`, `scope`, `fire`) or a
//! combination (`w+d`, `wf`, `wasd`).

use crate::control::{KEY_BACK, KEY_FORWARD, KEY_JUMP, KEY_LEFT, KEY_RIGHT, KEY_SCOPE};
use crate::input::{ImmediateAction, PlayerInput};
use anyhow::{Context, Result, bail};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Wait(f64),
    Hold { keys: u8, fire: bool, seconds: f64 },
    Yaw(f64),
    Turn(f64),
    Pitch(f64),
    PitchBy(f64),
    Action(ImmediateAction),
}

#[derive(Debug, Clone)]
struct ActiveHold {
    keys: u8,
    fire: bool,
    until: Instant,
}

#[derive(Debug, Clone)]
pub struct ScriptRunner {
    steps: VecDeque<Step>,
    active: Option<ActiveHold>,
    finished: bool,
}

/// Parse a held-key specification into key bits plus the fire flag.
pub fn parse_hold_keys(spec: &str) -> Result<(u8, bool)> {
    let mut keys = 0u8;
    let mut fire = false;
    let spec = spec.trim().to_ascii_lowercase();
    if spec.is_empty() {
        bail!("hold needs a key, e.g. w, wd, w+d, jump, scope, fire");
    }
    for raw in spec.split(['+', ',']) {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let mut matched = false;
        match token {
            "forward" | "w" => {
                keys |= KEY_FORWARD;
                matched = true;
            }
            "back" | "backward" | "s" => {
                keys |= KEY_BACK;
                matched = true;
            }
            "left" | "a" => {
                keys |= KEY_LEFT;
                matched = true;
            }
            "right" | "d" => {
                keys |= KEY_RIGHT;
                matched = true;
            }
            "jump" | "space" | "j" => {
                keys |= KEY_JUMP;
                matched = true;
            }
            "scope" | "shift" | "aim" => {
                keys |= KEY_SCOPE;
                matched = true;
            }
            "fire" | "f" => {
                fire = true;
                matched = true;
            }
            _ => {}
        }
        if matched {
            continue;
        }
        // Allow compact forms like "wf", "wd", "wasd" when every char is a key.
        if token
            .chars()
            .all(|c| matches!(c, 'w' | 'a' | 's' | 'd' | 'j' | 'f'))
        {
            for c in token.chars() {
                match c {
                    'w' => keys |= KEY_FORWARD,
                    'a' => keys |= KEY_LEFT,
                    's' => keys |= KEY_BACK,
                    'd' => keys |= KEY_RIGHT,
                    'j' => keys |= KEY_JUMP,
                    'f' => fire = true,
                    _ => {}
                }
            }
            continue;
        }
        bail!("unknown hold key {token:?} (use w/a/s/d/jump/scope/fire, e.g. w+d or wf)");
    }
    if keys == 0 && !fire {
        bail!("hold needs at least one key or fire");
    }
    Ok((keys, fire))
}

fn parse_seconds(value: &str, what: &str) -> Result<f64> {
    let seconds: f64 = value
        .parse()
        .with_context(|| format!("{what} needs a number of seconds, got {value:?}"))?;
    if !seconds.is_finite() || seconds < 0.0 || seconds > 3600.0 {
        bail!("{what} must be between 0 and 3600 seconds");
    }
    Ok(seconds)
}

fn parse_angle(value: &str, what: &str) -> Result<f64> {
    let angle: f64 = value
        .parse()
        .with_context(|| format!("{what} needs a number in radians, got {value:?}"))?;
    if !angle.is_finite() {
        bail!("{what} must be a finite number");
    }
    Ok(angle)
}

impl ScriptRunner {
    pub fn parse(text: &str) -> Result<Self> {
        let mut steps = VecDeque::new();
        for raw in text.split([';', '\n']) {
            let command = raw.trim();
            if command.is_empty() || command.starts_with('#') {
                continue;
            }
            let (name, rest) = match command.split_once(char::is_whitespace) {
                Some((name, rest)) => (name.to_ascii_lowercase(), rest.trim()),
                None => (command.to_ascii_lowercase(), ""),
            };
            let step = match name.as_str() {
                "wait" => Step::Wait(parse_seconds(rest, "wait")?),
                "hold" | "move" => {
                    let mut parts = rest.split_whitespace();
                    let keys_spec = parts.next().context("hold needs <keys> <seconds>")?;
                    let secs = parts
                        .next()
                        .with_context(|| format!("hold {keys_spec} needs a duration in seconds"))?;
                    if parts.next().is_some() {
                        bail!("hold takes only <keys> <seconds>");
                    }
                    let (keys, fire) = parse_hold_keys(keys_spec)?;
                    Step::Hold {
                        keys,
                        fire,
                        seconds: parse_seconds(secs, "hold")?,
                    }
                }
                "fire" => {
                    let (keys, fire) = parse_hold_keys("f")?;
                    let seconds = if rest.is_empty() {
                        0.12
                    } else {
                        parse_seconds(rest, "fire")?
                    };
                    Step::Hold {
                        keys,
                        fire,
                        seconds,
                    }
                }
                "yaw" => Step::Yaw(parse_angle(rest, "yaw")?),
                "turn" => Step::Turn(parse_angle(rest, "turn")?),
                "pitch" => Step::Pitch(parse_angle(rest, "pitch")?),
                "lookup" | "pitchby" => Step::PitchBy(parse_angle(rest, "pitchby")?),
                "look" => {
                    let mut parts = rest.split_whitespace();
                    let dyaw = parse_angle(
                        parts.next().context("look needs <dyaw> <dpitch>")?,
                        "look dyaw",
                    )?;
                    let dpitch = parse_angle(
                        parts.next().context("look needs <dyaw> <dpitch>")?,
                        "look dpitch",
                    )?;
                    steps.push_back(Step::Turn(dyaw));
                    Step::PitchBy(dpitch)
                }
                "respawn" => Step::Action(ImmediateAction::Respawn),
                "reload" => Step::Action(ImmediateAction::Reload),
                "melee" => Step::Action(ImmediateAction::Melee),
                "team" | "switchteam" => Step::Action(ImmediateAction::SwitchTeam),
                "pause" => Step::Action(ImmediateAction::Pause),
                "keepalive" => Step::Action(ImmediateAction::KeepAlive),
                "swap" | "swapweapon" => {
                    let idx = if rest.is_empty() {
                        1
                    } else {
                        rest.parse::<u8>()
                            .context("swap takes weapon index 0 or 1")?
                    };
                    if idx > 1 {
                        bail!("swap takes weapon index 0 or 1");
                    }
                    Step::Action(ImmediateAction::SwapWeapon(idx))
                }
                "grenade" | "throw" => {
                    let power = if rest.is_empty() {
                        0.0
                    } else {
                        rest.parse::<f32>()
                            .context("grenade power must be a number from 0 to 1")?
                    };
                    if !power.is_finite() || !(0.0..=1.0).contains(&power) {
                        bail!("grenade power must be from 0 to 1");
                    }
                    Step::Action(ImmediateAction::ThrowGrenade(power))
                }
                "chat" => {
                    if rest.is_empty() {
                        bail!("chat needs a message");
                    }
                    let text: String = rest.chars().take(64).collect();
                    Step::Action(ImmediateAction::Chat(text))
                }
                "class" | "changecharacter" => {
                    let idx: u8 = rest
                        .parse()
                        .context("class takes a class index from 0 to 6")?;
                    if idx > 6 {
                        bail!("class takes a class index from 0 to 6");
                    }
                    Step::Action(ImmediateAction::ChangeCharacter(idx))
                }
                other => bail!("unknown script command {other:?}"),
            };
            steps.push_back(step);
        }
        Ok(Self {
            steps,
            active: None,
            finished: false,
        })
    }

    #[allow(dead_code)]
    pub fn is_finished(&self) -> bool {
        self.finished && self.active.is_none() && self.steps.is_empty()
    }

    pub fn remaining_steps(&self) -> usize {
        self.steps.len()
    }

    /// Advance the script at time `now`, updating input state and queuing actions.
    pub fn update(&mut self, now: Instant, input: &mut PlayerInput) {
        if self.finished {
            return;
        }
        loop {
            if let Some(active) = &self.active {
                if now < active.until {
                    input.set_held(active.keys, active.fire);
                    return;
                }
                self.active = None;
                input.clear_held();
            }
            let Some(step) = self.steps.pop_front() else {
                input.clear_held();
                self.finished = true;
                return;
            };
            match step {
                Step::Wait(seconds) => {
                    input.clear_held();
                    if seconds > 0.0 {
                        self.active = Some(ActiveHold {
                            keys: 0,
                            fire: false,
                            until: now + Duration::from_secs_f64(seconds),
                        });
                        return;
                    }
                }
                Step::Hold {
                    keys,
                    fire,
                    seconds,
                } => {
                    input.set_held(keys, fire);
                    if seconds > 0.0 {
                        self.active = Some(ActiveHold {
                            keys,
                            fire,
                            until: now + Duration::from_secs_f64(seconds),
                        });
                        return;
                    }
                }
                Step::Yaw(yaw) => input.set_view(yaw, input.pitch),
                Step::Turn(delta) => input.turn(delta, 0.0),
                Step::Pitch(pitch) => input.set_view(input.yaw, pitch),
                Step::PitchBy(delta) => input.turn(0.0, delta),
                Step::Action(action) => input.queue(action),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{KEY_BACK, KEY_FIRE, KEY_FORWARD, KEY_LEFT, KEY_RIGHT};

    #[test]
    fn parses_key_combinations() {
        assert_eq!(parse_hold_keys("w").unwrap(), (KEY_FORWARD, false));
        assert_eq!(
            parse_hold_keys("w+d").unwrap(),
            (KEY_FORWARD | KEY_RIGHT, false)
        );
        assert_eq!(
            parse_hold_keys("s+a+shift").unwrap(),
            (KEY_BACK | KEY_LEFT | KEY_SCOPE, false)
        );
        assert_eq!(parse_hold_keys("wf").unwrap(), (KEY_FORWARD, true));
        assert_eq!(parse_hold_keys("fire").unwrap(), (0, true));
        assert_eq!(
            parse_hold_keys("wasd+jump").unwrap(),
            (
                KEY_FORWARD | KEY_BACK | KEY_LEFT | KEY_RIGHT | KEY_JUMP,
                false
            )
        );
        assert!(parse_hold_keys("").is_err());
        assert!(parse_hold_keys("banana").is_err());
    }

    #[test]
    fn parses_commands_and_reports_errors() {
        let runner = ScriptRunner::parse(
            "# demo\nwait 0.2; respawn; yaw 1.0; turn 0.25; pitch -0.1; hold wd 0.8;\n\
             fire 0.4; swap 1; grenade 0.5; melee; reload; chat hello world; class 2; keepalive; pause",
        )
        .unwrap();
        assert_eq!(runner.remaining_steps(), 15);
        assert!(ScriptRunner::parse("warp 1").is_err());
        assert!(ScriptRunner::parse("swap 2").is_err());
        assert!(ScriptRunner::parse("grenade 2").is_err());
        assert!(ScriptRunner::parse("hold w").is_err());
        assert!(ScriptRunner::parse("chat").is_err());
    }

    #[test]
    fn runs_timed_holds_and_queues_actions_in_order() {
        let base = Instant::now();
        let mut input = PlayerInput::default();
        let mut runner = ScriptRunner::parse(
            "wait 0.5; yaw 1.0; turn 0.25; hold wf 1.0; swap 1; grenade 0.5; melee; reload",
        )
        .unwrap();

        runner.update(base, &mut input);
        assert_eq!(input.keys(), 0);
        assert!(!input.fire_held());

        runner.update(base + Duration::from_millis(600), &mut input);
        assert!((input.yaw - 1.25).abs() < 1e-9);
        assert_eq!(input.keys(), KEY_FORWARD);
        assert!(input.fire_held());
        assert_eq!(input.outgoing_sample(0).shots, 1);
        assert!(input.take_actions().is_empty());

        runner.update(base + Duration::from_millis(1200), &mut input);
        assert_eq!(input.keys(), KEY_FORWARD);
        runner.update(base + Duration::from_millis(1650), &mut input);
        assert_eq!(input.keys(), 0);
        assert!(!input.fire_held());
        assert!(runner.is_finished());
        assert_eq!(
            input.take_actions(),
            vec![
                ImmediateAction::SwapWeapon(1),
                ImmediateAction::ThrowGrenade(0.5),
                ImmediateAction::Melee,
                ImmediateAction::Reload,
            ]
        );
    }

    #[test]
    fn hold_releases_exactly_at_end_time() {
        let base = Instant::now();
        let mut input = PlayerInput::default();
        let mut runner = ScriptRunner::parse("hold w 0.5; fire 0.1").unwrap();
        runner.update(base, &mut input);
        assert_eq!(input.keys(), KEY_FORWARD);
        runner.update(base + Duration::from_millis(510), &mut input);
        assert_eq!(input.keys(), 0);
        assert!(input.fire_held());
        assert_eq!(input.outgoing_sample(0).keys & KEY_FIRE, KEY_FIRE);
        runner.update(base + Duration::from_millis(650), &mut input);
        assert!(!input.fire_held());
        assert!(runner.is_finished());
    }
}
