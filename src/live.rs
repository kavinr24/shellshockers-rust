//! Shared state between the async live game task and the 3D window.
//!
//! The network loop owns the authoritative `World` and prediction; the window
//! reads snapshots and writes the local input state (view angles, held keys,
//! queued actions).

use crate::collision::CollisionGrid;
use crate::input::PlayerInput;
use crate::prediction::LocalPredictor;
use crate::world::World;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct LiveStats {
    pub frames_received: u64,
    pub packets_decoded: u64,
    pub players_seen: u64,
    pub sync_sent: u64,
    pub actions_sent: u64,
    pub fire: u64,
    pub deaths: u64,
    pub respawns: u64,
    pub decode_errors: u64,
    pub last_rtt_ms: Option<u128>,
    pub last_prediction_error: f32,
    pub prediction_snaps: u64,
}

#[derive(Debug)]
pub struct LiveView {
    pub world: World,
    /// Local input edited by the window and drained by the network loop.
    pub input: PlayerInput,
    pub joined: bool,
    pub alive: bool,
    pub my_player_id: Option<u8>,
    /// Local movement predictor. The live window steps it every frame with
    /// real frame time; the network task closes samples and applies acks.
    pub predictor: LocalPredictor,
    pub map_idx: Option<u8>,
    pub map_dir: Option<PathBuf>,
    pub map_error: Option<String>,
    /// Collision grid built from the live manifest once assets load.
    pub collision: Option<Arc<CollisionGrid>>,
    pub status: String,
    pub finished: bool,
    pub error: Option<String>,
    pub quit: bool,
    pub stats: LiveStats,
    pub sequence: u64,
}

impl Default for LiveView {
    fn default() -> Self {
        Self {
            world: World::new(),
            input: PlayerInput::default(),
            joined: false,
            alive: false,
            my_player_id: None,
            predictor: LocalPredictor::default(),
            map_idx: None,
            map_dir: None,
            map_error: None,
            collision: None,
            status: "Connecting to game server...".to_string(),
            finished: false,
            error: None,
            quit: false,
            stats: LiveStats::default(),
            sequence: 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SharedLive(Arc<Mutex<LiveView>>);

impl SharedLive {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lock(&self) -> MutexGuard<'_, LiveView> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
