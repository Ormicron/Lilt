//! Full-width bottom player bar: circular cover and now-playing info on the
//! left, transport + interactive waveform seeker in the centre, mute and play
//! queue on the right.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::RootView;
use crate::model::{PlaybackStatus, PlayerCommand, RepeatMode};
use crate::ui::{format_duration, theme};

/// Height of the waveform seek area (not the bars themselves).
const WAVE_H: f32 = 32.;
/// Raise the waveform strip so the tallest bars are centred in the player bar
/// rather than hanging off the bottom edge.
const WAVE_LIFT: f32 = 4.;
/// Fixed bar width; the pitch is `BAR_W + BAR_GAP` (3px bar, 3px gap).
const BAR_W: f32 = 3.;
const BAR_GAP: f32 = 3.;
const BAR_MIN: f32 = 6.;
const BAR_MAX: f32 = 24.;
const BAR_COUNT_MIN: usize = 32;
const BAR_COUNT_MAX: usize = 240;

pub fn render(
    root: &mut RootView,
    _window: &mut Window,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let playing = root.playback.status == PlaybackStatus::Playing;
    let track = root.playback.current.clone();
    let favourite = track
        .as_ref()
        .map(|t| root.favourites.contains(&t.path))
        .unwrap_or(false);
    let current_index = root.selected_index;
    let shuffle = root.playback.shuffle;
    let repeat_one = root.playback.repeat == RepeatMode::One;
    let progress = root.seek_preview.unwrap_or_else(|| playback_progress(root));
    let has_track = track.is_some();

    h_flex()
        .absolute()
        // Floating panel: inset from the window edges, above the list.
        .left(px(theme::PLAYER_MARGIN_X))
        .right(px(theme::PLAYER_MARGIN_X))
        .bottom(px(theme::PLAYER_MARGIN_B))
        .h(px(theme::PLAYER_H))
        .px(px(16.))
        .gap(px(16.))
        .items_center()
        .justify_between()
        .rounded(px(theme::PANEL_RADIUS))
        .bg(theme::float_bg())
        .border_1()
        .border_color(theme::hairline())
        .shadow(theme::shadow_float())
        .child(now_playing(root, &track, favourite, current_index, cx))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(16.))
                .child(controls(playing, has_track, shuffle, repeat_one, cx))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(WAVE_H))
                                .relative()
                                .top(px(-WAVE_LIFT))
                                .child(waveform(root, progress, playing, cx)),
                        )
                        .child(time_display(root)),
                ),
        )
        .child(output_controls(root, cx))
}

/// Cover, title/artist stack and the favourite toggle.
fn now_playing(
    root: &RootView,
    track: &Option<crate::model::Track>,
    favourite: bool,
    current_index: Option<usize>,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let title = track
        .as_ref()
        .map(|t| t.title.clone())
        .unwrap_or_else(|| "Nothing playing".into());
    let artist = track
        .as_ref()
        .map(|t| {
            if t.artist.is_empty() {
                "Unknown artist".to_string()
            } else {
                t.artist.clone()
            }
        })
        .unwrap_or_else(|| "No track selected".into());
    let muted = track.is_none();

    h_flex()
        .w(px(260.))
        .flex_shrink_0()
        .gap(px(12.))
        .items_center()
        .child(cover(root))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .font_semibold()
                        .text_color(if muted {
                            theme::text_count()
                        } else {
                            theme::text()
                        })
                        .child(title),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme::text_secondary())
                        .child(artist),
                ),
        )
        .child(
            Button::new("like")
                .ghost()
                .icon(gpui_kit::assets::IconName::Heart)
                .text_color(if favourite {
                    theme::favourite()
                } else {
                    theme::text_secondary()
                })
                .rounded(px(15.))
                .w(px(30.))
                .h(px(30.))
                .disabled(current_index.is_none())
                .tooltip(if favourite {
                    "Remove favourite"
                } else {
                    "Favourite"
                })
                .on_click(cx.listener(move |this, _, _window, cx| {
                    if let Some(ix) = current_index {
                        this.toggle_favourite(ix, cx);
                    }
                })),
        )
}

