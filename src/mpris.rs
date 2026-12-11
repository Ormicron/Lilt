//! MPRIS D-Bus service (org.mpris.MediaPlayer2 + .Player) via zbus.
//!
//! This is how desktop environments route media keys to the player on Wayland,
//! and how `playerctl` controls it. The service runs on its own thread and
//! forwards player methods into the same [`AppCommand`] channel as the tray.
//!
//! zbus generates one `Interface` impl per `#[interface]` block, so the two
//! MPRIS interfaces live on two wrapper types that share one inner state.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::model::{AppCommand, PlaybackState, PlaybackStatus, RepeatMode};

/// Shared snapshot the MPRIS thread reads when a desktop shell queries
/// properties. Wrapped in a mutex because D-Bus and the UI both touch it.
pub type SharedState = Arc<Mutex<PlaybackState>>;

const PATH: &str = "/org/mpris/MediaPlayer2";
const NAME: &str = "org.mpris.MediaPlayer2.Lilt";
/// Held for the process lifetime as the single-instance lock. Deliberately
/// outside the MPRIS namespace so `playerctl -l` does not list it as a player.
const INSTANCE_NAME: &str = "org.lilt.Lilt";

pub struct MprisInner {
    cmd_tx: Sender<AppCommand>,
    state: SharedState,
}

#[derive(Clone)]
pub struct MprisRoot(Arc<MprisInner>);

#[derive(Clone)]
pub struct MprisPlayer(Arc<MprisInner>);

/// Claim the single-instance lock before any window or tray exists. When
/// another Lilt owns it, ask that instance to raise its window and return
/// `None` so this process can exit without registering a second tray icon.
pub fn claim_single_instance() -> zbus::Result<Option<zbus::blocking::Connection>> {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};

    let conn = zbus::blocking::Connection::session()?;
    match conn.request_name_with_flags(INSTANCE_NAME, RequestNameFlags::DoNotQueue.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Ok(Some(conn)),
        // zbus turns the `Exists` reply into `NameTaken` with `DoNotQueue`.
        Ok(_) | Err(zbus::Error::NameTaken) => {
            eprintln!("Lilt: another instance is running; raising it");
            let _ = conn.call_method(
                Some(NAME),
                PATH,
                Some("org.mpris.MediaPlayer2"),
                "Raise",
                &(),
            );
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

impl MprisRoot {
    /// Block the calling thread serving both MPRIS interfaces until the
    /// connection drops.
    pub fn serve(cmd_tx: Sender<AppCommand>, state: SharedState) -> zbus::Result<()> {
        use zbus::blocking::connection::Builder;
        let signal_state = Arc::clone(&state);
        let inner = Arc::new(MprisInner { cmd_tx, state });
        let conn = Builder::session()?
            .name(NAME)?
            .serve_at(PATH, MprisRoot(Arc::clone(&inner)))?
            .serve_at(PATH, MprisPlayer(inner))?
            .build()?;

        // GNOME's media widget only redraws its play/pause icon when it
        // receives PropertiesChanged; the property getters alone are not
        // enough. ponytail: poll the shared snapshot at 10 Hz. The upgrade is
        // a change channel from the UI, but this keeps the service and UI
        // plumbing untouched.
        let signal_conn = conn.clone();
        std::thread::Builder::new()
            .name("lilt-mpris-signals".into())
            .spawn(move || watch_properties(signal_conn, signal_state))
            .expect("spawn MPRIS signal thread");

        conn.closed();
        Ok(())
    }
}

fn metadata_map(state: &PlaybackState) -> HashMap<String, zbus::zvariant::OwnedValue> {
    use zbus::zvariant::{OwnedValue, Value};
    // `HashMap<String, OwnedValue>` introspects as `a{sv}`, which is what MPRIS
    // mandates (returning a bare `Value` would say `v`).
    let own = |v: Value<'static>| OwnedValue::try_from(v).ok();
    let mut map: HashMap<String, OwnedValue> = HashMap::new();
    // MPRIS requires a track id even when nothing is loaded.
    if let Ok(id) = zbus::zvariant::ObjectPath::try_from("/org/mpris/MediaPlayer2/Track/NoTrack")
        && let Some(v) = own(Value::from(id))
    {
        map.insert("mpris:trackid".into(), v);
    }
    if let Some(track) = &state.current {
        if let Some(v) = own(Value::from(track.title.clone())) {
            map.insert("xesam:title".into(), v);
        }
        if let Some(v) = own(Value::from(vec![Value::from(track.artist.clone())])) {
            map.insert("xesam:artist".into(), v);
        }
        if let Some(v) = own(Value::from(track.album.clone())) {
            map.insert("xesam:album".into(), v);
        }
        if let Some(v) = own(Value::from(format!("file://{}", track.path.display()))) {
            map.insert("xesam:url".into(), v);
        }
        if let Some(v) = own(Value::from(track.duration.as_micros() as i64)) {
            map.insert("mpris:length".into(), v);
        }
        if let Ok(id) = zbus::zvariant::ObjectPath::try_from(format!(
            "/org/mpris/MediaPlayer2/Track/{}",
            state.current_index
        )) && let Some(v) = own(Value::from(id))
        {
            map.insert("mpris:trackid".into(), v);
        }
    }
    map
}

fn playback_status_str(status: PlaybackStatus) -> &'static str {
    match status {
        PlaybackStatus::Playing => "Playing",
        PlaybackStatus::Paused => "Paused",
        PlaybackStatus::Stopped => "Stopped",
    }
}

fn playback_status(state: &PlaybackState) -> String {
    playback_status_str(state.status).to_string()
}

fn loop_status_str(repeat: RepeatMode) -> &'static str {
    match repeat {
        RepeatMode::All => "Playlist",
        RepeatMode::One => "Track",
    }
}

