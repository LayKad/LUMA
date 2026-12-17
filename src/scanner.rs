//! Background library scanner. Runs on its own short-lived thread with its own DB
//! connection, so the UI never blocks. Unchanged files (same mtime + size) are skipped.

use crate::db;
use lofty::config::ParseOptions;
use lofty::prelude::*;
use lofty::probe::Probe;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

pub enum ScanMsg {
    Progress { done: usize, total: usize },
    Finished { scanned: usize, removed: usize },
}

pub const AUDIO_EXT: [&str; 5] = ["mp3", "flac", "wav", "ogg", "oga"];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXT.iter().any(|a| e.eq_ignore_ascii_case(a)))
}

pub fn spawn(folders: Vec<(i64, String)>, ctx: eframe::egui::Context, tx: Sender<ScanMsg>) {
    std::thread::Builder::new()
        .name("luma-scan".into())
        .spawn(move || {
            let (scanned, removed) = match db::open() {
                Ok(mut conn) => scan_all(&mut conn, &folders, &ctx, &tx),
                Err(_) => (0, 0),
            };
            let _ = tx.send(ScanMsg::Finished { scanned, removed });
            ctx.request_repaint();
        })
        .expect("spawn scanner thread");
}

struct FileEntry {
    path: PathBuf,
    mtime: i64,
    size: i64,
}

fn walk(dir: &Path, out: &mut Vec<FileEntry>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            walk(&p, out);
        } else if ft.is_file() && is_audio(&p) {
            if let Ok(md) = e.metadata() {
                let mtime = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                out.push(FileEntry { path: p, mtime, size: md.len() as i64 });
            }
        }
    }
}

