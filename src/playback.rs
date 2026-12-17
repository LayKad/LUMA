//! Play queue, shuffle and repeat on top of the audio engine.

use crate::audio::Audio;
use crate::library::Library;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "all" => Repeat::All,
            "one" => Repeat::One,
            _ => Repeat::Off,
        }
    }
}

pub struct Playback {
    pub audio: Audio,
    /// Track ids in play order.
    pub queue: Vec<i64>,
    /// Order before shuffling, restored when shuffle is turned off.
    original: Option<Vec<i64>>,
    pub index: Option<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
    rng: u64,
    /// Error from the last load attempt, shown as a toast by the UI.
    pub error: Option<String>,
}

impl Playback {
    pub fn new(audio: Audio) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            audio,
            queue: Vec::new(),
            original: None,
            index: None,
            shuffle: false,
            repeat: Repeat::Off,
            rng: seed | 1,
            error: None,
        }
    }

    pub fn current(&self) -> Option<i64> {
        self.index.and_then(|i| self.queue.get(i).copied())
    }

    pub fn is_playing(&self) -> bool {
        self.audio.is_playing()
    }

    fn rand(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn shuffle_slice(&mut self, v: &mut [i64]) {
        for i in (1..v.len()).rev() {
            let j = (self.rand() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }

    /// Replace the queue with `ids` and start playing at `start`.
    pub fn play_list(&mut self, lib: &Library, ids: Vec<i64>, start: usize) {
        if ids.is_empty() {
            return;
        }
        let start = start.min(ids.len() - 1);
        self.queue = ids;
        self.original = None;
        if self.shuffle {
            self.apply_shuffle(start);
        } else {
            self.index = Some(start);
        }
        self.load_current(lib, Duration::ZERO, true);
    }

    /// Start a list in shuffled order.
    pub fn play_shuffled(&mut self, lib: &Library, ids: Vec<i64>) {
        if ids.is_empty() {
            return;
        }
        self.shuffle = true;
        let start = (self.rand() % ids.len() as u64) as usize;
        self.play_list(lib, ids, start);
    }

    fn apply_shuffle(&mut self, current: usize) {
        self.original = Some(self.queue.clone());
        let cur = self.queue.remove(current);
        let mut rest = std::mem::take(&mut self.queue);
        self.shuffle_slice(&mut rest);
        self.queue.push(cur);
        self.queue.extend(rest);
        self.index = Some(0);
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.queue.is_empty() {
            return;
        }
        if self.shuffle {
            let cur = self.index.unwrap_or(0);
            self.apply_shuffle(cur);
        } else if let Some(orig) = self.original.take() {
            let cur = self.current();
            self.queue = orig;
            self.index = cur.and_then(|c| self.queue.iter().position(|&t| t == c)).or(Some(0));
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.next();
    }

    fn load_current(&mut self, lib: &Library, start: Duration, play: bool) {
        // Skip over files that can't be played (moved, deleted, damaged).
        let mut attempts = 0;
        while let Some(i) = self.index {
            let Some(track) = self.queue.get(i).and_then(|&id| lib.track(id)) else {
                self.queue.remove(i.min(self.queue.len().saturating_sub(1)));
                if self.queue.is_empty() {
                    self.index = None;
                    self.audio.stop();
                    return;
                }
                self.index = Some(i.min(self.queue.len() - 1));
                continue;
            };
            match self.audio.load(&track.path, start, play) {
                Ok(_) => return,
                Err(e) => {
                    self.error = Some(format!("{} — {e}", track.title));
                    attempts += 1;
                    if attempts >= self.queue.len().min(5) || i + 1 >= self.queue.len() {
                        self.audio.stop();
                        return;
                    }
                    self.index = Some(i + 1);
                }
            }
        }
    }

    pub fn play_index(&mut self, lib: &Library, i: usize) {
        if i < self.queue.len() {
            self.index = Some(i);
            self.load_current(lib, Duration::ZERO, true);
        }
    }

    pub fn toggle(&mut self, lib: &Library) {
        if self.audio.is_playing() {
            self.audio.pause();
        } else if self.audio.is_loaded() {
            if let Err(e) = self.audio.play() {
                self.error = Some(e);
            }
        } else if self.index.is_some() {
            self.load_current(lib, Duration::ZERO, true);
        } else if !lib.all_tracks.is_empty() {
            self.play_list(lib, lib.all_tracks.clone(), 0);
        }
    }

    /// Advance to the next track. `auto` is true when the previous one ended by itself.
    pub fn next(&mut self, lib: &Library, auto: bool) {
        let Some(i) = self.index else { return };
        if auto && self.repeat == Repeat::One {
            self.load_current(lib, Duration::ZERO, true);
        } else if i + 1 < self.queue.len() {
            self.index = Some(i + 1);
            self.load_current(lib, Duration::ZERO, true);
        } else if self.repeat == Repeat::All || !auto {
            // Wrap around (a fresh order when shuffling).
            if self.shuffle && self.queue.len() > 2 {
                let mut q = std::mem::take(&mut self.queue);
                self.shuffle_slice(&mut q);
                self.queue = q;
            }
            self.index = Some(0);
            self.load_current(lib, Duration::ZERO, true);
        } else {
            // End of the queue: rewind to the first track, paused.
            self.index = Some(0);
            self.load_current(lib, Duration::ZERO, false);
        }
    }

    pub fn prev(&mut self, lib: &Library) {
        let Some(i) = self.index else { return };
        if self.audio.position() > Duration::from_secs(3) || i == 0 {
            self.seek(Duration::ZERO);
        } else {
            self.index = Some(i - 1);
            self.load_current(lib, Duration::ZERO, true);
        }
    }

    pub fn seek(&mut self, pos: Duration) {
        self.audio.seek(pos);
    }

    pub fn enqueue(&mut self, lib: &Library, ids: &[i64]) {
        let was_empty = self.queue.is_empty();
        self.queue.extend_from_slice(ids);
        if let Some(o) = &mut self.original {
            o.extend_from_slice(ids);
        }
        if was_empty && !self.queue.is_empty() {
            self.index = Some(0);
            self.load_current(lib, Duration::ZERO, true);
        }
    }

    pub fn play_next(&mut self, lib: &Library, ids: &[i64]) {
        match self.index {
            Some(i) => {
                let at = (i + 1).min(self.queue.len());
                self.queue.splice(at..at, ids.iter().copied());
                if let Some(o) = &mut self.original {
                    o.extend_from_slice(ids);
                }
            }
            None => self.enqueue(lib, ids),
        }
    }

    pub fn remove_at(&mut self, lib: &Library, i: usize) {
        if i >= self.queue.len() {
            return;
        }
        let id = self.queue.remove(i);
        if let Some(o) = &mut self.original {
            if let Some(p) = o.iter().position(|&t| t == id) {
                o.remove(p);
            }
        }
        match self.index {
            Some(cur) if i < cur => self.index = Some(cur - 1),
            Some(cur) if i == cur => {
                if self.queue.is_empty() {
                    self.index = None;
                    self.audio.stop();
                } else {
                    let playing = self.audio.is_playing();
                    self.index = Some(cur.min(self.queue.len() - 1));
                    self.load_current(lib, Duration::ZERO, playing);
                }
            }
            _ => {}
        }
    }

    pub fn clear_upcoming(&mut self) {
        if let Some(i) = self.index {
            self.queue.truncate(i + 1);
            self.original = None;
        }
    }

    /// Drop queue entries whose tracks no longer exist (after a rescan or folder removal).
    pub fn prune(&mut self, lib: &Library) {
        let cur = self.current();
        self.queue.retain(|&id| lib.track(id).is_some());
        if let Some(o) = &mut self.original {
            o.retain(|&id| lib.track(id).is_some());
        }
        self.index = cur.and_then(|c| self.queue.iter().position(|&t| t == c));
        if self.index.is_none() && cur.is_some() {
            self.audio.stop();
        }
    }

    /// Restore a saved session: queue, position, paused.
    pub fn restore(&mut self, lib: &Library, queue: Vec<i64>, index: usize, pos: Duration) {
        self.queue = queue.into_iter().filter(|&id| lib.track(id).is_some()).collect();
        if self.queue.is_empty() {
            return;
        }
        self.index = Some(index.min(self.queue.len() - 1));
        self.load_current(lib, pos, false);
    }
}
