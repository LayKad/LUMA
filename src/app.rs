//! Application state, actions and the window chrome (sidebar, top bar, player bar).

use crate::art::ArtCache;
use crate::audio::Audio;
use crate::db::{self, Playlist};
use crate::library::{Library, SearchResults, fmt_time};
use crate::mediakeys::{self, MediaKey};
use crate::playback::{Playback, Repeat};
use crate::scanner::{self, ScanMsg};
use crate::theme::{self, ACCENT, BORDER, TEXT, TEXT_DIM, TEXT_FAINT, icon};
use crate::views;
use crate::widgets::{self as w, lerp_color};
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, Rect, Sense,
    Stroke, Ui, UiBuilder, pos2, vec2,
};
use rusqlite::Connection;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Albums,
    Album(i64),
    Artists,
    Artist(String),
    Songs,
    Favorites,
    Playlist(i64),
    Queue,
    Search,
    Settings,
}

impl View {
    pub fn key(&self) -> String {
        format!("{self:?}")
    }
}

pub enum Action {
    PlayList { ids: Vec<i64>, start: usize },
    PlayShuffled(Vec<i64>),
    Toggle,
    Next,
    Prev,
    Seek(f32),
    SetVolume(f32),
    ToggleMute,
    ToggleShuffle,
    CycleRepeat,
    Enqueue(Vec<i64>),
    PlayNext(Vec<i64>),
    PlayQueueIndex(usize),
    RemoveQueue(usize),
    ClearQueue,
    ToggleFav(i64),
    Go(View),
    Back,
    AddFolder,
    RemoveFolder(i64),
    Rescan,
    NewPlaylist(Vec<i64>),
    AddToPlaylist(i64, Vec<i64>),
    RemoveFromPlaylist(i64, usize),
    MoveInPlaylist(i64, usize, isize),
    RenamePlaylist(i64),
    DeletePlaylist(i64),
    ShowInExplorer(String),
}

enum Dialog {
    NewPlaylist { name: String, tracks: Vec<i64> },
    Rename { id: i64, name: String },
    ConfirmDelete { id: i64 },
    ConfirmRemoveFolder { id: i64 },
}

#[derive(Clone, Copy, PartialEq)]
pub enum SongSort {
    Default,
    Title,
    Artist,
    Album,
    Duration,
    Added,
}

#[derive(Clone, Copy, PartialEq)]
pub enum AlbumSort {
    Artist,
    Title,
    Recent,
}

/// Everything a page needs while drawing. Built from disjoint borrows of `App`.
pub struct Cx<'a> {
    pub lib: &'a Library,
    pub art: &'a mut ArtCache,
    pub act: &'a mut Vec<Action>,
    pub favs: &'a HashSet<i64>,
    pub fav_list: &'a [i64],
    pub playlists: &'a [Playlist],
    pub folders: &'a [(i64, String)],
    pub current: Option<i64>,
    pub playing: bool,
    pub queue: &'a [i64],
    pub queue_index: Option<usize>,
    pub selected: &'a mut Option<(String, usize)>,
    pub ppp: f32,
    pub scanning: Option<(usize, usize)>,
    pub logo: egui::TextureId,
}

impl Cx<'_> {
    pub fn art_tex(&mut self, album_id: i64, size: f32) -> Option<egui::TextureId> {
        if self.lib.has_art(album_id) { self.art.get(album_id, size * self.ppp) } else { None }
    }
}

pub struct App {
    conn: Connection,
    lib: Library,
    art: ArtCache,
    pb: Playback,
    favs: HashSet<i64>,
    fav_list: Vec<i64>,
    playlists: Vec<Playlist>,
    folders: Vec<(i64, String)>,

    view: View,
    history: Vec<View>,
    view_started: f64,
    search: String,
    search_applied: String,
    results: SearchResults,
    focus_search: bool,
    song_sort: (SongSort, bool),
    sorted_songs: Option<Vec<i64>>,
    album_sort: AlbumSort,
    sorted_albums: Option<Vec<i64>>,
    selected: Option<(String, usize)>,
    search_show_all: bool,

    scan_tx: Sender<ScanMsg>,
    scan_rx: Receiver<ScanMsg>,
    keys_rx: Receiver<MediaKey>,
    scanning: Option<(usize, usize)>,
    rescan_pending: bool,

    actions: Vec<Action>,
    dialog: Option<Dialog>,
    toast: Option<(String, f64)>,
    muted_from: Option<f32>,
    seek_preview: Option<f32>,
    last_title: Option<i64>,
    last_save: Instant,
    last_saved_track: Option<i64>,
    window_size: Option<(f32, f32, bool)>,
    logo: egui::TextureHandle,
    #[cfg(feature = "automation")]
    automation: Option<crate::automation::Automation>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install(&ctx);
        let conn = db::open().expect("open database");
        let lib = Library::load(&conn);
        let (scan_tx, scan_rx) = channel();
        let (keys_tx, keys_rx) = channel();
        mediakeys::spawn(keys_tx, ctx.clone());

        let mut pb = Playback::new(Audio::new(ctx.clone()));
        let get = |k: &str| db::get_state(&conn, k);
        if let Some(v) = get("volume").and_then(|v| v.parse::<f32>().ok()) {
            pb.audio.set_volume(v);
        }
        pb.shuffle = get("shuffle").as_deref() == Some("1");
        pb.repeat = Repeat::parse(get("repeat").as_deref().unwrap_or("off"));
        let queue: Vec<i64> = get("queue")
            .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
            .unwrap_or_default();
        let index = get("index").and_then(|s| s.parse().ok()).unwrap_or(0);
        let pos = get("position").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        pb.restore(&lib, queue, index, Duration::from_secs_f32(pos.max(0.0)));

