//! Saved guest session (created by `tools/get_session.py` through the real web login).

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(rename = "firebaseId")]
    pub firebase_id: String,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub session: i64,
    #[serde(default, rename = "savedAt")]
    pub saved_at: Option<u64>,
}

impl Session {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| {
            format!(
                "could not read session file {} (run: python tools/get_session.py --out analysis/session.json)",
                path.display()
            )
        })?;
        let session: Session = serde_json::from_str(&text)
            .with_context(|| format!("invalid session JSON in {}", path.display()))?;
        if session.firebase_id.is_empty() || session.session_id.is_empty() {
            bail!(
                "session file {} is missing firebaseId or sessionId",
                path.display()
            );
        }
        Ok(session)
    }

    pub fn short_id(&self) -> String {
        match self.id {
            Some(id) => format!("player #{id}"),
            None => "guest".to_string(),
        }
    }
}
