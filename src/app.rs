//! Application state for the main window: library, view selection, playback
//! snapshot, and the single command path. Rendering lives in `crate::ui`.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::list::{ListDelegate, ListItem, ListState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::library;
use crate::model::{AppCommand, PlaybackState, PlayerCommand, Track};
use crate::mpris::SharedState;

/// Which page the content area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryView {
    AllSongs,
    Albums,
    Artists,
}

impl LibraryView {
    pub fn title(self) -> &'static str {
        match self {
            LibraryView::AllSongs => "All Songs",
            LibraryView::Albums => "Albums",
            LibraryView::Artists => "Artists",
        }
    }
}

/// Sort order for the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Default,
    Title,
    Artist,
    Album,
    Duration,
}

impl SortKey {
    fn next(self) -> Self {
        match self {
            SortKey::Default => SortKey::Title,
            SortKey::Title => SortKey::Artist,
            SortKey::Artist => SortKey::Album,
            SortKey::Album => SortKey::Duration,
            SortKey::Duration => SortKey::Default,
        }
    }
}

/// One section of the list (a single section for All Songs, one per album or
/// artist in the grouped views).
pub struct Section {
    pub title: String,
    pub subtitle: String,
    pub items: Vec<usize>,
}

pub struct RootView {
    pub(crate) library: Vec<Track>,
    pub(crate) sections: Vec<Section>,
    pub(crate) view: LibraryView,
    pub(crate) sort: SortKey,
    pub(crate) query: String,
    pub(crate) favourites: Arc<HashSet<PathBuf>>,
    pub(crate) playback: PlaybackState,
    pub(crate) selected_index: Option<usize>,
    pub(crate) queue_open: bool,
    pub(crate) scanning: bool,
    pub(crate) music_dir: Option<PathBuf>,

    pub(crate) playlist: Entity<ListState<PlaylistDelegate>>,
    pub(crate) queue_list: Entity<ListState<QueueDelegate>>,
    pub(crate) search_input: Entity<InputState>,

    /// Fraction (0..1) under the pointer while the waveform is being dragged.
    pub(crate) seek_preview: Option<f32>,
    /// Fraction (0..1) under the pointer while merely hovering the waveform.
    pub(crate) wave_hover: Option<f32>,
    /// Window-space bounds of the waveform's bar area, filled by its canvas.
    pub(crate) wave_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,

    pub(crate) cover: Option<Arc<Image>>,
    pub(crate) cover_path: Option<PathBuf>,
    pub(crate) tray_state: Option<(String, bool)>,

    pub(crate) player_tx: Sender<PlayerCommand>,
    pub(crate) cmd_tx: Sender<AppCommand>,
    pub(crate) mpris_state: SharedState,
    pub(crate) tray: ksni::Handle<crate::tray::LiltTray>,

    _search_sub: Subscription,
}

