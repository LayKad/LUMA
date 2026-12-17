//! Page contents: grids, track lists and headers.

use crate::app::{Action, AlbumSort, Cx, SongSort, View};
use crate::library::{SearchResults, fmt_duration_long, fmt_time};
use crate::theme::{self, ACCENT, TEXT, TEXT_DIM, TEXT_FAINT, icon};
use crate::widgets::{self as w, lerp_color};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Rect, Sense, Stroke, Ui,
    UiBuilder, pos2, vec2,
};

const PAD: f32 = 28.0;

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    view: &View,
    search: &str,
    results: &SearchResults,
    search_show_all: &mut bool,
    song_sort: &mut (SongSort, bool),
    sorted_songs: &mut Option<Vec<i64>>,
    album_sort: &mut AlbumSort,
    sorted_albums: &mut Option<Vec<i64>>,
) {
    if cx.lib.is_empty() && !matches!(view, View::Settings | View::Playlist(_) | View::Queue) {
        welcome(ui, cx);
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt(view.key())
        .auto_shrink(false)
        .show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 4, bottom: 40 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match view {
                    View::Albums => albums_page(ui, cx, album_sort, sorted_albums),
                    View::Album(id) => album_page(ui, cx, *id),
                    View::Artists => artists_page(ui, cx),
                    View::Artist(name) => artist_page(ui, cx, name),
                    View::Songs => songs_page(ui, cx, song_sort, sorted_songs),
                    View::Favorites => favorites_page(ui, cx),
                    View::Playlist(id) => playlist_page(ui, cx, *id),
                    View::Queue => queue_page(ui, cx),
                    View::Search => search_page(ui, cx, search, results, search_show_all),
                    View::Settings => settings_page(ui, cx),
                }
            });
        });
}

// ---------------------------------------------------------------- headings

fn page_title(ui: &mut Ui, title: &str, subtitle: Option<String>) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title).font(theme::bold(30.0)).color(TEXT));
    if let Some(s) = subtitle {
        ui.add_space(-4.0);
        ui.label(egui::RichText::new(s).font(theme::font(13.0)).color(TEXT_DIM));
    }
    ui.add_space(14.0);
}

fn section_title(ui: &mut Ui, title: &str) {
    ui.add_space(18.0);
    ui.label(egui::RichText::new(title).font(theme::bold(20.0)).color(TEXT));
    ui.add_space(8.0);
}

/// Segmented "chip" selector used for sort modes.
fn chips<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (v, label) in options {
            let sel = *current == *v;
            let g = w::galley(ui, label, theme::semibold(12.5), TEXT, 200.0);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 26.0, 30.0), Sense::click());
            let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
            let (bg, fg) = if sel {
                (TEXT, Color32::BLACK)
            } else {
                (lerp_color(Color32::from_white_alpha(16), Color32::from_white_alpha(30), t), TEXT)
            };
            ui.painter().rect_filled(r, CornerRadius::same(15), bg);
            ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0, g, fg);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !sel {
                *current = *v;
                changed = true;
            }
        }
    });
    changed
}

// ---------------------------------------------------------------- big header (album/artist/playlist)

enum Cover<'a> {
    Album(i64, &'a str),
    Artist(Option<i64>, &'a str),
    Icon(&'a str, Color32),
}

fn hero(ui: &mut Ui, cx: &mut Cx, cover: Cover, kind: &str, title: &str, meta: &mut dyn FnMut(&mut Ui, &mut Cx)) {
    let width = ui.available_width();
    let art = if width < 640.0 { 150.0 } else { 210.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, art + 16.0), Sense::hover());
    let art_r = Rect::from_min_size(pos2(rect.left(), rect.top() + 8.0), vec2(art, art));
    match cover {
        Cover::Album(id, seed) => {
            let tex = cx.art_tex(id, art);
            w::shadow(ui.painter(), art_r, 8.0, 40, 140);
            w::paint_art(ui.painter(), art_r, 8.0, tex, seed, icon::ALBUM);
        }
        Cover::Artist(album, name) => {
            let tex = album.and_then(|a| cx.art_tex(a, art));
            w::shadow(ui.painter(), art_r, art / 2.0, 40, 140);
            w::paint_art(ui.painter(), art_r, art / 2.0, tex, name, icon::ARTIST);
        }
        Cover::Icon(ic, color) => {
            w::shadow(ui.painter(), art_r, 8.0, 40, 140);
            w::gradient(ui.painter(), art_r, CornerRadius::same(8), color, lerp_color(color, Color32::BLACK, 0.6));
            w::icon_at(ui, art_r.center(), ic, art * 0.3, Color32::from_white_alpha(230));
        }
    }
    let tx = art_r.right() + 26.0;
    let tw = rect.right() - tx;
    let text_rect = Rect::from_min_max(pos2(tx, art_r.top()), pos2(rect.right(), art_r.bottom()));
    ui.scope_builder(UiBuilder::new().max_rect(text_rect).layout(Layout::bottom_up(Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        meta(ui, cx);
        let size = if title.chars().count() > 28 || tw < 420.0 { 32.0 } else { 46.0 };
        let mut job = egui::text::LayoutJob::simple(title.to_string(), theme::bold(size), TEXT, tw);
        job.wrap.max_rows = 2;
        job.wrap.overflow_character = Some('…');
        let g = ui.painter().layout_job(job);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, TEXT);
        ui.label(egui::RichText::new(kind).font(theme::semibold(12.5)).color(TEXT));
    });
    ui.add_space(14.0);
}

fn action_row(ui: &mut Ui, cx: &mut Cx, ids: &[i64], extra: impl FnOnce(&mut Ui, &mut Cx)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let playing_this = cx.playing && cx.current.is_some_and(|c| ids.contains(&c)) && cx.queue.len() == ids.len();
        if w::play_button(ui, 54.0, playing_this, ACCENT, theme::ON_ACCENT).on_hover_text(if playing_this { "Pause" } else { "Play" }).clicked() && !ids.is_empty() {
            cx.act.push(if playing_this { Action::Toggle } else { Action::PlayList { ids: ids.to_vec(), start: 0 } });
        }
        if w::icon_button(ui, icon::SHUFFLE, 20.0, false, "Shuffle play").clicked() && !ids.is_empty() {
            cx.act.push(Action::PlayShuffled(ids.to_vec()));
        }
        if w::icon_button(ui, icon::QUEUE, 19.0, false, "Add to queue").clicked() && !ids.is_empty() {
            cx.act.push(Action::Enqueue(ids.to_vec()));
        }
        extra(ui, cx);
    });
    ui.add_space(10.0);
}