/// Rounded-square cover; the playing feel comes from the spectrum, not a ring.
fn cover(root: &RootView) -> impl IntoElement {
    div()
        .size(px(theme::TB_COVER))
        .flex_shrink_0()
        .rounded(px(10.))
        .overflow_hidden()
        .when_some(root.cover.clone(), |this, image| {
            this.child(
                img(ImageSource::Image(image))
                    .size_full()
                    .rounded(px(theme::TB_COVER / 2.))
                    .object_fit(ObjectFit::Cover),
            )
        })
        .when(root.cover.is_none(), |this| {
            this.bg(theme::hover_bg())
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(gpui_kit::assets::IconName::Music)
                        .size(px(22.))
                        .text_color(theme::text_count()),
                )
        })
}

/// Previous / play-pause / next / shuffle / loop, left-aligned in the centre
/// zone.
fn controls(
    playing: bool,
    has_track: bool,
    shuffle: bool,
    repeat_one: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    h_flex()
        .h(px(38.))
        .flex_shrink_0()
        .items_center()
        .gap(px(8.))
        .child(transport(
            "prev",
            gpui_kit::assets::IconName::SkipBack,
            "Previous",
            PlayerCommand::Prev,
            has_track,
            cx,
        ))
        .child(
            // The wrapper supplies the solid disc, its shadow and the dark-mode
            // hairline; Button's custom variant is intentionally translucent,
            // which is invisible over black.
            div()
                .size(px(theme::PLAY_BUTTON))
                .flex_shrink_0()
                .rounded(px(theme::PLAY_BUTTON / 2.))
                .bg(if has_track {
                    theme::play_bg()
                } else {
                    theme::hover_bg()
                })
                .shadow(theme::shadow_disc())
                .when(theme::is_dark(), |this| {
                    this.border_1().border_color(hsla(0., 0., 1., 0.15))
                })
                .child(
                    Button::new("play")
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .color(theme::play_bg())
                                .foreground(theme::play_fg())
                                .hover(rgb(0x2a2a2a).into())
                                .active(hsla(0., 0., 0.04, 1.)),
                        )
                        .rounded(px(theme::PLAY_BUTTON / 2.))
                        .icon(if playing {
                            gpui_kit::assets::IconName::Pause
                        } else {
                            gpui_kit::assets::IconName::Play
                        })
                        .w(px(theme::PLAY_BUTTON))
                        .h(px(theme::PLAY_BUTTON))
                        .disabled(!has_track)
                        .tooltip(if playing { "Pause" } else { "Play" })
                        .on_click(cx.listener(|this, _, _window, _cx| {
                            let _ = this.player_tx.send(PlayerCommand::Toggle);
                        })),
                ),
        )
        .child(transport(
            "next",
            gpui_kit::assets::IconName::SkipForward,
            "Next",
            PlayerCommand::Next,
            has_track,
            cx,
        ))
        .child(
            // Random order vs. queue order for Next (and end-of-track).
            Button::new("shuffle")
                .ghost()
                .icon(gpui_kit::assets::IconName::Shuffle)
                .text_color(if shuffle {
                    theme::accent()
                } else {
                    theme::text_secondary()
                })
                .rounded(px(17.))
                .w(px(34.))
                .h(px(34.))
                .tooltip(if shuffle {
                    "Shuffle on — random next"
                } else {
                    "Shuffle off — next in order"
                })
                .on_click(cx.listener(|this, _, _window, _cx| {
                    let _ = this.player_tx.send(PlayerCommand::ToggleShuffle);
                })),
        )
        .child(
            Button::new("loop")
                .ghost()
                .icon(if repeat_one {
                    gpui_kit::assets::IconName::Repeat1
                } else {
                    gpui_kit::assets::IconName::Repeat
                })
                .text_color(if repeat_one {
                    theme::accent()
                } else {
                    theme::text_secondary()
                })
                .rounded(px(17.))
                .w(px(34.))
                .h(px(34.))
                .tooltip(if repeat_one {
                    "Repeat one"
                } else {
                    "Repeat all"
                })
                .on_click(cx.listener(|this, _, _window, _cx| {
                    let _ = this.player_tx.send(PlayerCommand::ToggleRepeat);
                })),
        )
}

/// "2:13 / 3:34": current time is stronger, total time is muted.
fn time_display(root: &RootView) -> impl IntoElement {
    let duration = root.playback.duration;
    let shown = match root.seek_preview {
        Some(fraction) => Duration::from_secs_f32(duration.as_secs_f32() * fraction),
        None => root.playback.position,
    };
    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.))
        .child(time_text(format_duration(shown), theme::text()))
        .child(time_text("/".into(), theme::text_count()))
        .child(time_text(format_duration(duration), theme::text_count()))
}

