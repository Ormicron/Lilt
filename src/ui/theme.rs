//! deepin-music V23 ("行云") visual tokens, v2: three-layer surfaces
//! (`#F5F6F8` window base → white content → floating white panels), a single
//! `#007AFF` accent, and GPU-painted soft shadows.
//!
//! Window geometry: the window surface is exactly the window size and the
//! root fills it with rounded corners (CSD). Absolutely-positioned children
//! (player bar, queue panel) offset from the window edges.
//!
//! Colours come in light and dark variants and every token is paired.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::ThemeMode;
use gpui_kit::*;

// ---- geometry -----------------------------------------------------------
pub const WINDOW_W: f32 = 1070.;
pub const WINDOW_H: f32 = 680.;
pub const TITLEBAR_H: f32 = 50.;
pub const SIDEBAR_W: f32 = 220.;
pub const LIST_HEADER_H: f32 = 68.;
pub const COLUMN_HEADER_H: f32 = 36.;
pub const ROW_H: f32 = 60.;
pub const ROW_INSET: f32 = 20.; // list rows are inset 20px each side
pub const WINDOW_RADIUS: f32 = 16.;
/// Floating panels: bottom player bar and play-queue panel.
pub const PANEL_RADIUS: f32 = 12.;
pub const PLAYER_H: f32 = 72.;
/// Player bar side margins (window coords).
pub const PLAYER_MARGIN_X: f32 = 16.;
/// Player bar bottom margin (window coords).
pub const PLAYER_MARGIN_B: f32 = 14.;
/// Height the content list reserves for the floating player
/// (player + bottom margin + breathing gap).
pub const RESERVE_B: f32 = PLAYER_H + PLAYER_MARGIN_B + 10.;
pub const CONTENT_GAP: f32 = 10.;
pub const QUEUE_W: f32 = 320.;
pub const COVER: f32 = 40.;
pub const TB_COVER: f32 = 48.;
pub const PLAY_BUTTON: f32 = 46.;
pub const BUTTON: f32 = 36.;
pub const LEADING_COL: f32 = 56.;
pub const EXTENDED_COL: f32 = 168.; // artist/album, 168/810 of the content width
pub const DURATION_COL: f32 = 102.;

static DARK: AtomicBool = AtomicBool::new(false);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

// ---- colours -------------------------------------------------------------
/// Window base / sidebar surface.
pub fn bg() -> Hsla {
    if is_dark() {
        rgb(0x202020).into()
    } else {
        rgb(0xf5f6f8).into()
    }
}

/// Main content area.
pub fn surface() -> Hsla {
    if is_dark() {
        rgb(0x252525).into()
    } else {
        rgb(0xffffff).into()
    }
}

/// Floating panels (player bar, queue panel).
pub fn float_bg() -> Hsla {
    if is_dark() {
        rgb(0x2b2b2b).into()
    } else {
        rgb(0xffffff).into()
    }
}

pub fn text() -> Hsla {
    if is_dark() {
        hsla(0., 0., 0.97, 0.9)
    } else {
        hsla(0., 0., 0., 0.88)
    }
}

pub fn text_secondary() -> Hsla {
    if is_dark() {
        hsla(0., 0., 0.97, 0.7)
    } else {
        hsla(0., 0., 0., 0.55)
    }
}

/// Tertiary info: column headers, index numbers, times, counts, group labels.
pub fn text_count() -> Hsla {
    if is_dark() {
        hsla(0., 0., 0.97, 0.45)
    } else {
        rgb(0x999999).into()
    }
}

/// Border for filled controls such as the title-bar search field.
pub fn control_border() -> Hsla {
    if is_dark() {
        hsla(0., 0., 1., 0.20)
    } else {
        hsla(0., 0., 0., 0.14)
    }
}

/// Hairline stroke for floating panels; never used as an area divider.
pub fn hairline() -> Hsla {
    if is_dark() {
        hsla(0., 0., 1., 0.10)
    } else {
        hsla(0., 0., 0., 0.06)
    }
}

pub fn divider() -> Hsla {
    if is_dark() {
        hsla(0., 0., 1., 0.12)
    } else {
        hsla(0., 0., 0., 0.08)
    }
}

