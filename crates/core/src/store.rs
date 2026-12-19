//! SQLite storage: library, pending changes, response cache and settings.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error;

use crate::kioku::{Platform, WatchedItem};
use crate::library::{Book, BookKind, MAX_MODE_LEN, NewBook};
use crate::model::{ListEntry, Media, MediaKind, MediaRef, Service};
use crate::settings::Settings;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database was created by a newer version ({0})")]
    TooNew(i64),
    #[error("backup has an unsupported format")]
    BadBackup,
}

type Result<T> = std::result::Result<T, StoreError>;

/// A change that still has to reach a remote service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Save(Box<ListEntry>),
    Delete(MediaRef),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    /// Service the change is sent to.
    pub target: Service,
    /// Identity of the title in the list it was edited from.
    pub media: MediaRef,
    pub change: Change,
    pub attempts: u32,
    /// Distinguishes this edit from a newer one to the same title.
    pub revision: i64,
}

/// One reviewed Kioku import.
pub struct KiokuApply<'a> {
    /// The list the changes belong to.
    pub service: Service,
    pub platform: Platform,
    pub entries: &'a [ListEntry],
    pub targets: &'a [Service],
    /// Platform ids written to the list or found to need nothing.
    pub applied: &'a [String],
    /// Platform ids the user chose not to import.
    pub dismissed: &'a [String],
    pub now: i64,
}

#[derive(Serialize, Deserialize)]
struct Backup {
    format: u32,
    entries: Vec<ListEntry>,
}

pub struct Store {
    db: Connection,
}

