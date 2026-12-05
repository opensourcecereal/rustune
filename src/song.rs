use gpui::{Image, ImageFormat};
use lofty::picture::MimeType;
use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
use lofty::tag::ItemKey;
use std::{path::PathBuf, sync::Arc, time::Duration};

pub struct Song {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    pub cover: Option<Arc<Image>>,
    pub gain: f32,
}

fn mime_to_format(m: &MimeType) -> Option<ImageFormat> {
    match m {
        MimeType::Png => Some(ImageFormat::Png),
        MimeType::Jpeg => Some(ImageFormat::Jpeg),
        MimeType::Bmp => Some(ImageFormat::Bmp),
        MimeType::Gif => Some(ImageFormat::Gif),
        MimeType::Tiff => Some(ImageFormat::Tiff),
        _ => None,
    }
}

// turns a tag like "-6.48 dB" into a volume multiplier (never above 1.0)
fn parse_gain(text: &str) -> f32 {
    let t = text
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim();
    match t.parse::<f32>() {
        Ok(db) => 10f32.powf(db / 20.0).clamp(0.05, 1.0),
        Err(_) => 1.0,
    }
}

impl Song {
    pub fn from_path(path: PathBuf) -> Self {
        let mut title = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut artist = "Unknown artist".to_string();
        let mut album = String::new();
        let mut duration = Duration::default();
        let mut cover = None;
        let mut gain = 1.0f32;

        if let Ok(tagged) = lofty::read_from_path(&path) {
            duration = tagged.properties().duration();
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                if let Some(t) = tag.title() {
                    title = t.to_string();
                }
                if let Some(a) = tag.artist() {
                    artist = a.to_string();
                }
                if let Some(a) = tag.album() {
                    album = a.to_string();
                }
                if let Some(g) = tag.get_string(ItemKey::ReplayGainTrackGain) {
                    gain = parse_gain(g);
                }
                if let Some(pic) = tag.pictures().first() {
                    if let Some(fmt) = pic.mime_type().and_then(mime_to_format) {
                        cover = Some(Arc::new(Image::from_bytes(fmt, pic.data().to_vec())));
                    }
                }
            }
        }
        Self {
            path,
            title,
            artist,
            album,
            duration,
            cover,
            gain,
        }
    }
}

pub fn is_audio(p: &std::path::Path) -> bool {
    match p.extension().and_then(|e| e.to_str()) {
        Some(e) => matches!(e.to_lowercase().as_str(), "mp3" | "flac" | "ogg" | "wav"),
        None => false,
    }
}

pub fn read_cover_bytes(path: &std::path::Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag.pictures().first()?;
    Some(pic.data().to_vec())
}
