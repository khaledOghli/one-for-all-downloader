//! SQLite persistence for jobs and settings.

use crate::Result;
use crate::model::{Follow, Job, Settings};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

#[derive(Debug)]
pub struct Store(Mutex<Connection>);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let c = Connection::open(path)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS jobs (id TEXT PRIMARY KEY, created INTEGER NOT NULL, body TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS follows (id TEXT PRIMARY KEY, body TEXT NOT NULL);
             PRAGMA user_version = 1;",
        )?;
        Ok(Self(Mutex::new(c)))
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        f(&self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn jobs(&self) -> Result<Vec<Job>> {
        self.with(|c| {
            let mut q = c.prepare("SELECT body FROM jobs ORDER BY created")?;
            let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
            // A record from a future version should not take the whole list down.
            Ok(rows.iter().filter_map(|b| serde_json::from_str(b).inspect_err(|e| tracing::warn!("skipping unreadable job: {e}")).ok()).collect())
        })
    }

    pub fn save(&self, job: &Job) -> Result<()> {
        let body = serde_json::to_string(job)?;
        self.with(|c| {
            c.execute("INSERT INTO jobs VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET body = ?3", params![job.id, job.created_at, body])?;
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM jobs WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    pub fn follows(&self) -> Result<Vec<Follow>> {
        self.with(|c| {
            let mut q = c.prepare("SELECT body FROM follows ORDER BY rowid")?;
            let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows.iter().filter_map(|b| serde_json::from_str(b).ok()).collect())
        })
    }

    pub fn save_follow(&self, f: &Follow) -> Result<()> {
        let body = serde_json::to_string(f)?;
        self.with(|c| {
            c.execute("INSERT INTO follows VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET body = ?2", params![f.id, body])?;
            Ok(())
        })
    }

    pub fn delete_follow(&self, id: &str) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM follows WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    pub fn settings(&self) -> Result<Option<Settings>> {
        self.with(|c| {
            let body: Option<String> = c.query_row("SELECT body FROM settings WHERE id = 1", [], |r| r.get(0)).optional()?;
            Ok(body.and_then(|b| serde_json::from_str(&b).ok()))
        })
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let body = serde_json::to_string(s)?;
        self.with(|c| {
            c.execute("INSERT INTO settings VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET body = ?1", [body])?;
            Ok(())
        })
    }
}
