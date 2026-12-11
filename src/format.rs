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

/// Codec names of lossless audio (a sound-only file in one of these defaults to flac).
fn lossless_audio(codec: &str) -> bool {
    codec.starts_with("pcm_") || matches!(codec, "flac" | "alac" | "ape" | "wavpack" | "tta" | "mlp" | "truehd")
}

/// The output format for a sound-only input that has no format of its own here (aac, wma, aiff, m4b...).
fn audio_default(audio_codec: Option<&str>) -> Format {
    match audio_codec {
        Some(c) if lossless_audio(c) => Format::Flac,
        _ => Format::M4a,
    }
}

/// Work out the final format and codec.
/// Format: explicit option, else the input's own extension, else mp4. A sound-only input stays sound:
/// its own format if Yut can write it, otherwise flac (lossless sources) or m4a.
/// Codec: h264 unless h265 was asked for.
/// `has_video`: whether the input has real video (album art doesn't count); `audio_codec`: its first audio stream.
pub fn resolve(
    input: &Path,
    format: Option<Format>,
    codec: Option<VideoCodec>,
    has_video: bool,
    audio_codec: Option<&str>,
) -> Result<(Format, VideoCodec)> {
    if let Some(f) = format {
        if !f.is_audio() && !has_video {
            return Err(format!(
                "{} has no video, so it can't become .{} - pick an audio format (opus flac mp3 m4a ogg wav)",
                input.display(),
                f.ext()
            )
            .into());
        }
    }
    let fmt = match format {
        Some(f) => f,
        None => match Format::from_path(input) {
            Some(f) if f.is_audio() || has_video => f,
            // A video container with only sound in it (an .mkv or .webm of music), or an unknown extension.
            _ if !has_video => audio_default(audio_codec),
            _ => Format::Mp4,
        },
    };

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_only_inputs_stay_sound() {
        let r = |name: &str, fmt: Option<Format>, video: bool, codec: Option<&str>| resolve(Path::new(name), fmt, None, video, codec);
        assert_eq!(r("song.mp3", None, false, Some("mp3")).unwrap().0, Format::Mp3);
        assert_eq!(r("song.aac", None, false, Some("aac")).unwrap().0, Format::M4a);
        assert_eq!(r("song.aiff", None, false, Some("pcm_s16be")).unwrap().0, Format::Flac);
        assert_eq!(r("album.mkv", None, false, Some("flac")).unwrap().0, Format::Flac);
        assert_eq!(r("song.aac", Some(Format::Opus), false, Some("aac")).unwrap().0, Format::Opus);
        assert!(r("song.mp3", Some(Format::Mp4), false, Some("mp3")).is_err());
        // Videos are as before.
        assert_eq!(r("clip.avi", None, true, Some("mp3")).unwrap().0, Format::Mp4);
        assert_eq!(r("clip.webm", None, true, Some("opus")).unwrap().0, Format::Webm);
    }
}