fn time_text(text: String, color: Hsla) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .text_size(px(12.))
        .text_color(color)
        .child(text)
}

/// The interactive waveform. Each bar is split at the exact playback pixel:
/// blue on the left, grey on the right, with a capsule-shaped cut.
fn waveform(
    root: &RootView,
    progress: f32,
    playing: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let bounds = root.wave_bounds.clone();
    let width = root
        .wave_bounds
        .get()
        .map(|b| b.size.width / px(1.))
        .unwrap_or(520.);
    let count = bar_count(width);
    let bar_w = bar_width(width, count);
    let hover = root.wave_hover.map(|f| bar_index(f, width, count, bar_w));
    let duration = root.playback.duration;
    let seekable = !duration.is_zero();
    let tip = if seekable {
        root.seek_preview.or(root.wave_hover)
    } else {
        None
    };

    let style = WaveStyle {
        width,
        count,
        bar_w,
        progress: progress.clamp(0., 1.),
        hover,
        playing,
        violet: theme::wave_violet(),
        blue_dark: theme::wave_blue_start(),
        blue_light: theme::wave_blue_end(),
        idle: theme::wave_idle(),
    };
    let bars = h_flex().size_full().items_end().gap(px(BAR_GAP));
    let bars = if playing {
        bars.with_animation(
            "waveform-bars",
            Animation::new(Duration::from_secs(4))
                .repeat()
                .with_max_fps(20.),
            move |row, phase| build_bars(row, phase, style),
        )
        .into_any_element()
    } else {
        build_bars(bars, 0.0, style).into_any_element()
    };

    div()
        .id("waveform-seek")
        .relative()
        .size_full()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                if this.playback.duration.is_zero() || !inside_wave(this, event.position) {
                    return;
                }
                let Some(fraction) = fraction_at(this, event.position.x) else {
                    return;
                };
                this.wave_hover = Some(fraction);
                this.seek_preview = Some(fraction);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
            if this.playback.duration.is_zero() {
                return;
            }
            let Some(fraction) = fraction_at(this, event.position.x) else {
                return;
            };
            if event.pressed_button == Some(MouseButton::Left) && this.seek_preview.is_some() {
                this.wave_hover = Some(fraction);
                this.seek_preview = Some(fraction);
            } else if inside_wave(this, event.position) {
                this.wave_hover = Some(fraction);
            } else if this.wave_hover.is_some() {
                // Hover can outlive the pointer when a drag ends elsewhere.
                this.wave_hover = None;
            }
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, _window, cx| {
                let Some(fraction) = fraction_at(this, event.position.x) else {
                    return;
                };
                this.wave_hover = Some(fraction);
                if this.seek_preview.take().is_some() {
                    seek_to(this, fraction);
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, _window, cx| {
                // This fires for every release outside the bars; only finish a
                // scrub that actually started on the waveform.
                if this.seek_preview.is_none() {
                    return;
                }
                let Some(fraction) = fraction_at(this, event.position.x) else {
                    return;
                };
                // The pointer is outside the bars, so no hover tooltip should
                // survive the release.
                this.wave_hover = None;
                this.seek_preview = None;
                seek_to(this, fraction);
                cx.notify();
            }),
        )
        .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
            if !hovered && this.seek_preview.is_none() && this.wave_hover.is_some() {
                this.wave_hover = None;
                cx.notify();
            }
        }))
        // Records the bar area in window coordinates for pointer -> time math.
        .child(
            canvas(
                move |bar_bounds, _window, _cx| bounds.set(Some(bar_bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.)),
        )
        .child(bars)
        .when_some(tip, |this, fraction| {
            this.child(tooltip(fraction, duration))
        })
        .when(root.seek_preview.is_some(), |this| {
            this.child(drag_line(progress))
        })
}

#[derive(Clone, Copy)]
struct WaveStyle {
    width: f32,
    count: usize,
    bar_w: f32,
    progress: f32,
    hover: Option<usize>,
    playing: bool,
    violet: Hsla,
    blue_dark: Hsla,
    blue_light: Hsla,
    idle: Hsla,
}