impl RootView {
    pub fn new(
        player_tx: Sender<PlayerCommand>,
        cmd_tx: Sender<AppCommand>,
        mpris_state: SharedState,
        tray: ksni::Handle<crate::tray::LiltTray>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let music_dir = std::env::var_os("LILT_MUSIC_DIR")
            .map(PathBuf::from)
            .or_else(library::default_music_dir);

        let playlist =
            cx.new(|cx| ListState::new(PlaylistDelegate::new(cmd_tx.clone()), window, cx));
        let queue_list =
            cx.new(|cx| ListState::new(QueueDelegate::new(cmd_tx.clone()), window, cx));

        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let _search_sub = cx.subscribe(&search_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search_input.read(cx).value().to_string();
                this.rebuild_sections(cx);
            }
        });

        let mut this = Self {
            library: Vec::new(),
            sections: Vec::new(),
            view: LibraryView::AllSongs,
            sort: SortKey::Default,
            query: String::new(),
            favourites: Arc::new(HashSet::new()),
            playback: PlaybackState::default(),
            selected_index: None,
            queue_open: std::env::var_os("LILT_OPEN_QUEUE").is_some(),
            scanning: false,
            music_dir,
            playlist,
            queue_list,
            search_input,
            seek_preview: None,
            wave_hover: None,
            wave_bounds: Rc::new(Cell::new(None)),
            cover: None,
            cover_path: None,
            tray_state: None,
            player_tx,
            cmd_tx,
            mpris_state,
            tray,
            _search_sub,
        };

        if let Some(dir) = this.music_dir.clone() {
            this.start_scan(dir, cx);
        }
        this
    }

    // ---- library -------------------------------------------------------

    fn start_scan(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let tracks = cx
                .background_spawn(async move { library::scan_directory(&dir) })
                .await;
            this.update(cx, |this, cx| {
                let _ = this
                    .player_tx
                    .send(PlayerCommand::SetLibrary(tracks.clone()));
                this.library = tracks;
                this.scanning = false;
                this.rebuild_sections(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Recompute the visible sections from library + query + sort and push them
    /// into the list delegate.
    pub(crate) fn rebuild_sections(&mut self, cx: &mut Context<Self>) {
        let needle = self.query.trim().to_lowercase();
        let matches = |t: &Track| {
            needle.is_empty()
                || t.title.to_lowercase().contains(&needle)
                || t.artist.to_lowercase().contains(&needle)
                || t.album.to_lowercase().contains(&needle)
        };

        let mut indices: Vec<usize> = (0..self.library.len())
            .filter(|&i| matches(&self.library[i]))
            .collect();

        if self.sort != SortKey::Default {
            let lib = &self.library;
            indices.sort_by(|&a, &b| {
                let (a, b) = (&lib[a], &lib[b]);
                match self.sort {
                    SortKey::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                    SortKey::Artist => a.artist.to_lowercase().cmp(&b.artist.to_lowercase()),
                    SortKey::Album => a.album.to_lowercase().cmp(&b.album.to_lowercase()),
                    SortKey::Duration => a.duration.cmp(&b.duration),
                    SortKey::Default => std::cmp::Ordering::Equal,
                }
            });
        }

        let sections = match self.view {
            LibraryView::AllSongs => vec![Section {
                title: String::new(),
                subtitle: String::new(),
                items: indices,
            }],
            LibraryView::Albums => group(&self.library, &indices, |t| {
                let album = if t.album.is_empty() {
                    "Unknown album"
                } else {
                    &t.album
                };
                (album.to_string(), t.artist.clone())
            }),
            LibraryView::Artists => group(&self.library, &indices, |t| {
                let artist = if t.artist.is_empty() {
                    "Unknown artist"
                } else {
                    &t.artist
                };
                (artist.to_string(), String::new())
            }),
        };

        self.sections = sections;

        let tracks = Arc::new(self.library.clone());
        let sections = self
            .sections
            .iter()
            .map(|s| (s.title.clone(), s.subtitle.clone(), s.items.clone()))
            .collect::<Vec<_>>();
        let favourites = self.favourites.clone();
        self.playlist.update(cx, |state, cx| {
            let d = state.delegate_mut();
            d.tracks = tracks;
            d.sections = sections;
            d.favourites = favourites;
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn set_view(&mut self, view: LibraryView, cx: &mut Context<Self>) {
        if self.view != view {
            self.view = view;
            self.rebuild_sections(cx);
        }
    }

    pub(crate) fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        self.sort = self.sort.next();
        self.rebuild_sections(cx);
    }

    pub(crate) fn toggle_favourite(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.get(index) else {
            return;
        };
        let path = track.path.clone();
        let mut set = (*self.favourites).clone();
        if !set.remove(&path) {
            set.insert(path);
        }
        self.favourites = Arc::new(set);
        self.playlist.update(cx, |state, cx| {
            state.delegate_mut().favourites = self.favourites.clone();
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn play_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.get(index) else {
            return;
        };
        self.selected_index = Some(index);
        let queue = self.library.clone();
        let start = queue
            .iter()
            .position(|t| t.path == track.path)
            .unwrap_or(index);
        let _ = self.player_tx.send(PlayerCommand::LoadQueue {
            queue,
            start_index: start,
        });
        self.playlist.update(cx, |state, cx| {
            state.delegate_mut().selected = Some(index);
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn toggle_queue(&mut self, cx: &mut Context<Self>) {
        self.queue_open = !self.queue_open;
        if self.queue_open {
            let queue = self.playback.queue.clone();
            let current = self.playback.current.as_ref().map(|t| t.path.clone());
            self.queue_list.update(cx, |state, cx| {
                state.delegate_mut().set(queue, current);
                cx.notify();
            });
        }
        cx.notify();
    }

    // ---- commands ------------------------------------------------------

    pub fn dispatch(&mut self, cmd: AppCommand, cx: &mut Context<Self>) {
        match cmd {
            AppCommand::Play => {
                let _ = self.player_tx.send(PlayerCommand::Play);
            }
            AppCommand::Pause => {
                let _ = self.player_tx.send(PlayerCommand::Pause);
            }
            AppCommand::TogglePlay => {
                let _ = self.player_tx.send(PlayerCommand::Toggle);
            }
            AppCommand::Next => {
                let _ = self.player_tx.send(PlayerCommand::Next);
            }
            AppCommand::Prev => {
                let _ = self.player_tx.send(PlayerCommand::Prev);
            }
            AppCommand::Seek(pos) => {
                let _ = self.player_tx.send(PlayerCommand::Seek(pos));
            }
            AppCommand::SetVolume(v) => {
                let _ = self.player_tx.send(PlayerCommand::SetVolume(v));
            }
            AppCommand::ScanDirectory(dir) => {
                self.music_dir = Some(dir.clone());
                self.start_scan(dir, cx);
            }
            AppCommand::PlayTrack(index) => {
                self.play_index(index, cx);
            }
            AppCommand::EnqueueTrack(index) => {
                if let Some(track) = self.library.get(index).cloned() {
                    let _ = self.player_tx.send(PlayerCommand::Enqueue(track));
                }
            }
            AppCommand::PlayQueueIndex(index) => {
                let queue = self.playback.queue.as_ref().clone();
                if index < queue.len() {
                    let _ = self.player_tx.send(PlayerCommand::LoadQueue {
                        queue,
                        start_index: index,
                    });
                }
            }
            AppCommand::ToggleFavourite(index) => {
                self.toggle_favourite(index, cx);
            }
            AppCommand::ClearQueue => {
                let _ = self.player_tx.send(PlayerCommand::SetLibrary(Vec::new()));
                self.queue_list.update(cx, |state, cx| {
                    state.delegate_mut().set(Arc::new(Vec::new()), None);
                    cx.notify();
                });
            }
            AppCommand::SetShuffle(on) => {
                let _ = self.player_tx.send(PlayerCommand::SetShuffle(on));
            }
            AppCommand::SetColorScheme(dark) => {
                crate::ui::theme::apply(cx, dark);
                cx.notify();
            }
            AppCommand::Quit => {
                cx.quit();
            }
            AppCommand::ShowWindow | AppCommand::HideWindow | AppCommand::MinimizeWindow => {}
        }
    }

    pub fn apply_playback(&mut self, state: PlaybackState, cx: &mut Context<Self>) {
        if let Ok(mut shared) = self.mpris_state.lock() {
            *shared = state.clone();
        }

        let path = state.current.as_ref().map(|t| t.path.clone());
        if path != self.cover_path {
            self.cover = path.as_ref().and_then(|p| crate::ui::load_cover(p));
            self.cover_path = path;
        }

        let playing_ix = state
            .current
            .as_ref()
            .and_then(|track| self.library.iter().position(|t| t.path == track.path));
        let playing = state.status == crate::model::PlaybackStatus::Playing;
        let playing_path = state.current.as_ref().map(|t| t.path.clone());
        let moved = playing_ix != self.selected_index;
        if moved {
            self.selected_index = playing_ix;
        }
        self.playlist.update(cx, |list, cx| {
            let d = list.delegate_mut();
            if moved || d.playing != playing || d.playing_path != playing_path {
                if moved {
                    d.selected = playing_ix;
                }
                d.playing = playing;
                d.playing_path = playing_path;
                cx.notify();
            }
        });

        let title = match &state.current {
            Some(t) => format!(
                "{} — {}",
                t.title,
                if t.artist.is_empty() {
                    "Lilt"
                } else {
                    &t.artist
                }
            ),
            None => "Lilt".into(),
        };
        let playing = state.status == crate::model::PlaybackStatus::Playing;
        let tray_state = (title.clone(), playing);
        if self.tray_state.as_ref() != Some(&tray_state) {
            crate::tray::set_title(&self.tray, title);
            crate::tray::set_playing(&self.tray, state.status);
            crate::tray::set_has_track(&self.tray, state.current.is_some());
            self.tray_state = Some(tray_state);
        }

        if self.queue_open {
            let current = state.current.as_ref().map(|t| t.path.clone());
            let queue = state.queue.clone();
            self.queue_list.update(cx, |q, cx| {
                q.delegate_mut().set(queue, current);
                cx.notify();
            });
        }

        self.playback = state;
        cx.notify();
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::render(self, window, cx)
    }
}

fn group(
    library: &[Track],
    indices: &[usize],
    key: impl Fn(&Track) -> (String, String),
) -> Vec<Section> {
    let mut map: std::collections::BTreeMap<(String, String), Vec<usize>> =
        std::collections::BTreeMap::new();
    for &ix in indices {
        let (title, subtitle) = key(&library[ix]);
        map.entry((title, subtitle)).or_default().push(ix);
    }
    map.into_iter()
        .map(|((title, subtitle), items)| Section {
            title,
            subtitle,
            items,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Playlist delegate (virtualised music list)
// ---------------------------------------------------------------------------

pub struct PlaylistDelegate {
    pub tracks: Arc<Vec<Track>>,
    pub sections: Vec<(String, String, Vec<usize>)>,
    pub favourites: Arc<HashSet<PathBuf>>,
    pub selected: Option<usize>,
    /// Whether playback is currently Playing (drives the row EQ indicator).
    pub playing: bool,
    /// Path of the loaded track (drives which row shows the EQ indicator).
    pub playing_path: Option<PathBuf>,
    /// Library index of the hovered row (drives the row action button).
    pub hover_row: Option<usize>,
    pub show_extended: bool,
    /// Consecutive mouse-click count recorded by the row. A single click only
    /// selects; the list's confirm is ignored until a double click.
    pub mouse_clicks: usize,
    pub cmd_tx: Sender<AppCommand>,
    /// 40px row thumbnails, loaded lazily and capped.
    pub cover_cache: std::collections::HashMap<PathBuf, Option<Arc<Image>>>,
}

impl PlaylistDelegate {
    fn new(cmd_tx: Sender<AppCommand>) -> Self {
        Self {
            tracks: Arc::new(Vec::new()),
            sections: Vec::new(),
            favourites: Arc::new(HashSet::new()),
            selected: None,
            playing: false,
            playing_path: None,
            hover_row: None,
            show_extended: true,
            mouse_clicks: 0,
            cmd_tx,
            cover_cache: std::collections::HashMap::new(),
        }
    }
}

impl ListDelegate for PlaylistDelegate {
    type Item = ListItem;

    fn sections_count(&self, _cx: &App) -> usize {
        self.sections.len().max(1)
    }

    fn items_count(&self, section: usize, _cx: &App) -> usize {
        self.sections.get(section).map_or(0, |s| s.2.len())
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let lib_index = *self.sections.get(ix.section)?.2.get(ix.row)?;
        let track = self.tracks.get(lib_index)?.clone();
        Some(crate::ui::music_list::render_row(
            self, lib_index, ix.row, &track, window, cx,
        ))
    }

    fn render_section_header(
        &mut self,
        section: usize,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Option<impl IntoElement> {
        let s = self.sections.get(section)?;
        if s.0.is_empty() {
            return None::<AnyElement>;
        }
        let count = s.2.len();
        let subtitle = s.1.clone();
        Some(
            h_flex()
                .w_full()
                .h(px(34.))
                .px(px(crate::ui::theme::ROW_INSET))
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_semibold()
                        .text_color(crate::ui::theme::text())
                        .child(s.0.clone()),
                )
                .when(!subtitle.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(12.))
                            .text_color(crate::ui::theme::text_secondary())
                            .child(subtitle.clone()),
                    )
                })
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(crate::ui::theme::text_count())
                        .child(if count == 1 {
                            "1 song".to_string()
                        } else {
                            format!("{count} songs")
                        }),
                )
                .into_any_element(),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        if let Some(ix) = ix
            && let Some(&lib) = self.sections.get(ix.section).and_then(|s| s.2.get(ix.row))
        {
            self.selected = Some(lib);
        }
    }

    fn confirm(
        &mut self,
        _secondary: bool,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        // The list confirms on every click. Mouse single-clicks only select;
        // a double-click (or Enter from the keyboard) starts playback.
        let clicks = std::mem::take(&mut self.mouse_clicks);
        if clicks == 1 {
            return;
        }
        if let Some(ix) = self.selected {
            let _ = self.cmd_tx.send(AppCommand::PlayTrack(ix));
        }
    }
}

// ---------------------------------------------------------------------------
// Queue delegate (play-queue floating panel)
// ---------------------------------------------------------------------------

pub struct QueueDelegate {
    tracks: Arc<Vec<Track>>,
    pub current: Option<PathBuf>,
    selected_row: Option<usize>,
    cmd_tx: Sender<AppCommand>,
}

impl QueueDelegate {
    fn new(cmd_tx: Sender<AppCommand>) -> Self {
        Self {
            tracks: Arc::new(Vec::new()),
            current: None,
            selected_row: None,
            cmd_tx,
        }
    }

    pub fn set(&mut self, tracks: Arc<Vec<Track>>, current: Option<PathBuf>) {
        self.tracks = tracks;
        self.current = current;
    }
}

impl ListDelegate for QueueDelegate {
    type Item = ListItem;

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.tracks.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let track = self.tracks.get(ix.row)?;
        let is_current = self.current.as_ref() == Some(&track.path);
        let theme_text = crate::ui::theme::text();
        let theme_muted = crate::ui::theme::text_secondary();
        let accent = crate::ui::theme::accent();

        Some(
            ListItem::new(("queue", ix.row)).child(
                v_flex()
                    .w_full()
                    .px_3()
                    .py_1()
                    .gap_0p5()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(if is_current { accent } else { theme_text })
                            .child(track.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(theme_muted)
                            .child(track.artist.clone()),
                    ),
            ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        self.selected_row = ix.map(|p| p.row);
    }

    fn confirm(
        &mut self,
        _secondary: bool,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        // The queue list uses ListState's own selection; route the last
        // selected row through the command channel.
        if let Some(ix) = self.selected_row {
            let _ = self.cmd_tx.send(AppCommand::PlayQueueIndex(ix));
        }
    }
}
