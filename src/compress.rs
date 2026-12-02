use crate::{ffmpeg, Result};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Hardcoded Discord target size in MB.
pub const TARGET_MB: u64 = 19;

const TARGET_BYTES: u64 = TARGET_MB * 1_000_000;
/// Leave a little room for container overhead and bitrate wobble.
const OVERHEAD: f64 = 0.96;
const MIN_VIDEO_KBPS: f64 = 100.0;

/// Two-pass x264 encode aiming at TARGET_MB. Same compatible H.264/AAC MP4 flavour
/// as the cut itself. If the input is already small enough it is just copied.
pub fn compress(input: &Path, output: &Path, fallback_secs: f64) -> Result<()> {
    let size = fs::metadata(input)?.len();
    if size <= TARGET_BYTES {
        fs::copy(input, output)?;
        println!("Already under {TARGET_MB} MB, copied without re-encoding.");
        return Ok(());
    }

    let secs = ffmpeg::duration(input).filter(|d| *d > 0.0).unwrap_or(fallback_secs);
    let audio = ffmpeg::has_audio(input).unwrap_or(true);

    let total_kbps = TARGET_BYTES as f64 * 8.0 * OVERHEAD / secs / 1000.0;
    let audio_kbps = if !audio {
        0.0
    } else if total_kbps < 400.0 {
        64.0
    } else {
        128.0
    };

    let mut video_kbps = total_kbps - audio_kbps;
    if video_kbps < MIN_VIDEO_KBPS {
        eprintln!("cut: warning: clip is very long for {TARGET_MB} MB, quality will be poor and the size may overshoot");
        video_kbps = MIN_VIDEO_KBPS;
    }
    let video_kbps = video_kbps.floor() as u64;

    // Lower the resolution (short side) when the bitrate is tight.
    let short_side = match video_kbps {
        0..=599 => Some(480),
        600..=1499 => Some(720),
        _ => None,
    };

    println!("Target: video {video_kbps} kbps, audio {audio_kbps} kbps over {secs:.1} s");

    let log = std::env::temp_dir().join(format!("cut-{}-2pass", std::process::id()));
    let result = two_pass(input, output, video_kbps, audio_kbps as u64, audio, short_side, &log);
    cleanup(&log);
    result?;

    let out_size = fs::metadata(output)?.len();
    if out_size > TARGET_BYTES {
        eprintln!(
            "cut: warning: result is {:.1} MB, over the {TARGET_MB} MB target",
            out_size as f64 / 1_000_000.0
        );
    }
    Ok(())
}

fn two_pass(
    input: &Path,
    output: &Path,
    video_kbps: u64,
    audio_kbps: u64,
    audio: bool,
    short_side: Option<u32>,
    log: &Path,
) -> Result<()> {
    let video_args = |cmd: &mut Command, pass: &str| {
        cmd.arg("-i").arg(input).args(["-map", "0:v:0", "-sn", "-dn"]);
        if let Some(w) = short_side {
            cmd.args(["-vf", &scale_filter(w)]);
        }
        cmd.args(["-c:v", "libx264", "-preset", "medium", "-profile:v", "high"])
            .args(["-pix_fmt", "yuv420p", "-b:v", &format!("{video_kbps}k")])
            .args(["-pass", pass])
            .arg("-passlogfile")
            .arg(log);
    };

    println!("Pass 1/2");
    let mut p1 = ffmpeg::base();
    video_args(&mut p1, "1");
    p1.args(["-an", "-f", "null", if cfg!(windows) { "NUL" } else { "/dev/null" }]);
    ffmpeg::run(p1)?;

    println!("Pass 2/2");
    let mut p2 = ffmpeg::base();
    video_args(&mut p2, "2");
    if audio {
        p2.args(["-map", "0:a:0?", "-c:a", "aac", "-b:a", &format!("{audio_kbps}k")])
            .args(["-ac", "2", "-ar", "48000"]);
    } else {
        p2.arg("-an");
    }
    p2.args(["-movflags", "+faststart"]).arg(output);
    ffmpeg::run(p2)
}

/// Limit the shorter side to `w` pixels (never upscale), keep aspect, keep dimensions even.
fn scale_filter(w: u32) -> String {
    format!("scale='if(gt(iw,ih),-2,min({w},iw))':'if(gt(iw,ih),min({w},ih),-2)'")
}

/// Remove the two-pass log files ffmpeg leaves in the temp dir.
fn cleanup(log: &Path) {
    let (Some(dir), Some(prefix)) = (log.parent(), log.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return;
    };
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}
