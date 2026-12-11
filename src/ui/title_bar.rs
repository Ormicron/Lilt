//! 50px title bar: app icon, centred search field, add-music button and window
//! controls. Matches `WindowTitlebar.qml` minus the page-history arrows.

use std::sync::{Arc, OnceLock};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::*;

use crate::app::RootView;
use crate::ui::theme;

static LOGO: OnceLock<Arc<Image>> = OnceLock::new();

pub fn render(
    root: &mut RootView,
    _window: &mut Window,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let text = theme::text_secondary();

    h_flex()
        .h(px(theme::TITLEBAR_H))
        .w_full()
        .flex_shrink_0()
        .px(px(10.))
        .items_center()
        .gap_2()
        // Dragging the empty parts of the title bar moves the window.
        .on_mouse_down(MouseButton::Left, |_, window, _| {
            window.start_window_move();
        })
        .child(
            img(ImageSource::Image(
                LOGO.get_or_init(|| {
                    Arc::new(Image::from_bytes(
                        ImageFormat::Svg,
                        include_bytes!("../../logo.svg").to_vec(),
                    ))
                })
                .clone(),
            ))
            .size(px(24.))
            .flex_shrink_0(),
        )
        .child(
            h_flex().flex_1().min_w_0().justify_center().child(
                // Only the 300px field swallows the press; the empty
                // title-bar space around it must reach the window-move
                // handler above, or the window cannot be dragged.
                h_flex()
                    .w(px(300.))
                    .on_mouse_down(MouseButton::Left, block_drag)
                    .child(
                        Input::new(&root.search_input)
                            .cleanable(true)
                            .prefix(Icon::new(gpui_kit::assets::IconName::Search).text_color(text))
                            .w(px(300.))
                            .h(px(32.))
                            .rounded(px(8.))
                            .bg(theme::surface())
                            .border_1()
                            .border_color(theme::control_border()),
                    ),
            ),
        )
        .child(
            Button::new("add-music")
                .ghost()
                .icon(gpui_kit::assets::IconName::Plus)
                .tooltip("Rescan music folder")
                .on_mouse_down(MouseButton::Left, block_drag)
                .on_click(cx.listener(|this, _, _window, cx| {
                    if let Some(dir) = this.music_dir.clone() {
                        let _ = this
                            .cmd_tx
                            .send(crate::model::AppCommand::ScanDirectory(dir));
                    }
                    cx.notify();
                })),
        )
        .child(
            h_flex()
                .gap_1()
                .child(
                    Button::new("win-min")
                        .ghost()
                        .icon(gpui_kit::assets::IconName::Minus)
                        .w(px(theme::BUTTON))
                        .h(px(theme::BUTTON))
                        .on_mouse_down(MouseButton::Left, block_drag)
                        .on_click(cx.listener(|this, _, _window, _cx| {
                            // Routed through the app so the tray knows the
                            // window is no longer shown.
                            let _ = this.cmd_tx.send(crate::model::AppCommand::MinimizeWindow);
                        })),
                )
                .child(control_button(
                    "win-max",
                    gpui_kit::assets::IconName::Square,
                    |window, _cx| window.zoom_window(),
                ))
                .child(control_button(
                    "win-close",
                    gpui_kit::assets::IconName::X,
                    |window, _cx| {
                        // Close means hide to tray: the window is destroyed and
                        // re-opened from the tray, so no taskbar entry remains.
                        window.remove_window();
                    },
                )),
        )
}

/// Swallow the press so the title bar's window-move handler does not start a
/// compositor drag; without this a control needs a second click to activate.
fn block_drag(_: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    window.prevent_default();
    cx.stop_propagation();
}

fn control_button(
    id: &'static str,
    icon: gpui_kit::assets::IconName,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    Button::new(id)
        .ghost()
        .icon(icon)
        .w(px(theme::BUTTON))
        .h(px(theme::BUTTON))
        .on_mouse_down(MouseButton::Left, block_drag)
        .on_click(move |_, window, cx| on_click(window, cx))
}
