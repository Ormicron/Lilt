//! deepin-music style shell: title bar, library sidebar, music list, floating
//! toolbar and play-queue panel. Geometry and colours live in [`theme`].

pub mod music_list;
pub mod queue;
pub mod sidebar;
pub mod theme;
pub mod title_bar;
pub mod toolbar;

use std::path::Path;
use std::sync::Arc;

use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::RootView;

/// Load a track's cover once (embedded art first, then a folder image).
pub fn load_cover(path: &Path) -> Option<Arc<Image>> {
    let bytes =
        crate::metadata::embedded_cover(path).or_else(|| crate::metadata::folder_cover(path))?;
    let format = crate::metadata::image_format(&bytes);
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

pub fn format_duration(d: std::time::Duration) -> String {
    let total = d.as_secs();
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn render(
    root: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let width = window.viewport_size().width;
    let window_radius = if window.is_maximized() {
        px(0.)
    } else {
        px(theme::WINDOW_RADIUS)
    };
    let show_sidebar = width > px(600.);
    let content_width = if show_sidebar {
        width - px(theme::SIDEBAR_W)
    } else {
        width
    };
    let show_extended = content_width > px(500.);

    // Responsive column visibility, matching MusicContentWindow.qml.
    root.playlist.update(cx, |state, _cx| {
        state.delegate_mut().show_extended = show_extended;
    });

    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .rounded(window_radius)
        .bg(theme::bg())
        .text_color(theme::text())
        .child(
            v_flex()
                .size_full()
                .child(title_bar::render(root, window, cx))
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .when(show_sidebar, |this| this.child(sidebar::render(root, cx)))
                        .child(music_list::render(root, cx)),
                ),
        )
        .child(toolbar::render(root, window, cx))
        .when(root.queue_open, |this| this.child(queue::render(root, cx)))
}
