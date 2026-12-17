// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod art;
#[cfg(feature = "automation")]
mod automation;
mod audio;
mod db;
mod library;
mod mediakeys;
mod playback;
mod scanner;
mod theme;
mod views;
mod widgets;
#[cfg(test)]
mod tests;

use eframe::egui;

fn main() -> eframe::Result {
    let (w, h, maximized) = db::open()
        .ok()
        .and_then(|c| app::read_window_state(&c))
        .unwrap_or((1280.0, 800.0, false));

    let viewport = egui::ViewportBuilder::default()
        .with_title("LUMA")
        .with_app_id("luma")
        .with_inner_size([w, h])
        .with_min_inner_size([760.0, 520.0])
        .with_maximized(maximized)
        .with_icon(app_icon());

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        centered: true,
        ..Default::default()
    };
    eframe::run_native("LUMA", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// Draw the crescent logo into a small RGBA icon (no image files needed).
fn app_icon() -> egui::IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];
    let c = S as f32 / 2.0;
    for y in 0..S {
        for x in 0..S {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded dark tile.
            let tile = rounded_box(fx - c, fy - c, c - 1.0, 14.0);
            let tile_a = (0.5 - tile).clamp(0.0, 1.0);
            // Crescent: outer disc minus offset disc.
            let d1 = ((fx - c).powi(2) + (fy - c).powi(2)).sqrt() - 21.0;
            let d2 = ((fx - c - 9.0).powi(2) + (fy - c + 7.0).powi(2)).sqrt() - 17.0;
            let moon = d1.max(-d2);
            let moon_a = (0.5 - moon).clamp(0.0, 1.0);
            let bg = [0x14 as f32, 0x14 as f32, 0x18 as f32];
            let fg = [0xFF as f32, 0xC4 as f32, 0x4D as f32];
            let i = (y * S + x) * 4;
            for k in 0..3 {
                rgba[i + k] = (bg[k] * (1.0 - moon_a) + fg[k] * moon_a) as u8;
            }
            rgba[i + 3] = (tile_a * 255.0) as u8;
        }
    }
    egui::IconData { rgba, width: S as u32, height: S as u32 }
}

fn rounded_box(x: f32, y: f32, half: f32, r: f32) -> f32 {
    let qx = x.abs() - (half - r);
    let qy = y.abs() - (half - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}
