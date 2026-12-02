use crate::codec;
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

/// Encode `input` to `output` as `fmt`, optionally only the (start, end) range in seconds.
/// Re-encodes so cuts are frame accurate (stream copy can only cut on keyframes).
pub fn encode(input: &Path, output: &Path, range: Option<(f64, f64)>, fmt: Format, codec: VideoCodec) -> Result<()> {
    let mut cmd = base();
    if let Some((start, _)) = range {
        // Seeking before -i is fast and frame accurate when re-encoding.
        cmd.args(["-ss", &timecode::ffmpeg(start)]);
    }
    cmd.arg("-i").arg(input);
    if let Some((start, end)) = range {
        cmd.args(["-t", &timecode::ffmpeg(end - start)]);
    }

    if fmt.is_audio() {
        cmd.args(["-map", "0:a:0", "-vn", "-sn", "-dn"]);
    } else {
        // First video stream, first audio stream if there is one.
        cmd.args(["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"])
            .args(["-vf", codec::SCALE_EVEN]);
        codec::video_quality(&mut cmd, fmt, codec);
    }
    codec::audio_quality(&mut cmd, fmt);
    codec::container(&mut cmd, fmt);
    cmd.arg(output);
    run(cmd)?;

    let ok = std::fs::metadata(output).map(|m| m.len() > 0).unwrap_or(false);
    if !ok {
        return Err("ffmpeg produced no output - is the cut range inside the video?".into());
    }
    Ok(())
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