fn build_bars<E: ParentElement>(mut row: E, phase: f32, style: WaveStyle) -> E {
    let boundary_x = style.progress * style.width;
    let edge = bar_index(style.progress, style.width, style.count, style.bar_w);
    // Sweep the full gradient across the *played span*, not the whole strip:
    // at 10% progress the lit bars still show the entire deep-blue→cyan ramp,
    // and the playhead tip stays the brightest cyan.
    let span = (edge.max(1)) as f32;

    for i in 0..style.count {
        // Exact fill of this bar against the playback pixel. A bar that the
        // boundary crosses is split instead of switched wholesale, so the cut
        // can land anywhere on the waveform.
        let fill = bar_fill(i, boundary_x, style.bar_w);
        let mut height = base_height(i, style.count);

        if style.playing {
            if fill > 0.0 {
                height += (phase * std::f32::consts::TAU * 2.0 + i as f32 * 0.53).sin() * 1.2;
            }
            if i == edge || i + 1 == edge {
                height += (phase * std::f32::consts::TAU * 5.0 + i as f32 * 0.7)
                    .sin()
                    .abs()
                    * 3.0;
            }
        }
        if style.hover == Some(i) {
            height += 4.0;
        }
        height = height.clamp(BAR_MIN, BAR_MAX + 4.0);

        let t = if style.count > 1 {
            (i as f32 / span).min(1.0)
        } else {
            0.5
        };
        // Three-stop sweep across the played span: violet → deep blue →
        // light blue; the playhead tip stays the lightest blue.
        let fill_color = if t < 0.5 {
            style.blue_dark.mix(style.violet, 1.0 - t * 2.0)
        } else {
            style.blue_dark.mix(style.blue_light, (t - 0.5) * 2.0)
        };

        let cap = px(style.bar_w / 2.);
        let mut bar = div()
            .relative()
            .w(px(style.bar_w))
            .flex_shrink_0()
            .h(px(height))
            .rounded(cap)
            .bg(style.idle);
        if fill > 0.0 {
            let mut fill_el = div()
                .absolute()
                .top(px(0.))
                .bottom(px(0.))
                .left(px(0.))
                .w(relative(fill))
                .bg(fill_color);
            // A full bar is a capsule; a split bar keeps its left cap and ends
            // in a straight vertical cut, which is the progress boundary.
            fill_el = if fill >= 0.999 {
                fill_el.rounded(cap)
            } else {
                fill_el.rounded_tl(cap).rounded_bl(cap)
            };
            bar = bar.child(fill_el);
        }
        row = row.child(bar);
    }
    row
}

/// Height envelope: low at the edges, tallest around the middle, with a
/// deterministic per-bar ripple so the silhouette looks like audio, not noise.
fn base_height(i: usize, count: usize) -> f32 {
    let x = if count > 1 {
        i as f32 / (count - 1) as f32
    } else {
        0.5
    };
    let envelope = (std::f32::consts::PI * x).sin().max(0.0).powf(0.75);

    let mut noise = (i as u32).wrapping_mul(0x9e37_79b1);
    noise ^= noise >> 16;
    noise = noise.wrapping_mul(0x7feb_352d);
    noise ^= noise >> 15;
    let noise = (noise & 0xffff) as f32 / 65535.0;
    let ripple = 0.5 + 0.5 * (x * std::f32::consts::PI * 11.0).sin().abs();
    let body = 0.55 + 0.45 * (0.55 * noise + 0.45 * ripple);

    BAR_MIN + (BAR_MAX - BAR_MIN) * envelope * body
}

