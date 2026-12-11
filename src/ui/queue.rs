//! 320px play-queue panel pinned to the right (`CurrentPlayList.qml`).

use gpui_kit::component::list::List;
use gpui_kit::component::*;
use gpui_kit::*;

use crate::app::RootView;
use crate::model::AppCommand;
use crate::ui::theme;

pub fn render(root: &mut RootView, cx: &mut Context<RootView>) -> impl IntoElement {
    let count = root.playback.queue.len();

    v_flex()
        .absolute()
        .right(px(theme::PLAYER_MARGIN_X))
        .top(px(theme::CONTENT_GAP))
        .bottom(px(theme::RESERVE_B))
        .w(px(theme::QUEUE_W))
        .rounded(px(theme::PANEL_RADIUS))
        .bg(theme::float_bg())
        .border_1()
        .border_color(theme::hairline())
        .shadow(theme::shadow_float())
        .overflow_hidden()
        .child(
            v_flex()
                .w_full()
                .pt(px(10.))
                .px(px(10.))
                .gap_1()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_semibold()
                        .text_color(theme::text())
                        .child("Play queue"),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::text_count())
                                .child(if count == 1 {
                                    "1 song".to_string()
                                } else {
                                    format!("{count} songs")
                                }),
                        )
                        .child(
                            div()
                                .id("queue-empty")
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(theme::text_secondary())
                                .hover(|style| style.text_color(theme::accent()))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    let _ = this.cmd_tx.send(AppCommand::ClearQueue);
                                    cx.notify();
                                }))
                                .child("Empty"),
                        ),
                ),
        )
        .child(
            div().flex_1().min_h_0().w_full().pt(px(4.)).child(
                List::new(&root.queue_list)
                    .scrollbar_visible(false)
                    .flex_1()
                    .min_h_0(),
            ),
        )
}
