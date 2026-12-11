//! 220px library sidebar: "Library" (Albums / Artists / All Songs) and
//! "Playlists" (play queue), mirroring `MusicBaselistview.qml`.
//!
//! No right divider: the sidebar shows the window base colour while the
//! content area is white. Selection is a solid `#007AFF` capsule with a soft
//! blue glow; hover is a plain 8px-rounded grey wash.

use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{LibraryView, RootView};
use crate::ui::theme;

const ITEM_W: f32 = 188.;
const ITEM_H: f32 = 36.;

pub fn render(root: &RootView, cx: &mut Context<RootView>) -> impl IntoElement {
    let open_queue = root.queue_open;

    v_flex()
        .w(px(theme::SIDEBAR_W))
        .flex_shrink_0()
        .h_full()
        .pt(px(15.))
        .gap(px(28.))
        // Transparent: the window base colour (#F5F6F8) shows through.
        .child(
            v_flex()
                .w_full()
                .gap_1()
                .child(section_label("Library"))
                .child(item(
                    "view-albums",
                    gpui_kit::assets::IconName::Disc3,
                    "Albums",
                    root.view == LibraryView::Albums,
                    cx,
                    |this, cx| this.set_view(LibraryView::Albums, cx),
                ))
                .child(item(
                    "view-artists",
                    gpui_kit::assets::IconName::Mic,
                    "Artists",
                    root.view == LibraryView::Artists,
                    cx,
                    |this, cx| this.set_view(LibraryView::Artists, cx),
                ))
                .child(item(
                    "view-all",
                    gpui_kit::assets::IconName::Music,
                    "All Songs",
                    root.view == LibraryView::AllSongs,
                    cx,
                    |this, cx| this.set_view(LibraryView::AllSongs, cx),
                )),
        )
        .child(
            v_flex()
                .w_full()
                .gap_1()
                .child(section_label("Playlists"))
                .child(item(
                    "view-queue",
                    gpui_kit::assets::IconName::ListMusic,
                    "Play queue",
                    open_queue,
                    cx,
                    |this, cx| this.toggle_queue(cx),
                )),
        )
}

fn section_label(title: &'static str) -> impl IntoElement {
    div()
        .w_full()
        .px(px(20.))
        .pb(px(6.))
        .text_size(px(12.))
        .text_color(theme::text_count())
        .child(title)
}

fn item(
    id: &'static str,
    icon: gpui_kit::assets::IconName,
    label: &'static str,
    active: bool,
    cx: &mut Context<RootView>,
    on_click: impl Fn(&mut RootView, &mut Context<RootView>) + 'static,
) -> impl IntoElement {
    // Selected: solid accent capsule, white content, blue glow.
    // Unselected: grey content, light grey rounded hover wash.
    let fg = if active {
        hsla(0., 0., 1., 1.)
    } else {
        theme::text_secondary()
    };

    h_flex()
        .id(id)
        .w(px(ITEM_W))
        .h(px(ITEM_H))
        .ml(px(16.))
        .px(px(12.))
        .gap(px(8.))
        .items_center()
        .rounded(px(if active { ITEM_H / 2. } else { 8. }))
        .when(active, |this| {
            this.bg(theme::accent()).shadow(theme::shadow_glow())
        })
        .hover(|style| {
            if active {
                style
            } else {
                style.bg(theme::hover_bg())
            }
        })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _window, cx| on_click(this, cx)))
        .child(Icon::new(icon).size(px(18.)).text_color(fg))
        .child(
            div()
                .text_size(px(14.))
                .font_medium()
                .text_color(fg)
                .child(label),
        )
}
