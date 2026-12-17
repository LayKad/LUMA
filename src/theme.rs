//! Colors, fonts and egui style for LUMA's dark theme.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x12, 0x12, 0x15);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0D);
pub const BAR: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x11);
pub const SURFACE: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1F);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x25, 0x25, 0x2B);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x2A, 0x31);
pub const TEXT: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF6);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xA6, 0xA6, 0xB0);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x6E, 0x6E, 0x78);
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0xC4, 0x4D);
pub const ACCENT_HI: Color32 = Color32::from_rgb(0xFF, 0xD5, 0x80);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x14, 0x10, 0x05);

pub const SEMIBOLD: &str = "semibold";
pub const BOLD: &str = "bold";
pub const ICONS: &str = "icons";

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

/// Segoe MDL2 / Fluent icon code points.
pub mod icon {
    pub const SEARCH: &str = "\u{E721}";
    pub const BACK: &str = "\u{E72B}";
    pub const ALBUM: &str = "\u{E93C}";
    pub const ARTIST: &str = "\u{E77B}";
    pub const SONGS: &str = "\u{EC4F}";
    pub const HEART: &str = "\u{EB51}";
    pub const HEART_FILL: &str = "\u{EB52}";
    pub const QUEUE: &str = "\u{E8FD}";
    pub const ADD: &str = "\u{E710}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const DELETE: &str = "\u{E74D}";
    pub const EDIT: &str = "\u{E70F}";
    pub const SHUFFLE: &str = "\u{E8B1}";
    pub const REPEAT_ALL: &str = "\u{E8EE}";
    pub const REPEAT_ONE: &str = "\u{E8ED}";
    pub const PREV: &str = "\u{E892}";
    pub const NEXT: &str = "\u{E893}";
    pub const MUTE: &str = "\u{E74F}";
    pub const VOL1: &str = "\u{E993}";
    pub const VOL2: &str = "\u{E994}";
    pub const VOL3: &str = "\u{E995}";
    pub const CLOSE: &str = "\u{E711}";
    pub const PLAYLIST: &str = "\u{E90B}";
    pub const SPEAKER: &str = "\u{E767}";
    pub const MORE: &str = "\u{E712}";
}

fn load_system_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    names.iter().find_map(|n| std::fs::read(dir.join(n)).ok())
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |key: &str, files: &[&str], fonts: &mut FontDefinitions| -> bool {
        match load_system_font(files) {
            Some(bytes) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    let has_regular = add("segoe", &["segoeui.ttf"], &mut fonts);
    let has_sb = add("segoe-sb", &["seguisb.ttf"], &mut fonts);
    let has_b = add("segoe-b", &["segoeuib.ttf"], &mut fonts);
    let has_icons = add("icons", &["SegoeIcons.ttf", "segmdl2.ttf"], &mut fonts);

    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |primary: &[(&str, bool)]| -> Vec<String> {
        let mut v: Vec<String> =
            primary.iter().filter(|(_, ok)| *ok).map(|(n, _)| n.to_string()).collect();
        v.extend(defaults.iter().cloned());
        v
    };
    let regular = chain(&[("segoe", has_regular)]);
    let sb = chain(&[("segoe-sb", has_sb), ("segoe", has_regular)]);
    let b = chain(&[("segoe-b", has_b), ("segoe-sb", has_sb), ("segoe", has_regular)]);
    let icons = chain(&[("icons", has_icons)]);
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), sb);
    fonts.families.insert(FontFamily::Name(BOLD.into()), b);
    fonts.families.insert(FontFamily::Name(ICONS.into()), icons);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Small, font(12.0)),
            (TextStyle::Body, font(14.0)),
            (TextStyle::Button, font(14.0)),
            (TextStyle::Heading, bold(26.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            floating_width: 3.0,
            floating_allocated_width: 0.0,
            ..egui::style::ScrollStyle::floating()
        };
        style.animation_time = 0.14;
        style.interaction.tooltip_delay = 0.6;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.extreme_bg_color = Color32::from_rgb(0x1E, 0x1E, 0x24);
        v.faint_bg_color = SURFACE;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = egui::epaint::Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(140),
        };
        v.popup_shadow = egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
        v.selection.bg_fill = ACCENT.linear_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.override_text_color = None;
        let r = CornerRadius::same(8);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
            w.bg_stroke = Stroke::NONE;
        }
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.bg_fill = SURFACE_HI;
        v.widgets.inactive.weak_bg_fill = SURFACE_HI;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0x30, 0x30, 0x38);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x30, 0x30, 0x38);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.active.bg_fill = Color32::from_rgb(0x3A, 0x3A, 0x44);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0x3A, 0x3A, 0x44);
        v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.open.weak_bg_fill = SURFACE_HI;
    });
}

/// Deterministic pleasant color for placeholders (albums without art, artist avatars).
pub fn hash_color(s: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    let hue = (h % 360) as f32 / 360.0;
    let c = egui::ecolor::Hsva::new(hue, 0.45, 0.42, 1.0);
    Color32::from(c)
}
