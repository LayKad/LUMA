//! Audio output built on rodio. Files are streamed from disk through a small BufReader,
//! never loaded whole. The OS audio device is opened lazily and released after the
//! player has been paused for a while, so an idle LUMA uses no audio thread at all.

use eframe::egui;
use rodio::source::{EmptyCallback, Source};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use std::fs::File;
use std::io::BufReader;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Release the audio device after this long in the paused state.
const RELEASE_AFTER: Duration = Duration::from_secs(20);

pub struct Audio {
    ctx: egui::Context,
    device: Option<MixerDeviceSink>,
    player: Option<Player>,
    device_error: Arc<AtomicBool>,
    ended: Arc<AtomicU64>,
    generation: u64,
    volume: f32,
    path: Option<String>,
    duration: Option<Duration>,
    paused: bool,
    paused_since: Option<Instant>,
    /// Position to resume from when the player was released.
    parked_pos: Duration,
    /// The decoder is pre-seeked before it reaches the player, so the player's own
    /// position counter starts at 0; this is added back until the next player seek.
    pos_offset: Duration,
}

impl Audio {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            ctx,
            device: None,
            player: None,
            device_error: Arc::new(AtomicBool::new(false)),
            ended: Arc::new(AtomicU64::new(0)),
            generation: 0,
            volume: 0.8,
            path: None,
            duration: None,
            paused: true,
            paused_since: None,
            parked_pos: Duration::ZERO,
            pos_offset: Duration::ZERO,
        }
    }

    fn ensure_device(&mut self) -> Result<(), String> {
        if self.device.is_some() {
            return Ok(());
        }
        let flag = self.device_error.clone();
        let ctx = self.ctx.clone();
        let opened = DeviceSinkBuilder::from_default_device()
            .and_then(|b| {
                b.with_error_callback(move |_e| {
                    flag.store(true, Ordering::SeqCst);
                    ctx.request_repaint();
                })
                .open_stream()
            })
            .or_else(|_| DeviceSinkBuilder::open_default_sink());
        match opened {
            Ok(mut d) => {
                d.log_on_drop(false);
                self.device = Some(d);
                Ok(())
            }
            Err(e) => Err(format!("No audio output device: {e}")),
        }
    }

    /// Load a file and start (or prepare) playback at `start`.
    /// Returns the decoded duration if known.
    pub fn load(&mut self, path: &str, start: Duration, play: bool) -> Result<Option<Duration>, String> {
        self.player = None; // dropping the old player stops it
        self.path = Some(path.to_string());
        self.duration = None;
        self.paused = !play;
        self.parked_pos = start;
        self.paused_since = (!play).then(Instant::now);
        if !play {
            // Don't touch the audio device until the user actually presses play.
            return Ok(self.duration);
        }
        self.start_player(start)
    }

    fn start_player(&mut self, start: Duration) -> Result<Option<Duration>, String> {
        let Some(path) = self.path.clone() else { return Ok(None) };
        self.ensure_device()?;
        let file = File::open(&path).map_err(|e| format!("Can't open file: {e}"))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let hint = std::path::Path::new(&path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let hint = if hint == "oga" { "ogg".to_string() } else { hint };
        let mut decoder = Decoder::builder()
            .with_data(BufReader::with_capacity(64 * 1024, file))
            .with_byte_len(len)
            .with_seekable(true)
            .with_hint(&hint)
            .build()
            .map_err(|e| format!("Unsupported or damaged file: {e}"))?;
        self.duration = decoder.total_duration();
        self.pos_offset = Duration::ZERO;
        if start > Duration::from_millis(500) && decoder.try_seek(start).is_ok() {
            self.pos_offset = start;
        }

        let device = self.device.as_ref().unwrap();
        let player = Player::connect_new(device.mixer());
        player.pause();
        player.set_volume(perceptual(self.volume));
        player.append(decoder);
        self.generation += 1;
        let gen_id = self.generation;
        let ended = self.ended.clone();
        let ctx = self.ctx.clone();
        player.append(EmptyCallback::new(Box::new(move || {
            ended.store(gen_id, Ordering::SeqCst);
            ctx.request_repaint();
        })));
        if !self.paused {
            player.play();
        }
        self.player = Some(player);
        Ok(self.duration)
    }

    pub fn is_loaded(&self) -> bool {
        self.path.is_some()
    }

    pub fn is_playing(&self) -> bool {
        self.path.is_some() && !self.paused
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn play(&mut self) -> Result<(), String> {
        if self.path.is_none() {
            return Ok(());
        }
        self.paused = false;
        self.paused_since = None;
        match &self.player {
            Some(p) => p.play(),
            None => {
                let pos = self.parked_pos;
                if let Err(e) = self.start_player(pos) {
                    self.paused = true;
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        self.paused = true;
        self.paused_since = Some(Instant::now());
        if let Some(p) = &self.player {
            p.pause();
        }
    }

    pub fn stop(&mut self) {
        self.player = None;
        self.path = None;
        self.duration = None;
        self.paused = true;
        self.parked_pos = Duration::ZERO;
    }

    pub fn position(&self) -> Duration {
        match &self.player {
            Some(p) => p.get_pos() + self.pos_offset,
            None => self.parked_pos,
        }
    }

    pub fn seek(&mut self, pos: Duration) {
        match &self.player {
            Some(p) => {
                if p.try_seek(pos).is_ok() {
                    self.pos_offset = Duration::ZERO;
                }
            }
            None => self.parked_pos = pos,
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        if let Some(p) = &self.player {
            p.set_volume(perceptual(self.volume));
        }
    }

    /// True once when the current track finished playing.
    pub fn take_ended(&mut self) -> bool {
        let g = self.ended.load(Ordering::SeqCst);
        if g != 0 && g == self.generation && self.player.is_some() {
            self.ended.store(0, Ordering::SeqCst);
            return true;
        }
        false
    }

    /// Periodic housekeeping: recover from device loss, release the device when idle.
    /// Returns how soon it wants to be called again.
    pub fn maintain(&mut self) -> Option<Duration> {
        if self.device_error.swap(false, Ordering::SeqCst) {
            let pos = self.position();
            self.player = None;
            self.device = None;
            self.parked_pos = pos;
            if !self.paused {
                let _ = self.start_player(pos);
            }
        }
        if let Some(since) = self.paused_since {
            if self.device.is_some() {
                let idle = since.elapsed();
                if idle >= RELEASE_AFTER {
                    self.parked_pos = self.position();
                    self.player = None;
                    self.device = None;
                    return None;
                }
                return Some(RELEASE_AFTER - idle + Duration::from_millis(50));
            }
        }
        None
    }
}

/// Map a linear slider value to a gain that sounds even across the range.
fn perceptual(v: f32) -> f32 {
    v * v
}