fn add_to_playlist_menu(ui: &mut Ui, cx: &mut Cx, ids: &[i64]) {
    ui.menu_button("Add to playlist", |ui| {
        if ui.button("New playlist…").clicked() {
            cx.act.push(Action::NewPlaylist(ids.to_vec()));
        }
        if !cx.playlists.is_empty() {
            ui.separator();
        }
        for p in cx.playlists {
            if ui.button(&p.name).clicked() {
                cx.act.push(Action::AddToPlaylist(p.id, ids.to_vec()));
            }
        }
    });
}

// ---------------------------------------------------------------- album grid

fn grid_metrics(width: f32, min_card: f32) -> (usize, f32, f32) {
    let gap = 18.0;
    let cols = (((width + gap) / (min_card + gap)).floor() as usize).max(2);
    let card_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
    (cols, card_w, gap)
}

pub fn album_grid(ui: &mut Ui, cx: &mut Cx, ids: &[i64], max_rows: Option<usize>) {
    let width = ui.available_width();
    let (cols, card_w, gap) = grid_metrics(width, 168.0);
    let art = card_w - 24.0;
    let card_h = art + 80.0;
    let mut rows = ids.len().div_ceil(cols);
    if let Some(m) = max_rows {
        rows = rows.min(m);
    }
    let total_h = rows as f32 * (card_h + gap);
    let (rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
    let clip = ui.clip_rect();
    for row in 0..rows {
        let y = rect.top() + row as f32 * (card_h + gap);
        if y > clip.bottom() || y + card_h < clip.top() {
            continue;
        }
        for col in 0..cols {
            let i = row * cols + col;
            let Some(&aid) = ids.get(i) else { break };
            let r = Rect::from_min_size(pos2(rect.left() + col as f32 * (card_w + gap), y), vec2(card_w, card_h));
            album_card(ui, cx, aid, r, art);
        }
    }
}

fn album_card(ui: &mut Ui, cx: &mut Cx, aid: i64, r: Rect, art: f32) {
    let Some(album) = cx.lib.album(aid) else { return };
    let id = Id::unique(("album-card", aid));
    let resp = ui.interact(r, id, Sense::click());
    let hovered = resp.hovered() || resp.context_menu_opened();
    let t = ui.ctx().animate_bool_with_time(id, hovered, 0.15);
    ui.painter().rect_filled(r, CornerRadius::same(10), lerp_color(Color32::from_white_alpha(7), Color32::from_white_alpha(18), t));

    let art_r = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(art, art));
    let tex = cx.art_tex(aid, art);
    w::shadow(ui.painter(), art_r, 6.0, 16, 100);
    w::paint_art(ui.painter(), art_r, 6.0, tex, &album.title, icon::ALBUM);

    w::text_at(ui, pos2(art_r.left(), art_r.bottom() + 14.0), 0.0, &album.title, theme::semibold(14.0), TEXT, art);
    let sub = if album.year > 0 { format!("{} • {}", album.year, album.artist) } else { album.artist.clone() };
    w::text_at(ui, pos2(art_r.left(), art_r.bottom() + 36.0), 0.0, &sub, theme::font(12.5), TEXT_DIM, art);

    // Floating play button slides up on hover.
    let is_current = cx.current.and_then(|c| cx.lib.track(c)).is_some_and(|t| t.album_id == aid);
    let show = t.max(if is_current && cx.playing { 1.0 } else { 0.0 });
    let mut play_clicked = false;
    if show > 0.01 {
        let d = 46.0;
        let c = pos2(art_r.right() - d / 2.0 - 8.0, art_r.bottom() - d / 2.0 - 8.0 + (1.0 - show) * 10.0);
        let br = Rect::from_center_size(c, vec2(d, d));
        let bresp = ui.interact(br, id.with("play"), Sense::click());
        let painter = ui.painter().clone();
        painter.circle_filled(c + vec2(0.0, 3.0), d / 2.0 + 2.0, Color32::from_black_alpha((90.0 * show) as u8));
        let mut sub_ui = ui.new_child(UiBuilder::new().max_rect(br));
        sub_ui.multiply_opacity(show);
        w::paint_play_button(&sub_ui, c, d, is_current && cx.playing, ACCENT, theme::ON_ACCENT, &bresp);
        if bresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            play_clicked = true;
            if is_current {
                cx.act.push(Action::Toggle);
            } else {
                cx.act.push(Action::PlayList { ids: album.tracks.clone(), start: 0 });
            }
        }
    }
    let tracks = album.tracks.clone();
    let artist = album.artist.clone();
    if resp.clicked() && !play_clicked {
        cx.act.push(Action::Go(View::Album(aid)));
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    resp.context_menu(|ui| {
        if ui.button("Play").clicked() {
            cx.act.push(Action::PlayList { ids: tracks.clone(), start: 0 });
        }
        if ui.button("Shuffle play").clicked() {
            cx.act.push(Action::PlayShuffled(tracks.clone()));
        }
        if ui.button("Play next").clicked() {
            cx.act.push(Action::PlayNext(tracks.clone()));
        }
        if ui.button("Add to queue").clicked() {
            cx.act.push(Action::Enqueue(tracks.clone()));
        }
        add_to_playlist_menu(ui, cx, &tracks);
        ui.separator();
        if ui.button("Go to artist").clicked() {
            cx.act.push(Action::Go(View::Artist(artist.clone())));
        }
    });
}

