//! SQLite access: connection setup (WAL), migration runner, async wrapper.
//!
//! All query helpers in submodules are synchronous functions taking a
//! `&Connection` / `&mut Connection`; async callers go through [`Db::call`],
//! which runs them on the blocking pool.

pub mod agent_auth;
pub mod agent_data;
pub mod agent_owner;
pub mod att_repair;
pub mod attachments;
pub mod auth;
pub mod calendar;
pub mod categories;
pub mod contacts;
pub mod delete_log;
pub mod devices;
pub mod drafts;
pub mod expire;
pub mod filters;
pub mod gmail_drafts;
pub mod home;
pub mod imap_jobs;
pub mod imap_queue;
pub mod inbox_out;
pub mod keyset;
pub mod notice;
pub mod outbox;
pub mod outbox_attachments;
pub mod prefs;
pub mod project_timeline;
pub mod projects;
pub mod push;
pub mod read_state;
pub mod rule_runs;
pub mod rules;
pub mod search;
pub mod search_compound;
pub mod search_query;
pub mod search_snap;
pub mod search_suggest;
pub mod send_keys;
pub mod sender_counts;
pub mod sent;
pub mod signatures;
pub mod size_labels;
pub mod smart_rules;
pub mod snippets;
pub mod stats;
pub mod thread_state;
pub mod threads;
pub mod today;
pub mod trash;
pub mod triage_log;
pub mod vocab_words;
pub mod workflow;
pub mod zero;

use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, params};

pub use threads::Container;

/// Ordered list of embedded migrations: (version, sql).
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../../migrations/001_init.sql")),
    (2, include_str!("../../migrations/002_suggest_feed.sql")),
    (3, include_str!("../../migrations/003_pending_repairs.sql")),
    (4, include_str!("../../migrations/004_workflow.sql")),
    (5, include_str!("../../migrations/005_ai_calendar.sql")),
    (6, include_str!("../../migrations/006_dev.sql")),
    (7, include_str!("../../migrations/007_thread_state.sql")),
    (8, include_str!("../../migrations/008_snippets.sql")),
    (9, include_str!("../../migrations/009_sender_index.sql")),
    (10, include_str!("../../migrations/010_trash.sql")),
    (11, include_str!("../../migrations/011_trash_dest.sql")),
    (12, include_str!("../../migrations/012_signatures.sql")),
    (
        13,
        include_str!("../../migrations/013_attachment_names.sql"),
    ),
    (14, include_str!("../../migrations/014_push.sql")),
    (
        15,
        include_str!("../../migrations/015_sender_categories.sql"),
    ),
    (16, include_str!("../../migrations/016_todo.sql")),
    (17, include_str!("../../migrations/017_auth.sql")),
    (18, include_str!("../../migrations/018_zero_days.sql")),
    (
        19,
        include_str!("../../migrations/019_delete_proposals.sql"),
    ),
    (20, include_str!("../../migrations/020_attachment_meta.sql")),
    (
        21,
        include_str!("../../migrations/021_outbox_attachments.sql"),
    ),
    (22, include_str!("../../migrations/022_calendar.sql")),
    (23, include_str!("../../migrations/023_scale.sql")),
    (24, include_str!("../../migrations/024_imap_queue.sql")),
    (25, include_str!("../../migrations/025_outbox_append.sql")),
    (26, include_str!("../../migrations/026_drafts.sql")),
    (27, include_str!("../../migrations/027_vocab.sql")),
    (28, include_str!("../../migrations/028_drafts_rev.sql")),
    (29, include_str!("../../migrations/029_message_star.sql")),
    (31, include_str!("../../migrations/031_draft_origin.sql")),
    (32, include_str!("../../migrations/032_vocab_words.sql")),
    (
        33,
        include_str!("../../migrations/033_draft_appended_at.sql"),
    ),
    (34, include_str!("../../migrations/034_search_snaps.sql")),
    (35, include_str!("../../migrations/035_outbox_batch.sql")),
    (36, include_str!("../../migrations/036_projects.sql")),
    (
        37,
        include_str!("../../migrations/037_attachment_blob_of.sql"),
    ),
    (38, include_str!("../../migrations/038_rule_runs.sql")),
    (39, include_str!("../../migrations/039_arrival_hours.sql")),
    (40, include_str!("../../migrations/040_action_hours.sql")),
    (41, include_str!("../../migrations/041_devices.sql")),
    (42, include_str!("../../migrations/042_size_labels.sql")),
    (43, include_str!("../../migrations/043_zero.sql")),
    (44, include_str!("../../migrations/044_agent_auth.sql")),
    (45, include_str!("../../migrations/045_agent_data.sql")),
    (46, include_str!("../../migrations/046_send_keys.sql")),
];

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("blocking task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
    #[error("db mutex poisoned")]
    Poisoned,
}

pub type DbResult<T> = Result<T, DbError>;

/// Shared handle to the single SQLite connection.
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Db")
    }
}

