//! SQLite schema migrations, each wrapped in an explicit transaction so any
//! failure rolls back automatically.

use rusqlite::Connection;

use crate::store::{Result, StoreError};

/// Version of the database layout. A database from a newer one cannot be opened.
pub(crate) const SCHEMA_VERSION: i64 = 4;

const MIGRATIONS: [(i64, &str); 4] = [
    (
        1,
        "CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);
         CREATE TABLE entries(service TEXT NOT NULL, kind TEXT NOT NULL, id INTEGER NOT NULL,
            json TEXT NOT NULL, PRIMARY KEY(service, kind, id)) WITHOUT ROWID;
         CREATE TABLE outbox(revision INTEGER PRIMARY KEY AUTOINCREMENT, target TEXT NOT NULL,
            service TEXT NOT NULL, kind TEXT NOT NULL, id INTEGER NOT NULL, json TEXT NOT NULL,
            attempts INTEGER NOT NULL DEFAULT 0, error TEXT,
            UNIQUE(target, service, kind, id));
         CREATE TABLE cache(key TEXT PRIMARY KEY, json TEXT NOT NULL,
            stored_at INTEGER NOT NULL) WITHOUT ROWID;
         CREATE TABLE notified(key TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;",
    ),
    (
        // Kioku: platform ids already applied or dismissed, per list, and items left for review.
        2,
        "CREATE TABLE kioku_imported(service TEXT NOT NULL, platform TEXT NOT NULL,
            external_id TEXT NOT NULL, applied INTEGER NOT NULL, at INTEGER NOT NULL,
            PRIMARY KEY(service, platform, external_id)) WITHOUT ROWID;
         CREATE TABLE kioku_pending(service TEXT NOT NULL, platform TEXT NOT NULL,
            external_id TEXT NOT NULL, json TEXT NOT NULL,
            PRIMARY KEY(service, platform, external_id)) WITHOUT ROWID;",
    ),
    (
        // Kioku: titles the user chose for a series, by the series' name.
        3,
        "CREATE TABLE kioku_chosen(service TEXT NOT NULL, platform TEXT NOT NULL,
            key TEXT NOT NULL, json TEXT NOT NULL,
            PRIMARY KEY(service, platform, key)) WITHOUT ROWID;",
    ),
    (
        // Local reading library. `link_*` stay empty until a book is tied to a My Manga
        // entry; `mode` is the reader's own key for the mode chosen for this book.
        4,
        "CREATE TABLE IF NOT EXISTS books(id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL, title TEXT NOT NULL, pages INTEGER NOT NULL,
            last_page INTEGER NOT NULL DEFAULT 0, mode TEXT, size INTEGER,
            link_service TEXT, link_kind TEXT, link_id INTEGER,
            added_at INTEGER NOT NULL, opened_at INTEGER NOT NULL);",
    ),
];

pub(crate) fn migrate(db: &mut Connection) -> Result<()> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StoreError::TooNew(version));
    }
    for (target, sql) in MIGRATIONS {
        if version < target {
            let tx = db.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", target)?;
            tx.commit()?;
        }
    }
    Ok(())
}
