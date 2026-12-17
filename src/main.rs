//! Headless Shell Shockers Rust client (milestone 1).
//!
//! Flow: saved guest session -> matchmaker region list + ping -> findGame ->
//! game server joinGame handshake -> decode and log live packets.

mod assets;
mod buffer;
mod collision;
mod control;
mod game;
mod guns;
mod input;
mod live;
mod liveview;
mod mapdata;
mod maps;
mod matchmaker;
mod prediction;
mod protocol;
mod render;
mod script;
mod session;
mod terminal;
mod world;

use anyhow::{Context, Result, bail};
use session::Session;
use std::path::PathBuf;
use std::time::Duration;

const USAGE: &str = "\
shellshockers-rs - headless Shell Shockers network client

USAGE:
  shellshockers-rs [options]

OPTIONS:
  --session <path>     Guest session JSON (default: analysis/session.json)
  --region <id>        Region id, e.g. uswest (default: lowest measured ping)
  --game-type <0-3>    0 FFA, 1 Teams, 2 Spatula, 3 KOTC (default: 2)
  --play-type <0-2>    0 join public, 1 create private, 2 join private (default: 0)
  --map <idx>          Map index 0-115 for create private (requires --play-type 1)
  --game <link|code>   Join a game from a share link (https://shellshock.io/#code)
                       or a plain game code
  --list-maps          Print the live map catalog and exit
  --inspect-map-dir <dir>  Parse a map folder from tools/map_assets.py and print stats
  --render <dir>       Open the 3D map viewer for a map folder (manifest + map.glb)
  --screenshot <path>  With --render: draw one offscreen frame to PNG and exit
  --camera <x,y,z,yaw,pitch>  Starting camera for --render (radians)
  --name <name>        Player name (default: RustyEgg<id mod 1000>)
  --class <0-6>        Loadout/class index (default: 0)
  --seconds <n>        How long to stay in the game (default: 20; with --play: until Esc)
  --play               Playable terminal mode: keyboard, HUD, radar, chat, scoreboard
  --play3d             3D desktop game window (live network, mouse look, HUD)
  --topdown            Start the 3D window in top-down camera mode (implies --play3d)
  --control            Respawn and send live syncMe movement packets
  --move               Hold forward (W) while alive (implies --control)
  --yaw <radians>      View yaw for control packets (default: 0)
  --pitch <radians>    View pitch for control packets (default: 0)
  --script <commands>  Timed live action script (implies --control), e.g.
                       wait 1; respawn; wait 1; yaw 0.5; hold w 1; fire 0.5; reload
  --keepalive <secs>   Also send keepAlive every n seconds (optional)
  --hide-badge         Set the hide-badge flag in joinGame
  --dump-state <path>  Write the final world model JSON snapshot to this path
  --list-regions       Only fetch and ping regions, then exit
  -h, --help           Show this help

3D CONTROLS (--play3d):
  Click window to capture the mouse. W A S D move, Space jump/respawn, LMB/J fire,
  R reload, E/1/2 swap, Q grenade, F melee, V hold scope, M toggle top-down view,
  N toggle full 2D map, Tab hold scoreboard, Enter chat, P release/recapture mouse
  without leaving the game, Esc release mouse then close window.

PLAY CONTROLS (--play):
  W A S D move, Space jump, V scope, J hold fire, R reload, E swap weapon,
  Q grenade, F melee, P pause, arrows look, T/Space respawn when dead,
  Enter chat, Esc or Ctrl+C quit.
  A terminal of at least 80x24 is recommended.

GET A SESSION:
  python tools/get_session.py --out analysis/session.json
";

struct Args {
    session: PathBuf,
    region: Option<String>,
    game_type: u8,
    play_type: u8,
    map: Option<u8>,
    game: Option<String>,
    list_maps: bool,
    inspect_map_dir: Option<PathBuf>,
    render: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    camera: Option<String>,
    name: Option<String>,
    class_idx: u8,
    seconds: Option<u64>,
    play: bool,
    play3d: bool,
    topdown: bool,
    hide_badge: bool,
    dump_state: Option<PathBuf>,
    list_regions: bool,
    control: bool,
    move_forward: bool,
    yaw: f64,
    pitch: f64,
    script: Option<String>,
    keepalive_seconds: Option<u64>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            session: PathBuf::from("analysis/session.json"),
            region: None,
            game_type: 2,
            play_type: 0,
            map: None,
            game: None,
            list_maps: false,
            inspect_map_dir: None,
            render: None,
            screenshot: None,
            camera: None,
            name: None,
            class_idx: 0,
            seconds: None,
            play: false,
            play3d: false,
            topdown: false,
            hide_badge: false,
            dump_state: None,
            list_regions: false,
            control: false,
            move_forward: false,
            yaw: 0.0,
            pitch: 0.0,
            script: None,
            keepalive_seconds: None,
        }
    }
}

fn next_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    args.next()
        .with_context(|| format!("missing value for {flag}"))
}