pub(crate) fn scan_all(
    conn: &mut Connection,
    folders: &[(i64, String)],
    ctx: &eframe::egui::Context,
    tx: &Sender<ScanMsg>,
) -> (usize, usize) {
    // 1. Collect files.
    let mut files: Vec<(i64, FileEntry)> = Vec::new();
    for (fid, path) in folders {
        let mut v = Vec::new();
        walk(Path::new(path), &mut v);
        files.extend(v.into_iter().map(|f| (*fid, f)));
    }
    let total = files.len();
    let _ = tx.send(ScanMsg::Progress { done: 0, total });
    ctx.request_repaint();

    // 2. Existing state.
    let mut existing: HashMap<String, (i64, i64)> = HashMap::new(); // path -> (mtime, size)
    if let Ok(mut st) = conn.prepare("SELECT path, mtime, size FROM tracks") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?)))) {
            existing.extend(rows.flatten());
        }
    }

    let mut seen: HashSet<String> = HashSet::with_capacity(total);
    let mut scanned = 0;
    let now = db::now();

    // 3. Read tags of new/changed files. Tag reading is I/O bound (and slowed down by
    //    antivirus scanning on first access), so a few short-lived workers share it.
    //    Database writes stay on this thread, one transaction per batch.
    const BATCH: usize = 256;
    for (batch_idx, batch) in files.chunks(BATCH).enumerate() {
        let todo: Vec<&(i64, FileEntry)> = batch
            .iter()
            .filter(|(_, f)| {
                let p = f.path.to_string_lossy().into_owned();
                let unchanged = existing.get(&p) == Some(&(f.mtime, f.size));
                seen.insert(p);
                !unchanged
            })
            .collect();
        let metas = parallel_map(&todo, |(_, f)| read_meta(&f.path));
        if let Ok(txn) = conn.transaction() {
            for ((fid, f), meta) in todo.iter().map(|x| (&x.0, &x.1)).zip(metas) {
                let Some(album_id) = upsert_album(&txn, &meta) else { continue };
                let _ = txn.execute(
                    "INSERT INTO tracks(path, folder_id, title, artist, album_id, track_no, disc_no, year, duration_ms, mtime, size, added)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                     ON CONFLICT(path) DO UPDATE SET folder_id=excluded.folder_id, title=excluded.title,
                        artist=excluded.artist, album_id=excluded.album_id, track_no=excluded.track_no,
                        disc_no=excluded.disc_no, year=excluded.year, duration_ms=excluded.duration_ms,
                        mtime=excluded.mtime, size=excluded.size",
                    params![
                        f.path.to_string_lossy(), fid, meta.title, meta.artist, album_id, meta.track_no,
                        meta.disc_no, meta.year, meta.duration_ms as i64, f.mtime, f.size, now
                    ],
                );
                scanned += 1;
            }
            let _ = txn.commit();
        }
        let _ = tx.send(ScanMsg::Progress { done: ((batch_idx + 1) * BATCH).min(total), total });
        ctx.request_repaint();
    }

    // 4. Remove tracks whose files disappeared.
    let mut removed = 0;
    if let Ok(txn) = conn.transaction() {
        for path in existing.keys() {
            if !seen.contains(path) {
                removed += txn.execute("DELETE FROM tracks WHERE path = ?1", [path]).unwrap_or(0);
            }
        }
        let _ = txn.commit();
    }

    // 5. Album artist: tracks of an album with no explicit album-artist tag and several
    //    different artists become "Various Artists".
    let _ = conn.execute_batch(
        "UPDATE albums SET artist = 'Various Artists'
         WHERE artist_tag = 0 AND id IN (
            SELECT album_id FROM tracks GROUP BY album_id HAVING COUNT(DISTINCT artist) > 1);
         UPDATE albums SET year = COALESCE((SELECT MAX(year) FROM tracks WHERE album_id = albums.id), 0);",
    );
    let _ = db::cleanup_albums(conn);

    // 6. Album art for albums that have none yet.
    let mut pending: Vec<i64> = Vec::new();
    if let Ok(mut st) = conn.prepare("SELECT id FROM albums WHERE has_art = 0 AND art_checked = 0") {
        if let Ok(rows) = st.query_map([], |r| r.get::<_, i64>(0)) {
            pending.extend(rows.flatten());
        }
    }
    for ids in pending.chunks(64) {
        let jobs: Vec<(i64, Vec<String>)> = ids
            .iter()
            .map(|&album_id| {
                let paths = conn
                    .prepare("SELECT path FROM tracks WHERE album_id = ?1 ORDER BY disc_no, track_no LIMIT 4")
                    .and_then(|mut st| {
                        st.query_map([album_id], |r| r.get(0)).map(|rows| rows.flatten().collect())
                    })
                    .unwrap_or_default();
                (album_id, paths)
            })
            .collect();
        let thumbs = parallel_map(&jobs, |(_, paths)| find_art(paths));
        let Ok(txn) = conn.transaction() else { break };
        for ((album_id, _), thumb) in jobs.iter().zip(thumbs) {
            if let Some(data) = &thumb {
                let _ = txn.execute(
                    "INSERT OR REPLACE INTO art(album_id, data) VALUES (?1, ?2)",
                    params![album_id, data],
                );
            }
            let _ = txn.execute(
                "UPDATE albums SET has_art = ?1, art_checked = 1 WHERE id = ?2",
                params![thumb.is_some() as i64, album_id],
            );
        }
        let _ = txn.commit();
    }
    (scanned, removed)
}

