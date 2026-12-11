use crate::codec;
use crate::crop::{self, Crop};
use crate::format::{Format, VideoCodec};
use crate::{timecode, Result};
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

/// ffmpeg with our usual quiet-but-with-progress flags.
pub fn base() -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-stats", "-y"]);
    c
}

/// Run an ffmpeg command and turn failures into readable errors.
pub fn run(mut cmd: Command) -> Result<()> {
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("ffmpeg failed ({s})").into()),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            Err("ffmpeg was not found - install it and make sure it is on your PATH".into())
        }
        Err(e) => Err(format!("failed to run ffmpeg: {e}").into()),
    }
}

/// Extra work on top of the plain encode.
#[derive(Debug, Clone, Copy, Default)]
pub struct Extras {
    pub crop: Option<Crop>,
    pub audio_copy: bool,
    /// Leave the sound out.
    pub mute: bool,
    /// Copy the video stream as it is (a whole file where nothing but muting changes).
    pub copy_video: bool,
}

/// Encode `input` to `output` as `fmt`, optionally only the (start, end) range in seconds.
/// Re-encodes so cuts are frame accurate (stream copy can only cut on keyframes).
pub fn encode(
    input: &Path,
    output: &Path,
    range: Option<(f64, f64)>,
    fmt: Format,
    codec: VideoCodec,
    extras: Extras,
) -> Result<()> {
    let mut cmd = base();
    if let Some((start, _)) = range {
        // Seeking before -i is fast and frame accurate when re-encoding.
        cmd.args(["-ss", &timecode::ffmpeg(start)]);
    }
    cmd.arg("-i").arg(input);
    if let Some((start, end)) = range {
        cmd.args(["-t", &timecode::ffmpeg(end - start)]);
    }

    let mute = extras.mute && !fmt.is_audio();
    if fmt.is_audio() {
        cmd.args(["-map", "0:a:0", "-vn", "-sn", "-dn"]);
    } else if extras.copy_video {
        // Nothing about the picture changes: copy it, no re-encode.
        cmd.args(["-map", "0:v:0", "-sn", "-dn", "-c:v", "copy"]);
    } else {
        // First video stream, first audio stream if there is one (none when muting).
        cmd.args(["-map", "0:v:0"]);
        if !mute {
            cmd.args(["-map", "0:a:0?"]);
        }
        cmd.args(["-sn", "-dn"]).args(["-vf", &crop::chain(extras.crop.as_ref(), codec::SCALE_EVEN)]);
        codec::video_quality(&mut cmd, fmt, codec);
    }
    if mute {
        cmd.arg("-an");
    } else if extras.audio_copy && copyable_audio(input, fmt) {
        cmd.args(["-c:a", "copy"]);
    } else {
        codec::audio_quality(&mut cmd, fmt);
    }
    codec::container(&mut cmd, fmt);
    cmd.arg(output);
    run(cmd)?;

    let ok = std::fs::metadata(output).map(|m| m.len() > 0).unwrap_or(false);
    if !ok {
        return Err("ffmpeg produced no output - is the cut range inside the video?".into());
    }
    Ok(())
}

/// Codec name of the first audio stream. None = no audio stream, or ffprobe failed.
pub fn audio_codec(path: &Path) -> Option<String> {
    probe(path, "a:0", "codec_name").and_then(|v| v.into_iter().next())
}

/// For `ac`: true if the audio can be copied into `fmt`. Prints a warning when it can't
/// (and says nothing when there's no audio at all).
pub fn copyable_audio(path: &Path, fmt: Format) -> bool {
    match audio_codec(path) {
        Some(name) if codec::copy_ok(fmt, &name) => true,
        Some(name) => {
            eprintln!("yut: warning: {name} audio can't be copied into .{}, re-encoding it instead", fmt.ext());
            false
        }
        None => false,
    }
}

/// Average bitrate of the first audio stream in kbps. Uses the stream's bit_rate when the
/// container has one, otherwise adds up the audio packet sizes (mkv/webm often lack it).
pub fn audio_kbps(path: &Path, secs: f64) -> Option<f64> {
    if let Some(v) = probe(path, "a:0", "bit_rate") {
        if let Some(bps) = v.first().and_then(|b| b.parse::<f64>().ok()).filter(|b| *b > 0.0) {
            return Some(bps / 1000.0);
        }
    }
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "packet=size", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() || secs <= 0.0 {
        return None;
    }
    let bytes: u64 = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().trim_end_matches(',').parse::<u64>().ok())
        .sum();
    (bytes > 0).then(|| bytes as f64 * 8.0 / secs / 1000.0)
}

/// Ask ffprobe for fields of one stream (e.g. select "v:0", fields "codec_name,pix_fmt").
/// None = ffprobe unavailable/failed. Some(empty) = no such stream.
pub fn probe(path: &Path, select: &str, fields: &str) -> Option<Vec<String>> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", select])
        .args(["-show_entries", &format!("stream={fields}"), "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        Some(Vec::new())
    } else {
        Some(line.split(',').map(|x| x.trim().to_string()).collect())
    }
}

/// Duration in seconds via ffprobe (ships with ffmpeg). None if unavailable.
pub fn duration(path: &Path) -> Option<f64> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration"])
        .args(["-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Whether the file has real video: a video stream that isn't album art (mp3/flac/m4a covers show up as a
/// one-picture video stream). None if ffprobe is unavailable.
pub fn has_video(path: &Path) -> Option<bool> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v"])
        .args(["-show_entries", "stream=codec_type:stream_disposition=attached_pic", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // One line per video stream: "video,0" (real) or "video,1" (attached picture).
    Some(String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim().ends_with(",0") || l.trim() == "video"))
}

/// Whether the file has an audio stream. None if ffprobe is unavailable.
pub fn has_audio(path: &Path) -> Option<bool> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=codec_type", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
}