fn artist_grid(ui: &mut Ui, cx: &mut Cx, idx: &[usize], max_rows: Option<usize>) {
    let width = ui.available_width();
    let (cols, card_w, gap) = grid_metrics(width, 160.0);
    let art = card_w - 24.0;
    let card_h = art + 72.0;
    let mut rows = idx.len().div_ceil(cols);
    if let Some(m) = max_rows {
        rows = rows.min(m);
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (card_h + gap)), Sense::hover());
    let clip = ui.clip_rect();
    for row in 0..rows {
        let y = rect.top() + row as f32 * (card_h + gap);
        if y > clip.bottom() || y + card_h < clip.top() {
            continue;
        }
        for col in 0..cols {
            let Some(&ai) = idx.get(row * cols + col) else { break };
            let artist = &cx.lib.artists[ai];
            let r = Rect::from_min_size(pos2(rect.left() + col as f32 * (card_w + gap), y), vec2(card_w, card_h));
            let id = Id::unique(("artist-card", ai));
            let resp = ui.interact(r, id, Sense::click());
            let t = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.15);
            ui.painter().rect_filled(r, CornerRadius::same(10), lerp_color(Color32::from_white_alpha(7), Color32::from_white_alpha(18), t));
            let art_r = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(art, art));
            let name = artist.name.clone();
            let tracks = artist.tracks.clone();
            let n = artist.tracks.len();
            let tex = artist.art.and_then(|a| cx.art_tex(a, art));
            w::shadow(ui.painter(), art_r, art / 2.0, 18, 110);
            w::paint_art(ui.painter(), art_r, art / 2.0, tex, &name, icon::ARTIST);
            w::text_at(ui, pos2(art_r.left(), art_r.bottom() + 14.0), 0.0, &name, theme::semibold(14.0), TEXT, art);
            let sub = if n == 1 { "1 song".to_string() } else { format!("{n} songs") };
            w::text_at(ui, pos2(art_r.left(), art_r.bottom() + 36.0), 0.0, &sub, theme::font(12.5), TEXT_DIM, art);
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                cx.act.push(Action::Go(View::Artist(name.clone())));
            }
            resp.context_menu(|ui| {
                if ui.button("Play").clicked() {
                    cx.act.push(Action::PlayList { ids: tracks.clone(), start: 0 });
                }
                if ui.button("Shuffle play").clicked() {
                    cx.act.push(Action::PlayShuffled(tracks.clone()));
                }
                if ui.button("Add to queue").clicked() {
                    cx.act.push(Action::Enqueue(tracks.clone()));
                }
            });
        }
    }
}

// ---------------------------------------------------------------- track list

#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Library,
    Album,
    Artist,
    Favorites,
    Playlist(i64),
    Search,
    Queue(usize), // offset of the first row inside the play queue
}

struct ListOpts {
    art: bool,
    album_col: bool,
    track_numbers: bool,
    header: bool,
}

fn list_key(kind: ListKind) -> String {
    match kind {
        ListKind::Library => "lib".into(),
        ListKind::Album => "album".into(),
        ListKind::Artist => "artist".into(),
        ListKind::Favorites => "fav".into(),
        ListKind::Playlist(id) => format!("pl{id}"),
        ListKind::Search => "search".into(),
        ListKind::Queue(o) => format!("q{o}"),
    }
}

struct Cols {
    num: f32,
    title: f32,
    album: f32,
    heart: f32,
    dur: f32,
}

fn columns(width: f32, opts: &ListOpts) -> Cols {
    let num = 44.0;
    let heart = 40.0;
    let dur = 60.0;
    let rest = width - num - heart - dur - 16.0;
    let album = if opts.album_col && width > 720.0 { rest * 0.38 } else { 0.0 };
    Cols { num, title: rest - album, album, heart, dur }
}

