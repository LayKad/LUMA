//! Small hand-drawn widgets so LUMA looks like a product, not a default egui demo.

use crate::theme::{self, ACCENT, TEXT, TEXT_DIM};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense,
    Shape, Stroke, TextureId, Ui, Vec2, epaint, pos2, vec2,
};
use std::sync::Arc;

/// Lay out single-line text, cut with an ellipsis to `max_w`.
pub fn galley(ui: &Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width: max_w.max(1.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

/// Paint truncated text with its left edge at `pos` and vertical anchor `valign` (0 top, 0.5 center).
pub fn text_at(
    ui: &Ui,
    pos: Pos2,
    valign: f32,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Rect {
    let g = galley(ui, text, font, color, max_w);
    let p = pos2(pos.x, pos.y - g.size().y * valign);
    let r = Rect::from_min_size(p, g.size());
    ui.painter().galley(p, g, color);
    r
}

/// Clickable truncated text (e.g. artist links). Underlines on hover.
pub fn link_text(
    ui: &mut Ui,
    id: Id,
    pos: Pos2,
    valign: f32,
    text: &str,
    font: FontId,
    color: Color32,
    hover_color: Color32,
    max_w: f32,
) -> Response {
    let g = galley(ui, text, font, color, max_w);
    let p = pos2(pos.x, pos.y - g.size().y * valign);
    let rect = Rect::from_min_size(p, g.size());
    let resp = ui.interact(rect, id, Sense::click());
    let c = if resp.hovered() { hover_color } else { color };
    ui.painter().galley_with_override_text_color(p, g, c);
    if resp.hovered() {
        ui.painter().line_segment(
            [pos2(rect.left(), rect.bottom() - 1.0), pos2(rect.right(), rect.bottom() - 1.0)],
            Stroke::new(1.0, c),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn icon_at(ui: &Ui, center: Pos2, icon: &str, size: f32, color: Color32) {
    ui.painter().text(center, Align2::CENTER_CENTER, icon, theme::icon_font(size), color);
}

/// Animated color between `a` and `b` driven by a bool.
pub fn anim_color(ui: &Ui, id: Id, on: bool, a: Color32, b: Color32) -> Color32 {
    let t = ui.ctx().animate_bool_with_time(id, on, 0.12);
    lerp_color(a, b, t)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Icon-only button: dim at rest, bright on hover, accent when `active`.
/// Shows a small dot under the icon when active (like shuffle/repeat in Spotify).
pub fn icon_button(ui: &mut Ui, icon: &str, size: f32, active: bool, tooltip: &str) -> Response {
    let side = size + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    if ui.is_rect_visible(rect) {
        let rest = if active { ACCENT } else { TEXT_DIM };
        let hover = if active { theme::ACCENT_HI } else { TEXT };
        let c = anim_color(ui, resp.id, resp.hovered(), rest, hover);
        let pressed = resp.is_pointer_button_down_on();
        let s = if pressed { size * 0.92 } else { size };
        icon_at(ui, rect.center(), icon, s, c);
        if active {
            ui.painter().circle_filled(pos2(rect.center().x, rect.bottom() - 2.0), 2.0, ACCENT);
        }
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if tooltip.is_empty() { resp } else { resp.on_hover_text(tooltip) }
}

/// Icon button with a soft round hover background (top bar, headers).
pub fn round_icon_button(ui: &mut Ui, icon: &str, size: f32, tooltip: &str) -> Response {
    let side = size + 18.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
        let bg = lerp_color(Color32::from_white_alpha(10), Color32::from_white_alpha(26), t);
        ui.painter().circle_filled(rect.center(), side / 2.0, bg);
        icon_at(ui, rect.center(), icon, size, lerp_color(TEXT_DIM, TEXT, t));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tooltip)
}

pub fn paint_play_icon(painter: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    // Optically centred triangle.
    let h = s;
    let w = s * 0.88;
    let x0 = c.x - w * 0.38;
    let pts = vec![pos2(x0, c.y - h / 2.0), pos2(x0 + w, c.y), pos2(x0, c.y + h / 2.0)];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub fn paint_pause_icon(painter: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let bw = s * 0.30;
    let gap = s * 0.22;
    let r = CornerRadius::same(((s * 0.08).round() as u8).max(1));
    painter.rect_filled(
        Rect::from_min_size(pos2(c.x - gap / 2.0 - bw, c.y - s / 2.0), vec2(bw, s)),
        r,
        color,
    );
    painter.rect_filled(
        Rect::from_min_size(pos2(c.x + gap / 2.0, c.y - s / 2.0), vec2(bw, s)),
        r,
        color,
    );
}

/// Round play/pause button. Grows slightly on hover.
pub fn play_button(ui: &mut Ui, diameter: f32, playing: bool, fill: Color32, fg: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter + 4.0), Sense::click());
    paint_play_button(ui, rect.center(), diameter, playing, fill, fg, &resp);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn paint_play_button(
    ui: &Ui,
    center: Pos2,
    diameter: f32,
    playing: bool,
    fill: Color32,
    fg: Color32,
    resp: &Response,
) {
    let t = ui.ctx().animate_bool_with_time(resp.id.with("grow"), resp.hovered(), 0.12);
    let pressed = resp.is_pointer_button_down_on();
    let scale = if pressed { 0.96 } else { 1.0 + 0.05 * t };
    let r = diameter / 2.0 * scale;
    let fill = if fill == ACCENT { lerp_color(ACCENT, theme::ACCENT_HI, t) } else { fill };
    ui.painter().circle_filled(center, r, fill);
    let s = diameter * 0.36 * scale;
    if playing {
        paint_pause_icon(ui.painter(), center, s, fg);
    } else {
        paint_play_icon(ui.painter(), center, s, fg);
    }
}

/// Thin horizontal bar used for seeking and volume. `value` in 0..=1.
/// Returns the response plus the value under the pointer while dragging.
pub struct BarOut {
    pub resp: Response,
    pub preview: Option<f32>,
    pub committed: Option<f32>,
}

pub fn bar(ui: &mut Ui, id: Id, width: f32, value: f32) -> BarOut {
    let height = 16.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));

    let mut preview = None;
    let mut committed = None;
    let pos_to_v = |x: f32| ((x - track.left()) / track.width()).clamp(0.0, 1.0);
    if resp.dragged() || resp.is_pointer_button_down_on() {
        if let Some(p) = resp.interact_pointer_pos() {
            preview = Some(pos_to_v(p.x));
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            committed = Some(pos_to_v(p.x));
        }
    }
    let shown = preview.unwrap_or(value).clamp(0.0, 1.0);
    let active = resp.hovered() || resp.dragged();
    let t = ui.ctx().animate_bool_with_time(id.with("hover"), active, 0.12);

    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(38));
    let mut fill = track;
    fill.set_right(track.left() + track.width() * shown);
    painter.rect_filled(fill, CornerRadius::same(2), lerp_color(TEXT, ACCENT, t));
    if t > 0.0 {
        let knob = pos2(fill.right(), track.center().y);
        painter.circle_filled(knob + vec2(0.0, 1.0), 6.5 * t, Color32::from_black_alpha(90));
        painter.circle_filled(knob, 6.0 * t, TEXT);
    }
    BarOut { resp: resp.on_hover_cursor(CursorIcon::PointingHand), preview, committed }
}

/// Paint album art (or a tinted placeholder) into `rect` with rounded corners.
pub fn paint_art(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    tex: Option<TextureId>,
    seed: &str,
    placeholder_icon: &str,
) {
    let r = CornerRadius::same(radius.round() as u8);
    match tex {
        Some(id) => {
            let shape = epaint::RectShape::filled(rect, r, Color32::WHITE)
                .with_texture(id, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
            painter.add(shape);
        }
        None => {
            let base = theme::hash_color(seed);
            gradient(painter, rect, r, base, lerp_color(base, Color32::BLACK, 0.55));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                placeholder_icon,
                theme::icon_font((rect.height() * 0.34).clamp(10.0, 72.0)),
                Color32::from_white_alpha(150),
            );
        }
    }
}

/// Diagonal-ish vertical gradient with rounded corners (top -> bottom).
pub fn gradient(painter: &egui::Painter, rect: Rect, r: CornerRadius, top: Color32, bottom: Color32) {
    if r == CornerRadius::ZERO {
        vertical_gradient(painter, rect, top, bottom);
        return;
    }
    // Rounded: draw a filled rounded rect in the mid color, then the gradient inset.
    let inset = r.nw.max(r.sw) as f32;
    if inset * 2.0 >= rect.height() - 1.0 {
        // Circle-like shapes: a radial-ish look is cheaper and avoids seams.
        painter.rect_filled(rect, r, lerp_color(top, bottom, 0.45));
        painter.circle_filled(
            rect.center() - vec2(0.0, rect.height() * 0.08),
            rect.height() * 0.36,
            lerp_color(top, bottom, 0.25).gamma_multiply(0.35),
        );
        return;
    }
    painter.rect_filled(rect, r, lerp_color(top, bottom, 0.5));
    let top_rect = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + inset));
    let mid = Rect::from_min_max(pos2(rect.min.x, rect.min.y + inset), pos2(rect.max.x, rect.max.y - inset));
    let bot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - inset), rect.max);
    let k = |y: f32| (y - rect.top()) / rect.height().max(1.0);
    painter.rect_filled(
        top_rect,
        CornerRadius { nw: r.nw, ne: r.ne, sw: 0, se: 0 },
        lerp_color(top, bottom, k(top_rect.center().y)),
    );
    painter.rect_filled(
        bot,
        CornerRadius { nw: 0, ne: 0, sw: r.sw, se: r.se },
        lerp_color(top, bottom, k(bot.center().y)),
    );
    if mid.height() > 0.0 {
        vertical_gradient(
            painter,
            mid,
            lerp_color(top, bottom, k(mid.top())),
            lerp_color(top, bottom, k(mid.bottom())),
        );
    }
}

