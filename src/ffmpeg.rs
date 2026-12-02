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

/// Cut [start, end] out of `input` and write a widely compatible MP4:
/// H.264 (High, yuv420p, even dimensions) + AAC stereo, faststart.
/// Re-encodes so the cut is frame accurate (stream copy can only cut on keyframes).
pub fn cut(input: &Path, output: &Path, start: f64, end: f64) -> Result<()> {
    let mut cmd = base();
    cmd
        // Seeking before -i is fast and frame accurate when re-encoding.
        .args(["-ss", &timecode::ffmpeg(start)])
        .arg("-i")
        .arg(input)
        .args(["-t", &timecode::ffmpeg(end - start)])
        // First video stream, first audio stream if there is one.
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"])
        // Odd dimensions break yuv420p, so round down to even.
        .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"])
        .args(["-c:v", "libx264", "-preset", "medium", "-crf", "18"])
        .args(["-profile:v", "high", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-b:a", "192k", "-ac", "2", "-ar", "48000"])
        .args(["-movflags", "+faststart"])
        .arg(output);
    run(cmd)?;

    let ok = std::fs::metadata(output).map(|m| m.len() > 0).unwrap_or(false);
    if !ok {
        return Err("ffmpeg produced no output - is the cut range inside the video?".into());
    }
    Ok(())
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
