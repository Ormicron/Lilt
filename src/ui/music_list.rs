//! Music content: page header (play all + title + count + sort), column header,
//! and the virtualised 56px rows (`AllMusicList.qml`, `AllMusicListView.qml`,
//! `AllMusicListDelegate.qml`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::list::{List, ListItem, ListState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{PlaylistDelegate, RootView};
use crate::model::{AppCommand, Track};
use crate::ui::theme;

pub fn render(root: &mut RootView, cx: &mut Context<RootView>) -> AnyElement {
    let song_count = root.library.len();
    let items_count = root.sections.iter().map(|s| s.items.len()).sum::<usize>();
    let show_extended = root.playlist.read(cx).delegate().show_extended;

    if root.library.is_empty() {
        return v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme::surface())
            .child(header(root, song_count, items_count, cx))
            .child(empty_page(root.scanning))
            .into_any_element();
    }

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme::surface())
        .child(header(root, song_count, items_count, cx))
        .child(column_header(show_extended))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .pb(px(theme::RESERVE_B))
                .child(
                    List::new(&root.playlist)
                        .scrollbar_visible(true)
                        .flex_1()
                        .min_h_0(),
                ),
        )
        .into_any_element()
}

/// deepin's default page for an empty library (`AllMusicDefaultPage.qml`).
fn empty_page(scanning: bool) -> impl IntoElement {
    v_flex()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .gap_3()
        .child(
            Icon::new(gpui_kit::assets::IconName::Music)
                .size_12()
                .text_color(theme::text_count()),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(theme::text_secondary())
                .child(if scanning {
                    "Scanning your music folder…"
                } else {
                    "No music yet — add files to ~/Music or rescan"
                }),
        )
}

fn header(
    root: &RootView,
    song_count: usize,
    items_count: usize,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let title = root.view.title();
    let count_label = if items_count == song_count {
        songs_label(song_count)
    } else {
        format!("{items_count} of {}", songs_label(song_count))
    };
    let sort_label = format!("Sort: {}", sort_name(root.sort));

    h_flex()
        .h(px(theme::LIST_HEADER_H))
        .w_full()
        .flex_shrink_0()
        .px(px(theme::ROW_INSET))
        .gap_3()
        .items_center()
        .child(
            Button::new("play-all")
                .ghost()
                .icon(gpui_kit::assets::IconName::Play)
                .w(px(28.))
                .h(px(28.))
                .disabled(items_count == 0)
                .tooltip("Play all")
                .on_click(cx.listener(|this, _, _window, cx| {
                    if !this.library.is_empty() {
                        this.play_index(0, cx);
                    }
                })),
        )
        .child(
            div()
                .text_size(px(17.))
                .font_semibold()
                .text_color(theme::text())
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme::text_count())
                .child(count_label),
        )
        .child(div().flex_1())
        .child(
            Button::new("sort")
                .ghost()
                .icon(gpui_kit::assets::IconName::ArrowUpDown)
                .tooltip(sort_label)
                .on_click(cx.listener(|this, _, _window, cx| this.cycle_sort(cx))),
        )
}

fn sort_name(sort: crate::app::SortKey) -> &'static str {
    use crate::app::SortKey::*;
    match sort {
        Default => "Default",
        Title => "Title",
        Artist => "Artist",
        Album => "Album",
        Duration => "Duration",
    }
}

fn songs_label(n: usize) -> String {
    if n == 1 {
        "1 song".into()
    } else {
        format!("{n} songs")
    }
}

fn column_header(show_extended: bool) -> impl IntoElement {
    fn label(text: &'static str, width: impl Into<Length> + Clone) -> Div {
        div()
            .w(width)
            .text_size(px(12.))
            .text_color(theme::text_count())
            .child(text)
    }

    let mut row = h_flex()
        .h(px(theme::COLUMN_HEADER_H))
        .w_full()
        .flex_shrink_0()
        .px(px(theme::ROW_INSET))
        .items_center()
        .child(label("", px(theme::LEADING_COL)))
        .child(label(
            "Title",
            Length::Definite(DefiniteLength::Fraction(1.0)),
        ));
    if show_extended {
        row = row
            .child(label("Artist", px(theme::EXTENDED_COL)))
            .child(label("Album", px(theme::EXTENDED_COL)));
    }
    row.child(label("Duration", px(theme::DURATION_COL)))
}