/// Column header with optional sort controls (Songs page).
fn list_header(ui: &mut Ui, opts: &ListOpts, sort: Option<&mut (SongSort, bool)>) -> bool {
    let width = ui.available_width();
    let c = columns(width, opts);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let y = rect.center().y;
    let mut changed = false;
    let mut sort = sort;
    let mut col = |ui: &mut Ui, x: f32, label: &str, key: Option<SongSort>, right: bool| {
        let font = theme::semibold(12.0);
        let active = matches!((&sort, key), (Some(s), Some(k)) if s.0 == k);
        let color = if active { TEXT } else { TEXT_FAINT };
        let g = w::galley(ui, label, font, color, 300.0);
        let pos = if right { pos2(x - g.size().x, y - g.size().y / 2.0) } else { pos2(x, y - g.size().y / 2.0) };
        let r = Rect::from_min_size(pos, g.size()).expand(4.0);
        ui.painter().galley(pos, g, color);
        if let (Some(s), Some(k)) = (sort.as_deref_mut(), key) {
            if active {
                let arrow = if s.1 { "\u{E70E}" } else { "\u{E70D}" };
                let ax = if right { r.left() - 10.0 } else { r.right() + 8.0 };
                w::icon_at(ui, pos2(ax, y), arrow, 9.0, ACCENT);
            }
            let resp = ui.interact(r, Id::unique(("sort", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                if s.0 == k {
                    if s.1 { s.1 = false } else { *s = (SongSort::Default, true) }
                } else {
                    *s = (k, true);
                }
                changed = true;
            }
        }
    };
    col(ui, rect.left() + 16.0, "#", None, false);
    col(ui, rect.left() + c.num, "Title", Some(SongSort::Title), false);
    if c.album > 0.0 {
        col(ui, rect.left() + c.num + c.title, "Album", Some(SongSort::Album), false);
    }
    col(ui, rect.right() - 16.0, "Time", Some(SongSort::Duration), true);
    ui.painter().line_segment(
        [pos2(rect.left(), rect.bottom()), pos2(rect.right(), rect.bottom())],
        Stroke::new(1.0, Color32::from_white_alpha(18)),
    );
    ui.add_space(6.0);
    changed
}

fn track_list(ui: &mut Ui, cx: &mut Cx, ids: &[i64], kind: ListKind, opts: ListOpts) {
    if opts.header {
        list_header(ui, &opts, None);
    }
    track_rows(ui, cx, ids, kind, &opts);
}

fn track_rows(ui: &mut Ui, cx: &mut Cx, ids: &[i64], kind: ListKind, opts: &ListOpts) {
    let row_h = if opts.art { 58.0 } else { 52.0 };
    let width = ui.available_width();
    let cols = columns(width, opts);
    let (rect, _) = ui.allocate_exact_size(vec2(width, row_h * ids.len() as f32), Sense::hover());
    let clip = ui.clip_rect();
    let first = (((clip.top() - rect.top()) / row_h).floor().max(0.0)) as usize;
    let last = ((((clip.bottom() - rect.top()) / row_h).ceil()).max(0.0) as usize).min(ids.len());
    let key = list_key(kind);

    for i in first..last {
        let tid = ids[i];
        let Some(t) = cx.lib.track(tid) else { continue };
        let row = Rect::from_min_size(pos2(rect.left(), rect.top() + i as f32 * row_h), vec2(width, row_h));
        let rid = Id::unique(("row", &key, i));
        let resp = ui.interact(row, rid, Sense::click());
        let selected = cx.selected.as_ref().is_some_and(|(k, s)| *k == key && *s == i);
        let is_cur = match kind {
            ListKind::Queue(off) => cx.queue_index == Some(off + i),
            _ => cx.current == Some(tid),
        };
        let hovered = resp.hovered() || resp.context_menu_opened();
        let ht = ui.ctx().animate_bool_with_time(rid, hovered, 0.10);
        let bg = if selected {
            Color32::from_white_alpha(26)
        } else {
            lerp_color(Color32::TRANSPARENT, Color32::from_white_alpha(13), ht)
        };
        if bg.a() > 0 {
            ui.painter().rect_filled(row.shrink2(vec2(0.0, 1.0)), CornerRadius::same(8), bg);
        }

        // # column: number, speaker for the current track, play on hover.
        let num_c = pos2(row.left() + 22.0, row.center().y);
        let num_r = Rect::from_center_size(num_c, vec2(30.0, 30.0));
        let num_resp = ui.interact(num_r, rid.with("num"), Sense::click());
        if hovered {
            let playing_here = is_cur && cx.playing;
            let col = if num_resp.hovered() { TEXT } else { lerp_color(TEXT_DIM, TEXT, 0.6) };
            if playing_here {
                w::paint_pause_icon(ui.painter(), num_c, 12.0, col);
            } else {
                w::paint_play_icon(ui.painter(), num_c, 12.0, col);
            }
        } else if is_cur {
            w::icon_at(ui, num_c, icon::SPEAKER, 13.0, ACCENT);
        } else {
            let n = if opts.track_numbers && t.track_no > 0 { t.track_no as usize } else { i + 1 };
            ui.painter().text(num_c, Align2::CENTER_CENTER, n.to_string(), theme::font(13.5), TEXT_FAINT);
        }

        // Title + artist (+ art).
        let mut x = row.left() + cols.num;
        if opts.art {
            let ar = Rect::from_min_size(pos2(x, row.center().y - 21.0), vec2(42.0, 42.0));
            let tex = cx.art_tex(t.album_id, 42.0);
            w::paint_art(ui.painter(), ar, 4.0, tex, cx.lib.album_title(t.album_id), icon::SONGS);
            x += 54.0;
        }
        let tw = (row.left() + cols.num + cols.title - x - 16.0).max(20.0);
        let title_c = if is_cur { ACCENT } else { TEXT };
        w::text_at(ui, pos2(x, row.center().y - 9.0), 0.5, &t.title, theme::font(14.5), title_c, tw);
        let artist = t.artist.clone();
        if w::link_text(ui, rid.with("artist"), pos2(x, row.center().y + 11.0), 0.5, &artist, theme::font(12.5), TEXT_DIM, TEXT, tw).clicked() {
            cx.act.push(Action::Go(View::Artist(artist.clone())));
        }

        // Album column.
        if cols.album > 0.0 {
            let ax = row.left() + cols.num + cols.title;
            let album = cx.lib.album_title(t.album_id).to_string();
            let album_id = t.album_id;
            if w::link_text(ui, rid.with("album"), pos2(ax, row.center().y), 0.5, &album, theme::font(13.0), TEXT_DIM, TEXT, cols.album - 16.0).clicked() {
                cx.act.push(Action::Go(View::Album(album_id)));
            }
        }

        // Heart.
        let fav = cx.favs.contains(&tid);
        let hc = pos2(row.right() - cols.dur - cols.heart / 2.0, row.center().y);
        let hr = Rect::from_center_size(hc, vec2(30.0, 30.0));
        let hresp = ui.interact(hr, rid.with("heart"), Sense::click());
        if fav || hovered {
            let c = if fav { ACCENT } else if hresp.hovered() { TEXT } else { TEXT_DIM };
            w::icon_at(ui, hc, if fav { icon::HEART_FILL } else { icon::HEART }, 14.0, c);
        }
        if hresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cx.act.push(Action::ToggleFav(tid));
        }

        // Duration.
        let dur = if t.duration > 0 { fmt_time(t.duration) } else { "–".into() };
        ui.painter().text(pos2(row.right() - 16.0, row.center().y), Align2::RIGHT_CENTER, dur, theme::font(13.0), TEXT_DIM);

        // Interaction.
        let play_here = |cx: &mut Cx| match kind {
            ListKind::Queue(off) => cx.act.push(Action::PlayQueueIndex(off + i)),
            _ => cx.act.push(Action::PlayList { ids: ids.to_vec(), start: i }),
        };
        if num_resp.clicked() {
            if is_cur {
                cx.act.push(Action::Toggle);
            } else {
                play_here(cx);
            }
        } else if resp.double_clicked() {
            play_here(cx);
        } else if resp.clicked() {
            *cx.selected = Some((key.clone(), i));
        }
        let path = t.path.clone();
        let album_id = t.album_id;
        resp.context_menu(|ui| {
            ui.set_min_width(190.0);
            if ui.button("Play").clicked() {
                play_here(cx);
            }
            if !matches!(kind, ListKind::Queue(_)) {
                if ui.button("Play next").clicked() {
                    cx.act.push(Action::PlayNext(vec![tid]));
                }
                if ui.button("Add to queue").clicked() {
                    cx.act.push(Action::Enqueue(vec![tid]));
                }
            }
            add_to_playlist_menu(ui, cx, &[tid]);
            if ui.button(if fav { "Remove from Favorites" } else { "Add to Favorites" }).clicked() {
                cx.act.push(Action::ToggleFav(tid));
            }
            ui.separator();
            if let ListKind::Playlist(pid) = kind {
                if i > 0 && ui.button("Move up").clicked() {
                    cx.act.push(Action::MoveInPlaylist(pid, i, -1));
                }
                if i + 1 < ids.len() && ui.button("Move down").clicked() {
                    cx.act.push(Action::MoveInPlaylist(pid, i, 1));
                }
                if ui.button("Remove from this playlist").clicked() {
                    cx.act.push(Action::RemoveFromPlaylist(pid, i));
                }
                ui.separator();
            }
            if let ListKind::Queue(off) = kind {
                if ui.button("Remove from queue").clicked() {
                    cx.act.push(Action::RemoveQueue(off + i));
                }
                ui.separator();
            }
            if kind != ListKind::Album && ui.button("Go to album").clicked() {
                cx.act.push(Action::Go(View::Album(album_id)));
            }
            if kind != ListKind::Artist && ui.button("Go to artist").clicked() {
                cx.act.push(Action::Go(View::Artist(artist.clone())));
            }
            if ui.button("Show in Explorer").clicked() {
                cx.act.push(Action::ShowInExplorer(path.clone()));
            }
        });
    }
}

fn empty_state(ui: &mut Ui, ic: &str, title: &str, body: &str) {
    ui.add_space(50.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 36.0, Color32::from_white_alpha(14));
        w::icon_at(ui, r.center(), ic, 28.0, TEXT_DIM);
        ui.add_space(12.0);
        ui.label(egui::RichText::new(title).font(theme::bold(20.0)).color(TEXT));
        ui.label(egui::RichText::new(body).font(theme::font(14.0)).color(TEXT_DIM));
    });
}

