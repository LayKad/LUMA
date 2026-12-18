# LUMA

A lightweight music player for Windows, for music stored on your own computer.
Written in Rust (egui/eframe, rodio, lofty, SQLite). Currently available on Windows only, later updates will bring Linux support too

## Launch

Run `LUMA.exe`. It's a single file: no installer, and you can put it anywhere
(for example `C:\Program Files\LUMA\` or your Desktop).

1. Click **Add music folder** (or drop a folder onto the window).
2. LUMA scans the folder in the background. Albums appear as soon as the scan finishes.
3. Double-click a song, or press the play button on an album, to start listening.

Supported formats: **MP3, FLAC, WAV, OGG (Vorbis)**.

LUMA stores your library, playlists, favorites and playback position in
`%APPDATA%\LUMA\library.db`. Deleting that folder resets LUMA. Your music files are
never modified.

## Features

- Albums, Artists, Songs, Favorites and your own playlists
- Search across songs, albums and artists as you type
- Play / pause, next / previous, seeking, volume, shuffle, repeat (all / one)
- Play queue: *Play next*, *Add to queue*, remove, clear
- Album art from tags or `cover.jpg` / `folder.jpg` in the album folder
- Remembers the queue, current song, position, volume, shuffle/repeat and window size
- Picks up new, changed and deleted files every time it starts (only changed files are re-read)
- Keyboard media keys (Play/Pause, Next, Previous, Stop) work while LUMA is in the background

Right-click a song or album for more options (add to playlist, go to artist, show in Explorer…).

### Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Space | Play / pause |
| Ctrl + → / ← | Next / previous song |
| Ctrl + ↑ / ↓ | Volume up / down |
| Ctrl + F | Search |
| Alt + ← | Back |

## Resource use

Measured on this machine (Windows 11, GTX 1050 Ti) with a 3,012-song library:

| | |
| --- | --- |
| Window ready after launch | ~0.8–1.5 s |
| RAM (private working set) | ~54 MB (a blank egui/OpenGL window alone uses ~38 MB, mostly the GPU driver) |
| CPU while idle | 0% |
| CPU while playing | ~1.5% of one core |
| First scan of 3,000 files | ~6 s (warm disk cache); later scans only re-read changed files |

How it stays light:

- Audio is streamed from disk through a 64 KB buffer and never loaded whole.
- Album covers are stored as small 400 px thumbnails and decoded only when visible,
  in a texture cache capped at 16 MB.
- The library scan runs on a background thread, so the window never freezes.
- When idle, LUMA doesn't redraw at all. While playing it redraws twice a second.
- The audio device is released after 20 s of pause, so a paused LUMA has no audio thread running.

## Building from source

Requires Rust (stable) and the MSVC build tools.

```bash
cargo build --release
```

The executable is `target\release\luma.exe`.

Run the end-to-end tests against a folder of music (they use a temporary data folder
and play audio muted):

```bash
set LUMA_TEST_MUSIC=C:\path\to\some\music
cargo test --release -- --test-threads=1 --nocapture
```
