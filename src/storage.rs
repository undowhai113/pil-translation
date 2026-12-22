//! Thread-safe SQLite history, translation cache, and export storage for Pili.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::Utc;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use thiserror::Error;

use crate::config::DEFAULT_CONFIG_DIR_NAME;
use crate::models::{HistoryItem, TranslationResult};

/// Default SQLite database filename under `~/.pil_translation/`.
pub const DEFAULT_DB_FILE_NAME: &str = "history.db";

/// Errors returned by [`HistoryStore`].
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("CSV export error: {0}")]
    Csv(#[from] csv::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Database mutex poisoned")]
    LockPoisoned,
}

/// Returns the default database path (`~/.pil_translation/history.db`).
pub fn default_db_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DEFAULT_CONFIG_DIR_NAME)
        .join(DEFAULT_DB_FILE_NAME)
}

fn utc_now_iso() -> String {
    Utc::now().to_rfc3339()
}

fn sanitize_anki_field(value: &str) -> String {
    let normalized = value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', " ");
    normalized
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("<br>")
}

/// Thread-safe SQLite store for translation history and persistent translation cache.
#[derive(Clone)]
pub struct HistoryStore {
    conn: Arc<Mutex<Connection>>,
    db_path: Option<PathBuf>,
}

impl std::fmt::Debug for HistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryStore")
            .field("db_path", &self.db_path)
            .finish()
    }
}

impl HistoryStore {
    /// Opens or creates a SQLite history database at `db_path` (or `~/.pil_translation/history.db` if `None`).
    pub fn new(db_path: Option<PathBuf>) -> Result<Self, StorageError> {
        let target = db_path.unwrap_or_else(default_db_path);
        if target.as_os_str() == ":memory:" {
            return Self::in_memory();
        }
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(&target)?;
        Self::from_connection(conn, Some(target), false)
    }