// ---------------------------------------------------------------- pages

fn welcome(ui: &mut Ui, cx: &mut Cx) {
    let rect = ui.max_rect();
    let card = Rect::from_center_size(rect.center() - vec2(0.0, 30.0), vec2(460.0_f32.min(rect.width() - 40.0), 340.0));
    ui.scope_builder(UiBuilder::new().max_rect(card).layout(Layout::top_down(Align::Center)), |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(120.0, 120.0), Sense::hover());
        w::paint_logo(ui.painter(), r.center(), 32.0, cx.logo, 6);
        ui.add_space(18.0);
        if cx.scanning.is_some() {
            ui.label(egui::RichText::new("Scanning your music…").font(theme::bold(26.0)).color(TEXT));
            ui.add_space(4.0);
            let (d, t) = cx.scanning.unwrap_or((0, 0));
            let msg = if t == 0 { "Looking for audio files".to_string() } else { format!("{d} of {t} files") };
            ui.label(egui::RichText::new(msg).font(theme::font(14.5)).color(TEXT_DIM));
        } else {
            ui.label(egui::RichText::new("Welcome to LUMA").font(theme::bold(30.0)).color(TEXT));
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Add a folder with your music to get started.\nMP3, FLAC, WAV and OGG are supported.")
                    .font(theme::font(14.5))
                    .color(TEXT_DIM),
            );
            ui.add_space(22.0);
            if w::pill(ui, "Add music folder", Some(icon::FOLDER), true).clicked() {
                cx.act.push(Action::AddFolder);
            }
            ui.add_space(10.0);
            ui.label(egui::RichText::new("or drop a folder onto this window").font(theme::font(12.5)).color(TEXT_FAINT));
        }
    });
}