pub fn vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

pub fn shadow(painter: &egui::Painter, rect: Rect, radius: f32, blur: u8, alpha: u8) {
    let s = epaint::Shadow {
        offset: [0, (blur / 3) as i8],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    painter.add(s.as_shape(rect, CornerRadius::same(radius as u8)));
}

/// Pill-shaped text button. `primary` = accent fill.
pub fn pill(ui: &mut Ui, text: &str, icon: Option<&str>, primary: bool) -> Response {
    let font = theme::semibold(14.0);
    let g = galley(ui, text, font.clone(), TEXT, 400.0);
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let size = vec2(g.size().x + icon_w + 36.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
        let (bg, fg) = if primary {
            (lerp_color(ACCENT, theme::ACCENT_HI, t), theme::ON_ACCENT)
        } else {
            (lerp_color(Color32::from_white_alpha(18), Color32::from_white_alpha(34), t), TEXT)
        };
        let r = if resp.is_pointer_button_down_on() { rect.shrink(1.0) } else { rect };
        ui.painter().rect_filled(r, CornerRadius::same(19), bg);
        let mut x = r.left() + 18.0;
        if let Some(ic) = icon {
            icon_at(ui, pos2(x + 8.0, r.center().y), ic, 14.0, fg);
            x += icon_w;
        }
        ui.painter().galley_with_override_text_color(
            pos2(x, r.center().y - g.size().y / 2.0),
            g,
            fg,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Text input styled as a rounded search field.
pub fn search_field(ui: &mut Ui, text: &mut String, width: f32, request_focus: bool) -> Response {
    let height = 38.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let id = Id::unique("search-field");
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    let t = ui.ctx().animate_bool_with_time(id.with("f"), focused || hovered, 0.12);
    let bg = lerp_color(Color32::from_rgb(0x1E, 0x1E, 0x24), Color32::from_rgb(0x28, 0x28, 0x30), t);
    ui.painter().rect_filled(rect, CornerRadius::same(19), bg);
    if focused {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(19),
            Stroke::new(1.0, Color32::from_white_alpha(60)),
            egui::StrokeKind::Inside,
        );
    }
    icon_at(ui, pos2(rect.left() + 20.0, rect.center().y), theme::icon::SEARCH, 14.0, TEXT_DIM);
    let inner = Rect::from_min_max(
        pos2(rect.left() + 40.0, rect.top()),
        pos2(rect.right() - if text.is_empty() { 14.0 } else { 36.0 }, rect.bottom()),
    );
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(egui::RichText::new("Search songs, albums, artists").color(theme::TEXT_FAINT))
        .font(theme::font(14.0))
        .text_color(TEXT)
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, te);
    if request_focus {
        resp.request_focus();
    }
    if !text.is_empty() {
        let c = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), Vec2::splat(22.0));
        let cr = ui.interact(c, id.with("clear"), Sense::click());
        let col = if cr.hovered() { TEXT } else { TEXT_DIM };
        icon_at(ui, c.center(), theme::icon::CLOSE, 11.0, col);
        if cr.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            text.clear();
        }
    }
    resp
}

/// Anti-aliased crescent logo rendered once into a texture (gold on transparent).
pub fn crescent_image(px: usize) -> egui::ColorImage {
    let s = px as f32 / 64.0;
    let mut rgba = vec![0u8; px * px * 4];
    for y in 0..px {
        for x in 0..px {
            let (fx, fy) = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            let d1 = ((fx - 32.0).powi(2) + (fy - 32.0).powi(2)).sqrt() - 30.0;
            let d2 = ((fx - 44.6).powi(2) + (fy - 23.0).powi(2)).sqrt() - 23.4;
            let a = (0.5 - d1.max(-d2) * s).clamp(0.0, 1.0);
            let i = (y * px + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[ACCENT.r(), ACCENT.g(), ACCENT.b(), (a * 255.0) as u8]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([px, px], &rgba)
}

/// Logo with a soft glow; `r` is the moon radius.
pub fn paint_logo(painter: &egui::Painter, c: Pos2, r: f32, tex: TextureId, glow_rings: usize) {
    for k in 0..glow_rings {
        painter.circle_filled(c, r + 3.0 + k as f32 * (r * 0.22), ACCENT.gamma_multiply(0.045));
    }
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.0 * 64.0 / 60.0));
    painter.image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}