/// Hover wash; reads as `#F2F3F5` on white and `#E9EBEE` on the base grey.
pub fn hover_bg() -> Hsla {
    if is_dark() {
        hsla(0., 0., 1., 0.08)
    } else {
        hsla(0., 0., 0., 0.05)
    }
}

/// Click-selected (not playing) list row wash.
pub fn selected_bg() -> Hsla {
    hsla(0.58, 1.0, 0.5, if is_dark() { 0.20 } else { 0.08 })
}

pub fn accent() -> Hsla {
    if is_dark() {
        rgb(0x0a84ff).into()
    } else {
        rgb(0x007aff).into()
    }
}

pub fn favourite() -> Hsla {
    rgb(0xfa5a5a).into()
}

/// Played waveform gradient, three stops: violet → deep blue → light blue,
/// swept across the played span. The stops are far apart in hue and lightness
/// so the sweep reads as a gradient, not one colour.
pub fn wave_violet() -> Hsla {
    rgb(0x6c3bff).into()
}

/// Middle stop (deep blue).
pub fn wave_blue_start() -> Hsla {
    rgb(0x0a44d0).into()
}

/// Final stop (light blue) at the playhead tip.
pub fn wave_blue_end() -> Hsla {
    rgb(0x55e6ff).into()
}

/// Unplayed waveform bars.
pub fn wave_idle() -> Hsla {
    if is_dark() {
        hsla(0., 0., 1., 0.20)
    } else {
        rgb(0xe5e7eb).into()
    }
}

/// Play/pause disc: near-black in both palettes, white glyph.
pub fn play_bg() -> Hsla {
    rgb(0x111111).into()
}

pub fn play_fg() -> Hsla {
    rgb(0xffffff).into()
}

// ---- shadows ---------------------------------------------------------------
fn shadow(color: Hsla, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// Floating panels: bottom player bar and play-queue panel.
pub fn shadow_float() -> Vec<BoxShadow> {
    let a = if is_dark() { 0.4 } else { 0.12 };
    vec![
        shadow(hsla(0., 0., 0., a), 8., 24., 0.),
        shadow(hsla(0., 0., 0., a * 0.5), 2., 6., 0.),
    ]
}

/// Blue glow behind the selected sidebar capsule.
pub fn shadow_glow() -> Vec<BoxShadow> {
    vec![shadow(hsla(0.58, 1., 0.5, 0.35), 2., 8., 0.)]
}

/// Under the black play disc.
pub fn shadow_disc() -> Vec<BoxShadow> {
    vec![shadow(hsla(0., 0., 0., 0.25), 4., 12., 0.)]
}

/// Fully transparent — the "no background" token.
pub fn panel_bg() -> Hsla {
    hsla(0., 0., 0., 0.0)
}

/// Initial palette. The actual light/dark mode is applied by [`apply`] once the
/// system theme has been read.
pub fn init(cx: &mut App) {
    apply(cx, false);
}

/// Switch the whole application to light or dark and restyle every stock
/// widget through gpui-component's global theme.
pub fn apply(cx: &mut App, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    if dark {
        gpui_kit::component::Theme::change(ThemeMode::Dark, None, cx);
    } else {
        gpui_kit::component::Theme::change(ThemeMode::Light, None, cx);
    }

    let theme = gpui_kit::component::Theme::global_mut(cx);
    theme.colors.background = bg();
    theme.colors.foreground = text();
    theme.colors.muted_foreground = text_secondary();
    theme.colors.border = divider();
    theme.colors.primary = accent();
    theme.colors.primary_foreground = rgb(0xffffff).into();
    theme.colors.secondary = surface();
    theme.colors.secondary_foreground = text();
    theme.colors.accent = if dark {
        hsla(0., 0., 1., 0.08)
    } else {
        hsla(0., 0., 0., 0.05)
    };
    theme.colors.accent_foreground = text();
    theme.colors.muted = if dark {
        hsla(0., 0., 1., 0.06)
    } else {
        hsla(0., 0., 0., 0.04)
    };
    theme.colors.popover = float_bg();
    theme.colors.popover_foreground = text();
    theme.radius = px(8.);
    theme.radius_lg = px(PANEL_RADIUS);
}