/// Map `f` over `items` on up to 4 scoped threads, keeping order. Threads end with the call.
fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
    if items.len() < 8 || workers == 1 {
        return items.iter().map(&f).collect();
    }
    let per = items.len().div_ceil(workers);
    std::thread::scope(|s| {
        let handles: Vec<_> = items
            .chunks(per)
            .map(|chunk| s.spawn(|| chunk.iter().map(&f).collect::<Vec<R>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

// ---------------------------------------------------------------- metadata

struct Meta {
    title: String,
    artist: String,
    album: String,
    album_artist: Option<String>,
    track_no: u32,
    disc_no: u32,
    year: i32,
    duration_ms: u64,
    dir: String,
}

fn clean(s: &str) -> Option<String> {
    let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!s.is_empty()).then(|| s.to_string())
}

fn read_meta(path: &Path) -> Meta {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir_path = path.parent().unwrap_or(Path::new(""));
    let dir_name = dir_path.file_name().map(|s| s.to_string_lossy().into_owned());

    let mut m = Meta {
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        album_artist: None,
        track_no: 0,
        disc_no: 0,
        year: 0,
        duration_ms: 0,
        dir: dir_path.to_string_lossy().into_owned(),
    };

    let opts = ParseOptions::new().read_cover_art(false);
    let tagged = Probe::open(path)
        .and_then(|p| p.options(opts).guess_file_type().map_err(Into::into))
        .and_then(|p| p.read());
    if let Ok(tf) = tagged {
        m.duration_ms = tf.properties().duration().as_millis() as u64;
        if let Some(tag) = tf.primary_tag().or_else(|| tf.first_tag()) {
            m.title = tag.title().and_then(|s| clean(&s)).unwrap_or_default();
            m.artist = tag.artist().and_then(|s| clean(&s)).unwrap_or_default();
            m.album = tag.album().and_then(|s| clean(&s)).unwrap_or_default();
            m.album_artist = tag.get_string(ItemKey::AlbumArtist).and_then(clean);
            m.track_no = tag.track().unwrap_or(0);
            m.disc_no = tag.disk().unwrap_or(0);
            m.year = tag.date().map(|d| d.year as i32).unwrap_or(0);
            if m.year == 0 {
                m.year = tag
                    .get_string(ItemKey::Year)
                    .and_then(|s| s.get(..4).and_then(|y| y.parse().ok()))
                    .unwrap_or(0);
            }
        }
    }

    // Fallbacks from the file name: "Artist - Title" or "01 - Title".
    if m.title.is_empty() {
        let mut name = stem.as_str();
        if let Some((a, b)) = stem.split_once(" - ") {
            let a_trim = a.trim();
            if a_trim.chars().all(|c| c.is_ascii_digit()) {
                if m.track_no == 0 {
                    m.track_no = a_trim.parse().unwrap_or(0);
                }
                name = b;
            } else {
                if m.artist.is_empty() {
                    m.artist = a_trim.to_string();
                }
                name = b;
            }
        }
        m.title = clean(name).unwrap_or(stem.clone());
    }
    if m.artist.is_empty() {
        m.artist = m.album_artist.clone().unwrap_or_else(|| "Unknown Artist".into());
    }
    if m.album.is_empty() {
        m.album = dir_name.unwrap_or_else(|| "Unknown Album".into());
    }
    m
}

fn upsert_album(c: &Connection, m: &Meta) -> Option<i64> {
    // Albums with an album-artist tag are grouped by that artist; otherwise by folder,
    // which keeps compilations together without merging unrelated same-named albums.
    let key = match &m.album_artist {
        Some(aa) => format!("{}\u{1}{}", m.album.to_lowercase(), aa.to_lowercase()),
        None => format!("{}\u{1}{}", m.album.to_lowercase(), m.dir.to_lowercase()),
    };
    let artist = m.album_artist.as_deref().unwrap_or(&m.artist);
    if let Some(id) = c
        .query_row("SELECT id FROM albums WHERE key = ?1", [&key], |r| r.get::<_, i64>(0))
        .optional()
        .ok()
        .flatten()
    {
        return Some(id);
    }
    c.execute(
        "INSERT INTO albums(key, title, artist, artist_tag, year) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![key, m.album, artist, m.album_artist.is_some() as i64, m.year],
    )
    .ok()?;
    Some(c.last_insert_rowid())
}

// ---------------------------------------------------------------- album art

pub const ART_SIZE: u32 = 400;

const COVER_NAMES: [&str; 6] = ["cover", "folder", "front", "album", "albumart", "albumartlarge"];

fn find_art(track_paths: &[String]) -> Option<Vec<u8>> {
    // Embedded art first (most accurate), then common image files in the folder.
    let opts = ParseOptions::new().read_properties(false);
    for p in track_paths {
        let Ok(tf) = Probe::open(p).and_then(|p| p.options(opts).read()) else { continue };
        for tag in tf.tags() {
            let pics = tag.pictures();
            let pic = pics
                .iter()
                .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
                .or_else(|| pics.first());
            if let Some(pic) = pic {
                if let Some(t) = make_thumb(pic.data()) {
                    return Some(t);
                }
            }
        }
    }
    let dir = Path::new(track_paths.first()?).parent()?;
    let mut fallback: Option<PathBuf> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if COVER_NAMES.iter().any(|n| stem == *n || stem.starts_with(n)) {
            fallback = Some(p);
            break;
        }
        if fallback.is_none() {
            fallback = Some(p);
        }
    }
    let bytes = std::fs::read(fallback?).ok()?;
    make_thumb(&bytes)
}

/// Decode any cover image, center-crop to a square, downscale and re-encode as a small JPEG.
pub fn make_thumb(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = img.resize_to_fill(ART_SIZE, ART_SIZE, image::imageops::FilterType::CatmullRom);
    let rgb = img.to_rgb8();
    let mut out = Vec::with_capacity(48 * 1024);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&rgb).ok()?;
    Some(out)
}
