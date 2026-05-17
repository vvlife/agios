use std::path::PathBuf;

use anyhow::Result;
use chrono::Utc;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use tracing::info;

use crate::types::Checkpoint;

pub struct Storage {
    db: std::sync::Mutex<Connection>,
    data_dir: PathBuf,
}

impl Storage {
    pub fn new(agios_dir: &PathBuf) -> Result<Self> {
        let data_dir = agios_dir.join("data");
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join("agios.db");
        let db = Connection::open(&db_path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS checkpoints (
                hash TEXT PRIMARY KEY,
                parent TEXT,
                agent_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                step INTEGER NOT NULL,
                message_count INTEGER NOT NULL,
                timestamp TEXT NOT NULL,
                data BLOB NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_session ON checkpoints(session_id);
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                agent_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'active'
            );",
        )?;
        info!("Storage initialized at {}", db_path.display());
        Ok(Self { db: std::sync::Mutex::new(db), data_dir })
    }

    pub fn hash_messages(agent_id: &str, session_id: &str, step: u32, data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"agios-checkpoint-v1");
        hasher.update(agent_id.as_bytes());
        hasher.update(session_id.as_bytes());
        hasher.update(&step.to_le_bytes());
        hasher.update(data);
        hex::encode(hasher.finalize())
    }

    pub fn save_checkpoint(&self, parent: Option<&str>, agent_id: &str, session_id: &str, step: u32, data: &[u8]) -> Result<Checkpoint> {
        let timestamp = Utc::now().to_rfc3339();
        let hash = Self::hash_messages(agent_id, session_id, step, data);
        let message_count = 0;
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT OR REPLACE INTO checkpoints (hash, parent, agent_id, session_id, step, message_count, timestamp, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![hash, parent, agent_id, session_id, step, message_count, timestamp, data],
        )?;
        db.execute(
            "INSERT OR REPLACE INTO sessions (id, agent_id, created_at, updated_at, status) VALUES (?1, ?2, COALESCE((SELECT created_at FROM sessions WHERE id=?1), ?3), ?3, 'active')",
            rusqlite::params![session_id, agent_id, timestamp],
        )?;
        Ok(Checkpoint { hash: hash.clone(), parent: parent.map(String::from), agent_id: agent_id.into(), session_id: session_id.into(), step, message_count, timestamp })
    }

    pub fn load_checkpoint(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare("SELECT data FROM checkpoints WHERE hash = ?1")?;
        let mut rows = stmt.query(rusqlite::params![hash])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }

    pub fn latest_checkpoint(&self, session_id: &str) -> Result<Option<(Checkpoint, Vec<u8>)>> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare(
            "SELECT hash, parent, agent_id, session_id, step, message_count, timestamp, data FROM checkpoints WHERE session_id = ?1 ORDER BY step DESC, rowid DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(rusqlite::params![session_id])?;
        match rows.next()? {
            Some(row) => {
                let cp = Checkpoint {
                    hash: row.get(0)?,
                    parent: row.get(1)?,
                    agent_id: row.get(2)?,
                    session_id: row.get(3)?,
                    step: row.get(4)?,
                    message_count: row.get(5)?,
                    timestamp: row.get(6)?,
                };
                let data: Vec<u8> = row.get(7)?;
                Ok(Some((cp, data)))
            }
            None => Ok(None),
        }
    }

    pub fn list_sessions(&self) -> Result<Vec<(String, String, String, String)>> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare(
            "SELECT id, agent_id, created_at, status FROM sessions ORDER BY updated_at DESC LIMIT 20",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))
        })?;
        let mut sessions = Vec::new();
        for r in rows {
            sessions.push(r?);
        }
        Ok(sessions)
    }

    pub fn artifacts_dir(&self) -> PathBuf {
        self.data_dir.join("artifacts")
    }
}