fn albums_page(ui: &mut Ui, cx: &mut Cx, sort: &mut AlbumSort, sorted: &mut Option<Vec<i64>>) {
    page_title(ui, "Albums", Some(format!("{} albums", cx.lib.albums.len())));
    if chips(ui, sort, &[(AlbumSort::Artist, "Artist"), (AlbumSort::Title, "A–Z"), (AlbumSort::Recent, "Recently added")]) {
        *sorted = None;
    }
    ui.add_space(14.0);
    let ids = sorted.get_or_insert_with(|| {
        let mut v: Vec<&crate::library::Album> = cx.lib.albums.iter().collect();
        match sort {
            AlbumSort::Artist => {}
            AlbumSort::Title => v.sort_by_cached_key(|a| a.title.to_lowercase()),
            AlbumSort::Recent => v.sort_by_key(|a| std::cmp::Reverse(a.added)),
        }
        v.into_iter().map(|a| a.id).collect()
    });
    let ids = ids.clone();
    album_grid(ui, cx, &ids, None);
}

fn album_page(ui: &mut Ui, cx: &mut Cx, id: i64) {
    let Some(album) = cx.lib.album(id) else { return };
    let title = album.title.clone();
    let artist = album.artist.clone();
    let tracks = album.tracks.clone();
    let year = album.year;
    let dur = album.duration;
    hero(ui, cx, Cover::Album(id, &title), "Album", &title, &mut |ui, cx| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let r = ui.add(egui::Label::new(egui::RichText::new(&artist).font(theme::semibold(14.0)).color(TEXT)).sense(Sense::click()));
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                cx.act.push(Action::Go(View::Artist(artist.clone())));
            }
            let mut meta = String::new();
            if year > 0 {
                meta += &format!("  •  {year}");
            }
            let n = tracks.len();
            meta += &format!("  •  {} {}, {}", n, if n == 1 { "song" } else { "songs" }, fmt_duration_long(dur));
            ui.label(egui::RichText::new(meta).font(theme::font(14.0)).color(TEXT_DIM));
        });
    });
    action_row(ui, cx, &tracks, |ui, cx| {
        let t = tracks.clone();
        let more = w::icon_button(ui, icon::MORE, 18.0, false, "More");
        egui::Popup::menu(&more).show(|ui| {
            if ui.button("Play next").clicked() {
                cx.act.push(Action::PlayNext(t.clone()));
            }
            add_to_playlist_menu(ui, cx, &t);
        });
    });
    track_list(ui, cx, &tracks, ListKind::Album, ListOpts { art: false, album_col: false, track_numbers: true, header: true });
}

fn artists_page(ui: &mut Ui, cx: &mut Cx) {
    page_title(ui, "Artists", Some(format!("{} artists", cx.lib.artists.len())));
    let idx: Vec<usize> = (0..cx.lib.artists.len()).collect();
    artist_grid(ui, cx, &idx, None);
}

fn artist_page(ui: &mut Ui, cx: &mut Cx, name: &str) {
    let Some(a) = cx.lib.artist(name) else {
        empty_state(ui, icon::ARTIST, "Artist not found", "It may have been removed from your library.");
        return;
    };
    let tracks = a.tracks.clone();
    let albums = a.albums.clone();
    let art = a.art;
    let display = a.name.clone();
    let n_tracks = tracks.len();
    let n_albums = albums.len();
    hero(ui, cx, Cover::Artist(art, &display), "Artist", &display, &mut |ui, _| {
        let s = format!(
            "{n_albums} {}  •  {n_tracks} {}",
            if n_albums == 1 { "album" } else { "albums" },
            if n_tracks == 1 { "song" } else { "songs" }
        );
        ui.label(egui::RichText::new(s).font(theme::font(14.0)).color(TEXT_DIM));
    });
    action_row(ui, cx, &tracks, |_, _| {});
    section_title(ui, "Albums");
    album_grid(ui, cx, &albums, None);
    section_title(ui, "Songs");
    track_list(ui, cx, &tracks, ListKind::Artist, ListOpts { art: true, album_col: true, track_numbers: false, header: true });
}

fn songs_page(ui: &mut Ui, cx: &mut Cx, sort: &mut (SongSort, bool), sorted: &mut Option<Vec<i64>>) {
    let total: u32 = cx.lib.tracks.iter().map(|t| t.duration).sum();
    page_title(ui, "Songs", Some(format!("{} songs, {}", cx.lib.tracks.len(), fmt_duration_long(total))));
    if sorted.is_none() {
        *sorted = Some(sort_tracks(cx, *sort));
    }
    action_row(ui, cx, sorted.as_deref().unwrap_or_default(), |_, _| {});
    let mut kind = sort.0;
    if chips(
        ui,
        &mut kind,
        &[
            (SongSort::Default, "Library order"),
            (SongSort::Title, "Title"),
            (SongSort::Artist, "Artist"),
            (SongSort::Album, "Album"),
            (SongSort::Added, "Recently added"),
        ],
    ) {
        *sort = (kind, true);
        *sorted = Some(sort_tracks(cx, *sort));
    }
    ui.add_space(10.0);
    let opts = ListOpts { art: true, album_col: true, track_numbers: false, header: true };
    if list_header(ui, &opts, Some(sort)) {
        *sorted = Some(sort_tracks(cx, *sort));
    }
    track_rows(ui, cx, sorted.as_deref().unwrap_or_default(), ListKind::Library, &opts);
}

