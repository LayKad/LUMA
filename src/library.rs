//! In-memory view of the library, rebuilt from SQLite after each scan.
//! Only metadata lives here (a few hundred bytes per track); audio and art stay on disk.

use crate::db;
use rusqlite::Connection;
use std::collections::HashMap;

pub struct Track {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album_id: i64,
    pub track_no: u32,
    pub disc_no: u32,
    pub duration: u32, // seconds
    pub added: i64,
}

pub struct Album {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub year: i32,
    pub has_art: bool,
    pub tracks: Vec<i64>,
    pub duration: u32,
    pub added: i64,
}

pub struct Artist {
    pub name: String,
    pub tracks: Vec<i64>,
    pub albums: Vec<i64>,
    pub art: Option<i64>, // album id used as the artist picture
}

#[derive(Default)]
pub struct Library {
    pub tracks: Vec<Track>,
    track_idx: HashMap<i64, usize>,
    pub albums: Vec<Album>,
    album_idx: HashMap<i64, usize>,
    pub artists: Vec<Artist>,
    artist_idx: HashMap<String, usize>,
    /// Track ids in default "library" order: artist, album, disc, track.
    pub all_tracks: Vec<i64>,
}

impl Library {
    pub fn load(conn: &Connection) -> Self {
        let rows = db::load_tracks(conn);
        let album_rows = db::load_albums(conn);

        let mut lib = Library::default();
        for a in album_rows {
            lib.album_idx.insert(a.id, lib.albums.len());
            lib.albums.push(Album {
                id: a.id,
                title: a.title,
                artist: a.artist,
                year: a.year,
                has_art: a.has_art,
                tracks: Vec::new(),
                duration: 0,
                added: 0,
            });
        }
        for r in rows {
            lib.track_idx.insert(r.id, lib.tracks.len());
            let _ = r.year;
            lib.tracks.push(Track {
                id: r.id,
                path: r.path,
                title: r.title,
                artist: r.artist,
                album_id: r.album_id,
                track_no: r.track_no,
                disc_no: r.disc_no,
                duration: (r.duration_ms / 1000) as u32,
                added: r.added,
            });
        }

        // Album track lists.
        for t in &lib.tracks {
            if let Some(&ai) = lib.album_idx.get(&t.album_id) {
                let a = &mut lib.albums[ai];
                a.tracks.push(t.id);
                a.duration += t.duration;
                a.added = a.added.max(t.added);
            }
        }
        let tracks = &lib.tracks;
        let tidx = &lib.track_idx;
        let key = |id: &i64| {
            let t = &tracks[tidx[id]];
            (t.disc_no, t.track_no, t.title.to_lowercase())
        };
        for a in &mut lib.albums {
            a.tracks.sort_by_cached_key(key);
        }
        lib.albums.retain(|a| !a.tracks.is_empty());
        lib.albums
            .sort_by_cached_key(|a| (a.artist.to_lowercase(), a.year, a.title.to_lowercase()));
        lib.album_idx = lib.albums.iter().enumerate().map(|(i, a)| (a.id, i)).collect();

        // Default track order follows album order.
        lib.all_tracks = lib.albums.iter().flat_map(|a| a.tracks.iter().copied()).collect();

        // Artists from track artists.
        for &tid in &lib.all_tracks {
            let t = &lib.tracks[lib.track_idx[&tid]];
            let k = t.artist.to_lowercase();
            let idx = *lib.artist_idx.entry(k).or_insert_with(|| {
                lib.artists.push(Artist {
                    name: t.artist.clone(),
                    tracks: Vec::new(),
                    albums: Vec::new(),
                    art: None,
                });
                lib.artists.len() - 1
            });
            let ar = &mut lib.artists[idx];
            ar.tracks.push(tid);
            if !ar.albums.contains(&t.album_id) {
                ar.albums.push(t.album_id);
            }
        }
        for ar in &mut lib.artists {
            ar.art = ar
                .albums
                .iter()
                .copied()
                .find(|id| lib.album_idx.get(id).is_some_and(|&i| lib.albums[i].has_art));
        }
        lib.artists.sort_by_cached_key(|a| a.name.to_lowercase());
        lib.artist_idx =
            lib.artists.iter().enumerate().map(|(i, a)| (a.name.to_lowercase(), i)).collect();
        lib
    }

    pub fn track(&self, id: i64) -> Option<&Track> {
        self.track_idx.get(&id).map(|&i| &self.tracks[i])
    }

    pub fn album(&self, id: i64) -> Option<&Album> {
        self.album_idx.get(&id).map(|&i| &self.albums[i])
    }

    pub fn album_title(&self, id: i64) -> &str {
        self.album(id).map(|a| a.title.as_str()).unwrap_or("")
    }

    pub fn artist(&self, name: &str) -> Option<&Artist> {
        self.artist_idx.get(&name.to_lowercase()).map(|&i| &self.artists[i])
    }

    pub fn has_art(&self, album_id: i64) -> bool {
        self.album(album_id).is_some_and(|a| a.has_art)
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn search(&self, query: &str) -> SearchResults {
        let q = query.trim().to_lowercase();
        let mut res = SearchResults::default();
        if q.is_empty() {
            return res;
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        let all = |hay: &str| words.iter().all(|w| hay.contains(w));
        for &tid in &self.all_tracks {
            let t = &self.tracks[self.track_idx[&tid]];
            let hay = format!(
                "{} {} {}",
                t.title.to_lowercase(),
                t.artist.to_lowercase(),
                self.album_title(t.album_id).to_lowercase()
            );
            if all(&hay) {
                res.tracks.push(tid);
            }
        }
        for a in &self.albums {
            let hay = format!("{} {}", a.title.to_lowercase(), a.artist.to_lowercase());
            if all(&hay) {
                res.albums.push(a.id);
            }
        }
        for (i, a) in self.artists.iter().enumerate() {
            if all(&a.name.to_lowercase()) {
                res.artists.push(i);
            }
        }
        // Rank prefix matches on titles first.
        res.tracks.sort_by_key(|id| {
            let t = self.track(*id).unwrap();
            !t.title.to_lowercase().starts_with(&q)
        });
        res
    }
}

#[derive(Default)]
pub struct SearchResults {
    pub tracks: Vec<i64>,
    pub albums: Vec<i64>,
    pub artists: Vec<usize>,
}

pub fn fmt_time(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

pub fn fmt_duration_long(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    if h > 0 {
        format!("{h} h {m} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{secs} sec")
    }
}
