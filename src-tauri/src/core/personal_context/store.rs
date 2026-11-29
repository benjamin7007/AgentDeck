use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

pub struct Store {
    pub(crate) conn: Connection,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if !meta.is_file() || meta.file_type().is_symlink() {
                anyhow::bail!("PROFILE_UNSAFE_PATH: state database is not a regular file");
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1 {
                    anyhow::bail!("PROFILE_UNSAFE_PATH: linked state database");
                }
            }
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS targets(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS proposals(id TEXT PRIMARY KEY,payload TEXT NOT NULL,status TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS previews(id TEXT PRIMARY KEY,payload TEXT NOT NULL,used INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS operations(id TEXT PRIMARY KEY,payload TEXT NOT NULL,status TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY,operation_id TEXT UNIQUE NOT NULL,action TEXT NOT NULL,before_text TEXT NOT NULL,after_text TEXT NOT NULL,source TEXT NOT NULL,created_at INTEGER NOT NULL);")?;
        Ok(Self { conn })
    }
    pub fn get<T: DeserializeOwned>(&self, table: &str, id: &str) -> Result<Option<T>> {
        debug_assert!(["targets", "proposals", "previews", "operations"].contains(&table));
        let raw: Option<String> = self
            .conn
            .query_row(
                &format!("SELECT payload FROM {table} WHERE id=?1"),
                [id],
                |r| r.get(0),
            )
            .optional()?;
        raw.map(|v| serde_json::from_str(&v).map_err(Into::into))
            .transpose()
    }
    pub fn target<T: Serialize>(&self, id: &str, value: &T) -> Result<()> {
        self.conn.execute("INSERT INTO targets(id,payload) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",params![id,serde_json::to_string(value)?])?;
        Ok(())
    }
    pub fn record<T: Serialize>(
        &self,
        table: &str,
        id: &str,
        value: &T,
        status: &str,
    ) -> Result<()> {
        debug_assert!(["proposals", "operations"].contains(&table));
        self.conn.execute(&format!("INSERT INTO {table}(id,payload,status) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload,status=excluded.status"),params![id,serde_json::to_string(value)?,status])?;
        Ok(())
    }
    pub fn pending<T: DeserializeOwned>(&self, table: &str) -> Result<Vec<T>> {
        debug_assert!(["proposals", "operations"].contains(&table));
        let mut stmt = self.conn.prepare(&format!(
            "SELECT payload FROM {table} WHERE status='pending' ORDER BY rowid"
        ))?;
        let strings = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        strings
            .into_iter()
            .map(|s| serde_json::from_str(&s).map_err(Into::into))
            .collect()
    }
    pub fn status(&self, table: &str, id: &str, status: &str) -> Result<()> {
        debug_assert!(["proposals", "operations"].contains(&table));
        self.conn.execute(
            &format!("UPDATE {table} SET status=?2 WHERE id=?1"),
            params![id, status],
        )?;
        Ok(())
    }
}