fn sort_tracks(cx: &Cx, sort: (SongSort, bool)) -> Vec<i64> {
    let lib = cx.lib;
    let mut ids = lib.all_tracks.clone();
    let t = |id: &i64| lib.track(*id).unwrap();
    match sort.0 {
        SongSort::Default => {}
        SongSort::Title => ids.sort_by_cached_key(|id| t(id).title.to_lowercase()),
        SongSort::Artist => ids.sort_by_cached_key(|id| t(id).artist.to_lowercase()),
        SongSort::Album => ids.sort_by_cached_key(|id| lib.album_title(t(id).album_id).to_lowercase()),
        SongSort::Duration => ids.sort_by_key(|id| t(id).duration),
        SongSort::Added => ids.sort_by_key(|id| std::cmp::Reverse(t(id).added)),
    }
    if !sort.1 {
        ids.reverse();
    }
    ids
}

fn favorites_page(ui: &mut Ui, cx: &mut Cx) {
    let ids: Vec<i64> = cx.fav_list.iter().copied().filter(|id| cx.lib.track(*id).is_some()).collect();
    let dur: u32 = ids.iter().filter_map(|id| cx.lib.track(*id)).map(|t| t.duration).sum();
    let n = ids.len();
    hero(ui, cx, Cover::Icon(icon::HEART_FILL, Color32::from_rgb(0xE0, 0x9A, 0x1E)), "Playlist", "Favorites", &mut |ui, _| {
        let s = format!("{n} {}, {}", if n == 1 { "song" } else { "songs" }, fmt_duration_long(dur));
        ui.label(egui::RichText::new(s).font(theme::font(14.0)).color(TEXT_DIM));
    });
    if ids.is_empty() {
        empty_state(ui, icon::HEART, "Songs you like will appear here", "Tap the heart next to any song to save it.");
        return;
    }
    action_row(ui, cx, &ids, |_, _| {});
    track_list(ui, cx, &ids, ListKind::Favorites, ListOpts { art: true, album_col: true, track_numbers: false, header: true });
}

fn playlist_page(ui: &mut Ui, cx: &mut Cx, id: i64) {
    let Some(p) = cx.playlists.iter().find(|p| p.id == id) else {
        empty_state(ui, icon::PLAYLIST, "Playlist not found", "");
        return;
    };
    let name = p.name.clone();
    let ids: Vec<i64> = p.tracks.clone();
    let dur: u32 = ids.iter().filter_map(|id| cx.lib.track(*id)).map(|t| t.duration).sum();
    let cover = ids.iter().filter_map(|t| cx.lib.track(*t)).map(|t| t.album_id).find(|a| cx.lib.has_art(*a));
    let n = ids.len();
    let cover = match cover {
        Some(a) => Cover::Album(a, &name),
        None => Cover::Icon(icon::PLAYLIST, theme::hash_color(&name)),
    };
    hero(ui, cx, cover, "Playlist", &name, &mut |ui, _| {
        let s = format!("{n} {}, {}", if n == 1 { "song" } else { "songs" }, fmt_duration_long(dur));
        ui.label(egui::RichText::new(s).font(theme::font(14.0)).color(TEXT_DIM));
    });
    action_row(ui, cx, &ids, |ui, cx| {
        if w::icon_button(ui, icon::EDIT, 17.0, false, "Rename").clicked() {
            cx.act.push(Action::RenamePlaylist(id));
        }
        if w::icon_button(ui, icon::DELETE, 17.0, false, "Delete playlist").clicked() {
            cx.act.push(Action::DeletePlaylist(id));
        }
    });
    if ids.is_empty() {
        empty_state(ui, icon::PLAYLIST, "This playlist is empty", "Right-click any song and choose “Add to playlist”.");
        return;
    }
    track_list(ui, cx, &ids, ListKind::Playlist(id), ListOpts { art: true, album_col: true, track_numbers: false, header: true });
}

fn queue_page(ui: &mut Ui, cx: &mut Cx) {
    page_title(ui, "Queue", None);
    let Some(idx) = cx.queue_index else {
        empty_state(ui, icon::QUEUE, "Nothing in the queue", "Play an album or a song and it will show up here.");
        return;
    };
    let queue = cx.queue.to_vec();
    ui.label(egui::RichText::new("Now playing").font(theme::bold(17.0)).color(TEXT));
    ui.add_space(6.0);
    let opts = ListOpts { art: true, album_col: true, track_numbers: false, header: false };
    track_rows(ui, cx, &queue[idx..=idx.min(queue.len() - 1)], ListKind::Queue(idx), &opts);
    let upcoming = &queue[(idx + 1).min(queue.len())..];
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Next up").font(theme::bold(17.0)).color(TEXT));
        if !upcoming.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::pill(ui, "Clear", None, false).clicked() {
                    cx.act.push(Action::ClearQueue);
                }
            });
        }
    });
    ui.add_space(6.0);
    if upcoming.is_empty() {
        ui.label(egui::RichText::new("No more songs queued.").color(TEXT_DIM));
    } else {
        track_rows(ui, cx, upcoming, ListKind::Queue(idx + 1), &opts);
    }
}

