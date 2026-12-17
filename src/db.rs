//! SQLite persistence: library, playlists, favorites and playback state.

use rusqlite::{Connection, OptionalExtension, params};
use std::path::PathBuf;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS folders(
    id   INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS albums(
    id          INTEGER PRIMARY KEY,
    key         TEXT NOT NULL UNIQUE,
    title       TEXT NOT NULL,
    artist      TEXT NOT NULL,
    artist_tag  INTEGER NOT NULL DEFAULT 0,
    year        INTEGER NOT NULL DEFAULT 0,
    has_art     INTEGER NOT NULL DEFAULT 0,
    art_checked INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS tracks(
    id          INTEGER PRIMARY KEY,
    path        TEXT NOT NULL UNIQUE,
    folder_id   INTEGER NOT NULL,
    title       TEXT NOT NULL,
    artist      TEXT NOT NULL,
    album_id    INTEGER NOT NULL,
    track_no    INTEGER NOT NULL DEFAULT 0,
    disc_no     INTEGER NOT NULL DEFAULT 0,
    year        INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    mtime       INTEGER NOT NULL DEFAULT 0,
    size        INTEGER NOT NULL DEFAULT 0,
    added       INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS tracks_album  ON tracks(album_id);
CREATE INDEX IF NOT EXISTS tracks_folder ON tracks(folder_id);
CREATE TABLE IF NOT EXISTS art(
    album_id INTEGER PRIMARY KEY,
    data     BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS favorites(
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    added    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS playlists(
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL,
    created INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS playlist_tracks(
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    pos         INTEGER NOT NULL,
    track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS playlist_tracks_idx ON playlist_tracks(playlist_id, pos);
CREATE TABLE IF NOT EXISTS state(
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// `%APPDATA%\LUMA` (created on demand). `LUMA_DATA_DIR` overrides it (used by tests).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("LUMA_DATA_DIR") {
        let d = PathBuf::from(d);
        let _ = std::fs::create_dir_all(&d);
        return d;
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let dir = base.join("LUMA");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn db_path() -> PathBuf {
    data_dir().join("library.db")
}

pub fn open() -> rusqlite::Result<Connection> {
    let conn = Connection::open(db_path())?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA cache_size=-1024;
         PRAGMA temp_store=MEMORY;",
    )?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- folders

pub fn folders(c: &Connection) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    if let Ok(mut st) = c.prepare("SELECT id, path FROM folders ORDER BY path") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))) {
            out.extend(rows.flatten());
        }
    }
    out
}

pub fn add_folder(c: &Connection, path: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR IGNORE INTO folders(path) VALUES (?1)", [path])?;
    Ok(())
}

pub fn remove_folder(c: &Connection, id: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM tracks WHERE folder_id = ?1", [id])?;
    c.execute("DELETE FROM folders WHERE id = ?1", [id])?;
    cleanup_albums(c)?;
    Ok(())
}

/// Drop albums (and their art) that no longer have any tracks.
pub fn cleanup_albums(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks);
         DELETE FROM art WHERE album_id NOT IN (SELECT id FROM albums);",
    )
}

// ---------------------------------------------------------------- library rows

pub struct TrackRow {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album_id: i64,
    pub track_no: u32,
    pub disc_no: u32,
    pub year: i32,
    pub duration_ms: u64,
    pub added: i64,
}

pub struct AlbumRow {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub year: i32,
    pub has_art: bool,
}

pub fn load_tracks(c: &Connection) -> Vec<TrackRow> {
    let mut out = Vec::new();
    let Ok(mut st) = c.prepare(
        "SELECT id, path, title, artist, album_id, track_no, disc_no, year, duration_ms, added FROM tracks",
    ) else {
        return out;
    };
    if let Ok(rows) = st.query_map([], |r| {
        Ok(TrackRow {
            id: r.get(0)?,
            path: r.get(1)?,
            title: r.get(2)?,
            artist: r.get(3)?,
            album_id: r.get(4)?,
            track_no: r.get(5)?,
            disc_no: r.get(6)?,
            year: r.get(7)?,
            duration_ms: r.get::<_, i64>(8)?.max(0) as u64,
            added: r.get(9)?,
        })
    }) {
        out.extend(rows.flatten());
    }
    out
}

pub fn load_albums(c: &Connection) -> Vec<AlbumRow> {
    let mut out = Vec::new();
    let Ok(mut st) = c.prepare("SELECT id, title, artist, year, has_art FROM albums") else {
        return out;
    };
    if let Ok(rows) = st.query_map([], |r| {
        Ok(AlbumRow {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            year: r.get(3)?,
            has_art: r.get::<_, i64>(4)? != 0,
        })
    }) {
        out.extend(rows.flatten());
    }
    out
}

pub fn art_blob(c: &Connection, album_id: i64) -> Option<Vec<u8>> {
    c.query_row("SELECT data FROM art WHERE album_id = ?1", [album_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

// ---------------------------------------------------------------- favorites

pub fn favorites(c: &Connection) -> Vec<i64> {
    let mut out = Vec::new();
    if let Ok(mut st) = c.prepare("SELECT track_id FROM favorites ORDER BY added DESC, rowid DESC") {
        if let Ok(rows) = st.query_map([], |r| r.get::<_, i64>(0)) {
            out.extend(rows.flatten());
        }
    }
    out
}

pub fn set_favorite(c: &Connection, track_id: i64, fav: bool) {
    let _ = if fav {
        c.execute(
            "INSERT OR IGNORE INTO favorites(track_id, added) VALUES (?1, ?2)",
            params![track_id, now()],
        )
    } else {
        c.execute("DELETE FROM favorites WHERE track_id = ?1", [track_id])
    };
}

// ---------------------------------------------------------------- playlists

pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub tracks: Vec<i64>,
}

pub fn playlists(c: &Connection) -> Vec<Playlist> {
    let mut out: Vec<Playlist> = Vec::new();
    if let Ok(mut st) = c.prepare("SELECT id, name FROM playlists ORDER BY created, id") {
        if let Ok(rows) = st.query_map([], |r| {
            Ok(Playlist { id: r.get(0)?, name: r.get(1)?, tracks: Vec::new() })
        }) {
            out.extend(rows.flatten());
        }
    }
    if let Ok(mut st) =
        c.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY pos")
    {
        for p in &mut out {
            if let Ok(rows) = st.query_map([p.id], |r| r.get::<_, i64>(0)) {
                p.tracks.extend(rows.flatten());
            }
        }
    }
    out
}

pub fn create_playlist(c: &Connection, name: &str) -> Option<i64> {
    c.execute("INSERT INTO playlists(name, created) VALUES (?1, ?2)", params![name, now()])
        .ok()?;
    Some(c.last_insert_rowid())
}

pub fn rename_playlist(c: &Connection, id: i64, name: &str) {
    let _ = c.execute("UPDATE playlists SET name = ?1 WHERE id = ?2", params![name, id]);
}

pub fn delete_playlist(c: &Connection, id: i64) {
    let _ = c.execute("DELETE FROM playlists WHERE id = ?1", [id]);
}

/// Rewrite the whole track list of a playlist (playlists are small, this keeps it simple).
pub fn save_playlist_tracks(c: &mut Connection, id: i64, tracks: &[i64]) {
    let Ok(tx) = c.transaction() else { return };
    let _ = tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", [id]);
    if let Ok(mut st) =
        tx.prepare("INSERT INTO playlist_tracks(playlist_id, pos, track_id) VALUES (?1, ?2, ?3)")
    {
        for (i, t) in tracks.iter().enumerate() {
            let _ = st.execute(params![id, i as i64, t]);
        }
    }
    let _ = tx.commit();
}

// ---------------------------------------------------------------- key/value state

pub fn get_state(c: &Connection, key: &str) -> Option<String> {
    c.query_row("SELECT value FROM state WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

pub fn set_states(c: &mut Connection, items: &[(&str, String)]) {
    let Ok(tx) = c.transaction() else { return };
    if let Ok(mut st) = tx.prepare("INSERT OR REPLACE INTO state(key, value) VALUES (?1, ?2)") {
        for (k, v) in items {
            let _ = st.execute(params![k, v]);
        }
    }
    let _ = tx.commit();
}
