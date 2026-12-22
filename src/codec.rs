//! Encoder settings per format. Everything aims at "plays almost anywhere":
//! H.264 High + yuv420p + AAC for mp4/mov/mkv, VP9 + Opus for webm.
use crate::format::{Format, VideoCodec};
use std::path::Path;
use std::process::Command;

/// Rounds odd dimensions down to even (yuv420p needs even sizes).
pub const SCALE_EVEN: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";

/// Hint for Apple players: HEVC in mp4/mov must be tagged hvc1.
fn hvc1(cmd: &mut Command, fmt: Format) {
    if matches!(fmt, Format::Mp4 | Format::Mov) {
        cmd.args(["-tag:v", "hvc1"]);
    }
}

/// Video, constant quality (used for the cut itself).
pub fn video_quality(cmd: &mut Command, fmt: Format, codec: VideoCodec) {
    match (fmt, codec) {
        (Format::Webm, _) => {
            cmd.args(["-c:v", "libvpx-vp9", "-crf", "28", "-b:v", "0"])
                .args(["-row-mt", "1", "-deadline", "good", "-cpu-used", "3", "-pix_fmt", "yuv420p"]);
        }
        (_, VideoCodec::H264) => {
            cmd.args(["-c:v", "libx264", "-preset", "medium", "-crf", "18"])
                .args(["-profile:v", "high", "-pix_fmt", "yuv420p"]);
        }
        (_, VideoCodec::H265) => {
            cmd.args(["-c:v", "libx265", "-preset", "medium", "-crf", "20"])
                .args(["-pix_fmt", "yuv420p", "-x265-params", "log-level=error"]);
            hvc1(cmd, fmt);
        }
    }
}

/// Video, target bitrate (used for the Discord-sized copy). `pass`: "1" or "2", and where the first pass keeps
/// its notes for the second.
pub fn video_bitrate(cmd: &mut Command, fmt: Format, codec: VideoCodec, kbps: u64, pass: (&str, &Path)) {
    let rate = format!("{kbps}k");
    let (number, log) = pass;
    let two_pass = |cmd: &mut Command| {
        cmd.args(["-pass", number]).arg("-passlogfile").arg(log);
    };
    match (fmt, codec) {
        (Format::Webm, _) => {
            cmd.args(["-c:v", "libvpx-vp9", "-b:v", &rate])
                .args(["-row-mt", "1", "-deadline", "good", "-cpu-used", "3", "-pix_fmt", "yuv420p"]);
            two_pass(cmd);
        }
        (_, VideoCodec::H264) => {
            cmd.args(["-c:v", "libx264", "-preset", "medium", "-b:v", &rate])
                .args(["-profile:v", "high", "-pix_fmt", "yuv420p"]);
            two_pass(cmd);
        }
        (_, VideoCodec::H265) => {
            // x265 takes no notice of ffmpeg's own -pass: it has to be told itself.
            let params = format!("log-level=error:pass={number}:stats={}", x265_path(log));
            cmd.args(["-c:v", "libx265", "-preset", "medium", "-b:v", &rate])
                .args(["-pix_fmt", "yuv420p", "-x265-params", &params]);
            hvc1(cmd, fmt);
        }
    }
}

/// A path inside `-x265-params`, where `:` separates the options (so `C:` needs a backslash, and backslashes
/// can't be used for the folders).
fn x265_path(path: &Path) -> String {
    let mut text = String::new();
    for c in path.to_string_lossy().chars() {
        match c {
            '\\' if cfg!(windows) => text.push('/'),
            '\\' | ':' | '\'' | '=' | ' ' => text.extend(['\\', c]),
            _ => text.push(c),
        }
    }
    text
}

/// Audio, constant quality (used for the cut itself).
pub fn audio_quality(cmd: &mut Command, fmt: Format) {
    match fmt {
        Format::Mp4 | Format::Mov | Format::Mkv | Format::M4a => {
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-ac", "2", "-ar", "48000"]);
        }
        Format::Webm | Format::Opus => {
            cmd.args(["-c:a", "libopus", "-b:a", "128k", "-ac", "2"]);
        }
        Format::Mp3 => {
            cmd.args(["-c:a", "libmp3lame", "-q:a", "2", "-ac", "2"]);
        }
        Format::Ogg => {
            cmd.args(["-c:a", "libvorbis", "-q:a", "5", "-ac", "2"]);
        }
        Format::Flac => {
            cmd.args(["-c:a", "flac"]);
        }
        Format::Wav => {
            cmd.args(["-c:a", "pcm_s16le"]);
        }
    }
}

/// Audio, target bitrate (lossy formats only; flac/wav are handled before this).
pub fn audio_bitrate(cmd: &mut Command, fmt: Format, kbps: u64) {
    let rate = format!("{kbps}k");
    match fmt {
        Format::Mp4 | Format::Mov | Format::Mkv | Format::M4a => {
            cmd.args(["-c:a", "aac", "-b:a", &rate, "-ac", "2", "-ar", "48000"]);
        }
        Format::Webm | Format::Opus => {
            // Constrained VBR keeps the average close to the target (plain VBR can drift a lot).
            cmd.args(["-c:a", "libopus", "-b:a", &rate, "-vbr", "constrained", "-ac", "2"]);
        }
        Format::Mp3 => {
            cmd.args(["-c:a", "libmp3lame", "-b:a", &rate, "-ac", "2"]);
        }
        Format::Ogg => {
            cmd.args(["-c:a", "libvorbis", "-b:a", &rate, "-ac", "2"]);
        }
        Format::Flac | Format::Wav => {}
    }
}

/// Can audio in codec `name` (ffprobe's codec_name) be copied untouched into `fmt`?
/// Kept on the safe side: only combinations that play back properly.
pub fn copy_ok(fmt: Format, name: &str) -> bool {
    match fmt {
        Format::Mkv => true,
        Format::Mp4 => matches!(name, "aac" | "mp3" | "alac" | "ac3" | "eac3" | "opus" | "flac"),
        Format::Mov => matches!(name, "aac" | "mp3" | "alac" | "ac3" | "eac3") || name.starts_with("pcm_"),
        Format::Webm => matches!(name, "opus" | "vorbis"),
        Format::Opus => name == "opus",
        Format::Ogg => matches!(name, "vorbis" | "opus" | "flac"),
        Format::Mp3 => name == "mp3",
        Format::M4a => matches!(name, "aac" | "alac"),
        Format::Flac => name == "flac",
        Format::Wav => name.starts_with("pcm_"),
    }
}

/// Container flags.
pub fn container(cmd: &mut Command, fmt: Format) {
    if fmt.faststart() {
        cmd.args(["-movflags", "+faststart"]);
    }
}