fn parse_args() -> Result<Args> {
    let mut parsed = Args::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--session" => parsed.session = PathBuf::from(next_value(&mut args, &arg)?),
            "--region" => parsed.region = Some(next_value(&mut args, &arg)?),
            "--game-type" => {
                parsed.game_type = next_value(&mut args, &arg)?
                    .parse()
                    .context("--game-type must be 0..3")?
            }
            "--play-type" => {
                parsed.play_type = next_value(&mut args, &arg)?
                    .parse()
                    .context("--play-type must be 0..2")?
            }
            "--map" => {
                let idx: u8 = next_value(&mut args, &arg)?
                    .parse()
                    .context("--map must be a map index 0..115")?;
                if maps::map_info(idx).is_none() {
                    bail!(
                        "--map index {idx} is not in the live map catalog (0..{})",
                        maps::MAPS.len() - 1
                    );
                }
                parsed.map = Some(idx);
            }
            "--game" | "--join" | "--game-link" => {
                parsed.game = Some(next_value(&mut args, &arg)?)
            }
            "--list-maps" => parsed.list_maps = true,
            "--inspect-map-dir" => {
                parsed.inspect_map_dir = Some(PathBuf::from(next_value(&mut args, &arg)?))
            }
            "--render" => parsed.render = Some(PathBuf::from(next_value(&mut args, &arg)?)),
            "--screenshot" => {
                parsed.screenshot = Some(PathBuf::from(next_value(&mut args, &arg)?))
            }
            "--camera" => parsed.camera = Some(next_value(&mut args, &arg)?),
            "--name" => parsed.name = Some(next_value(&mut args, &arg)?),
            "--class" => {
                parsed.class_idx = next_value(&mut args, &arg)?
                    .parse()
                    .context("--class must be a number 0..6")?
            }
            "--seconds" => {
                parsed.seconds = Some(
                    next_value(&mut args, &arg)?
                        .parse()
                        .context("--seconds must be a non-negative integer")?,
                )
            }
            "--play" => {
                parsed.play = true;
                parsed.control = true;
            }
            "--play3d" => {
                parsed.play3d = true;
                parsed.control = true;
            }
            "--topdown" => {
                parsed.play3d = true;
                parsed.topdown = true;
                parsed.control = true;
            }
            "--control" => parsed.control = true,
            "--move" => {
                parsed.control = true;
                parsed.move_forward = true;
            }
            "--yaw" => {
                parsed.yaw = next_value(&mut args, &arg)?
                    .parse()
                    .context("--yaw must be a number in radians")?
            }
            "--pitch" => {
                parsed.pitch = next_value(&mut args, &arg)?
                    .parse()
                    .context("--pitch must be a number in radians")?
            }
            "--script" => {
                parsed.script = Some(next_value(&mut args, &arg)?);
                parsed.control = true;
            }
            "--keepalive" => {
                let secs: u64 = next_value(&mut args, &arg)?
                    .parse()
                    .context("--keepalive must be a positive integer number of seconds")?;
                if secs == 0 {
                    bail!("--keepalive must be at least 1 second");
                }
                parsed.keepalive_seconds = Some(secs);
            }
            "--hide-badge" => parsed.hide_badge = true,
            "--dump-state" => parsed.dump_state = Some(PathBuf::from(next_value(&mut args, &arg)?)),
            "--list-regions" | "--regions-only" => parsed.list_regions = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            other => bail!("unknown argument {other:?} (try --help)"),
        }
    }
    if parsed.game_type > 3 {
        bail!("--game-type must be 0..3");
    }
    if parsed.play_type > 2 {
        bail!("--play-type must be 0..2");
    }
    if parsed.class_idx > 6 {
        bail!("--class must be 0..6");
    }
    if parsed.play && parsed.script.is_some() {
        bail!("--play and --script cannot be used together");
    }
    if parsed.play && parsed.play3d {
        bail!("--play and --play3d cannot be used together");
    }
    if parsed.play3d && parsed.script.is_some() {
        bail!("--play3d and --script cannot be used together");
    }
    if parsed.map.is_some() && parsed.play_type != 1 {
        bail!("--map requires --play-type 1 (create private)");
    }
    if parsed.game.is_some() && parsed.map.is_some() {
        bail!("--game and --map cannot be used together");
    }
    if let Some(game) = &parsed.game {
        matchmaker::parse_game_code(game)?;
    }
    if parsed.screenshot.is_some() && parsed.render.is_none() {
        bail!("--screenshot requires --render <dir>");
    }
    if parsed.camera.is_some() && parsed.render.is_none() {
        bail!("--camera requires --render <dir>");
    }
    Ok(parsed)
}

fn default_name(session: &Session) -> String {
    format!("RustyEgg{:03}", session.id.unwrap_or(0) % 1000)
}