        let song_sort = match get("song_sort").as_deref() {
            Some("title") => SongSort::Title,
            Some("artist") => SongSort::Artist,
            Some("album") => SongSort::Album,
            Some("duration") => SongSort::Duration,
            Some("added") => SongSort::Added,
            _ => SongSort::Default,
        };
        let album_sort = match get("album_sort").as_deref() {
            Some("title") => AlbumSort::Title,
            Some("recent") => AlbumSort::Recent,
            _ => AlbumSort::Artist,
        };

        let folders = db::folders(&conn);
        let fav_list = db::favorites(&conn);
        let mut app = Self {
            art: ArtCache::new(ctx.clone()),
            favs: fav_list.iter().copied().collect(),
            fav_list,
            playlists: db::playlists(&conn),
            folders,
            lib,
            pb,
            view: View::Albums,
            history: Vec::new(),
            view_started: 0.0,
            search: String::new(),
            search_applied: String::new(),
            results: SearchResults::default(),
            focus_search: false,
            song_sort: (song_sort, get("song_sort_desc").as_deref() != Some("1")),
            sorted_songs: None,
            album_sort,
            sorted_albums: None,
            selected: None,
            search_show_all: false,
            scan_tx,
            scan_rx,
            keys_rx,
            scanning: None,
            rescan_pending: false,
            actions: Vec::new(),
            dialog: None,
            toast: None,
            muted_from: None,
            seek_preview: None,
            last_title: None,
            last_save: Instant::now(),
            last_saved_track: None,
            window_size: None,
            logo: ctx.load_texture("logo", w::crescent_image(128), egui::TextureOptions::LINEAR),
            #[cfg(feature = "automation")]
            automation: crate::automation::Automation::start(ctx.clone()),
            conn,
        };
        app.last_saved_track = app.pb.current();
        // Pick up changes made on disk while LUMA was closed.
        if !app.folders.is_empty() {
            app.start_scan(&ctx);
        }
        app
    }

    // ------------------------------------------------------------ state

    fn save_state(&mut self) {
        let pos = self.pb.audio.position().as_secs_f32();
        let queue: Vec<String> = self.pb.queue.iter().map(|i| i.to_string()).collect();
        let sort = match self.song_sort.0 {
            SongSort::Default => "default",
            SongSort::Title => "title",
            SongSort::Artist => "artist",
            SongSort::Album => "album",
            SongSort::Duration => "duration",
            SongSort::Added => "added",
        };
        let album_sort = match self.album_sort {
            AlbumSort::Artist => "artist",
            AlbumSort::Title => "title",
            AlbumSort::Recent => "recent",
        };
        let mut items = vec![
            ("volume", self.muted_from.unwrap_or(self.pb.audio.volume()).to_string()),
            ("shuffle", if self.pb.shuffle { "1" } else { "0" }.to_string()),
            ("repeat", self.pb.repeat.as_str().to_string()),
            ("queue", queue.join(",")),
            ("index", self.pb.index.unwrap_or(0).to_string()),
            ("position", format!("{pos:.1}")),
            ("song_sort", sort.to_string()),
            ("song_sort_desc", if self.song_sort.1 { "0" } else { "1" }.to_string()),
            ("album_sort", album_sort.to_string()),
        ];
        if let Some((w, h, max)) = self.window_size {
            items.push(("window", format!("{w:.0},{h:.0},{}", max as u8)));
        }
        db::set_states(&mut self.conn, &items);
        self.last_save = Instant::now();
        self.last_saved_track = self.pb.current();
    }

    fn reload_library(&mut self) {
        self.lib = Library::load(&self.conn);
        self.fav_list = db::favorites(&self.conn);
        self.favs = self.fav_list.iter().copied().collect();
        self.playlists = db::playlists(&self.conn);
        self.folders = db::folders(&self.conn);
        self.pb.prune(&self.lib);
        self.art.forget_missing();
        self.sorted_songs = None;
        self.sorted_albums = None;
        self.search_applied.clear(); // force re-search
        if let View::Album(id) = self.view {
            if self.lib.album(id).is_none() {
                self.view = View::Albums;
            }
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        if self.scanning.is_some() {
            self.rescan_pending = true;
            return;
        }
        self.scanning = Some((0, 0));
        scanner::spawn(self.folders.clone(), ctx.clone(), self.scan_tx.clone());
    }

    fn toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time)));
    }

    fn navigate(&mut self, ctx: &egui::Context, v: View) {
        if v != self.view {
            let old = std::mem::replace(&mut self.view, v);
            if old != View::Search {
                self.history.push(old);
            }
            if self.history.len() > 50 {
                self.history.remove(0);
            }
            self.view_started = ctx.input(|i| i.time);
            self.selected = None;
        }
    }

    fn current_duration(&self) -> Option<Duration> {
        self.pb.audio.duration().or_else(|| {
            let t = self.lib.track(self.pb.current()?)?;
            (t.duration > 0).then(|| Duration::from_secs(t.duration as u64))
        })
    }

    fn add_folder_path(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        let p = path.to_string_lossy().into_owned();
        if db::add_folder(&self.conn, &p).is_ok() {
            self.folders = db::folders(&self.conn);
            self.toast(ctx, "Scanning your music…");
            self.start_scan(ctx);
        }
    }

    fn playlist_mut(&mut self, id: i64) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|p| p.id == id)
    }

    fn save_playlist(&mut self, id: i64) {
        if let Some(p) = self.playlists.iter().find(|p| p.id == id) {
            let tracks = p.tracks.clone();
            db::save_playlist_tracks(&mut self.conn, id, &tracks);
        }
    }

    // ------------------------------------------------------------ actions

    fn apply_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.actions);
        for a in actions {
            self.apply(ctx, a);
        }
        if let Some(e) = self.pb.error.take() {
            self.toast(ctx, format!("Can't play {e}"));
        }
    }

    fn apply(&mut self, ctx: &egui::Context, a: Action) {
        let lib = &self.lib;
        match a {
            Action::PlayList { ids, start } => self.pb.play_list(lib, ids, start),
            Action::PlayShuffled(ids) => self.pb.play_shuffled(lib, ids),
            Action::Toggle => self.pb.toggle(lib),
            Action::Next => self.pb.next(lib, false),
            Action::Prev => self.pb.prev(lib),
            Action::Seek(f) => {
                if let Some(d) = self.current_duration() {
                    self.pb.seek(d.mul_f32(f.clamp(0.0, 0.999)));
                }
            }
            Action::SetVolume(v) => {
                self.muted_from = None;
                self.pb.audio.set_volume(v);
            }
            Action::ToggleMute => match self.muted_from.take() {
                Some(v) => self.pb.audio.set_volume(v),
                None => {
                    self.muted_from = Some(self.pb.audio.volume().max(0.05));
                    self.pb.audio.set_volume(0.0);
                }
            },
            Action::ToggleShuffle => self.pb.toggle_shuffle(),
            Action::CycleRepeat => self.pb.cycle_repeat(),
            Action::Enqueue(ids) => {
                let n = ids.len();
                self.pb.enqueue(lib, &ids);
                self.toast(ctx, if n == 1 { "Added to queue".into() } else { format!("{n} songs added to queue") });
            }
            Action::PlayNext(ids) => {
                self.pb.play_next(lib, &ids);
                self.toast(ctx, "Will play next");
            }
            Action::PlayQueueIndex(i) => self.pb.play_index(lib, i),
            Action::RemoveQueue(i) => self.pb.remove_at(lib, i),
            Action::ClearQueue => self.pb.clear_upcoming(),
            Action::ToggleFav(id) => {
                let fav = !self.favs.contains(&id);
                db::set_favorite(&self.conn, id, fav);
                if fav {
                    self.favs.insert(id);
                    self.fav_list.insert(0, id);
                    self.toast(ctx, "Added to Favorites");
                } else {
                    self.favs.remove(&id);
                    self.fav_list.retain(|&t| t != id);
                }
            }
            Action::Go(v) => {
                if v == View::Search {
                    self.focus_search = true;
                } else if self.view == View::Search {
                    self.search.clear();
                }
                self.navigate(ctx, v);
            }
            Action::Back => {
                if let Some(v) = self.history.pop() {
                    self.view = v;
                    self.view_started = ctx.input(|i| i.time);
                    self.search.clear();
                }
            }
            Action::AddFolder => {
                if let Some(dir) = rfd::FileDialog::new().set_title("Choose a music folder").pick_folder() {
                    self.add_folder_path(ctx, &dir);
                }
            }
            Action::RemoveFolder(id) => self.dialog = Some(Dialog::ConfirmRemoveFolder { id }),
            Action::Rescan => {
                self.toast(ctx, "Rescanning library…");
                self.start_scan(ctx);
            }
            Action::NewPlaylist(tracks) => {
                self.dialog = Some(Dialog::NewPlaylist { name: String::new(), tracks });
            }
            Action::AddToPlaylist(pid, ids) => {
                let mut name = String::new();
                if let Some(p) = self.playlist_mut(pid) {
                    p.tracks.extend_from_slice(&ids);
                    name = p.name.clone();
                }
                self.save_playlist(pid);
                self.toast(ctx, format!("Added to {name}"));
            }
            Action::RemoveFromPlaylist(pid, i) => {
                if let Some(p) = self.playlist_mut(pid) {
                    if i < p.tracks.len() {
                        p.tracks.remove(i);
                    }
                }
                self.save_playlist(pid);
            }
            Action::MoveInPlaylist(pid, i, d) => {
                if let Some(p) = self.playlist_mut(pid) {
                    let j = i as isize + d;
                    if j >= 0 && (j as usize) < p.tracks.len() && i < p.tracks.len() {
                        p.tracks.swap(i, j as usize);
                    }
                }
                self.save_playlist(pid);
            }
            Action::RenamePlaylist(id) => {
                let name = self.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                self.dialog = Some(Dialog::Rename { id, name });
            }
            Action::DeletePlaylist(id) => self.dialog = Some(Dialog::ConfirmDelete { id }),
            Action::ShowInExplorer(path) => {
                let _ = std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn();
            }
        }
    }

    // ------------------------------------------------------------ chrome

    fn sidebar(&mut self, ui: &mut Ui, collapsed: bool) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme::SIDEBAR);
        let pad = if collapsed { 10.0 } else { 14.0 };
        let mut y = rect.top() + 22.0;

        // Logo: a crescent "moon" mark + wordmark.
        let mark_c = if collapsed { pos2(rect.center().x, y + 14.0) } else { pos2(rect.left() + 34.0, y + 14.0) };
        w::paint_logo(ui.painter(), mark_c, 14.0, self.logo.id(), 3);
        if !collapsed {
            ui.painter().text(
                pos2(mark_c.x + 24.0, mark_c.y),
                egui::Align2::LEFT_CENTER,
                "LUMA",
                theme::bold(22.0),
                TEXT,
            );
        }
        y += 58.0;

        let nav = [
            (View::Albums, icon::ALBUM, "Albums"),
            (View::Artists, icon::ARTIST, "Artists"),
            (View::Songs, icon::SONGS, "Songs"),
            (View::Favorites, icon::HEART, "Favorites"),
        ];
        for (v, ic, label) in nav {
            let r = Rect::from_min_size(pos2(rect.left() + pad, y), vec2(rect.width() - pad * 2.0, 40.0));
            let selected = self.view == v
                || matches!((&self.view, &v), (View::Album(_), View::Albums) | (View::Artist(_), View::Artists));
            if nav_item(ui, r, ic, label, selected, collapsed).clicked() {
                self.actions.push(Action::Go(v));
            }
            y += 44.0;
        }

        // Playlists
        y += 14.0;
        if !collapsed {
            ui.painter().text(
                pos2(rect.left() + pad + 12.0, y + 10.0),
                egui::Align2::LEFT_CENTER,
                "PLAYLISTS",
                theme::semibold(11.5),
                TEXT_FAINT,
            );
            let add_r = Rect::from_center_size(pos2(rect.right() - pad - 14.0, y + 10.0), vec2(26.0, 26.0));
            let add = ui.interact(add_r, Id::unique("new-playlist"), Sense::click());
            let c = if add.hovered() { TEXT } else { TEXT_DIM };
            if add.hovered() {
                ui.painter().circle_filled(add_r.center(), 13.0, Color32::from_white_alpha(18));
            }
            w::icon_at(ui, add_r.center(), icon::ADD, 12.0, c);
            if add.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("New playlist").clicked() {
                self.actions.push(Action::NewPlaylist(Vec::new()));
            }
            y += 30.0;
        } else {
            let r = Rect::from_min_size(pos2(rect.left() + pad, y), vec2(rect.width() - pad * 2.0, 40.0));
            if nav_item(ui, r, icon::ADD, "New playlist", false, true).on_hover_text("New playlist").clicked() {
                self.actions.push(Action::NewPlaylist(Vec::new()));
            }
            y += 44.0;
        }

        let bottom_reserved = if self.scanning.is_some() && !collapsed { 104.0 } else { 64.0 };
        let list_rect = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), rect.bottom() - bottom_reserved));
        let mut clicked: Option<i64> = None;
        let mut ctx_action: Option<Action> = None;
        ui.scope_builder(UiBuilder::new().max_rect(list_rect), |ui| {
            egui::ScrollArea::vertical().id_salt("pl-scroll").auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if self.playlists.is_empty() && !collapsed {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad + 12.0);
                        ui.label(egui::RichText::new("Create a playlist with +").color(TEXT_FAINT).size(12.5));
                    });
                }
                for p in &self.playlists {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                    let r = Rect::from_min_max(pos2(r.left() + pad, r.top()), pos2(r.right() - pad, r.bottom()));
                    let selected = self.view == View::Playlist(p.id);
                    let resp = nav_item(ui, r, icon::PLAYLIST, &p.name, selected, collapsed);
                    let resp = if collapsed { resp.on_hover_text(&p.name) } else { resp };
                    if resp.clicked() {
                        clicked = Some(p.id);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Play").clicked() {
                            ctx_action = Some(Action::PlayList { ids: p.tracks.clone(), start: 0 });
                        }
                        if ui.button("Rename…").clicked() {
                            ctx_action = Some(Action::RenamePlaylist(p.id));
                        }
                        if ui.button("Delete…").clicked() {
                            ctx_action = Some(Action::DeletePlaylist(p.id));
                        }
                    });
                }
            });
        });
        if let Some(id) = clicked {
            self.actions.push(Action::Go(View::Playlist(id)));
        }
        if let Some(a) = ctx_action {
            self.actions.push(a);
        }

        // Footer: scan progress + settings.
        let mut fy = rect.bottom() - bottom_reserved + 8.0;
        if let (Some((done, total)), false) = (self.scanning, collapsed) {
            let r = Rect::from_min_size(pos2(rect.left() + pad, fy), vec2(rect.width() - pad * 2.0, 36.0));
            ui.painter().rect_filled(r, CornerRadius::same(8), theme::SURFACE);
            let label = if total == 0 { "Looking for music…".to_string() } else { format!("Scanning  {done} / {total}") };
            ui.painter().text(pos2(r.left() + 12.0, r.top() + 13.0), egui::Align2::LEFT_CENTER, label, theme::font(12.0), TEXT_DIM);
            let track = Rect::from_min_size(pos2(r.left() + 12.0, r.bottom() - 9.0), vec2(r.width() - 24.0, 3.0));
            ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(25));
            let frac = if total == 0 {
                // Indeterminate: a moving segment.
                let t = ui.input(|i| i.time) as f32;
                ui.ctx().request_repaint_after(Duration::from_millis(33));
                let x = (t * 0.8).fract();
                let mut seg = track;
                seg.set_left(track.left() + track.width() * x * 0.8);
                seg.set_width(track.width() * 0.2);
                ui.painter().rect_filled(seg, CornerRadius::same(2), ACCENT);
                None
            } else {
                Some(done as f32 / total.max(1) as f32)
            };
            if let Some(f) = frac {
                let mut fill = track;
                fill.set_width(track.width() * f);
                ui.painter().rect_filled(fill, CornerRadius::same(2), ACCENT);
            }
            fy += 44.0;
        }
        let r = Rect::from_min_size(pos2(rect.left() + pad, fy), vec2(rect.width() - pad * 2.0, 40.0));
        let resp = nav_item(ui, r, icon::SETTINGS, "Library & settings", self.view == View::Settings, collapsed);
        if resp.on_hover_text("Library folders and settings").clicked() {
            self.actions.push(Action::Go(View::Settings));
        }
        // Separator line.
        ui.painter().line_segment(
            [rect.right_top(), rect.right_bottom()],
            Stroke::new(1.0, Color32::from_rgb(0x18, 0x18, 0x1C)),
        );
    }

    fn top_bar(&mut self, ui: &mut Ui, rect: Rect) {
        ui.scope_builder(
            UiBuilder::new().max_rect(rect.shrink2(vec2(28.0, 0.0))).layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let back_enabled = !self.history.is_empty();
                ui.add_enabled_ui(back_enabled, |ui| {
                    if w::round_icon_button(ui, icon::BACK, 13.0, "Back").clicked() {
                        self.actions.push(Action::Back);
                    }
                });
                let width = (ui.available_width() - 60.0).clamp(160.0, 440.0);
                let focus = std::mem::take(&mut self.focus_search);
                let resp = w::search_field(ui, &mut self.search, width, focus);
                if resp.changed() || (resp.gained_focus() && !self.search.is_empty()) {
                    self.search_show_all = false;
                    if !self.search.trim().is_empty() && self.view != View::Search {
                        let ctx = ui.ctx().clone();
                        self.navigate(&ctx, View::Search);
                    }
                }
                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.search.clear();
                    resp.surrender_focus();
                }
            },
        );
        if self.view == View::Search && self.search.trim().is_empty() && !ui.memory(|m| m.has_focus(Id::unique("search-field"))) {
            // Search cleared: go back to where we were.
            if let Some(v) = self.history.pop() {
                self.view = v;
            }
        }
    }

    fn player_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0.0, theme::BAR);
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, Color32::from_rgb(0x1C, 0x1C, 0x21)));

        let width = rect.width();
        let narrow = width < 860.0;
        let left_w = (width * 0.30).clamp(180.0, 360.0);
        let right_w = if narrow { 120.0 } else { (width * 0.26).clamp(170.0, 300.0) };
        let current = self.pb.current().and_then(|id| self.lib.track(id).map(|t| (id, t)));

        // ---------- left: now playing
        if let Some((id, t)) = current {
            let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, rect.center().y - 28.0), vec2(56.0, 56.0));
            let tex = if self.lib.has_art(t.album_id) {
                self.art.get(t.album_id, 56.0 * ui.ctx().pixels_per_point())
            } else {
                None
            };
            w::shadow(ui.painter(), art_r, 6.0, 12, 90);
            w::paint_art(ui.painter(), art_r, 6.0, tex, self.lib.album_title(t.album_id), icon::SONGS);
            let art_resp = ui.interact(art_r, Id::unique("np-art"), Sense::click());
            if art_resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Go to album").clicked() {
                self.actions.push(Action::Go(View::Album(t.album_id)));
            }
            let tx = art_r.right() + 14.0;
            let max_w = left_w - (tx - rect.left()) - 44.0;
            let title = t.title.clone();
            let artist = t.artist.clone();
            let album_id = t.album_id;
            if w::link_text(ui, Id::unique("np-title"), pos2(tx, rect.center().y - 9.0), 0.5, &title, theme::semibold(14.5), TEXT, TEXT, max_w).clicked() {
                self.actions.push(Action::Go(View::Album(album_id)));
            }
            if w::link_text(ui, Id::unique("np-artist"), pos2(tx, rect.center().y + 11.0), 0.5, &artist, theme::font(12.5), TEXT_DIM, TEXT, max_w).clicked() {
                self.actions.push(Action::Go(View::Artist(artist.clone())));
            }
            let fav = self.favs.contains(&id);
            let hr = Rect::from_center_size(pos2(rect.left() + left_w - 22.0, rect.center().y), vec2(30.0, 30.0));
            ui.scope_builder(UiBuilder::new().max_rect(hr), |ui| {
                let ic = if fav { icon::HEART_FILL } else { icon::HEART };
                if w::icon_button(ui, ic, 15.0, fav, if fav { "Remove from Favorites" } else { "Add to Favorites" }).clicked() {
                    self.actions.push(Action::ToggleFav(id));
                }
            });
        }

        // ---------- center: transport + seek
        let center_w = (width - left_w - right_w - 32.0).clamp(220.0, 680.0);
        let cx = rect.left() + left_w + (width - left_w - right_w) / 2.0;
        let playing = self.pb.is_playing();
        let controls_w = 5.0 * 32.0 + 44.0 + 4.0 * 12.0;
        let row = Rect::from_min_size(pos2(cx - controls_w / 2.0, rect.top() + 8.0), vec2(controls_w, 48.0));
        ui.scope_builder(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let sh = if self.pb.shuffle { "Shuffle: on" } else { "Shuffle: off" };
            if w::icon_button(ui, icon::SHUFFLE, 15.0, self.pb.shuffle, sh).clicked() {
                self.actions.push(Action::ToggleShuffle);
            }
            if w::icon_button(ui, icon::PREV, 15.0, false, "Previous").clicked() {
                self.actions.push(Action::Prev);
            }
            if w::play_button(ui, 40.0, playing, TEXT, Color32::BLACK).on_hover_text(if playing { "Pause" } else { "Play" }).clicked() {
                self.actions.push(Action::Toggle);
            }
            if w::icon_button(ui, icon::NEXT, 15.0, false, "Next").clicked() {
                self.actions.push(Action::Next);
            }
            let (ric, rtip) = match self.pb.repeat {
                Repeat::Off => (icon::REPEAT_ALL, "Repeat: off"),
                Repeat::All => (icon::REPEAT_ALL, "Repeat: all"),
                Repeat::One => (icon::REPEAT_ONE, "Repeat: one"),
            };
            if w::icon_button(ui, ric, 15.0, self.pb.repeat != Repeat::Off, rtip).clicked() {
                self.actions.push(Action::CycleRepeat);
            }
        });

        let dur = self.current_duration();
        let pos = self.pb.audio.position();
        let frac = match dur {
            Some(d) if d.as_secs_f32() > 0.0 => (pos.as_secs_f32() / d.as_secs_f32()).clamp(0.0, 1.0),
            _ => 0.0,
        };
        let seek_y = rect.top() + 66.0;
        let time_w = 44.0;
        let bar_w = center_w - time_w * 2.0 - 16.0;
        let bar_left = cx - bar_w / 2.0;
        let shown_secs = match (self.seek_preview, dur) {
            (Some(f), Some(d)) => (d.as_secs_f32() * f) as u32,
            _ => pos.as_secs() as u32,
        };
        ui.painter().text(pos2(bar_left - 10.0, seek_y), egui::Align2::RIGHT_CENTER, fmt_time(shown_secs), theme::font(11.5), TEXT_DIM);
        ui.painter().text(
            pos2(bar_left + bar_w + 10.0, seek_y),
            egui::Align2::LEFT_CENTER,
            dur.map(|d| fmt_time(d.as_secs() as u32)).unwrap_or_else(|| "-:--".into()),
            theme::font(11.5),
            TEXT_DIM,
        );
        let bar_r = Rect::from_min_size(pos2(bar_left, seek_y - 8.0), vec2(bar_w, 16.0));
        ui.scope_builder(UiBuilder::new().max_rect(bar_r), |ui| {
            let out = w::bar(ui, Id::unique("seek"), bar_w, frac);
            self.seek_preview = out.preview;
            if let Some(f) = out.committed {
                if current.is_some() {
                    self.actions.push(Action::Seek(f));
                }
            }
            if out.resp.hovered() {
                if let (Some(d), Some(p)) = (dur, out.resp.hover_pos()) {
                    let f = ((p.x - bar_r.left()) / bar_r.width()).clamp(0.0, 1.0);
                    out.resp.on_hover_text_at_pointer(fmt_time((d.as_secs_f32() * f) as u32));
                }
            }
        });

        // ---------- right: queue + volume
        let right = Rect::from_min_max(pos2(rect.right() - right_w, rect.top()), pos2(rect.right() - 16.0, rect.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let vol = self.pb.audio.volume();
            if !narrow {
                let out = w::bar(ui, Id::unique("volume"), 96.0, vol);
                if let Some(v) = out.preview.or(out.committed) {
                    self.actions.push(Action::SetVolume(v));
                }
                let scroll = if out.resp.hovered() { ui.input(|i| i.smooth_scroll_delta.y) } else { 0.0 };
                if scroll != 0.0 {
                    self.actions.push(Action::SetVolume((vol + scroll / 600.0).clamp(0.0, 1.0)));
                }
            }
            let vic = if self.muted_from.is_some() || vol == 0.0 {
                icon::MUTE
            } else if vol < 0.34 {
                icon::VOL1
            } else if vol < 0.67 {
                icon::VOL2
            } else {
                icon::VOL3
            };
            let tip = format!("Volume {}%", (vol * 100.0).round());
            if w::icon_button(ui, vic, 15.0, false, &tip).clicked() {
                self.actions.push(Action::ToggleMute);
            }
            let in_queue = self.view == View::Queue;
            if w::icon_button(ui, icon::QUEUE, 15.0, in_queue, "Queue").clicked() {
                self.actions.push(if in_queue { Action::Back } else { Action::Go(View::Queue) });
            }
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.dialog else { return };
        let mut close = false;
        let mut result: Option<Box<dyn FnOnce(&mut App, &egui::Context)>> = None;
        let modal = egui::Modal::new(Id::unique("dialog"))
            .backdrop_color(Color32::from_black_alpha(150))
            .frame(
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .corner_radius(14)
                    .inner_margin(24)
                    .stroke(Stroke::new(1.0, BORDER))
                    .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(160) }),
            );
        let resp = modal.show(ctx, |ui| {
            ui.set_width(380.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            match dialog {
                Dialog::NewPlaylist { name, tracks } => {
                    let suggested = format!("My playlist #{}", self.playlists.len() + 1);
                    ui.label(egui::RichText::new("Create playlist").font(theme::bold(20.0)).color(TEXT));
                    let te = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text(egui::RichText::new(&suggested).color(TEXT_FAINT))
                            .font(theme::font(15.0))
                            .margin(vec2(10.0, 8.0))
                            .desired_width(f32::INFINITY),
                    );
                    te.request_focus();
                    ui.add_space(6.0);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = w::pill(ui, "Create", None, true).clicked() || enter;
                        if w::pill(ui, "Cancel", None, false).clicked() {
                            close = true;
                        }
                        if ok {
                            let name = if name.trim().is_empty() { suggested.clone() } else { name.trim().to_string() };
                            let tracks = std::mem::take(tracks);
                            result = Some(Box::new(move |app: &mut App, ctx| {
                                if let Some(id) = db::create_playlist(&app.conn, &name) {
                                    app.playlists.push(Playlist { id, name: name.clone(), tracks: tracks.clone() });
                                    if !tracks.is_empty() {
                                        app.save_playlist(id);
                                        app.toast(ctx, format!("Added to {name}"));
                                    }
                                    app.navigate(ctx, View::Playlist(id));
                                }
                            }));
                            close = true;
                        }
                    });
                }
                Dialog::Rename { id, name } => {
                    ui.label(egui::RichText::new("Rename playlist").font(theme::bold(20.0)).color(TEXT));
                    let te = ui.add(
                        egui::TextEdit::singleline(name).font(theme::font(15.0)).margin(vec2(10.0, 8.0)).desired_width(f32::INFINITY),
                    );
                    te.request_focus();
                    ui.add_space(6.0);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = w::pill(ui, "Save", None, true).clicked() || enter;
                        if w::pill(ui, "Cancel", None, false).clicked() {
                            close = true;
                        }
                        if ok && !name.trim().is_empty() {
                            let (id, name) = (*id, name.trim().to_string());
                            result = Some(Box::new(move |app: &mut App, _| {
                                db::rename_playlist(&app.conn, id, &name);
                                if let Some(p) = app.playlist_mut(id) {
                                    p.name = name;
                                }
                            }));
                            close = true;
                        }
                    });
                }
                Dialog::ConfirmDelete { id } => {
                    let id = *id;
                    ui.label(egui::RichText::new("Delete playlist?").font(theme::bold(20.0)).color(TEXT));
                    ui.label(egui::RichText::new("This removes the playlist. Your music files are not touched.").color(TEXT_DIM));
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::pill(ui, "Delete", None, true).clicked() {
                            result = Some(Box::new(move |app: &mut App, ctx| {
                                db::delete_playlist(&app.conn, id);
                                app.playlists.retain(|p| p.id != id);
                                if app.view == View::Playlist(id) {
                                    app.view = View::Albums;
                                }
                                app.history.retain(|v| *v != View::Playlist(id));
                                app.toast(ctx, "Playlist deleted");
                            }));
                            close = true;
                        }
                        if w::pill(ui, "Cancel", None, false).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::ConfirmRemoveFolder { id } => {
                    let id = *id;
                    ui.label(egui::RichText::new("Remove folder?").font(theme::bold(20.0)).color(TEXT));
                    ui.label(egui::RichText::new("Its songs will be removed from your LUMA library. Files on disk are not deleted.").color(TEXT_DIM));
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::pill(ui, "Remove", None, true).clicked() {
                            result = Some(Box::new(move |app: &mut App, ctx| {
                                let _ = db::remove_folder(&app.conn, id);
                                app.reload_library();
                                app.toast(ctx, "Folder removed");
                            }));
                            close = true;
                        }
                        if w::pill(ui, "Cancel", None, false).clicked() {
                            close = true;
                        }
                    });
                }
            }
        });
        if resp.should_close() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            self.dialog = None;
        }
        if let Some(f) = result {
            f(self, ctx);
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context, area: Rect) {
        let Some((msg, t0)) = &self.toast else { return };
        let now = ctx.input(|i| i.time);
        let age = (now - *t0) as f32;
        const LIFE: f32 = 2.6;
        if age > LIFE {
            self.toast = None;
            return;
        }
        let alpha = (age / 0.15).min(1.0).min((LIFE - age) / 0.3).clamp(0.0, 1.0);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("toast")));
        let font = theme::semibold(13.5);
        let g = painter.layout_no_wrap(msg.clone(), font, Color32::BLACK);
        let size = g.size() + vec2(36.0, 20.0);
        let rise = (1.0 - alpha) * 8.0;
        let r = Rect::from_center_size(pos2(area.center().x, area.bottom() - 36.0 + rise), size);
        w::shadow(&painter, r, 10.0, 18, (110.0 * alpha) as u8);
        painter.rect_filled(r, CornerRadius::same(10), Color32::from_rgb(0xF4, 0xF4, 0xF6).gamma_multiply(alpha));
        painter.galley_with_override_text_color(r.center() - g.size() / 2.0, g, Color32::from_rgb(0x14, 0x14, 0x18).gamma_multiply(alpha));
        if age < 0.15 || age > LIFE - 0.3 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_secs_f32(LIFE - 0.3 - age));
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let text_focused = ctx.egui_wants_keyboard_input();
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::CTRL, Key::F) {
                self.focus_search = true;
            }
            if i.consume_key(Modifiers::CTRL, Key::ArrowRight) {
                self.actions.push(Action::Next);
            }
            if i.consume_key(Modifiers::CTRL, Key::ArrowLeft) {
                self.actions.push(Action::Prev);
            }
            if i.consume_key(Modifiers::CTRL, Key::ArrowUp) {
                self.actions.push(Action::SetVolume((self.pb.audio.volume() + 0.05).min(1.0)));
            }
            if i.consume_key(Modifiers::CTRL, Key::ArrowDown) {
                self.actions.push(Action::SetVolume((self.pb.audio.volume() - 0.05).max(0.0)));
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowLeft) || i.pointer.button_pressed(egui::PointerButton::Extra1) {
                self.actions.push(Action::Back);
            }
            if !text_focused && self.dialog.is_none() && i.consume_key(Modifiers::NONE, Key::Space) {
                self.actions.push(Action::Toggle);
            }
        });
    }
}


