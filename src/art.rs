//! Album art cache. Covers are stored as small JPEGs in SQLite; a single worker thread
//! decodes them on demand at the size actually displayed. Textures live in an LRU
//! bounded by a byte budget, so scrolling a huge library never piles up memory.

use crate::db;
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Decoded texture sizes in pixels. The smallest one that covers the on-screen size is used.
const SIZES: [u16; 3] = [96, 240, 400];
/// Upper bound for texture memory (RGBA bytes).
const BUDGET: usize = 16 * 1024 * 1024;

type Key = (i64, u16);

enum Slot {
    Pending,
    Missing,
    Ready { tex: TextureHandle, bytes: usize, used: u64 },
}

struct Decoded {
    key: Key,
    image: Option<ColorImage>,
    color: Option<Color32>,
}

pub struct ArtCache {
    slots: HashMap<Key, Slot>,
    colors: HashMap<i64, Color32>,
    frame: u64,
    bytes: usize,
    req_tx: Sender<Key>,
    res_rx: Receiver<Decoded>,
}

impl ArtCache {
    pub fn new(ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = channel::<Key>();
        let (res_tx, res_rx) = channel::<Decoded>();
        std::thread::Builder::new()
            .name("luma-art".into())
            .spawn(move || worker(req_rx, res_tx, ctx))
            .expect("spawn art thread");
        Self {
            slots: HashMap::new(),
            colors: HashMap::new(),
            frame: 0,
            bytes: 0,
            req_tx,
            res_rx,
        }
    }

    /// Call once per frame before drawing.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        let mut got_any = false;
        while let Ok(d) = self.res_rx.try_recv() {
            got_any = true;
            if let Some(c) = d.color {
                self.colors.insert(d.key.0, c);
            }
            let slot = match d.image {
                Some(img) => {
                    let bytes = img.width() * img.height() * 4;
                    self.bytes += bytes;
                    let tex = ctx.load_texture(
                        format!("art-{}-{}", d.key.0, d.key.1),
                        img,
                        TextureOptions::LINEAR,
                    );
                    Slot::Ready { tex, bytes, used: self.frame }
                }
                None => Slot::Missing,
            };
            self.slots.insert(d.key, slot);
        }
        if got_any && self.bytes > BUDGET {
            self.evict();
        }
    }

    fn evict(&mut self) {
        let mut ready: Vec<(u64, Key, usize)> = self
            .slots
            .iter()
            .filter_map(|(k, s)| match s {
                Slot::Ready { used, bytes, .. } => Some((*used, *k, *bytes)),
                _ => None,
            })
            .collect();
        ready.sort_unstable_by_key(|r| r.0);
        for (used, key, bytes) in ready {
            if self.bytes <= BUDGET * 3 / 4 || used + 2 >= self.frame {
                break;
            }
            self.slots.remove(&key);
            self.bytes -= bytes;
        }
    }

    /// Texture for `album_id` at roughly `px` physical pixels, or None while loading/absent.
    pub fn get(&mut self, album_id: i64, px: f32) -> Option<egui::TextureId> {
        let size = SIZES.iter().copied().find(|&s| s as f32 >= px).unwrap_or(SIZES[2]);
        let key = (album_id, size);
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { tex, used, .. }) => {
                *used = self.frame;
                return Some(tex.id());
            }
            Some(Slot::Pending) | Some(Slot::Missing) => {}
            None => {
                self.slots.insert(key, Slot::Pending);
                let _ = self.req_tx.send(key);
            }
        }
        // While the exact size loads, show any other size we already have.
        SIZES.iter().find_map(|&s| match self.slots.get(&(album_id, s)) {
            Some(Slot::Ready { tex, .. }) => Some(tex.id()),
            _ => None,
        })
    }

    /// Average color of a cover (available once any size of it has been decoded).
    pub fn color(&self, album_id: i64) -> Option<Color32> {
        self.colors.get(&album_id).copied()
    }

    /// After a rescan, albums that had no cover may have one now.
    pub fn forget_missing(&mut self) {
        self.slots.retain(|_, s| !matches!(s, Slot::Missing));
    }
}

fn worker(rx: Receiver<Key>, tx: Sender<Decoded>, ctx: egui::Context) {
    let conn = db::open().ok();
    while let Ok(first) = rx.recv() {
        // Drain the backlog and serve the newest requests first: those are what's on screen.
        let mut batch = vec![first];
        while let Ok(k) = rx.try_recv() {
            batch.push(k);
        }
        for key in batch.into_iter().rev() {
            let blob = conn.as_ref().and_then(|c| db::art_blob(c, key.0));
            let (image, color) = match blob.and_then(|b| decode(&b, key.1 as u32)) {
                Some((img, col)) => (Some(img), Some(col)),
                None => (None, None),
            };
            if tx.send(Decoded { key, image, color }).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    }
}

fn decode(bytes: &[u8], size: u32) -> Option<(ColorImage, Color32)> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() != size {
        img.resize_exact(size, size, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();

    // Average color, nudged darker/saturated so it works as a background tint.
    let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
    let px = rgba.pixels().len().max(1) as u64;
    for p in rgba.pixels() {
        r += p[0] as u64;
        g += p[1] as u64;
        b += p[2] as u64;
    }
    let color = Color32::from_rgb((r / px) as u8, (g / px) as u8, (b / px) as u8);

    let ci = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    Some((ci, color))
}
