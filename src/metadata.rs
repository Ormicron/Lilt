//! Metadata: read tags, duration and embedded cover art with `lofty`.

use std::path::Path;

use gpui_kit::*;
use lofty::file::AudioFile;
use lofty::file::TaggedFileExt;
use lofty::picture::PictureType;
use lofty::prelude::Accessor;
use lofty::tag::TagType;

use crate::model::Track;

/// Fill in tag metadata for a track. Tag read failures are non-fatal: the
/// caller passes a track already seeded with its path.
pub fn enrich(track: &mut Track) {
    let Ok(file) = lofty::read_from_path(&track.path) else {
        return;
    };
    let properties = file.properties();
    track.duration = properties.duration();

    let Some(tag) = file.primary_tag() else {
        return;
    };

    if let Some(title) = tag.title() {
        let title = title.trim().to_string();
        if !title.is_empty() {
            track.title = title;
        }
    }
    if let Some(artist) = tag.artist() {
        track.artist = artist.trim().to_string();
    }
    if let Some(album) = tag.album() {
        track.album = album.trim().to_string();
    }
    track.track_number = tag.track();
}

/// Best-effort embedded cover art bytes for a track, favouring the front cover.
///
/// Loading is on demand (never during a full library scan): playlist rows show
/// only text, and this is called when a track becomes the now-playing detail.
pub fn embedded_cover(path: &Path) -> Option<Vec<u8>> {
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag()?;

    let pictures = tag.pictures();
    if pictures.is_empty() {
        return None;
    }

    // Prefer CoverFront, then any image picture.
    pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| {
            pictures
                .iter()
                .find(|p| p.pic_type() != PictureType::Other && p.pic_type() != PictureType::Icon)
        })
        .or_else(|| pictures.first())
        .map(|p| p.data().to_vec())
}

/// Fallback cover files found next to a track, in the usual deepin/desktop order.
pub fn folder_cover(path: &Path) -> Option<Vec<u8>> {
    let dir = path.parent()?;
    for name in [
        "cover.jpg",
        "cover.png",
        "folder.jpg",
        "folder.png",
        "front.jpg",
        "front.png",
    ] {
        let candidate = dir.join(name);
        if let Ok(bytes) = std::fs::read(&candidate) {
            return Some(bytes);
        }
    }
    None
}

/// Sniff a gpui `ImageFormat` from the image bytes via the `image` crate.
pub fn image_format(bytes: &[u8]) -> ImageFormat {
    use image::ImageFormat as F;
    match image::guess_format(bytes) {
        Ok(F::Png) => ImageFormat::Png,
        Ok(F::Jpeg) => ImageFormat::Jpeg,
        Ok(F::WebP) => ImageFormat::Webp,
        Ok(F::Gif) => ImageFormat::Gif,
        Ok(F::Bmp) => ImageFormat::Bmp,
        Ok(F::Tiff) => ImageFormat::Tiff,
        Ok(F::Ico) => ImageFormat::Ico,
        _ => ImageFormat::Jpeg, // most common cover format; last resort
    }
}

// Silence unused warnings for helpers that later milestones may not wire up yet.
#[allow(unused)]
fn _unused_imports(_: TagType, _: lofty::picture::MimeType) {}