fn nav_item(ui: &mut Ui, r: Rect, ic: &str, label: &str, selected: bool, collapsed: bool) -> egui::Response {
    let id = Id::unique(("nav", label, r.top() as i32));
    let resp = ui.interact(r, id, Sense::click());
    let t = ui.ctx().animate_bool_with_time(id, resp.hovered() || selected, 0.12);
    let bg = if selected {
        theme::SURFACE_HI
    } else {
        lerp_color(Color32::TRANSPARENT, Color32::from_white_alpha(10), t)
    };
    ui.painter().rect_filled(r, CornerRadius::same(8), bg);
    let fg = if selected { TEXT } else { lerp_color(TEXT_DIM, TEXT, t) };
    let ic_c = if selected { ACCENT } else { fg };
    if collapsed {
        w::icon_at(ui, r.center(), ic, 16.0, ic_c);
    } else {
        w::icon_at(ui, pos2(r.left() + 22.0, r.center().y), ic, 15.0, ic_c);
        w::text_at(ui, pos2(r.left() + 46.0, r.center().y), 0.5, label, if selected { theme::semibold(14.0) } else { theme::font(14.0) }, fg, r.width() - 56.0);
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if collapsed { resp.on_hover_text(label) } else { resp }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Scanner progress.
        let mut finished = None;
        while let Ok(m) = self.scan_rx.try_recv() {
            match m {
                ScanMsg::Progress { done, total } => self.scanning = Some((done, total)),
                ScanMsg::Finished { scanned, removed } => finished = Some((scanned, removed)),
            }
        }
        if let Some((scanned, removed)) = finished {
            self.scanning = None;
            let before = self.lib.tracks.len();
            self.reload_library();
            let after = self.lib.tracks.len();
            if scanned > 0 || removed > 0 {
                let added = after.saturating_sub(before);
                let msg = if added > 0 { format!("{added} new songs in your library") } else { "Library updated".into() };
                self.toast(ctx, msg);
            }
            if std::mem::take(&mut self.rescan_pending) {
                self.start_scan(ctx);
            }
        }

        // Hardware media keys work even when LUMA is in the background.
        while let Ok(k) = self.keys_rx.try_recv() {
            match k {
                MediaKey::PlayPause => self.pb.toggle(&self.lib),
                MediaKey::Next => self.pb.next(&self.lib, false),
                MediaKey::Prev => self.pb.prev(&self.lib),
                MediaKey::Stop => {
                    if self.pb.is_playing() {
                        self.pb.audio.pause();
                    }
                    self.pb.seek(Duration::ZERO);
                }
            }
        }

        // Track finished -> next (works while minimized too: the audio thread wakes us).
        if self.pb.audio.take_ended() {
            self.pb.next(&self.lib, true);
        }
        if let Some(after) = self.pb.audio.maintain() {
            ctx.request_repaint_after(after);
        }

        // Persist playback state when something meaningful changed, or every 15 s of playback.
        if self.pb.current() != self.last_saved_track
            || (self.pb.is_playing() && self.last_save.elapsed() > Duration::from_secs(15))
        {
            self.save_state();
        }

        // Window title follows the current song (visible in the taskbar).
        let cur = self.pb.current();
        if cur != self.last_title {
            self.last_title = cur;
            let title = match cur.and_then(|id| self.lib.track(id)) {
                Some(t) => format!("{} — {} · LUMA", t.title, t.artist),
                None => "LUMA".to_string(),
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.art.begin_frame(&ctx);
        self.shortcuts(&ctx);

        // Remember window geometry.
        ctx.input(|i| {
            let vp = i.viewport();
            if let Some(r) = vp.inner_rect {
                let max = vp.maximized.unwrap_or(false);
                if !max && vp.minimized != Some(true) {
                    self.window_size = Some((r.width(), r.height(), false));
                } else if let Some(ws) = &mut self.window_size {
                    ws.2 = max;
                }
            }
        });

        // Folders dropped onto the window.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for p in dropped {
            let dir = if p.is_dir() { Some(p) } else { p.parent().map(|x| x.to_path_buf()) };
            if let Some(d) = dir {
                self.add_folder_path(&ctx, &d);
            }
        }

        if self.search != self.search_applied {
            self.search_applied = self.search.clone();
            self.results = self.lib.search(&self.search);
        }

        let full = ui.max_rect();
        let width = full.width();
        let collapsed = width < 980.0;
        let sidebar_w = if collapsed { 72.0 } else { 248.0 };

        egui::Panel::bottom("player-bar")
            .exact_size(92.0)
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.player_bar(ui));

        egui::Panel::left("sidebar")
            .exact_size(sidebar_w)
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.sidebar(ui, collapsed));

        let mut content_rect = Rect::NOTHING;
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let rect = ui.max_rect();
            content_rect = rect;
            ui.painter().rect_filled(rect, 0.0, theme::BG);

            // Header tint from the current page's artwork.
            let tint = self.header_tint();
            if let Some(c) = tint {
                let g = Rect::from_min_size(rect.min, vec2(rect.width(), 380.0));
                w::vertical_gradient(ui.painter(), g, lerp_color(c, theme::BG, 0.25), theme::BG);
            }

            let top = Rect::from_min_size(rect.min, vec2(rect.width(), 68.0));
            self.top_bar(ui, top);

            let body = Rect::from_min_max(pos2(rect.left(), top.bottom()), rect.max);
            let now = ui.input(|i| i.time);
            let t = (((now - self.view_started) / 0.22) as f32).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            if t < 1.0 {
                ui.ctx().request_repaint();
            }
            let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
            body_ui.set_clip_rect(body);
            body_ui.multiply_opacity(ease);
            let offset = (1.0 - ease) * 10.0;
            if offset > 0.1 {
                body_ui.add_space(offset);
            }

            let ppp = ui.ctx().pixels_per_point();
            let mut cx = Cx {
                lib: &self.lib,
                art: &mut self.art,
                act: &mut self.actions,
                favs: &self.favs,
                fav_list: &self.fav_list,
                playlists: &self.playlists,
                folders: &self.folders,
                current: self.pb.current(),
                playing: self.pb.is_playing(),
                queue: &self.pb.queue,
                queue_index: self.pb.index,
                selected: &mut self.selected,
                ppp,
                scanning: self.scanning,
                logo: self.logo.id(),
            };
            views::show(
                &mut body_ui,
                &mut cx,
                &self.view,
                &self.search,
                &self.results,
                &mut self.search_show_all,
                &mut self.song_sort,
                &mut self.sorted_songs,
                &mut self.album_sort,
                &mut self.sorted_albums,
            );
        });

        self.dialogs(&ctx);
        self.toast_ui(&ctx, content_rect);
        self.apply_actions(&ctx);

        // While playing, refresh twice a second for the progress bar; idle otherwise.
        if self.pb.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    #[cfg(feature = "automation")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(a) = &mut self.automation {
            a.inject(ctx, raw);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_state();
    }
}