async fn run(args: Args) -> Result<()> {
    if args.list_maps {
        maps::print_catalog();
        return Ok(());
    }
    if let Some(dir) = &args.inspect_map_dir {
        mapdata::inspect_directory(dir)?;
        return Ok(());
    }
    if let Some(dir) = &args.render {
        let scene = render::SceneData::load(dir)?;
        println!("[render] loaded {}", scene.summary());
        let camera = args
            .camera
            .as_deref()
            .map(render::Camera::parse)
            .transpose()?;
        if let Some(path) = &args.screenshot {
            let camera = camera.unwrap_or(scene.camera_start);
            render::render_screenshot(&scene, &camera, 1280, 720, path)?;
            println!("[render] wrote screenshot {}", path.display());
            return Ok(());
        }
        render::run_viewer(scene, camera)?;
        return Ok(());
    }
    let session = Session::load(&args.session)?;
    println!(
        "[main] loaded session {} from {} (savedAt={})",
        session.short_id(),
        args.session.display(),
        session
            .saved_at
            .map(|t| t.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    );

    let found = if let Some(input) = &args.game {
        let code = matchmaker::parse_game_code(input)?;
        println!("[match] joining game link/code {code:?} via matchmaker...");
        matchmaker::join_game(&session.session_id, &code).await?
    } else {
        println!("[match] fetching regions from matchmaker...");
        let mut regions = matchmaker::fetch_regions().await?;
        println!("[match] probing {} regions...", regions.len());
        matchmaker::probe_regions(&mut regions).await;
        matchmaker::print_regions(&regions);

        if args.list_regions {
            return Ok(());
        }

        let chosen = matchmaker::choose_region(&regions, args.region.as_deref())?;
        println!(
            "[main] selected region {} (ping={})",
            chosen.id,
            chosen
                .ping_ms
                .map(|ms| format!("{ms} ms"))
                .unwrap_or_else(|| "n/a".to_string())
        );

        println!(
            "[match] findGame region={} playType={} gameType={} ...",
            chosen.id, args.play_type, args.game_type
        );
        matchmaker::find_game(
            &session.session_id,
            &chosen.id,
            args.play_type,
            args.game_type,
            args.map,
        )
        .await?
    };
    println!(
        "[match] gameFound: region={} subdomain={} id={} uuid={} private={} noobLobby={}",
        found.region, found.subdomain, found.id, found.uuid, found.private, found.noob_lobby
    );
    println!(
        "[match] share link: {}   (game code: {})",
        game::game_share_link(&found),
        found.id
    );

    let player_name = args.name.unwrap_or_else(|| default_name(&session));
    let duration = if args.play || args.play3d {
        args.seconds.map(Duration::from_secs)
    } else {
        Some(Duration::from_secs(args.seconds.unwrap_or(20)))
    };
    let keepalive = args
        .keepalive_seconds
        .or(if args.play || args.play3d { Some(5) } else { None })
        .map(Duration::from_secs);
    if args.play3d {
        let live = live::SharedLive::new();
        let opts = game::GameRunOptions {
            player_name,
            class_idx: args.class_idx,
            hide_badge: args.hide_badge,
            duration,
            play: false,
            control: true,
            move_forward: false,
            yaw: args.yaw,
            pitch: args.pitch,
            dump_state: args.dump_state,
            script: None,
            keepalive,
            live: Some(live.clone()),
            map_cache_dir: PathBuf::from("analysis/maps"),
        };
        let live_task = live.clone();
        let found_task = found.clone();
        let session_task = session.clone();
        let mut handle = tokio::spawn(async move {
            let result = game::run_game(&found_task, &session_task, opts).await;
            if let Err(err) = &result {
                let mut view = live_task.lock();
                view.error = Some(format!("{err:#}"));
                view.status = "CONNECTION FAILED".to_string();
                view.finished = true;
                view.sequence += 1;
            }
            result
        });
        let view_result = liveview::run_live_viewer(live.clone(), args.topdown);
        live.lock().quit = true;
        view_result?;
        let stats_result = tokio::select! {
            res = &mut handle => match res {
                Ok(result) => result,
                Err(join) => bail!("game task failed: {join}"),
            },
            _ = tokio::time::sleep(Duration::from_secs(3)) => {
                handle.abort();
                println!("[main] network task did not stop in time; aborted");
                return Ok(());
            }
        };
        let stats = stats_result?;
        println!(
            "[main] finished: decoded {} packets from {} frames ({} decode errors)",
            stats.packets_decoded, stats.frames_received, stats.decode_errors
        );
        return Ok(());
    }
    let opts = game::GameRunOptions {
        player_name,
        class_idx: args.class_idx,
        hide_badge: args.hide_badge,
        duration,
        play: args.play,
        control: args.control,
        move_forward: args.move_forward,
        yaw: args.yaw,
        pitch: args.pitch,
        dump_state: args.dump_state,
        script: args.script,
        keepalive,
        live: None,
        map_cache_dir: PathBuf::from("analysis/maps"),
    };
    let stats = game::run_game(&found, &session, opts).await?;
    println!(
        "[main] finished: decoded {} packets from {} frames ({} decode errors)",
        stats.packets_decoded, stats.frames_received, stats.decode_errors
    );
    Ok(())
}

#[tokio::main]
async fn main() {
    // tokio-tungstenite enables rustls without choosing a crypto provider.
    // ring is deprecated in rustls for lacking post-quantum support, but it builds
    // without extra native tooling on Windows, so keep it for now.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let args = match parse_args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("error: {e:#}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(args).await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
