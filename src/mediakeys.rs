//! Global keyboard media keys (Play/Pause, Next, Previous, Stop) via `RegisterHotKey`.
//! One small thread sleeps in `GetMessageW`, so it costs no CPU while idle.
//! If another program already owns a key, that key is simply skipped.

use eframe::egui;
use std::sync::mpsc::Sender;

#[derive(Clone, Copy)]
pub enum MediaKey {
    PlayPause,
    Next,
    Prev,
    Stop,
}

#[cfg(windows)]
pub fn spawn(tx: Sender<MediaKey>, ctx: egui::Context) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_NOREPEAT, RegisterHotKey, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
        VK_MEDIA_STOP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

    let _ = std::thread::Builder::new()
        .name("luma-keys".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            let keys = [
                (1, VK_MEDIA_PLAY_PAUSE, MediaKey::PlayPause),
                (2, VK_MEDIA_NEXT_TRACK, MediaKey::Next),
                (3, VK_MEDIA_PREV_TRACK, MediaKey::Prev),
                (4, VK_MEDIA_STOP, MediaKey::Stop),
            ];
            let mut any = false;
            for (id, vk, _) in keys {
                // SAFETY: plain Win32 call; a null HWND binds the hotkey to this thread's queue.
                any |= unsafe { RegisterHotKey(std::ptr::null_mut(), id, MOD_NOREPEAT, vk as u32) } != 0;
            }
            if !any {
                return;
            }
            let mut msg = MSG::default();
            // SAFETY: standard message loop on the thread that registered the hotkeys.
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                if msg.message == WM_HOTKEY {
                    if let Some((_, _, k)) = keys.iter().find(|(id, _, _)| *id as usize == msg.wParam) {
                        if tx.send(*k).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            }
        });
}

#[cfg(not(windows))]
pub fn spawn(_tx: Sender<MediaKey>, _ctx: egui::Context) {}