fn search_page(ui: &mut Ui, cx: &mut Cx, query: &str, res: &SearchResults, show_all: &mut bool) {
    if query.trim().is_empty() {
        empty_state(ui, icon::SEARCH, "Search your library", "Find songs, albums and artists as you type.");
        return;
    }
    if res.tracks.is_empty() && res.albums.is_empty() && res.artists.is_empty() {
        empty_state(ui, icon::SEARCH, &format!("No results for “{}”", query.trim()), "Check the spelling or try fewer words.");
        return;
    }
    if !res.tracks.is_empty() {
        section_title(ui, "Songs");
        let n = if *show_all { res.tracks.len().min(500) } else { res.tracks.len().min(6) };
        let opts = ListOpts { art: true, album_col: true, track_numbers: false, header: false };
        track_rows(ui, cx, &res.tracks[..n], ListKind::Search, &opts);
        if res.tracks.len() > 6 {
            ui.add_space(6.0);
            let label = if *show_all { "Show less".to_string() } else { format!("Show all {} songs", res.tracks.len()) };
            if w::pill(ui, &label, None, false).clicked() {
                *show_all = !*show_all;
            }
        }
    }
    if !res.artists.is_empty() {
        section_title(ui, "Artists");
        artist_grid(ui, cx, &res.artists, Some(1));
    }
    if !res.albums.is_empty() {
        section_title(ui, "Albums");
        album_grid(ui, cx, &res.albums, Some(2));
    }
}

fn settings_page(ui: &mut Ui, cx: &mut Cx) {
    page_title(ui, "Library & settings", None);

    let card = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
        egui::Frame::new()
            .fill(Color32::from_white_alpha(8))
            .corner_radius(12)
            .inner_margin(20)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui);
            });
        ui.add_space(14.0);
    };

    card(ui, &mut |ui| {
        ui.label(egui::RichText::new("Music folders").font(theme::bold(17.0)).color(TEXT));
        ui.label(egui::RichText::new("LUMA watches these folders and picks up new music each time it starts.").color(TEXT_DIM));
        ui.add_space(8.0);
        if cx.folders.is_empty() {
            ui.label(egui::RichText::new("No folders yet.").color(TEXT_FAINT));
        }
        for (id, path) in cx.folders {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            let hovered = ui.rect_contains_pointer(r);
            if hovered {
                ui.painter().rect_filled(r, CornerRadius::same(8), Color32::from_white_alpha(10));
            }
            w::icon_at(ui, pos2(r.left() + 20.0, r.center().y), icon::FOLDER, 15.0, ACCENT);
            w::text_at(ui, pos2(r.left() + 44.0, r.center().y), 0.5, path, theme::font(14.0), TEXT, r.width() - 100.0);
            let br = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(32.0, 32.0));
            ui.scope_builder(UiBuilder::new().max_rect(br), |ui| {
                if w::icon_button(ui, icon::DELETE, 14.0, false, "Remove folder").clicked() {
                    cx.act.push(Action::RemoveFolder(*id));
                }
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if w::pill(ui, "Add folder", Some(icon::ADD), true).clicked() {
                cx.act.push(Action::AddFolder);
            }
            if !cx.folders.is_empty() && w::pill(ui, "Rescan library", Some(icon::REFRESH), false).clicked() {
                cx.act.push(Action::Rescan);
            }
            if let Some((d, t)) = cx.scanning {
                let s = if t == 0 { "Looking for files…".to_string() } else { format!("Scanning {d} / {t}…") };
                ui.label(egui::RichText::new(s).color(TEXT_DIM));
            }
        });
    });

    card(ui, &mut |ui| {
        ui.label(egui::RichText::new("Your library").font(theme::bold(17.0)).color(TEXT));
        ui.add_space(4.0);
        let total: u32 = cx.lib.tracks.iter().map(|t| t.duration).sum();
        let stat = |ui: &mut Ui, n: String, label: &str| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(n).font(theme::bold(24.0)).color(TEXT));
                ui.label(egui::RichText::new(label).color(TEXT_DIM));
            });
            ui.add_space(30.0);
        };
        ui.horizontal(|ui| {
            stat(ui, cx.lib.tracks.len().to_string(), "songs");
            stat(ui, cx.lib.albums.len().to_string(), "albums");
            stat(ui, cx.lib.artists.len().to_string(), "artists");
            stat(ui, fmt_duration_long(total), "of music");
        });
    });

    card(ui, &mut |ui| {
        ui.label(egui::RichText::new("Keyboard shortcuts").font(theme::bold(17.0)).color(TEXT));
        ui.add_space(4.0);
        egui::Grid::new("keys").num_columns(2).spacing(vec2(28.0, 6.0)).show(ui, |ui| {
            for (k, d) in [
                ("Space", "Play / pause"),
                ("Ctrl + → / ←", "Next / previous song"),
                ("Ctrl + ↑ / ↓", "Volume up / down"),
                ("Ctrl + F", "Search"),
                ("Alt + ←", "Back"),
            ] {
                ui.label(egui::RichText::new(k).font(theme::semibold(13.5)).color(TEXT));
                ui.label(egui::RichText::new(d).color(TEXT_DIM));
                ui.end_row();
            }
        });
    });

    ui.label(
        egui::RichText::new(format!("LUMA {}  •  Data stored in {}", env!("CARGO_PKG_VERSION"), crate::db::data_dir().display()))
            .font(theme::font(12.0))
            .color(TEXT_FAINT),
    );
}