/// Version of the database layout. A database from a newer one cannot be opened.
pub const SCHEMA_VERSION: i64 = 4;
const BACKUP_FORMAT: u32 = 1;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// Layout version of a database, without changing it. `None` when there is none.
    pub fn schema_of(path: &Path) -> Result<Option<i64>> {
        if !path.is_file() {
            return Ok(None);
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Some(db.query_row("PRAGMA user_version", [], |r| r.get(0))?))
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "trusted_schema", false)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::TooNew(version));
        }
        if version < 1 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);
                 CREATE TABLE entries(service TEXT NOT NULL, kind TEXT NOT NULL, id INTEGER NOT NULL,
                    json TEXT NOT NULL, PRIMARY KEY(service, kind, id)) WITHOUT ROWID;
                 CREATE TABLE outbox(revision INTEGER PRIMARY KEY AUTOINCREMENT, target TEXT NOT NULL,
                    service TEXT NOT NULL, kind TEXT NOT NULL, id INTEGER NOT NULL, json TEXT NOT NULL,
                    attempts INTEGER NOT NULL DEFAULT 0, error TEXT,
                    UNIQUE(target, service, kind, id));
                 CREATE TABLE cache(key TEXT PRIMARY KEY, json TEXT NOT NULL,
                    stored_at INTEGER NOT NULL) WITHOUT ROWID;
                 CREATE TABLE notified(key TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;
                 PRAGMA user_version=1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            // Kioku: platform ids already applied or dismissed, per list, and
            // items left for review.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE kioku_imported(service TEXT NOT NULL, platform TEXT NOT NULL,
                    external_id TEXT NOT NULL, applied INTEGER NOT NULL, at INTEGER NOT NULL,
                    PRIMARY KEY(service, platform, external_id)) WITHOUT ROWID;
                 CREATE TABLE kioku_pending(service TEXT NOT NULL, platform TEXT NOT NULL,
                    external_id TEXT NOT NULL, json TEXT NOT NULL,
                    PRIMARY KEY(service, platform, external_id)) WITHOUT ROWID;
                 PRAGMA user_version=2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            // Kioku: titles the user chose for a series, by the series' name.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE kioku_chosen(service TEXT NOT NULL, platform TEXT NOT NULL,
                    key TEXT NOT NULL, json TEXT NOT NULL,
                    PRIMARY KEY(service, platform, key)) WITHOUT ROWID;
                 PRAGMA user_version=3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            // Local reading library. `link_*` stay empty until a book is tied to a My Manga
            // entry; `mode` is the reader's own key for the mode chosen for this book.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS books(id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE,
                    kind TEXT NOT NULL, title TEXT NOT NULL, pages INTEGER NOT NULL,
                    last_page INTEGER NOT NULL DEFAULT 0, mode TEXT, size INTEGER,
                    link_service TEXT, link_kind TEXT, link_id INTEGER,
                    added_at INTEGER NOT NULL, opened_at INTEGER NOT NULL);
                 PRAGMA user_version=4;
                 COMMIT;",
            )?;
        }
        Ok(Self { db })
    }

    // Local library

    /// Adds a book, or refreshes the one already stored for that path (keeping the
    /// place in it, within the new page count). Counts as opened at `now`.
    pub fn add_book(&self, b: &NewBook, now: i64) -> Result<Book> {
        let path = path_text(&b.path);
        let title: String = b.title.chars().take(300).collect();
        self.db.execute(
            "INSERT INTO books(path,kind,title,pages,size,added_at,opened_at) VALUES(?1,?2,?3,?4,?5,?6,?6)
             ON CONFLICT(path) DO UPDATE SET kind=?2, title=?3, pages=?4, size=?5, opened_at=?6,
                last_page=MIN(last_page, MAX(?4-1,0))",
            params![path, b.kind.key(), title, b.pages, b.size.and_then(|n| i64::try_from(n).ok()), now],
        )?;
        self.book_by_path(&b.path)?.ok_or(StoreError::Db(rusqlite::Error::QueryReturnedNoRows))
    }

    /// Books, the most recently read first.
    pub fn books(&self) -> Result<Vec<Book>> {
        let mut q = self.db.prepare_cached(&format!("{BOOK_SELECT} ORDER BY opened_at DESC, id DESC"))?;
        let rows = q.query_map([], read_book)?;
        // A row from a damaged file is skipped rather than blocking the library.
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?.into_iter().flatten().collect())
    }

    pub fn book(&self, id: i64) -> Result<Option<Book>> {
        let r = self.db.query_row(&format!("{BOOK_SELECT} WHERE id=?1"), [id], read_book).optional()?;
        Ok(r.flatten())
    }

    pub fn book_by_path(&self, path: &Path) -> Result<Option<Book>> {
        let r = self.db.query_row(&format!("{BOOK_SELECT} WHERE path=?1"), [path_text(path)], read_book);
        Ok(r.optional()?.flatten())
    }

    /// Remembers the last page read (clamped to the book) and bumps it to the top.
    pub fn set_book_page(&self, id: i64, page: u32, now: i64) -> Result<()> {
        self.db.execute(
            "UPDATE books SET last_page=MIN(?2, MAX(pages-1,0)), opened_at=?3 WHERE id=?1",
            params![id, page, now],
        )?;
        Ok(())
    }

    /// Sets the reading mode of one book; `None` goes back to the default.
    /// Returns false when the key is too long to be one.
    pub fn set_book_mode(&self, id: i64, mode: Option<&str>) -> Result<bool> {
        if mode.is_some_and(|m| m.is_empty() || m.chars().count() > MAX_MODE_LEN) {
            return Ok(false);
        }
        self.db.execute("UPDATE books SET mode=?2 WHERE id=?1", params![id, mode])?;
        Ok(true)
    }

    /// Ties a book to a My Manga entry, or unties it.
    pub fn link_book(&self, id: i64, to: Option<MediaRef>) -> Result<()> {
        self.db.execute(
            "UPDATE books SET link_service=?2, link_kind=?3, link_id=?4 WHERE id=?1",
            params![id, to.map(|m| m.service.key()), to.map(|m| m.kind.key()), to.map(|m| m.id as i64)],
        )?;
        Ok(())
    }

    /// Points a book at its new place after it was moved. Fails if another book has it.
    pub fn move_book(&self, id: i64, path: &Path) -> Result<()> {
        self.db.execute("UPDATE books SET path=?2 WHERE id=?1", params![id, path_text(path)])?;
        Ok(())
    }

    /// Removes a book from the library; the file is not touched.
    pub fn delete_book(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM books WHERE id=?1", [id])?;
        Ok(())
    }

    // Settings

    pub fn settings(&self) -> Result<Settings> {
        let json: Option<String> =
            self.db.query_row("SELECT json FROM settings WHERE id=1", [], |r| r.get(0)).optional()?;
        // A damaged settings row must never prevent startup.
        Ok(json.and_then(|j| serde_json::from_str::<Settings>(&j).ok()).unwrap_or_default().normalized())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.db.execute(
            "INSERT INTO settings(id,json) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET json=?1",
            [serde_json::to_string(s)?],
        )?;
        Ok(())
    }

    // Library

    pub fn entries(&self, service: Service, kind: MediaKind) -> Result<Vec<ListEntry>> {
        let mut q = self.db.prepare_cached("SELECT json FROM entries WHERE service=?1 AND kind=?2")?;
        let rows = q.query_map([service.key(), kind.key()], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    pub fn entry(&self, m: MediaRef) -> Result<Option<ListEntry>> {
        let json: Option<String> = self
            .db
            .query_row(
                "SELECT json FROM entries WHERE service=?1 AND kind=?2 AND id=?3",
                params![m.service.key(), m.kind.key(), m.id as i64],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    pub fn put_entry(&self, e: &ListEntry) -> Result<()> {
        put_entry(&self.db, e)
    }

    pub fn delete_entry(&self, m: MediaRef) -> Result<()> {
        delete_entry(&self.db, m)
    }

    /// Saves an edit locally and queues it for `targets`, atomically.
    pub fn save_and_queue(&mut self, e: &ListEntry, targets: &[Service]) -> Result<()> {
        let tx = self.db.transaction()?;
        put_entry(&tx, e)?;
        for t in targets {
            queue(&tx, *t, e.media.media_ref(), &Change::Save(Box::new(e.clone())))?;
        }
        Ok(tx.commit()?)
    }

    pub fn delete_and_queue(&mut self, e: &ListEntry, targets: &[Service]) -> Result<()> {
        let m = e.media.media_ref();
        let tx = self.db.transaction()?;
        delete_entry(&tx, m)?;
        for t in targets {
            // Other services know the title under their own id.
            if let Some(id) = e.media.id_on(*t) {
                queue(&tx, *t, m, &Change::Delete(MediaRef { service: *t, id, ..m }))?;
            }
        }
        Ok(tx.commit()?)
    }

    /// Replaces one list with the remote copy, keeping edits that have not been
    /// sent yet. With `merge`, local titles missing from the remote copy are kept
    /// and queued for upload instead of dropped.
    pub fn replace_library(
        &mut self,
        service: Service,
        kind: MediaKind,
        remote: &[ListEntry],
        merge: bool,
    ) -> Result<()> {
        let keep: Vec<ListEntry> = if merge {
            let known: std::collections::HashSet<u64> = remote.iter().map(|e| e.media.id).collect();
            self.entries(service, kind)?.into_iter().filter(|e| !known.contains(&e.media.id)).collect()
        } else {
            Vec::new()
        };
        let pending: Vec<Pending> = self
            .pending()?
            .into_iter()
            .filter(|p| p.target == service && p.media.service == service && p.media.kind == kind)
            .collect();
        // The schedule is learned over time; a list read again does not carry it.
        let schedules: std::collections::HashMap<u64, crate::model::Schedule> =
            self.entries(service, kind)?.into_iter().map(|e| (e.media.id, e.media.schedule)).collect();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM entries WHERE service=?1 AND kind=?2", [service.key(), kind.key()])?;
        for e in remote.iter().filter(|e| e.media.service == service && e.media.kind == kind) {
            match schedules.get(&e.media.id) {
                Some(old) if e.media.schedule == crate::model::Schedule::default() => {
                    let mut e = e.clone();
                    e.media.schedule = *old;
                    put_entry(&tx, &e)?;
                }
                _ => put_entry(&tx, e)?,
            }
        }
        for e in &keep {
            put_entry(&tx, e)?;
            queue(&tx, service, e.media.media_ref(), &Change::Save(Box::new(e.clone())))?;
        }
        for p in pending {
            match p.change {
                Change::Save(e) => put_entry(&tx, &e)?,
                Change::Delete(m) => delete_entry(&tx, m)?,
            }
        }
        Ok(tx.commit()?)
    }

    // Outbox

    pub fn pending(&self) -> Result<Vec<Pending>> {
        let mut q = self.db.prepare_cached(
            "SELECT revision,target,service,kind,id,json,attempts FROM outbox ORDER BY revision",
        )?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, u32>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (revision, target, service, kind, id, json, attempts) = row?;
            let svc = |s: &str| Service::ALL.into_iter().find(|x| x.key() == s);
            let kind = MediaKind::ALL.into_iter().find(|x| x.key() == kind);
            if let (Some(target), Some(service), Some(kind)) = (svc(&target), svc(&service), kind) {
                out.push(Pending {
                    target,
                    media: MediaRef { service, kind, id: id as u64 },
                    change: serde_json::from_str(&json)?,
                    attempts,
                    revision,
                });
            }
        }
        Ok(out)
    }

    /// Marks an edit as sent. A newer edit to the same title stays queued.
    pub fn sent(&self, revision: i64) -> Result<()> {
        self.db.execute("DELETE FROM outbox WHERE revision=?1", [revision])?;
        Ok(())
    }

    pub fn failed(&self, revision: i64, error: &str) -> Result<()> {
        let error: String = error.chars().take(300).collect();
        self.db.execute(
            "UPDATE outbox SET attempts=attempts+1, error=?2 WHERE revision=?1",
            params![revision, error],
        )?;
        Ok(())
    }

    /// Forgets everything that belongs to an account, on sign-out.
    pub fn clear_account(&mut self, service: Service) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM outbox WHERE target=?1", [service.key()])?;
        tx.execute("DELETE FROM entries WHERE service=?1", [service.key()])?;
        // Another account may have a different list: its history is reviewed anew.
        tx.execute("DELETE FROM kioku_imported WHERE service=?1", [service.key()])?;
        tx.execute("DELETE FROM kioku_pending WHERE service=?1", [service.key()])?;
        Ok(tx.commit()?)
    }

    // Kioku

    /// Platform ids already applied to or dismissed from the `service` list.
    pub fn kioku_known(&self, service: Service, platform: Platform) -> Result<HashSet<String>> {
        let mut q = self
            .db
            .prepare_cached("SELECT external_id FROM kioku_imported WHERE service=?1 AND platform=?2")?;
        let rows = q.query_map([service.key(), platform.key()], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Titles the user chose for series of `platform`, by [`Group::key`](crate::kioku::Group::key).
    pub fn kioku_chosen(&self, service: Service, platform: Platform) -> Result<HashMap<String, Media>> {
        let mut q =
            self.db.prepare_cached("SELECT key,json FROM kioku_chosen WHERE service=?1 AND platform=?2")?;
        let rows = q.query_map([service.key(), platform.key()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (k, json) = row?;
            if let Ok(m) = serde_json::from_str(&json) {
                out.insert(k, m);
            }
        }
        Ok(out)
    }

    pub fn kioku_choose(&self, service: Service, platform: Platform, key: &str, media: &Media) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO kioku_chosen(service,platform,key,json) VALUES(?1,?2,?3,?4)",
            params![service.key(), platform.key(), key, serde_json::to_string(media)?],
        )?;
        Ok(())
    }

    /// Items left for review at the last sync.
    pub fn kioku_pending(&self, service: Service, platform: Platform) -> Result<Vec<WatchedItem>> {
        let mut q =
            self.db.prepare_cached("SELECT json FROM kioku_pending WHERE service=?1 AND platform=?2")?;
        let rows = q.query_map([service.key(), platform.key()], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            // An item saved by another version is simply read again from the platform.
            if let Ok(i) = serde_json::from_str(&row?) {
                out.push(i);
            }
        }
        Ok(out)
    }

    pub fn kioku_set_pending(
        &mut self,
        service: Service,
        platform: Platform,
        items: &[WatchedItem],
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM kioku_pending WHERE service=?1 AND platform=?2",
            [service.key(), platform.key()],
        )?;
        for i in items {
            tx.execute(
                "INSERT OR REPLACE INTO kioku_pending(service,platform,external_id,json) VALUES(?1,?2,?3,?4)",
                params![service.key(), platform.key(), i.external_id, serde_json::to_string(i)?],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Saves reviewed changes, queues them for `targets` and remembers which
    /// platform ids were applied or dismissed, all at once.
    pub fn kioku_apply(&mut self, a: &KiokuApply<'_>) -> Result<()> {
        let tx = self.db.transaction()?;
        for e in a.entries {
            put_entry(&tx, e)?;
            for t in a.targets {
                queue(&tx, *t, e.media.media_ref(), &Change::Save(Box::new(e.clone())))?;
            }
        }
        for (ids, applied) in [(a.applied, true), (a.dismissed, false)] {
            for id in ids {
                tx.execute(
                    "INSERT OR REPLACE INTO kioku_imported(service,platform,external_id,applied,at)
                     VALUES(?1,?2,?3,?4,?5)",
                    params![a.service.key(), a.platform.key(), id, applied, a.now],
                )?;
                tx.execute(
                    "DELETE FROM kioku_pending WHERE service=?1 AND platform=?2 AND external_id=?3",
                    params![a.service.key(), a.platform.key(), id],
                )?;
            }
        }
        Ok(tx.commit()?)
    }

    // Cache

    /// A cached value and its age in seconds.
    pub fn cached<T: DeserializeOwned>(&self, key: &str, now: i64) -> Result<Option<(T, i64)>> {
        let row: Option<(String, i64)> = self
            .db
            .query_row("SELECT json,stored_at FROM cache WHERE key=?1", [key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(row.and_then(|(j, at)| Some((serde_json::from_str(&j).ok()?, (now - at).max(0)))))
    }

    pub fn put_cache<T: Serialize>(&self, key: &str, value: &T, now: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO cache(key,json,stored_at) VALUES(?1,?2,?3)
             ON CONFLICT(key) DO UPDATE SET json=?2, stored_at=?3",
            params![key, serde_json::to_string(value)?, now],
        )?;
        Ok(())
    }

    /// Clears the rows Kuro keeps about itself (`app`) or about titles (the rest).
    pub fn clear_cache(&self, app: bool) -> Result<()> {
        self.db.execute(&format!("DELETE FROM cache WHERE {}", cache_part(app)), [])?;
        Ok(())
    }

    pub fn cache_bytes(&self, app: bool) -> Result<u64> {
        let sql = format!("SELECT COALESCE(SUM(LENGTH(json)),0) FROM cache WHERE {}", cache_part(app));
        let n: i64 = self.db.query_row(&sql, [], |r| r.get(0))?;
        Ok(n.max(0) as u64)
    }

    /// Drops cache and notification rows older than `days`.
    pub fn prune(&self, now: i64, days: i64) -> Result<()> {
        let limit = now - days * 86_400;
        self.db.execute("DELETE FROM cache WHERE stored_at<?1", [limit])?;
        self.db.execute("DELETE FROM notified WHERE at<?1", [limit])?;
        Ok(())
    }

    // Notifications

    pub fn was_notified(&self, key: &str) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM notified WHERE key=?1)", [key], |r| r.get(0))?)
    }

    pub fn mark_notified(&self, key: &str, now: i64) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO notified(key,at) VALUES(?1,?2)", params![key, now])?;
        Ok(())
    }

    // Backup

    pub fn export(&self, service: Service) -> Result<String> {
        let mut entries = self.entries(service, MediaKind::Anime)?;
        entries.extend(self.entries(service, MediaKind::Manga)?);
        Ok(serde_json::to_string_pretty(&Backup { format: BACKUP_FORMAT, entries })?)
    }

    /// Adds entries from a backup, replacing ones with the same id, and queues
    /// them for `targets`. Returns how many there were.
    pub fn import(&mut self, json: &str, targets: &[Service]) -> Result<usize> {
        let b: Backup = serde_json::from_str(json)?;
        let valid = |e: &ListEntry| e.media.id > 0 && i64::try_from(e.media.id).is_ok();
        if b.format != BACKUP_FORMAT || !b.entries.iter().all(valid) {
            return Err(StoreError::BadBackup);
        }
        let tx = self.db.transaction()?;
        for e in &b.entries {
            let e = crate::progress::sanitize(e);
            put_entry(&tx, &e)?;
            for t in targets {
                queue(&tx, *t, e.media.media_ref(), &Change::Save(Box::new(e.clone())))?;
            }
        }
        tx.commit()?;
        Ok(b.entries.len())
    }
}

const BOOK_SELECT: &str = "SELECT id,path,kind,title,pages,last_page,mode,size,link_service,link_kind,link_id,\
    added_at,opened_at FROM books";

/// Paths are kept as text; one that is not valid Unicode is stored lossily.
fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `None` when the row cannot be a book (unknown kind). Values are clamped: the
/// file is untrusted, so the last page is always inside the book.
fn read_book(r: &rusqlite::Row<'_>) -> rusqlite::Result<Option<Book>> {
    let kind: String = r.get(2)?;
    let pages = r.get::<_, i64>(4)?.clamp(0, i64::from(u32::MAX)) as u32;
    let last = r.get::<_, i64>(5)?.clamp(0, i64::from(u32::MAX)) as u32;
    let mode: Option<String> = r.get(6)?;
    let link = match (
        r.get::<_, Option<String>>(8)?,
        r.get::<_, Option<String>>(9)?,
        r.get::<_, Option<i64>>(10)?,
    ) {
        (Some(s), Some(k), Some(id)) if id > 0 => {
            let service = Service::ALL.into_iter().find(|x| x.key() == s);
            let kind = MediaKind::ALL.into_iter().find(|x| x.key() == k);
            service.zip(kind).map(|(service, kind)| MediaRef { service, kind, id: id as u64 })
        }
        _ => None,
    };
    let Some(kind) = BookKind::from_key(&kind) else { return Ok(None) };
    Ok(Some(Book {
        id: r.get(0)?,
        path: r.get::<_, String>(1)?.into(),
        kind,
        title: r.get(3)?,
        pages,
        last_page: last.min(pages.saturating_sub(1)),
        mode: mode.filter(|m| m.chars().count() <= MAX_MODE_LEN),
        link,
        size: r.get::<_, Option<i64>>(7)?.and_then(|n| u64::try_from(n).ok()),
        added_at: r.get(11)?,
        opened_at: r.get(12)?,
    }))
}

fn put_entry(db: &Connection, e: &ListEntry) -> Result<()> {
    let m = e.media.media_ref();
    db.execute(
        "INSERT INTO entries(service,kind,id,json) VALUES(?1,?2,?3,?4)
         ON CONFLICT(service,kind,id) DO UPDATE SET json=?4",
        params![m.service.key(), m.kind.key(), m.id as i64, serde_json::to_string(e)?],
    )?;
    Ok(())
}

fn delete_entry(db: &Connection, m: MediaRef) -> Result<()> {
    db.execute(
        "DELETE FROM entries WHERE service=?1 AND kind=?2 AND id=?3",
        params![m.service.key(), m.kind.key(), m.id as i64],
    )?;
    Ok(())
}

fn queue(db: &Connection, target: Service, m: MediaRef, change: &Change) -> Result<()> {
    // INSERT OR REPLACE assigns a fresh revision, so an in-flight older edit
    // cannot acknowledge this one.
    db.execute(
        "INSERT OR REPLACE INTO outbox(target,service,kind,id,json) VALUES(?1,?2,?3,?4,?5)",
        params![target.key(), m.service.key(), m.kind.key(), m.id as i64, serde_json::to_string(change)?],
    )?;
    Ok(())
}

/// Cache rows about Kuro itself rather than about titles: the newest release.
fn cache_part(app: bool) -> &'static str {
    if app { "key='latest-release'" } else { "key<>'latest-release'" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ListStatus, Media};

    fn entry(id: u64, progress: u32) -> ListEntry {
        ListEntry { progress, ..ListEntry::new(Media { id, mal_id: Some(id + 100), ..Media::default() }) }
    }

    #[test]
    fn persists_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Store::open(&path).unwrap().put_entry(&entry(1, 3)).unwrap();
        let s = Store::open(&path).unwrap();
        assert_eq!(s.entry(entry(1, 0).media.media_ref()).unwrap().unwrap().progress, 3);
    }

    #[test]
    fn refuses_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Store::open(&path).unwrap();
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(Store::open(&path), Err(StoreError::TooNew(99))));
        // The setup reads it to know whether an older Kuro can still open the lists.
        assert_eq!(Store::schema_of(&path).unwrap(), Some(99));
        assert_eq!(Store::schema_of(&dir.path().join("none.db")).unwrap(), None);
    }

    #[test]
    fn refresh_keeps_unsent_edits() {
        let mut s = Store::in_memory().unwrap();
        s.save_and_queue(&entry(1, 5), &[Service::AniList]).unwrap();
        s.put_entry(&entry(3, 1)).unwrap();
        s.replace_library(Service::AniList, MediaKind::Anime, &[entry(1, 4), entry(2, 0)], false).unwrap();
        let mut got: Vec<_> = s
            .entries(Service::AniList, MediaKind::Anime)
            .unwrap()
            .iter()
            .map(|e| (e.media.id, e.progress))
            .collect();
        got.sort_unstable();
        assert_eq!(got, [(1, 5), (2, 0)]);
    }

    #[test]
    fn refresh_keeps_the_schedule_learned_so_far() {
        let mut s = Store::in_memory().unwrap();
        let mut known = entry(1, 2);
        known.media.schedule = crate::model::Schedule { previous: Some(5), ..Default::default() };
        s.put_entry(&known).unwrap();
        s.replace_library(Service::AniList, MediaKind::Anime, &[entry(1, 3)], false).unwrap();
        let e = s.entry(known.media.media_ref()).unwrap().unwrap();
        assert_eq!((e.progress, e.media.schedule.previous), (3, Some(5)));
    }

    #[test]
    fn refresh_does_not_resurrect_unsent_deletes() {
        let mut s = Store::in_memory().unwrap();
        s.delete_and_queue(&entry(1, 0), &[Service::AniList]).unwrap();
        s.replace_library(Service::AniList, MediaKind::Anime, &[entry(1, 0)], false).unwrap();
        assert!(s.entries(Service::AniList, MediaKind::Anime).unwrap().is_empty());
    }

    #[test]
    fn first_sign_in_uploads_only_missing_titles() {
        let mut s = Store::in_memory().unwrap();
        s.put_entry(&entry(1, 9)).unwrap();
        s.put_entry(&entry(2, 5)).unwrap();
        s.replace_library(Service::AniList, MediaKind::Anime, &[entry(1, 3)], true).unwrap();
        assert_eq!(s.entry(entry(1, 0).media.media_ref()).unwrap().unwrap().progress, 3);
        let p = s.pending().unwrap();
        assert_eq!((p.len(), p[0].media.id), (1, 2));
        s.clear_account(Service::AniList).unwrap();
        assert!(s.pending().unwrap().is_empty());
        assert!(s.entries(Service::AniList, MediaKind::Anime).unwrap().is_empty());
    }

    #[test]
    fn newer_edit_survives_ack_of_older_one() {
        let mut s = Store::in_memory().unwrap();
        s.save_and_queue(&entry(1, 1), &[Service::AniList]).unwrap();
        let old = s.pending().unwrap()[0].revision;
        s.save_and_queue(&entry(1, 2), &[Service::AniList]).unwrap();
        s.sent(old).unwrap();
        let p = s.pending().unwrap();
        assert_eq!(p.len(), 1);
        assert!(matches!(&p[0].change, Change::Save(e) if e.progress == 2));
    }

    #[test]
    fn queues_per_service_with_translated_delete_ids() {
        let mut s = Store::in_memory().unwrap();
        s.delete_and_queue(&entry(1, 0), &Service::ALL).unwrap();
        let p = s.pending().unwrap();
        assert_eq!(p.len(), 2);
        assert!(
            p.iter()
                .any(|p| matches!(p.change, Change::Delete(m) if m.service == Service::Mal && m.id == 101))
        );
    }

    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        let s = Store::in_memory().unwrap();
        s.db.execute("INSERT INTO settings VALUES(1,'{oops')", []).unwrap();
        assert_eq!(s.settings().unwrap(), Settings::default());
    }

    #[test]
    fn cache_reports_age_and_ignores_corruption() {
        let s = Store::in_memory().unwrap();
        s.put_cache("k", &vec![1, 2], 100).unwrap();
        assert_eq!(s.cached::<Vec<i32>>("k", 160).unwrap(), Some((vec![1, 2], 60)));
        assert_eq!(s.cached::<String>("k", 160).unwrap(), None);
        s.prune(100 + 10 * 86_400, 5).unwrap();
        assert_eq!(s.cached::<Vec<i32>>("k", 160).unwrap(), None);
    }

    #[test]
    fn app_and_title_caches_clear_apart() {
        let s = Store::in_memory().unwrap();
        s.put_cache("latest-release", &"0.6.0", 100).unwrap();
        s.put_cache("detail:1", &"x", 100).unwrap();
        assert!(s.cache_bytes(true).unwrap() > 0 && s.cache_bytes(false).unwrap() > 0);
        s.clear_cache(true).unwrap();
        assert_eq!(s.cached::<String>("latest-release", 100).unwrap(), None);
        assert!(s.cached::<String>("detail:1", 100).unwrap().is_some());
        s.clear_cache(false).unwrap();
        assert_eq!(s.cache_bytes(false).unwrap(), 0);
    }

    #[test]
    fn backup_round_trip_and_validation() {
        let a = Store::in_memory().unwrap();
        let mut e = entry(7, 2);
        e.status = ListStatus::Paused;
        e.notes = "it's \"quoted\"; DROP TABLE entries;--".into();
        a.put_entry(&e).unwrap();
        let json = a.export(Service::AniList).unwrap();
        let mut b = Store::in_memory().unwrap();
        assert_eq!(b.import(&json, &[Service::Mal]).unwrap(), 1);
        assert_eq!(b.entry(e.media.media_ref()).unwrap(), Some(e));
        assert_eq!(b.pending().unwrap().len(), 1);
        assert!(b.import("{}", &[]).is_err());
        assert!(matches!(b.import(r#"{"format":9,"entries":[]}"#, &[]), Err(StoreError::BadBackup)));
        assert!(matches!(
            b.import(r#"{"format":1,"entries":[{"media":{"id":18446744073709551615}}]}"#, &[]),
            Err(StoreError::BadBackup)
        ));
    }

    #[test]
    fn version_one_databases_gain_the_kioku_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);
                 CREATE TABLE entries(service TEXT NOT NULL, kind TEXT NOT NULL, id INTEGER NOT NULL,
                    json TEXT NOT NULL, PRIMARY KEY(service, kind, id)) WITHOUT ROWID;
                 CREATE TABLE outbox(revision INTEGER PRIMARY KEY AUTOINCREMENT, target TEXT NOT NULL,
                    service TEXT NOT NULL, kind TEXT NOT NULL, id INTEGER NOT NULL, json TEXT NOT NULL,
                    attempts INTEGER NOT NULL DEFAULT 0, error TEXT, UNIQUE(target, service, kind, id));
                 CREATE TABLE cache(key TEXT PRIMARY KEY, json TEXT NOT NULL, stored_at INTEGER NOT NULL);
                 CREATE TABLE notified(key TEXT PRIMARY KEY, at INTEGER NOT NULL);
                 PRAGMA user_version=1;",
            )
            .unwrap();
            db.execute(
                "INSERT INTO entries VALUES('anilist','anime',1,?1)",
                [serde_json::to_string(&entry(1, 4)).unwrap()],
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.entry(entry(1, 0).media.media_ref()).unwrap().unwrap().progress, 4);
        assert!(s.kioku_known(Service::AniList, Platform::Crunchyroll).unwrap().is_empty());
        let v: i64 = s.db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        assert!(s.books().unwrap().is_empty());
        assert!(s.kioku_chosen(Service::AniList, Platform::Netflix).unwrap().is_empty());
    }

    #[test]
    fn kioku_imports_are_atomic_remembered_and_forgotten_on_sign_out() {
        use crate::kioku::Watched;
        let mut s = Store::in_memory().unwrap();
        let item = |id: &str| WatchedItem {
            platform: Platform::Crunchyroll,
            series_title: "Iron Orchard".into(),
            season: Some(1),
            season_title: None,
            episode: Some(1),
            estimated: false,
            series_id: None,
            episode_title: None,
            movie: false,
            watched_at: None,
            progress: Watched::Completed,
            external_id: id.into(),
        };
        s.kioku_set_pending(Service::AniList, Platform::Crunchyroll, &[item("p"), item("q")]).unwrap();
        let (applied, dismissed) = (["a".to_owned(), "p".to_owned()], ["q".to_owned()]);
        s.kioku_apply(&KiokuApply {
            service: Service::AniList,
            platform: Platform::Crunchyroll,
            entries: &[entry(1, 3)],
            targets: &[Service::AniList],
            applied: &applied,
            dismissed: &dismissed,
            now: 5,
        })
        .unwrap();
        assert_eq!(s.entry(entry(1, 0).media.media_ref()).unwrap().unwrap().progress, 3);
        assert_eq!(s.pending().unwrap().len(), 1);
        let known = s.kioku_known(Service::AniList, Platform::Crunchyroll).unwrap();
        assert_eq!(known.len(), 3);
        assert!(s.kioku_known(Service::Mal, Platform::Crunchyroll).unwrap().is_empty());
        assert!(s.kioku_pending(Service::AniList, Platform::Crunchyroll).unwrap().is_empty());
        s.kioku_set_pending(Service::AniList, Platform::Crunchyroll, &[item("r")]).unwrap();
        s.clear_account(Service::AniList).unwrap();
        assert!(s.kioku_known(Service::AniList, Platform::Crunchyroll).unwrap().is_empty());
        assert!(s.kioku_pending(Service::AniList, Platform::Crunchyroll).unwrap().is_empty());
    }

    #[test]
    fn chosen_titles_are_remembered_per_list_and_platform() {
        let s = Store::in_memory().unwrap();
        let m = Media { id: 7, title: "Iron Orchard".into(), ..Media::default() };
        s.kioku_choose(Service::AniList, Platform::Netflix, "k", &m).unwrap();
        s.kioku_choose(Service::AniList, Platform::Netflix, "k", &m).unwrap();
        let got = s.kioku_chosen(Service::AniList, Platform::Netflix).unwrap();
        assert_eq!(got.get("k").map(|m| m.id), Some(7));
        assert!(s.kioku_chosen(Service::Mal, Platform::Netflix).unwrap().is_empty());
        assert!(s.kioku_chosen(Service::AniList, Platform::Crunchyroll).unwrap().is_empty());
    }

    fn new_book(path: &str, pages: u32) -> NewBook {
        NewBook { path: path.into(), kind: BookKind::Archive, title: "Vol 1".into(), pages, size: Some(10) }
    }

    #[test]
    fn books_keep_their_place_and_order() {
        let s = Store::in_memory().unwrap();
        let a = s.add_book(&new_book("/m/a.cbz", 20), 10).unwrap();
        let b = s.add_book(&new_book("/m/b.cbz", 5), 20).unwrap();
        assert_eq!((a.last_page, a.added_at, a.mode.clone(), a.link), (0, 10, None, None));
        assert_eq!(s.books().unwrap().iter().map(|x| x.id).collect::<Vec<_>>(), [b.id, a.id]);
        s.set_book_page(a.id, 7, 30).unwrap();
        assert_eq!(s.books().unwrap()[0].id, a.id);
        assert_eq!(s.book(a.id).unwrap().unwrap().last_page, 7);
        // Past the end stays on the last page.
        s.set_book_page(b.id, 99, 31).unwrap();
        assert!(s.book(b.id).unwrap().unwrap().finished());
        assert_eq!(s.book(b.id).unwrap().unwrap().last_page, 4);
        // Adding the same path again refreshes it instead of duplicating it.
        let again = s.add_book(&new_book("/m/a.cbz", 5), 40).unwrap();
        assert_eq!((again.id, again.last_page, again.pages, again.added_at), (a.id, 4, 5, 10));
        assert_eq!(s.books().unwrap().len(), 2);
        s.delete_book(a.id).unwrap();
        assert!(s.book(a.id).unwrap().is_none());
        assert!(s.book_by_path(Path::new("/m/b.cbz")).unwrap().is_some());
    }

    #[test]
    fn book_mode_link_and_move() {
        let s = Store::in_memory().unwrap();
        let a = s.add_book(&new_book("/m/a.cbz", 3), 1).unwrap();
        assert!(s.set_book_mode(a.id, Some("rtl")).unwrap());
        assert!(!s.set_book_mode(a.id, Some(&"x".repeat(MAX_MODE_LEN + 1))).unwrap());
        assert!(!s.set_book_mode(a.id, Some("")).unwrap());
        assert_eq!(s.book(a.id).unwrap().unwrap().mode.as_deref(), Some("rtl"));
        let m = MediaRef { service: Service::AniList, kind: MediaKind::Manga, id: 42 };
        s.link_book(a.id, Some(m)).unwrap();
        assert_eq!(s.book(a.id).unwrap().unwrap().link, Some(m));
        s.link_book(a.id, None).unwrap();
        assert_eq!(s.book(a.id).unwrap().unwrap().link, None);
        s.move_book(a.id, Path::new("/n/a.cbz")).unwrap();
        assert_eq!(s.book_by_path(Path::new("/n/a.cbz")).unwrap().unwrap().id, a.id);
        let b = s.add_book(&new_book("/m/b.cbz", 3), 2).unwrap();
        assert!(s.move_book(b.id, Path::new("/n/a.cbz")).is_err());
    }

    #[test]
    fn damaged_book_rows_are_clamped_or_skipped() {
        let s = Store::in_memory().unwrap();
        let ok = s.add_book(&new_book("/m/a.cbz", 4), 1).unwrap();
        s.db.execute(
            "UPDATE books SET last_page=9999999999, mode=?2, link_service='nope', link_kind='manga', link_id=3
             WHERE id=?1",
            params![ok.id, "y".repeat(500)],
        )
        .unwrap();
        s.db.execute(
            "INSERT INTO books(path,kind,title,pages,added_at,opened_at) VALUES('/z','weird','t',-5,0,0)",
            [],
        )
        .unwrap();
        let got = s.books().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].last_page, got[0].mode.clone(), got[0].link), (3, None, None));
    }

    #[test]
    fn version_three_databases_gain_the_books_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            let s = Store::open(&path).unwrap();
            s.put_entry(&entry(1, 4)).unwrap();
            s.db.execute_batch("DROP TABLE books; PRAGMA user_version=3;").unwrap();
        }
        assert_eq!(Store::schema_of(&path).unwrap(), Some(3));
        let s = Store::open(&path).unwrap();
        assert_eq!(Store::schema_of(&path).unwrap(), Some(SCHEMA_VERSION));
        assert_eq!(s.entry(entry(1, 0).media.media_ref()).unwrap().unwrap().progress, 4);
        let b = s.add_book(&new_book("/m/a.cbz", 2), 1).unwrap();
        drop(s);
        // Opening again does not touch the books.
        assert_eq!(Store::open(&path).unwrap().books().unwrap(), [b]);
    }

    #[test]
    fn notifications_fire_once() {
        let s = Store::in_memory().unwrap();
        assert!(!s.was_notified("x").unwrap());
        s.mark_notified("x", 1).unwrap();
        assert!(s.was_notified("x").unwrap());
    }
}
