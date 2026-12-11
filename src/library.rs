//! Library: scan local directories for audio files and build `Track`s.
//!
//! Scanning is done off the GPUI main thread; the result is a `Vec<Track>`
//! handed back to the UI.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::metadata;
use crate::model::Track;

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac"];

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Recursively scan a directory, reading tags for every audio file found.
pub fn scan_directory(root: &Path) -> Vec<Track> {
    let mut tracks = Vec::new();

    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !entry.file_type().is_file() || !is_audio(path) {
            continue;
        }
        let mut track = Track::from_path(path.to_path_buf());
        metadata::enrich(&mut track);
        tracks.push(track);
    }

    tracks.sort_by(|a, b| {
        a.artist
            .to_lowercase()
            .cmp(&b.artist.to_lowercase())
            .then(a.album.to_lowercase().cmp(&b.album.to_lowercase()))
            .then(a.track_number.cmp(&b.track_number))
            .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    tracks
}

/// A directory that a player should scan for music on startup.
pub fn default_music_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| h.join("Music"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Minimal 16-bit mono PCM WAV: 8 kHz, `samples` silence samples.
    fn write_wav(path: &Path, samples: u32) {
        let data_len = samples * 2;
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap(); // fmt chunk size
        f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        f.write_all(&1u16.to_le_bytes()).unwrap(); // mono
        f.write_all(&8000u32.to_le_bytes()).unwrap(); // sample rate
        f.write_all(&(8000u32 * 2).to_le_bytes()).unwrap(); // byte rate
        f.write_all(&2u16.to_le_bytes()).unwrap(); // block align
        f.write_all(&16u16.to_le_bytes()).unwrap(); // bits per sample
        f.write_all(b"data").unwrap();
        f.write_all(&data_len.to_le_bytes()).unwrap();
        f.write_all(&vec![0u8; data_len as usize]).unwrap();
    }

    #[test]
    fn scan_picks_audio_files_and_reads_duration() {
        let dir = std::env::temp_dir().join(format!("lilt-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_wav(&dir.join("a.wav"), 8000); // exactly 1 second at 8 kHz
        std::fs::write(dir.join("notes.txt"), b"not audio").unwrap();

        let tracks = scan_directory(&dir);
        assert_eq!(tracks.len(), 1, "only audio files are picked up");
        assert_eq!(tracks[0].title, "a");
        let secs = tracks[0].duration.as_secs_f32();
        assert!((secs - 1.0).abs() < 0.05, "duration from lofty, got {secs}");

        std::fs::remove_dir_all(&dir).ok();
    }
}
