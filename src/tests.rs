//! End-to-end checks against a real folder of test music.
//! Run with: LUMA_TEST_MUSIC=<folder> cargo test --release -- --test-threads=1 --nocapture

use crate::{audio::Audio, db, library::Library, playback::{Playback, Repeat}, scanner};
use rodio::Source;
use std::time::{Duration, Instant};

fn setup() -> Option<(rusqlite::Connection, String)> {
    let music = std::env::var("LUMA_TEST_MUSIC").ok()?;
    let data = std::env::temp_dir().join(format!("luma-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    // SAFETY: tests run single-threaded (--test-threads=1) before any other thread reads env.
    unsafe { std::env::set_var("LUMA_DATA_DIR", &data) };
    let mut conn = db::open().unwrap();
    db::add_folder(&conn, &music).unwrap();
    let folders = db::folders(&conn);
    let (tx, _rx) = std::sync::mpsc::channel();
    let t = Instant::now();
    let (scanned, _) = scanner::scan_all(&mut conn, &folders, &eframe::egui::Context::default(), &tx);
    println!("scan: {scanned} files in {:?}", t.elapsed());
    Some((conn, music))
}

#[test]
fn library_scan_tags_art_decode_persist_and_play() {
    let Some((mut conn, _music)) = setup() else {
        println!("LUMA_TEST_MUSIC not set, skipping");
        return;
    };
    let lib = Library::load(&conn);
    for t in &lib.tracks {
        println!("  [{}] {} — {} | {} | #{} | {}s", t.album_id, t.title, t.artist, lib.album_title(t.album_id), t.track_no, t.duration);
    }
    assert_eq!(lib.tracks.len(), 12, "all files found");
    assert_eq!(lib.albums.len(), 4, "grouped into albums");

    // Tags (including Cyrillic), filename fallback, album artist logic.
    let flac = lib.albums.iter().find(|a| a.title == "Тишина").expect("flac album");
    assert_eq!(flac.artist, "Северное сияние");
    assert_eq!(flac.tracks.len(), 3);
    assert_eq!(lib.track(flac.tracks[1]).unwrap().title, "Звёздная ночь");
    let lofi = lib.albums.iter().find(|a| a.title == "Lo-Fi Collection").unwrap();
    assert_eq!(lofi.artist, "Various Artists");
    let wav = lib.albums.iter().find(|a| a.title == "Field Recordings").expect("wav album from folder name");
    let w1 = lib.track(wav.tracks[0]).unwrap();
    assert_eq!(w1.title, "Morning Birds");
    assert_eq!(w1.track_no, 1);
    assert!(lib.tracks.iter().all(|t| t.duration > 0), "durations read for every format");
    let mp3 = lib.albums.iter().find(|a| a.title == "Night Drive").unwrap();
    assert_eq!(lib.track(mp3.tracks[1]).unwrap().duration, 300);

    // Album art: embedded (mp3, flac), folder cover.jpg (ogg), none (wav).
    assert!(mp3.has_art && flac.has_art && lofi.has_art && !wav.has_art);
    let blob = db::art_blob(&conn, mp3.id).unwrap();
    println!("art thumbnail: {} bytes", blob.len());
    assert!(blob.len() < 80_000);

    // Search.
    let r = lib.search("сияние");
    assert_eq!((r.tracks.len(), r.albums.len(), r.artists.len()), (3, 1, 1));
    assert_eq!(lib.search("mellow coffee").tracks.len(), 1);
    assert_eq!(lib.artists.len(), 5);

    // Decode + seek every format without the output device.
    for t in &lib.tracks {
        let f = std::fs::File::open(&t.path).unwrap();
        let mut dec = rodio::Decoder::try_from(f).unwrap_or_else(|e| panic!("decode {}: {e}", t.path));
        let n: usize = dec.by_ref().take(44100 * 2).count();
        assert!(n > 40000, "samples decoded for {}", t.path);
        dec.try_seek(Duration::from_secs(20)).unwrap_or_else(|e| panic!("seek {}: {e}", t.path));
        assert!(dec.by_ref().take(1000).count() == 1000, "audio after seek in {}", t.path);
    }

    // Rescan is incremental: nothing re-read when files are unchanged.
    let folders = db::folders(&conn);
    let (tx, _rx) = std::sync::mpsc::channel();
    let t0 = Instant::now();
    let (rescanned, removed) = scanner::scan_all(&mut conn, &folders, &eframe::egui::Context::default(), &tx);
    println!("rescan: {rescanned} re-read, {removed} removed in {:?}", t0.elapsed());
    assert_eq!((rescanned, removed), (0, 0));
    let ids_before: Vec<i64> = lib.all_tracks.clone();

    // Favorites, playlists and state survive reopening the database.
    db::set_favorite(&conn, ids_before[0], true);
    db::set_favorite(&conn, ids_before[3], true);
    let pid = db::create_playlist(&conn, "Road trip").unwrap();
    db::save_playlist_tracks(&mut conn, pid, &[ids_before[2], ids_before[5], ids_before[1]]);
    db::set_states(&mut conn, &[("volume", "0.42".into()), ("queue", "1,2,3".into())]);
    drop(conn);
    let conn = db::open().unwrap();
    assert_eq!(db::favorites(&conn).len(), 2);
    let pls = db::playlists(&conn);
    assert_eq!(pls.len(), 1);
    assert_eq!(pls[0].name, "Road trip");
    assert_eq!(pls[0].tracks, vec![ids_before[2], ids_before[5], ids_before[1]]);
    assert_eq!(db::get_state(&conn, "volume").as_deref(), Some("0.42"));
    let lib2 = Library::load(&conn);
    assert_eq!(lib2.all_tracks, ids_before, "track ids stable across rescans");

    // Real playback through the default output device, muted.
    let ctx = eframe::egui::Context::default();
    let mut audio = Audio::new(ctx);
    audio.set_volume(0.0);
    let mut pb = Playback::new(audio);
    let order = lib.all_tracks.clone();
    for (i, &id) in order.iter().enumerate() {
        let t = lib.track(id).unwrap();
        pb.play_list(&lib, order.clone(), i);
        assert!(pb.error.is_none(), "load error: {:?}", pb.error);
        std::thread::sleep(Duration::from_millis(700));
        let pos = pb.audio.position();
        println!("  played {:<28} pos={:?}", t.title, pos);
        assert!(pos > Duration::from_millis(300), "position advances for {}", t.path);
    }

    // Seek during playback.
    let long = mp3.tracks[1];
    let idx = order.iter().position(|&x| x == long).unwrap();
    pb.play_list(&lib, order.clone(), idx);
    std::thread::sleep(Duration::from_millis(300));
    pb.seek(Duration::from_secs(150));
    std::thread::sleep(Duration::from_millis(300));
    let p = pb.audio.position().as_secs_f32();
    println!("  after seek to 150s: {p:.2}s");
    assert!((149.5..152.0).contains(&p));

    // Pause stops the clock; resume continues.
    pb.toggle(&lib);
    let p1 = pb.audio.position();
    std::thread::sleep(Duration::from_millis(400));
    assert!(pb.audio.position() - p1 < Duration::from_millis(30), "paused");
    pb.toggle(&lib);
    std::thread::sleep(Duration::from_millis(400));
    assert!(pb.audio.position() > p1 + Duration::from_millis(200), "resumed");

    // End of track -> auto-advance (seek near the end and wait).
    let short_idx = order.iter().position(|&x| x == mp3.tracks[0]).unwrap();
    pb.play_list(&lib, order.clone(), short_idx);
    pb.seek(Duration::from_secs(39));
    let t0 = Instant::now();
    let mut ended = false;
    while t0.elapsed() < Duration::from_secs(4) {
        if pb.audio.take_ended() {
            ended = true;
            pb.next(&lib, true);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(ended, "end of track detected");
    assert_eq!(pb.index, Some(short_idx + 1), "advanced to the next track");

    // Queue logic: repeat one, shuffle keeps current first, prev restarts.
    pb.repeat = Repeat::One;
    let cur = pb.current();
    pb.next(&lib, true);
    assert_eq!(pb.current(), cur);
    pb.repeat = Repeat::Off;
    pb.toggle_shuffle();
    assert_eq!(pb.index, Some(0));
    assert_eq!(pb.current(), cur);
    let mut sorted = pb.queue.clone();
    sorted.sort();
    let mut o = order.clone();
    o.sort();
    assert_eq!(sorted, o, "shuffle keeps every track once");
    pb.toggle_shuffle();
    assert_eq!(pb.queue, order, "unshuffle restores order");
    assert_eq!(pb.current(), cur);

    // Pausing releases the audio device after a while (checked by maintain()).
    pb.audio.pause();
    assert!(pb.audio.maintain().is_some(), "device still held right after pause");

    // Restore: queue + position, paused, no device opened.
    let mut pb2 = Playback::new(Audio::new(eframe::egui::Context::default()));
    pb2.restore(&lib, order.clone(), idx, Duration::from_secs(77));
    assert!(!pb2.is_playing());
    assert_eq!(pb2.current(), Some(long));
    assert_eq!(pb2.audio.position(), Duration::from_secs(77));
    pb2.audio.set_volume(0.0);
    pb2.audio.play().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let p = pb2.audio.position().as_secs_f32();
    println!("  restored and resumed at {p:.2}s");
    assert!((77.0..78.5).contains(&p));

    drop((pb, pb2, conn));
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("luma-test-{}", std::process::id())));
}
