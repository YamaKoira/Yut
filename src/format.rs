use crate::Result;
use std::path::Path;

/// Output container/format. Video ones carry video + audio, audio ones are sound only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Mov,
    Mkv,
    Webm,
    Opus,
    Flac,
    Mp3,
    M4a,
    Ogg,
    Wav,
}

impl Format {
    pub fn from_name(name: &str) -> Option<Format> {
        Some(match name.to_lowercase().as_str() {
            "mp4" | "m4v" => Format::Mp4,
            "mov" => Format::Mov,
            "mkv" => Format::Mkv,
            "webm" => Format::Webm,
            "opus" => Format::Opus,
            "flac" => Format::Flac,
            "mp3" => Format::Mp3,
            "m4a" => Format::M4a,
            "ogg" | "oga" => Format::Ogg,
            "wav" => Format::Wav,
            _ => return None,
        })
    }

    pub fn from_path(path: &Path) -> Option<Format> {
        path.extension().and_then(|e| Format::from_name(&e.to_string_lossy()))
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Mov => "mov",
            Format::Mkv => "mkv",
            Format::Webm => "webm",
            Format::Opus => "opus",
            Format::Flac => "flac",
            Format::Mp3 => "mp3",
            Format::M4a => "m4a",
            Format::Ogg => "ogg",
            Format::Wav => "wav",
        }
    }

    pub fn is_audio(self) -> bool {
        matches!(self, Format::Opus | Format::Flac | Format::Mp3 | Format::M4a | Format::Ogg | Format::Wav)
    }

    /// Lossless formats can't be squeezed to a target size.
    pub fn is_lossless(self) -> bool {
        matches!(self, Format::Flac | Format::Wav)
    }

    /// Containers where moving the index to the front helps streaming/previews.
    pub fn faststart(self) -> bool {
        matches!(self, Format::Mp4 | Format::Mov | Format::M4a)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    H265,
}

impl VideoCodec {
    pub fn name(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::H265 => "h265",
        }
    }
}

/// Work out the final format and codec.
/// Format: explicit option, else the input's own extension, else mp4.
/// Codec: h264 unless h265 was asked for.
pub fn resolve(input: &Path, format: Option<Format>, codec: Option<VideoCodec>) -> Result<(Format, VideoCodec)> {
    let fmt = format.or_else(|| Format::from_path(input)).unwrap_or(Format::Mp4);

    if let Some(c) = codec {
        if fmt == Format::Webm {
            return Err(format!(
                "webm always uses VP9, so {} can't be used with it (try mp4, mov or mkv)",
                c.name()
            )
            .into());
        }
        if fmt.is_audio() {
            return Err(format!("{} only applies to video formats, not .{}", c.name(), fmt.ext()).into());
        }
    }
    Ok((fmt, codec.unwrap_or(VideoCodec::H264)))
}