impl App {
    fn header_tint(&mut self) -> Option<Color32> {
        let album = match &self.view {
            View::Album(id) => Some(*id),
            View::Artist(name) => self.lib.artist(name).and_then(|a| a.art),
            View::Playlist(id) => self
                .playlists
                .iter()
                .find(|p| p.id == *id)
                .and_then(|p| p.tracks.iter().find_map(|t| self.lib.track(*t).map(|t| t.album_id)))
                .filter(|a| self.lib.has_art(*a)),
            View::Favorites => return Some(Color32::from_rgb(0x5A, 0x44, 0x12)),
            _ => None,
        }?;
        let c = self.art.color(album)?;
        // Darken + keep saturation so text stays readable.
        Some(lerp_color(c, Color32::BLACK, 0.35))
    }
}

pub fn read_window_state(conn: &Connection) -> Option<(f32, f32, bool)> {
    let s = db::get_state(conn, "window")?;
    let mut it = s.split(',');
    let w: f32 = it.next()?.parse().ok()?;
    let h: f32 = it.next()?.parse().ok()?;
    let max = it.next().map(|m| m == "1").unwrap_or(false);
    let ok = (600.0..=7680.0).contains(&w) && (400.0..=4320.0).contains(&h);
    ok.then_some((w, h, max))
}
