//! Lilt — a minimal tray music player faithful to deepin-music's look and
//! core interactions, built with Rust + gpui-kit.
//!
//! Threads:
//!   * GPUI main thread — UI, command pump, playback-state pump.
//!   * playback thread — rodio + symphonia decoding, pushes `PlaybackState`.
//!   * tray thread — ksni StatusNotifierItem.
//!   * MPRIS thread — zbus org.mpris.MediaPlayer2 service (media keys).
//!   * theme thread — watches the desktop's light/dark preference.

mod app;
mod audio;
mod library;
mod metadata;
mod model;
mod mpris;
mod system_theme;
mod tray;
mod ui;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::*;
use gpui_kit::*;

use crate::model::{AppCommand, PlaybackState};

/// One bounded poll of a blocking channel. Bounded (rather than a plain
/// `recv`) so a parked background worker can never starve the executor on a
/// 1–2 core machine.
enum Polled<T> {
    Item(T),
    Timeout,
    Closed,
}

fn poll_blocking<T>(rx: &Mutex<mpsc::Receiver<T>>) -> Polled<T> {
    let rx = rx.lock().expect("pump mutex poisoned");
    match rx.recv_timeout(Duration::from_millis(250)) {
        Ok(item) => Polled::Item(item),
        Err(RecvTimeoutError::Timeout) => Polled::Timeout,
        Err(RecvTimeoutError::Disconnected) => Polled::Closed,
    }
}

fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(120.), px(120.)),
            size(px(ui::theme::WINDOW_W), px(ui::theme::WINDOW_H)),
        ))),
        window_min_size: Some(size(px(ui::theme::WINDOW_W), px(ui::theme::WINDOW_H))),
        titlebar: Some(TitlebarOptions {
            title: Some("Lilt".into()),
            ..TitleBar::title_bar_options()
        }),
        app_id: Some("lilt".into()),
        // Rounded app corners: the surface is transparent outside the root's
        // rounded background.
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        ..TitleBar::window_options()
    }
}

