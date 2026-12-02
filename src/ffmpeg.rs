use crate::{timecode, Result};
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

/// Cut [start, end] out of `input` and write a widely compatible MP4:
/// H.264 (High, yuv420p, even dimensions) + AAC stereo, faststart.
/// Re-encodes so the cut is frame accurate (stream copy can only cut on keyframes).
pub fn cut(input: &Path, output: &Path, start: f64, end: f64) -> Result<()> {
    let duration = end - start;

    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-stats", "-y"])
        // Seeking before -i is fast and frame accurate when re-encoding.
        .args(["-ss", &timecode::ffmpeg(start)])
        .arg("-i")
        .arg(input)
        .args(["-t", &timecode::ffmpeg(duration)])
        // First video stream, first audio stream if there is one.
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"])
        // Odd dimensions break yuv420p, so round down to even.
        .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"])
        .args(["-c:v", "libx264", "-preset", "medium", "-crf", "18"])
        .args(["-profile:v", "high", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-b:a", "192k", "-ac", "2", "-ar", "48000"])
        .args(["-movflags", "+faststart"])
        .arg(output)
        .status()
        .map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                "ffmpeg was not found - install it and make sure it is on your PATH".to_string()
            } else {
                format!("failed to run ffmpeg: {e}")
            }
        })?;

    if !status.success() {
        return Err(format!("ffmpeg failed ({status})").into());
    }

    let ok = std::fs::metadata(output).map(|m| m.len() > 0).unwrap_or(false);
    if !ok {
        return Err("ffmpeg produced no output - is the cut range inside the video?".into());
    }
    Ok(())
}
