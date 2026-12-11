//! Shared data model and cross-thread command/event types.
//!
//! Everything here is plain data (Send + Clone) so it can cross the three
//! threads of the app: GPUI main thread, the playback thread, and the
//! tray/MPRIS D-Bus thread.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// A single track in the library / playlist.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    pub track_number: Option<u32>,
}

impl Track {
    /// A track whose tags could not be read: the file stem becomes the title.
    pub fn from_path(path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Self {
            path,
            title,
            artist: String::new(),
            album: String::new(),
            duration: Duration::ZERO,
            track_number: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatMode {
    /// Wrap around to the first track after the last one.
    #[default]
    All,
    /// Replay the current track when it ends.
    One,
}

/// Immutable snapshot of playback state. The playback thread is the source of
/// truth; it pushes a fresh snapshot to the UI on every change.
#[derive(Clone, Debug)]
pub struct PlaybackState {
    pub current: Option<Track>,
    pub status: PlaybackStatus,
    pub position: Duration,
    pub duration: Duration,
    pub volume: f32,
    pub repeat: RepeatMode,
    /// Random next-track order instead of walking the queue in order.
    pub shuffle: bool,
    pub queue: Arc<Vec<Track>>,
    pub current_index: usize,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            current: None,
            status: PlaybackStatus::Stopped,
            position: Duration::ZERO,
            duration: Duration::ZERO,
            volume: 0.8,
            repeat: RepeatMode::All,
            shuffle: false,
            queue: Arc::new(Vec::new()),
            current_index: 0,
        }
    }
}

/// Commands the tray, MPRIS, and UI all converge on. Consumed by the single
/// GPUI command pump, which routes playback intent to the playback thread and
/// window/tray intent to the window.
#[derive(Clone, Debug)]
pub enum AppCommand {
    ShowWindow,
    HideWindow,
    MinimizeWindow,
    Play,
    Pause,
    TogglePlay,
    Next,
    Prev,
    Seek(Duration),
    SetVolume(f32),
    ScanDirectory(PathBuf),
    PlayTrack(usize),
    PlayQueueIndex(usize),
    /// Add a library track to the end of the play queue (row "＋" button).
    EnqueueTrack(usize),
    ToggleFavourite(usize),
    ClearQueue,
    /// Switch between random and in-order playback (MPRIS `Shuffle`).
    SetShuffle(bool),
    SetColorScheme(bool),
    Quit,
}

/// Commands sent from the UI (or the command pump) to the playback thread.
#[derive(Clone, Debug)]
pub enum PlayerCommand {
    LoadQueue {
        queue: Vec<Track>,
        start_index: usize,
    },
    /// Replace the queue without starting playback (used after a library scan).
    SetLibrary(Vec<Track>),
    Play,
    Pause,
    Toggle,
    Seek(Duration),
    SetVolume(f32),
    Next,
    Prev,
    ToggleRepeat,
    ToggleShuffle,
    SetShuffle(bool),
    /// Append a track to the queue; starts it if nothing is playing.
    Enqueue(crate::model::Track),
}
