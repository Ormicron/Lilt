//! System tray via ksni (StatusNotifierItem over D-Bus).
//!
//! The tray lives on its own thread and forwards every action into the same
//! [`AppCommand`] channel the UI consumes, so there is a single command path.

use std::sync::mpsc::Sender;

use ksni::{Tray, TrayService};

use crate::model::{AppCommand, PlaybackStatus};

pub struct LiltTray {
    cmd_tx: Sender<AppCommand>,
    pub title: String,
    pub playing: bool,
    pub has_track: bool,
    pub window_visible: bool,
}

impl LiltTray {
    pub fn new(cmd_tx: Sender<AppCommand>) -> Self {
        Self {
            cmd_tx,
            title: "Lilt".into(),
            playing: false,
            has_track: false,
            window_visible: true,
        }
    }
}

impl Tray for LiltTray {
    fn id(&self) -> String {
        "Lilt".into()
    }

    fn icon_name(&self) -> String {
        "audio-x-generic".into()
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    /// Left click on the tray icon shows the window when it is hidden and
    /// hides it when it is visible.
    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.cmd_tx.send(if self.window_visible {
            AppCommand::HideWindow
        } else {
            AppCommand::ShowWindow
        });
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let toggle = StandardItem {
            label: if self.playing { "Pause" } else { "Play" }.into(),
            enabled: self.has_track,
            icon_name: if self.playing {
                "media-playback-pause"
            } else {
                "media-playback-start"
            }
            .into(),
            activate: Box::new(|this: &mut Self| {
                let _ = this.cmd_tx.send(AppCommand::TogglePlay);
            }),
            ..Default::default()
        };

        let prev = StandardItem {
            label: "Previous".into(),
            enabled: self.has_track,
            icon_name: "media-skip-backward".into(),
            activate: Box::new(|this: &mut Self| {
                let _ = this.cmd_tx.send(AppCommand::Prev);
            }),
            ..Default::default()
        };

        let next = StandardItem {
            label: "Next".into(),
            enabled: self.has_track,
            icon_name: "media-skip-forward".into(),
            activate: Box::new(|this: &mut Self| {
                let _ = this.cmd_tx.send(AppCommand::Next);
            }),
            ..Default::default()
        };

        let window = StandardItem {
            label: if self.window_visible {
                "Hide to tray"
            } else {
                "Show Lilt"
            }
            .into(),
            icon_name: if self.window_visible {
                "window-minimize"
            } else {
                "view-restore"
            }
            .into(),
            activate: Box::new(|this: &mut Self| {
                let _ = this.cmd_tx.send(if this.window_visible {
                    AppCommand::HideWindow
                } else {
                    AppCommand::ShowWindow
                });
            }),
            ..Default::default()
        };

        let quit = StandardItem {
            label: "Quit".into(),
            icon_name: "application-exit".into(),
            activate: Box::new(|this: &mut Self| {
                let _ = this.cmd_tx.send(AppCommand::Quit);
            }),
            ..Default::default()
        };

        vec![
            toggle.into(),
            prev.into(),
            next.into(),
            MenuItem::Separator,
            window.into(),
            MenuItem::Separator,
            quit.into(),
        ]
    }
}

/// Start the tray thread. Returns the tray handle so the UI can push state.
pub fn start(cmd_tx: Sender<AppCommand>) -> ksni::Handle<LiltTray> {
    let service = TrayService::new(LiltTray::new(cmd_tx));
    let handle = service.handle();
    service.spawn();
    handle
}

pub fn set_title(handle: &ksni::Handle<LiltTray>, title: String) {
    handle.update(move |tray: &mut LiltTray| tray.title = title);
}

pub fn set_playing(handle: &ksni::Handle<LiltTray>, status: PlaybackStatus) {
    handle.update(move |tray: &mut LiltTray| {
        tray.playing = status == PlaybackStatus::Playing;
    });
}

pub fn set_has_track(handle: &ksni::Handle<LiltTray>, has_track: bool) {
    handle.update(move |tray: &mut LiltTray| tray.has_track = has_track);
}

pub fn set_window_visible(handle: &ksni::Handle<LiltTray>, visible: bool) {
    handle.update(move |tray: &mut LiltTray| tray.window_visible = visible);
}