/// Poll the playback snapshot and broadcast the properties GNOME/MPRIS
/// clients need. Position is deliberately not included: MPRIS clients poll it.
fn watch_properties(conn: zbus::blocking::Connection, state: SharedState) {
    use zbus::zvariant::Value;

    let mut last_status: Option<PlaybackStatus> = None;
    let mut last_repeat: Option<RepeatMode> = None;
    let mut last_shuffle: Option<bool> = None;
    let mut last_volume: Option<f32> = None;
    let mut last_track: Option<PathBuf> = None;

    loop {
        std::thread::sleep(Duration::from_millis(100));

        let (status, repeat, shuffle, volume, track, metadata) = {
            let Ok(state) = state.lock() else {
                return;
            };
            let track = state.current.as_ref().map(|t| t.path.clone());
            let metadata = (track != last_track).then(|| metadata_map(&state));
            (
                state.status,
                state.repeat,
                state.shuffle,
                state.volume,
                track,
                metadata,
            )
        };

        let status_changed = last_status != Some(status);
        let repeat_changed = last_repeat != Some(repeat);
        let shuffle_changed = last_shuffle != Some(shuffle);
        let volume_changed = last_volume.is_none_or(|v| (v - volume).abs() > 0.001);
        let track_changed = metadata.is_some();
        if status_changed || repeat_changed || shuffle_changed || volume_changed || track_changed {
            let mut changed: HashMap<&str, Value<'_>> = HashMap::new();
            if status_changed {
                changed.insert("PlaybackStatus", Value::from(playback_status_str(status)));
            }
            if repeat_changed {
                changed.insert("LoopStatus", Value::from(loop_status_str(repeat)));
            }
            if shuffle_changed {
                changed.insert("Shuffle", Value::from(shuffle));
            }
            if volume_changed {
                changed.insert("Volume", Value::from(volume as f64));
            }
            if let Some(metadata) = metadata {
                changed.insert("Metadata", Value::from(metadata));
            }
            let body = ("org.mpris.MediaPlayer2.Player", changed, Vec::<&str>::new());
            let _ = conn.emit_signal(
                None::<&str>,
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &body,
            );
        }

        last_status = Some(status);
        last_repeat = Some(repeat);
        last_shuffle = Some(shuffle);
        last_volume = Some(volume);
        last_track = track;
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl MprisRoot {
    fn raise(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::ShowWindow);
    }

    fn quit(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        "Lilt".into()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "lilt".into()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayer {
    fn next(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::Next);
    }

    fn previous(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::Prev);
    }

    fn pause(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::Pause);
    }

    fn play_pause(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::TogglePlay);
    }

    fn play(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::Play);
    }

    fn stop(&self) {
        let _ = self.0.cmd_tx.send(AppCommand::Pause);
    }

    fn seek(&self, offset: i64) {
        // offset is in microseconds and may be negative.
        let delta = std::time::Duration::from_micros(offset.unsigned_abs());
        let pos = {
            let state = self.0.state.lock().unwrap();
            if offset < 0 {
                state.position.saturating_sub(delta)
            } else {
                state.position.saturating_add(delta)
            }
        };
        let _ = self.0.cmd_tx.send(AppCommand::Seek(pos));
    }

    fn set_position(&self, _track_id: zbus::zvariant::ObjectPath<'_>, position: i64) {
        let _ = self
            .0
            .cmd_tx
            .send(AppCommand::Seek(std::time::Duration::from_micros(
                position.max(0) as u64,
            )));
    }

    fn open_uri(&self, _uri: String) {}

    #[zbus(property)]
    fn playback_status(&self) -> String {
        playback_status(&self.0.state.lock().unwrap())
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, zbus::zvariant::OwnedValue> {
        metadata_map(&self.0.state.lock().unwrap())
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.0.state.lock().unwrap().position.as_micros() as i64
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.0.state.lock().unwrap().shuffle
    }

    #[zbus(property)]
    fn set_shuffle(&self, shuffle: bool) {
        // zbus emits PropertiesChanged from the getter right after this call,
        // so the shared snapshot has to carry the new value already.
        if let Ok(mut state) = self.0.state.lock() {
            state.shuffle = shuffle;
        }
        let _ = self.0.cmd_tx.send(AppCommand::SetShuffle(shuffle));
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        match self.0.state.lock().unwrap().repeat {
            RepeatMode::All => "Playlist".into(),
            RepeatMode::One => "Track".into(),
        }
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.0.state.lock().unwrap().volume as f64
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        let v = volume.clamp(0.0, 1.0) as f32;
        // zbus emits PropertiesChanged from the getter right after this call,
        // so the shared snapshot has to carry the new value already.
        if let Ok(mut state) = self.0.state.lock() {
            state.volume = v;
        }
        let _ = self.0.cmd_tx.send(AppCommand::SetVolume(v));
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}