impl Db {
    /// Open (creating parent dirs), apply PRAGMAs and run migrations.
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        // Create the file 0600 before SQLite does (it would use the umask), then open it.
        #[cfg(unix)]
        restrict_db_file(path)?;
        Self::init(Connection::open(path)?)
    }

    /// Fresh in-memory database with the full schema (tests).
    pub fn open_in_memory() -> DbResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> DbResult<Self> {
        configure(&conn)?;
        migrate(&mut conn)?;
        conn.execute_batch("PRAGMA optimize")?;
        LAST_OPTIMIZE.fetch_max(now_unix(), Ordering::Relaxed);
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run `f` with the connection on tokio's blocking pool.
    pub async fn call<F, R>(&self, f: F) -> DbResult<R>
    where
        F: FnOnce(&mut Connection) -> DbResult<R> + Send + 'static,
        R: Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().map_err(|_| DbError::Poisoned)?;
            optimize_if_due(&guard);
            f(&mut guard)
        })
        .await?
    }

    /// Run `f` synchronously on the current thread (tests, non-async contexts).
    pub fn with_conn<F, R>(&self, f: F) -> DbResult<R>
    where
        F: FnOnce(&mut Connection) -> DbResult<R>,
    {
        let mut guard = self.conn.lock().map_err(|_| DbError::Poisoned)?;
        f(&mut guard)
    }
}

/// Create the DB file with mode 0600 if missing; tighten an existing one (and WAL/SHM side files).
#[cfg(unix)]
fn restrict_db_file(path: &Path) -> DbResult<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    for suffix in ["", "-wal", "-shm"] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        let p = std::path::PathBuf::from(p);
        if p.exists() {
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(())
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    // journal_mode returns a row; in-memory DBs report "memory", which is fine.
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = -65536; PRAGMA mmap_size = 268435456; PRAGMA temp_store = MEMORY;",
    )?;
    conn.set_prepared_statement_cache_capacity(128);
    Ok(())
}

/// Unix time of the last `PRAGMA optimize` (process-wide; one database per process).
static LAST_OPTIMIZE: AtomicI64 = AtomicI64::new(0);

/// Run `PRAGMA optimize` at most once an hour (cheap clock check otherwise).
pub fn optimize_if_due(conn: &Connection) {
    optimize_if_due_at(conn, now_unix());
}

fn optimize_if_due_at(conn: &Connection, now: i64) -> bool {
    let last = LAST_OPTIMIZE.load(Ordering::Relaxed);
    if now - last < 3600
        || LAST_OPTIMIZE
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return false;
    }
    if let Err(e) = conn.execute_batch("PRAGMA optimize") {
        tracing::warn!(error = %e, "PRAGMA optimize failed");
    }
    true
}

/// Apply all pending migrations, each in its own transaction.
pub fn migrate(conn: &mut Connection) -> DbResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        )",
    )?;
    // Every missing version, not only those above the newest: migrations of parallel
    // branches (018 / 019) may land in either order.
    let applied: std::collections::HashSet<i64> = conn
        .prepare("SELECT version FROM schema_migrations")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for (version, sql) in MIGRATIONS.iter().filter(|(v, _)| !applied.contains(v)) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![version, now_unix()],
        )?;
        tx.commit()?;
        tracing::info!(version, "applied migration");
    }
    Ok(())
}

/// Current Unix time in seconds.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::OptionalExtension;

    #[test]
    fn optimize_runs_at_most_hourly() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let t = 4_000_000_000_000;
            assert!(optimize_if_due_at(c, t));
            assert!(!optimize_if_due_at(c, t + 10));
            assert!(!optimize_if_due_at(c, t + 3599));
            assert!(optimize_if_due_at(c, t + 3600));
            let cache: i64 = c.query_row("PRAGMA cache_size", [], |r| r.get(0))?;
            assert_eq!(cache, -65536);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_missing_lower_migration_is_applied() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            // As if 019 had landed before an 018-style gap: drop 17's row and table.
            c.execute("DELETE FROM schema_migrations WHERE version = 17", [])?;
            c.execute_batch("DROP TABLE sessions; DROP TABLE passkeys; DROP TABLE auth_kv;")?;
            let has17 = |c: &Connection| -> DbResult<bool> {
                Ok(c.query_row(
                    "SELECT 1 FROM schema_migrations WHERE version = 17",
                    [],
                    |_| Ok(()),
                )
                .optional()?
                .is_some())
            };
            assert!(!has17(c)?);
            migrate(c)?;
            assert!(has17(c)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn migrations_idempotent() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            migrate(c)?;
            let n: i64 = c.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))?;
            assert_eq!(n, MIGRATIONS.len() as i64);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn versions_increase_and_gaps_apply() {
        assert!(MIGRATIONS.windows(2).all(|w| w[0].0 < w[1].0));
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let max: i64 = c.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })?;
            assert_eq!(max, MIGRATIONS.last().unwrap().0);
            // Schema of the last migration (after the 5 → 9 gap) is there.
            c.query_row("SELECT trash_dest FROM threads LIMIT 0", [], |_| Ok(()))
                .optional()?;
            Ok(())
        })
        .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn db_file_is_mode_600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("email-db-mode-{}", uuid::Uuid::new_v4()));
        let path = dir.join("mail.db");
        let db = Db::open(&path).unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        drop(db);
        // An existing wide-open file is tightened on the next open.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        drop(Db::open(&path).unwrap());
        assert_eq!(mode(&path), 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opens_file_db_in_wal() {
        let dir = std::env::temp_dir().join(format!("email-db-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("nested/mail.db");
        let db = Db::open(&path).unwrap();
        let mode: String = db
            .with_conn(|c| Ok(c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(mode, "wal");
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn async_call() {
        let db = Db::open_in_memory().unwrap();
        let n = db
            .call(|c| Ok(c.query_row("SELECT 41 + 1", [], |r| r.get::<_, i64>(0))?))
            .await
            .unwrap();
        assert_eq!(n, 42);
    }
}