/// One 56px row, inset 20px with an 8px hover/selection surface.
pub fn render_row(
    delegate: &mut PlaylistDelegate,
    lib_index: usize,
    row: usize,
    track: &Track,
    _window: &mut Window,
    cx: &mut Context<ListState<PlaylistDelegate>>,
) -> ListItem {
    let is_current = delegate.selected == Some(lib_index);
    // The actually-playing row (distinct from a click-selected row).
    let is_playing_row = delegate.playing && delegate.playing_path.as_ref() == Some(&track.path);
    let hovered = delegate.hover_row == Some(lib_index);
    let favourite = delegate.favourites.contains(&track.path);
    let show_extended = delegate.show_extended;

    // No wash on the playing row; a light blue wash marks a click-selection.
    let base_bg = if is_current && !is_playing_row {
        theme::selected_bg()
    } else {
        theme::panel_bg()
    };

    let title_color = if is_playing_row {
        theme::accent()
    } else {
        theme::text()
    };

    let artwork = delegate.cover(&track.path);

    let leading = h_flex()
        .w(px(theme::LEADING_COL))
        .flex_shrink_0()
        .gap_2()
        .items_center()
        .child(if is_playing_row {
            eq_bars(lib_index, delegate.playing)
        } else {
            div()
                .text_size(px(12.))
                .text_color(theme::text_count())
                .child(format!("{:02}", row + 1))
                .into_any_element()
        })
        .child(
            div()
                .id(("fav", lib_index))
                .cursor_pointer()
                .on_click(cx.listener(move |state, _, _window, cx| {
                    let _ = state
                        .delegate()
                        .cmd_tx
                        .send(AppCommand::ToggleFavourite(lib_index));
                    cx.stop_propagation();
                }))
                .child(
                    Icon::new(gpui_kit::assets::IconName::Heart)
                        .size_4()
                        .text_color(if favourite {
                            theme::favourite()
                        } else {
                            theme::text_count()
                        }),
                ),
        );

    let title_cell = h_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .items_center()
        .child(match artwork {
            Some(image) => img(ImageSource::Image(image))
                .size(px(theme::COVER))
                .rounded(px(4.))
                .flex_shrink_0()
                .into_any_element(),
            None => div()
                .w(px(theme::COVER))
                .h(px(theme::COVER))
                .flex_shrink_0()
                .rounded(px(4.))
                .bg(hsla(0., 0., 0., 0.05))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(gpui_kit::assets::IconName::Music)
                        .size_4()
                        .text_color(theme::text_count()),
                )
                .into_any_element(),
        })
        .child(
            div()
                .truncate()
                .text_size(px(14.))
                .font_medium()
                .text_color(title_color)
                .child(track.title.clone()),
        );

    let artist = div()
        .w(px(theme::EXTENDED_COL))
        .flex_shrink_0()
        .truncate()
        .text_size(px(13.))
        .text_color(theme::text_secondary())
        .child(if track.artist.is_empty() {
            "Unknown".to_string()
        } else {
            track.artist.clone()
        });

    let album = div()
        .w(px(theme::EXTENDED_COL))
        .flex_shrink_0()
        .truncate()
        .text_size(px(13.))
        .text_color(theme::text_secondary())
        .child(if track.album.is_empty() {
            "Unknown".to_string()
        } else {
            track.album.clone()
        });

    let duration = div()
        .w(px(theme::DURATION_COL))
        .flex_shrink_0()
        .text_size(px(13.))
        .text_color(theme::text_secondary())
        .child(crate::ui::format_duration(track.duration));

    // Trailing zone: on hover the duration cross-swaps for the row action
    // (same 102px slot, so the layout never jumps).
    let trailing: AnyElement = if hovered {
        h_flex()
            .w(px(theme::DURATION_COL))
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                div()
                    .id(("add-queue", lib_index))
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(theme::text_secondary())
                    .hover(|style| style.bg(theme::hover_bg()).text_color(theme::text()))
                    .on_click(cx.listener(move |state, _, _window, cx| {
                        let _ = state
                            .delegate()
                            .cmd_tx
                            .send(AppCommand::EnqueueTrack(lib_index));
                        cx.stop_propagation();
                    }))
                    .child(Icon::new(gpui_kit::assets::IconName::Plus).size(px(14.))),
            )
            .into_any_element()
    } else {
        duration.into_any_element()
    };

    let inner = h_flex()
        .id(("row", lib_index))
        .w_full()
        .h(px(theme::ROW_H))
        .px(px(10.))
        .gap_3()
        .items_center()
        .rounded(px(6.))
        .bg(base_bg)
        .hover(|style| style.bg(theme::hover_bg()))
        .on_hover(cx.listener(move |state, hovered: &bool, _window, cx| {
            let d = state.delegate_mut();
            if *hovered {
                d.hover_row = Some(lib_index);
            } else if d.hover_row == Some(lib_index) {
                d.hover_row = None;
            } else {
                return;
            }
            cx.notify();
        }))
        .child(leading)
        .child(title_cell)
        .when(show_extended, |this| this.child(artist).child(album))
        .child(trailing);

    ListItem::new(("track", lib_index))
        .on_click(cx.listener(|state, event: &ClickEvent, _window, _cx| {
            state.delegate_mut().mouse_clicks = event.click_count();
        }))
        .child(div().w_full().px(px(theme::ROW_INSET - 10.)).child(inner))
}

/// The playing-row indicator: three 3px accent bars in place of the index
/// number. They bounce while playing and freeze while paused.
fn eq_bars(lib_index: usize, playing: bool) -> AnyElement {
    let base = [7., 11., 15.];
    let build = move |row: Div, phase: f32| {
        let mut row = row;
        for (i, h) in base.iter().enumerate() {
            let height = if playing {
                h + (phase * std::f32::consts::TAU + i as f32 * 0.9).sin() * 3.5
            } else {
                h * 0.6
            };
            row = row.child(
                div()
                    .w(px(3.))
                    .h(px(height.max(3.)))
                    .rounded(px(1.5))
                    .bg(theme::accent()),
            );
        }
        row
    };
    let row = v_flex().h(px(16.)).items_end().gap(px(2.));
    if playing {
        row.with_animation(
            ("eq", lib_index),
            Animation::new(Duration::from_millis(800))
                .repeat()
                .with_max_fps(20.),
            build,
        )
        .into_any_element()
    } else {
        build(row, 0.).into_any_element()
    }
}

/// Small bounded cover cache: rows are 40px thumbnails and only visible rows
/// render, so caching the compressed bytes is both cheap and enough.
impl PlaylistDelegate {
    pub fn cover(&mut self, path: &PathBuf) -> Option<Arc<Image>> {
        if let Some(hit) = self.cover_cache.get(path) {
            return hit.clone();
        }
        if self.cover_cache.len() > 160 {
            self.cover_cache.clear();
        }
        let loaded = crate::ui::load_cover(path);
        self.cover_cache.insert(path.clone(), loaded.clone());
        loaded
    }
}