fn main() {
    // Single instance: a second launch (GNOME's media widget does this when
    // the window is hidden) must raise the running player, not create another
    // tray icon. The guard is held until `run` returns (process exit).
    // Keep `StartupNotify=false` in the installed desktop entry: this forwarder
    // maps no window, so a requested startup sequence would hold the shell's
    // app in STARTING (no dock icon) until GNOME's 15 s startup timeout.
    let _instance_guard: Option<zbus::blocking::Connection> = match mpris::claim_single_instance() {
        Ok(Some(conn)) => Some(conn),
        Ok(None) => return,
        Err(err) => {
            eprintln!("Lilt: single-instance check failed: {err:#}");
            None
        }
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        // Closing the last window must not quit: the tray owns the app lifetime.
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            gpui_kit::init(cx);
            ui::theme::init(cx);

            // Cross-thread plumbing.
            let (state_tx, state_rx) = mpsc::channel::<PlaybackState>();
            let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>();

            let mpris_state: Arc<Mutex<PlaybackState>> =
                Arc::new(Mutex::new(PlaybackState::default()));

            let player_tx = audio::spawn(state_tx).expect("spawn playback thread");
            let tray_handle = tray::start(cmd_tx.clone());

            // MPRIS (media keys, playerctl).
            let mpris_cmd_tx = cmd_tx.clone();
            let mpris_shared = Arc::clone(&mpris_state);
            std::thread::Builder::new()
                .name("lilt-mpris".into())
                .spawn(move || {
                    let _ = mpris::MprisRoot::serve(mpris_cmd_tx, mpris_shared);
                })
                .expect("spawn mpris thread");

            // Desktop light/dark preference. `LILT_FORCE_DARK` pins dark mode
            // for screenshots and development.
            let force_dark = std::env::var_os("LILT_FORCE_DARK").is_some();
            if force_dark {
                ui::theme::apply(cx, true);
            } else {
                system_theme::spawn(cmd_tx.clone());
            }

            // First window. The root view lives in the App entity map, so it
            // survives the window being destroyed and re-created.
            let (window_handle, root) =
                gpui_kit::open_window(window_options(), cx, |window, cx| {
                    cx.new(|cx| {
                        app::RootView::new(
                            player_tx.clone(),
                            cmd_tx.clone(),
                            mpris_state.clone(),
                            tray_handle.clone(),
                            window,
                            cx,
                        )
                    })
                })
                .expect("failed to open window");

            eprintln!("Lilt: opened window {:?}", window_handle);
            let window_handle = Rc::new(RefCell::new(Some(window_handle)));

            // When the window goes away (our close button, Alt+F4, tray hide),
            // remember that it is hidden so the tray menu can offer "Show".
            {
                let slot = window_handle.clone();
                let tray = tray_handle.clone();
                // App-lifetime observer: leaked on purpose, there is nothing to
                // drop it from once `run` returns.
                std::mem::forget(cx.on_window_closed(move |_cx, _id| {
                    eprintln!("Lilt: on_window_closed");
                    *slot.borrow_mut() = None;
                    tray::set_window_visible(&tray, false);
                }));
            }

            // Command pump (App level: it must outlive any single window).
            let cmd_rx = Arc::new(Mutex::new(cmd_rx));
            let pump_root = root.clone();
            let pump_win = window_handle.clone();
            let pump_tray = tray_handle.clone();
            cx.spawn(async move |cx| {
                loop {
                    let rx = cmd_rx.clone();
                    let next = cx.background_spawn(async move { poll_blocking(&rx) }).await;
                    let cmd = match next {
                        Polled::Item(cmd) => cmd,
                        Polled::Timeout => continue,
                        Polled::Closed => break,
                    };

                    let root = pump_root.clone();
                    let slot = pump_win.clone();
                    let tray = pump_tray.clone();
                    cx.update(move |app| match cmd {
                        AppCommand::Quit => app.quit(),

                        AppCommand::SetColorScheme(dark) => {
                            ui::theme::apply(app, dark);
                            root.update(app, |_, cx| cx.notify());
                        }

                        AppCommand::ShowWindow => {
                            let existing = *slot.borrow();
                            match existing {
                                Some(handle) => {
                                    handle
                                        .update(app, |_, window, _| window.activate_window())
                                        .ok();
                                }
                                None => {
                                    match gpui_kit::open_window(window_options(), app, |_, _| {
                                        root.clone()
                                    }) {
                                        Ok((handle, _)) => {
                                            *slot.borrow_mut() = Some(handle);
                                            tray::set_window_visible(&tray, true);
                                        }
                                        Err(err) => {
                                            eprintln!("Lilt: failed to reopen window: {err:#}");
                                        }
                                    }
                                }
                            }
                        }

                        AppCommand::MinimizeWindow => {
                            let handle = *slot.borrow();
                            if let Some(handle) = handle {
                                handle
                                    .update(app, |_, window, _| window.minimize_window())
                                    .ok();
                                // Minimised is "not shown" for the tray toggle, so
                                // the next click restores the window.
                                tray::set_window_visible(&tray, false);
                            }
                        }

                        AppCommand::HideWindow => {
                            // Copy the handle out first: `on_window_closed` runs
                            // inside `update` and borrows the slot mutably.
                            let handle = *slot.borrow();
                            if let Some(handle) = handle {
                                handle
                                    .update(app, |_, window, _| window.remove_window())
                                    .ok();
                            }
                        }

                        other => {
                            root.update(app, |root, cx| root.dispatch(other, cx));
                        }
                    });
                }
            })
            .detach();

            // Playback state pump.
            let state_rx = Arc::new(Mutex::new(state_rx));
            let state_root = root;
            cx.spawn(async move |cx| {
                loop {
                    let rx = state_rx.clone();
                    let next = cx.background_spawn(async move { poll_blocking(&rx) }).await;
                    let state = match next {
                        Polled::Item(state) => state,
                        Polled::Timeout => continue,
                        Polled::Closed => break,
                    };
                    let root = state_root.clone();
                    cx.update(move |app| {
                        root.update(app, |root, cx| root.apply_playback(state, cx));
                    });
                }
            })
            .detach();
        });
}