fn tooltip(fraction: f32, duration: Duration) -> impl IntoElement {
    let total = (duration.as_secs_f32() * fraction) as u64;
    let label = format!("{:02}:{:02}", total / 60, total % 60);
    div()
        .absolute()
        .left(relative(fraction.clamp(0.06, 0.94)))
        .ml(px(-24.))
        // Sit in the empty strip above the bars, so the hovered bar's lift
        // stays visible and the waveform/controls are not covered.
        .top(px(-8.))
        .h(px(20.))
        .w(px(48.))
        .rounded(px(5.))
        .bg(rgb(0x1c1c1e))
        .border_1()
        .border_color(hsla(0., 0., 1., 0.14))
        .text_color(rgb(0xffffff))
        .text_size(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .shadow_sm()
        .child(label)
}

fn drag_line(fraction: f32) -> impl IntoElement {
    div()
        .absolute()
        .left(relative(fraction))
        .ml(px(-1.))
        .top(px(0.))
        .bottom(px(0.))
        .w(px(2.))
        .rounded(px(1.))
        .bg(theme::text())
}

fn bar_count(width: f32) -> usize {
    ((width / (BAR_W + BAR_GAP)).round() as usize).clamp(BAR_COUNT_MIN, BAR_COUNT_MAX)
}

fn bar_width(_width: f32, _count: usize) -> f32 {
    BAR_W
}

fn bar_index(fraction: f32, width: f32, count: usize, bar_w: f32) -> usize {
    let x = fraction.clamp(0., 1.) * width;
    ((x / (bar_w + BAR_GAP)).floor() as usize).min(count.saturating_sub(1))
}

fn bar_fill(i: usize, boundary_x: f32, bar_w: f32) -> f32 {
    let start = i as f32 * (bar_w + BAR_GAP);
    ((boundary_x - start) / bar_w).clamp(0., 1.)
}

fn inside_wave(root: &RootView, position: Point<Pixels>) -> bool {
    root.wave_bounds
        .get()
        .is_some_and(|bounds| bounds.contains(&position))
}

fn fraction_at(root: &RootView, x: Pixels) -> Option<f32> {
    let bounds = root.wave_bounds.get()?;
    if bounds.size.width <= px(0.) {
        return None;
    }
    Some(((x - bounds.origin.x) / bounds.size.width).clamp(0., 1.))
}

fn seek_to(root: &RootView, fraction: f32) {
    if root.playback.duration.is_zero() {
        return;
    }
    let secs = root.playback.duration.as_secs_f32() * fraction.clamp(0., 1.);
    let _ = root
        .player_tx
        .send(PlayerCommand::Seek(Duration::from_secs_f32(secs)));
}

fn playback_progress(root: &RootView) -> f32 {
    let total = root.playback.duration.as_secs_f32();
    if total > 0.0 {
        (root.playback.position.as_secs_f32() / total).clamp(0., 1.)
    } else {
        0.
    }
}

fn output_controls(root: &RootView, cx: &mut Context<RootView>) -> impl IntoElement {
    let muted = root.playback.volume <= 0.001;
    h_flex()
        .flex_shrink_0()
        .gap(px(6.))
        .items_center()
        .child(
            Button::new("volume")
                .ghost()
                .icon(if muted {
                    gpui_kit::assets::IconName::VolumeX
                } else {
                    gpui_kit::assets::IconName::Volume2
                })
                .rounded(px(16.))
                .w(px(32.))
                .h(px(32.))
                .tooltip(if muted { "Unmute" } else { "Mute" })
                .on_click(cx.listener(|this, _, _window, _cx| {
                    let volume = if this.playback.volume > 0.0 { 0.0 } else { 0.8 };
                    let _ = this.player_tx.send(PlayerCommand::SetVolume(volume));
                })),
        )
        .child(
            Button::new("queue")
                .ghost()
                .icon(gpui_kit::assets::IconName::ListMusic)
                .text_color(if root.queue_open {
                    theme::accent()
                } else {
                    theme::text_secondary()
                })
                .rounded(px(16.))
                .w(px(32.))
                .h(px(32.))
                .tooltip("Play queue")
                .on_click(cx.listener(|this, _, _window, cx| this.toggle_queue(cx))),
        )
}

fn transport(
    id: &'static str,
    icon: gpui_kit::assets::IconName,
    tooltip: &'static str,
    command: PlayerCommand,
    enabled: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    Button::new(id)
        .ghost()
        .icon(icon)
        .w(px(34.))
        .h(px(34.))
        .rounded(px(17.))
        .disabled(!enabled)
        .tooltip(tooltip)
        .on_click(cx.listener(move |this, _, _window, _cx| {
            let _ = this.player_tx.send(command.clone());
        }))
}

#[cfg(test)]
mod tests {
    use super::{BAR_GAP, bar_count, bar_fill, bar_index, bar_width};

    #[test]
    fn waveform_cut_lands_in_the_selected_bar() {
        let width = 492.;
        let count = bar_count(width);
        let bar_w = bar_width(width, count);
        let index = count / 3;
        let start = index as f32 * (bar_w + BAR_GAP);
        let boundary_x = start + bar_w * 0.42;
        let fraction = boundary_x / width;

        assert_eq!(bar_index(fraction, width, count, bar_w), index);
        assert!((bar_fill(index, boundary_x, bar_w) - 0.42).abs() < 1e-5);
    }
}