    /// Creates an isolated in-memory SQLite database, ideal for unit tests.
    pub fn in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn, None, true)
    }

    /// Returns the filesystem path of the database, or `None` for in-memory stores.
    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    fn from_connection(
        conn: Connection,
        db_path: Option<PathBuf>,
        is_memory: bool,
    ) -> Result<Self, StorageError> {
        conn.create_scalar_function(
            "contains_ci",
            2,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let haystack: Option<String> = ctx.get(0)?;
                let needle: Option<String> = ctx.get(1)?;
                let Some(needle) = needle else {
                    return Ok(1i64);
                };
                if needle.is_empty() {
                    return Ok(1i64);
                }
                let Some(haystack) = haystack else {
                    return Ok(0i64);
                };
                let matched = haystack.to_lowercase().contains(&needle.to_lowercase());
                Ok(if matched { 1i64 } else { 0i64 })
            },
        )?;

        if !is_memory {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        conn.pragma_update(None, "busy_timeout", 5000)?;

        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_text TEXT NOT NULL,
                translated_text TEXT NOT NULL,
                source_lang TEXT NOT NULL DEFAULT 'auto',
                target_lang TEXT NOT NULL DEFAULT 'vi',
                engine TEXT NOT NULL DEFAULT '',
                phonetic TEXT NOT NULL DEFAULT '',
                favorite INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_history_created_at
                ON history (created_at DESC);

            CREATE INDEX IF NOT EXISTS idx_history_favorite
                ON history (favorite);

            CREATE TABLE IF NOT EXISTS translation_cache (
                source_text TEXT NOT NULL,
                source_lang TEXT NOT NULL,
                target_lang TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (source_text, source_lang, target_lang)
            );

            CREATE INDEX IF NOT EXISTS idx_cache_text_target
                ON translation_cache (source_text, target_lang, updated_at DESC);
            ",
        )?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path,
        })
    }

    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.conn.lock().map_err(|_| StorageError::LockPoisoned)
    }

    fn row_to_item(row: &Row<'_>) -> rusqlite::Result<HistoryItem> {
        let fav_int: i64 = row.get("favorite")?;
        Ok(HistoryItem {
            id: Some(row.get("id")?),
            source_text: row.get("source_text")?,
            translated_text: row.get("translated_text")?,
            source_lang: row.get("source_lang")?,
            target_lang: row.get("target_lang")?,
            engine: row.get("engine")?,
            phonetic: row.get("phonetic")?,
            favorite: fav_int != 0,
            created_at: row.get("created_at")?,
        })
    }

    /// Persists a translation result into history and returns the created [`HistoryItem`].
    pub fn add(&self, result: &TranslationResult) -> Result<HistoryItem, StorageError> {
        let phonetic = result
            .dictionary
            .as_ref()
            .filter(|d| !d.phonetic.is_empty())
            .map(|d| d.phonetic.clone())
            .unwrap_or_else(|| result.transliteration.clone());

        let created_at = utc_now_iso();
        let conn = self.lock_conn()?;
        conn.execute(
            "
            INSERT INTO history (
                source_text,
                translated_text,
                source_lang,
                target_lang,
                engine,
                phonetic,
                favorite,
                created_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)
            ",
            params![
                result.source_text,
                result.translated_text,
                result.source_lang,
                result.target_lang,
                result.engine,
                phonetic,
                created_at,
            ],
        )?;
        let id = conn.last_insert_rowid();

        Ok(HistoryItem {
            id: Some(id),
            source_text: result.source_text.clone(),
            translated_text: result.translated_text.clone(),
            source_lang: result.source_lang.clone(),
            target_lang: result.target_lang.clone(),
            engine: result.engine.clone(),
            phonetic,
            favorite: false,
            created_at,
        })
    }

    /// Lists stored history items newest-first with optional search query, favorite filter, and limit.
    ///
    /// Pass `limit == 0` to return all matching items without a row cap.
    pub fn list_items(
        &self,
        search: &str,
        favorites_only: bool,
        limit: usize,
    ) -> Result<Vec<HistoryItem>, StorageError> {
        let mut clauses: Vec<&'static str> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();

        if favorites_only {
            clauses.push("favorite = 1");
        }

        let term = search.trim();
        if !term.is_empty() {
            clauses.push(
                "(contains_ci(source_text, ?) = 1 \
                 OR contains_ci(translated_text, ?) = 1 \
                 OR contains_ci(phonetic, ?) = 1 \
                 OR contains_ci(engine, ?) = 1)",
            );
            for _ in 0..4 {
                values.push(SqlValue::Text(term.to_string()));
            }
        }

        let mut sql = String::from(
            "SELECT id, source_text, translated_text, source_lang, target_lang, \
             engine, phonetic, favorite, created_at FROM history",
        );
        if !clauses.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&clauses.join(" AND "));
        }
        sql.push_str(" ORDER BY id DESC");

        if limit > 0 {
            sql.push_str(" LIMIT ?");
            values.push(SqlValue::Integer(limit as i64));
        }

        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), Self::row_to_item)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    /// Toggles favorite status for an item and returns its new state (`false` if missing).
    pub fn toggle_favorite(&self, id: i64) -> Result<bool, StorageError> {
        let conn = self.lock_conn()?;
        let existing: Option<i64> = conn
            .query_row(
                "SELECT favorite FROM history WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        let Some(current) = existing else {
            return Ok(false);
        };

        let new_val = if current != 0 { 0i64 } else { 1i64 };
        conn.execute(
            "UPDATE history SET favorite = ?1 WHERE id = ?2",
            params![new_val, id],
        )?;
        Ok(new_val != 0)
    }

    /// Deletes a single history item by its primary key `id`.
    pub fn delete(&self, id: i64) -> Result<(), StorageError> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM history WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Clears history records, optionally keeping favorited entries.
    pub fn clear(&self, keep_favorites: bool) -> Result<(), StorageError> {
        let conn = self.lock_conn()?;
        if keep_favorites {
            conn.execute("DELETE FROM history WHERE favorite = 0", [])?;
        } else {
            conn.execute("DELETE FROM history", [])?;
        }
        Ok(())
    }

    /// Looks up a previously cached translation result.
    ///
    /// When `source_lang` is `"auto"` and no exact `"auto"` key exists, falls back
    /// to the most recently updated entry matching `(source_text, target_lang)`.
    pub fn get_cached_translation(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<Option<TranslationResult>, StorageError> {
        let norm_text = text.trim();
        if norm_text.is_empty() {
            return Ok(None);
        }

        let src = normalize_lang_or(source_lang, "auto");
        let tgt = normalize_lang_or(target_lang, "vi");

        let conn = self.lock_conn()?;
        let mut payload_json: Option<String> = conn
            .query_row(
                "
                SELECT payload_json FROM translation_cache
                WHERE source_text = ?1 AND source_lang = ?2 AND target_lang = ?3
                ",
                params![norm_text, src, tgt],
                |row| row.get(0),
            )
            .optional()?;

        if payload_json.is_none() && src == "auto" {
            payload_json = conn
                .query_row(
                    "
                    SELECT payload_json FROM translation_cache
                    WHERE source_text = ?1 AND target_lang = ?2
                    ORDER BY updated_at DESC
                    LIMIT 1
                    ",
                    params![norm_text, tgt],
                    |row| row.get(0),
                )
                .optional()?;
        }

        let Some(raw) = payload_json else {
            return Ok(None);
        };

        match serde_json::from_str::<TranslationResult>(&raw) {
            Ok(mut result) => {
                result.from_cache = true;
                Ok(Some(result))
            }
            Err(_) => Ok(None),
        }
    }

    /// Stores a successful translation result in the persistent cache.
    pub fn cache_translation(&self, result: &TranslationResult) -> Result<(), StorageError> {
        if result.error.is_some() || result.translated_text.trim().is_empty() {
            return Ok(());
        }
        let norm_text = result.source_text.trim();
        if norm_text.is_empty() {
            return Ok(());
        }

        let src = normalize_lang_or(&result.source_lang, "auto");
        let tgt = normalize_lang_or(&result.target_lang, "vi");

        let mut storable = result.clone();
        storable.from_cache = false;
        let payload_json = serde_json::to_string(&storable)?;
        let updated_at = utc_now_iso();

        let conn = self.lock_conn()?;
        conn.execute(
            "
            INSERT INTO translation_cache (
                source_text, source_lang, target_lang, payload_json, updated_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(source_text, source_lang, target_lang)
            DO UPDATE SET
                payload_json = excluded.payload_json,
                updated_at = excluded.updated_at
            ",
            params![norm_text, src, tgt, payload_json, updated_at],
        )?;
        Ok(())
    }

    /// Exports history items to a UTF-8 CSV file. Returns the number of exported rows.
    pub fn export_csv(&self, path: &Path, favorites_only: bool) -> Result<usize, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let items = self.list_items("", favorites_only, 0)?;

        let mut writer = csv::Writer::from_path(path)?;
        writer.write_record([
            "id",
            "source_text",
            "translated_text",
            "source_lang",
            "target_lang",
            "engine",
            "phonetic",
            "favorite",
            "created_at",
        ])?;

        for item in &items {
            let id_str = item.id.map(|v| v.to_string()).unwrap_or_default();
            let fav_str = if item.favorite { "1" } else { "0" };
            writer.write_record([
                id_str.as_str(),
                item.source_text.as_str(),
                item.translated_text.as_str(),
                item.source_lang.as_str(),
                item.target_lang.as_str(),
                item.engine.as_str(),
                item.phonetic.as_str(),
                fav_str,
                item.created_at.as_str(),
            ])?;
        }
        writer.flush()?;
        Ok(items.len())
    }

    /// Exports history items as an Anki-ready TSV file (`Front<TAB>Back<TAB>Tags`).
    /// Returns the number of exported notes.
    pub fn export_anki_tsv(&self, path: &Path, favorites_only: bool) -> Result<usize, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let items = self.list_items("", favorites_only, 0)?;

        let mut file = File::create(path)?;
        for item in &items {
            let front = sanitize_anki_field(&item.source_text);
            let mut back = sanitize_anki_field(&item.translated_text);
            if !item.phonetic.is_empty() {
                let phonetic_clean = sanitize_anki_field(&item.phonetic);
                back.push_str("<br>");
                back.push_str(&phonetic_clean);
            }

            let mut tags = vec!["pili".to_string()];
            if !item.source_lang.is_empty() && !item.target_lang.is_empty() {
                tags.push(format!("{}-{}", item.source_lang, item.target_lang));
            }
            if item.favorite {
                tags.push("favorite".to_string());
            }

            writeln!(file, "{front}\t{back}\t{}", tags.join(" "))?;
        }
        file.flush()?;
        Ok(items.len())
    }
}

fn normalize_lang_or(lang: &str, fallback: &str) -> String {
    let trimmed = lang.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}
