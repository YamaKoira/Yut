use crate::codec;
use crate::ffmpeg;
use crate::format::{Format, VideoCodec};
use crate::Result;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Hardcoded Discord target size in MB.
pub const TARGET_MB: u64 = 19;

const TARGET_BYTES: u64 = TARGET_MB * 1_000_000;
/// Leave a little room for container overhead and bitrate wobble.
const OVERHEAD: f64 = 0.96;
const MIN_VIDEO_KBPS: f64 = 100.0;

/// Shrink `input` to about TARGET_MB as `fmt`.
/// Video: two-pass encode at a computed bitrate. Audio: one pass at a computed bitrate.
///
/// `trusted` means the input was just made by this tool in exactly the target
/// format/codec (the cut file). Otherwise it is checked with ffprobe, and a file that is
/// already small AND already in the right format/codec is copied; everything else is
/// re-encoded (never to a bitrate above what the source already had).
pub fn compress(
    input: &Path,
    output: &Path,
    fmt: Format,
    codec: VideoCodec,
    fallback_secs: Option<f64>,
    trusted: bool,
) -> Result<()> {
    let size = fs::metadata(input)?.len();
    let compatible = trusted || is_compatible(input, fmt, codec);

    if size <= TARGET_BYTES && compatible {
        fs::copy(input, output)?;
        println!("Already under {TARGET_MB} MB and in the right format, copied without re-encoding.");
        return Ok(());
    }

    if fmt.is_lossless() {
        return lossless(input, output, fmt, codec, compatible);
    }

    let secs = ffmpeg::duration(input)
        .filter(|d| *d > 0.0)
        .or(fallback_secs)
        .ok_or("could not read the duration (is ffprobe installed?)")?;

    let budget_kbps = TARGET_BYTES as f64 * 8.0 * OVERHEAD / secs / 1000.0;
    // Don't inflate a small source up to the full budget.
    let source_kbps = size as f64 * 8.0 / secs / 1000.0;
    let total_kbps = budget_kbps.min(source_kbps);

    if fmt.is_audio() {
        audio_only(input, output, fmt, total_kbps, secs)?;
    } else {
        video(input, output, fmt, codec, total_kbps, secs)?;
    }

    let out_size = fs::metadata(output)?.len();
    if out_size > TARGET_BYTES {
        eprintln!(
            "yut: warning: result is {:.1} MB, over the {TARGET_MB} MB target",
            out_size as f64 / 1_000_000.0
        );
    }
    Ok(())
}

/// flac/wav can't be shrunk, only converted. Works only if the converted file happens to fit.
fn lossless(input: &Path, output: &Path, fmt: Format, codec: VideoCodec, compatible: bool) -> Result<()> {
    let too_big = || {
        format!(
            "{} is lossless and can't be shrunk to {TARGET_MB} MB - use opus, mp3, m4a or ogg",
            fmt.ext()
        )
    };
    if compatible {
        // Already in this format, and bigger than the target.
        return Err(too_big().into());
    }
    ffmpeg::encode(input, output, None, fmt, codec)?;
    if fs::metadata(output)?.len() > TARGET_BYTES {
        let _ = fs::remove_file(output);
        return Err(too_big().into());
    }
    Ok(())
}

/// Is the file already in exactly the format/codec we would produce?
/// Checks the extension, the stream codecs and (for video) yuv420p.
fn is_compatible(input: &Path, fmt: Format, codec: VideoCodec) -> bool {
    if Format::from_path(input) != Some(fmt) {
        return false;
    }

    let audio = match ffmpeg::probe(input, "a:0", "codec_name") {
        Some(v) => v.into_iter().next(),
        None => return false,
    };
    match &audio {
        Some(a) => {
            let ok = match fmt {
                Format::Mp4 | Format::Mov | Format::Mkv | Format::M4a => a == "aac",
                Format::Webm | Format::Opus => a == "opus",
                Format::Mp3 => a == "mp3",
                Format::Ogg => a == "vorbis",
                Format::Flac => a == "flac",
                Format::Wav => a.starts_with("pcm_"),
            };
            if !ok {
                return false;
            }
        }
        None if fmt.is_audio() => return false,
        None => {}
    }
    if fmt.is_audio() {
        return true;
    }

    let want = match (fmt, codec) {
        (Format::Webm, _) => "vp9",
        (_, VideoCodec::H264) => "h264",
        (_, VideoCodec::H265) => "hevc",
    };
    match ffmpeg::probe(input, "v:0", "codec_name,pix_fmt") {
        Some(v) => v.len() == 2 && v[0] == want && v[1] == "yuv420p",
        None => false,
    }
}

fn audio_only(input: &Path, output: &Path, fmt: Format, total_kbps: f64, secs: f64) -> Result<()> {
    let min = if fmt == Format::Mp3 { 32.0 } else { 16.0 };
    if total_kbps < min {
        eprintln!("yut: warning: clip is very long for {TARGET_MB} MB, quality will be poor and the size may overshoot");
    }
    let mut kbps = total_kbps.clamp(min, 320.0).floor() as u64;
    println!("Target: audio {kbps} kbps over {secs:.1} s");

    // Same overshoot guard as video: retry once, scaled down, if the first try is too big.
    for attempt in 1..=2 {
        let mut cmd = ffmpeg::base();
        cmd.arg("-i").arg(input).args(["-map", "0:a:0", "-vn", "-sn", "-dn"]);
        codec::audio_bitrate(&mut cmd, fmt, kbps);
        codec::container(&mut cmd, fmt);
        cmd.arg(output);
        ffmpeg::run(cmd)?;

        let out_size = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
        if out_size <= TARGET_BYTES || attempt == 2 {
            break;
        }
        let new_kbps = ((kbps as f64 * TARGET_BYTES as f64 / out_size as f64 * 0.95).floor() as u64).max(min as u64);
        if new_kbps >= kbps {
            break;
        }
        println!("Came out at {:.1} MB, retrying at {new_kbps} kbps", out_size as f64 / 1_000_000.0);
        kbps = new_kbps;
    }
    Ok(())
}

fn video(input: &Path, output: &Path, fmt: Format, vcodec: VideoCodec, total_kbps: f64, secs: f64) -> Result<()> {
    let audio = ffmpeg::has_audio(input).unwrap_or(true);
    let audio_kbps = if !audio {
        0.0
    } else if total_kbps < 400.0 {
        64.0
    } else {
        128.0
    };

    let mut video_kbps = total_kbps - audio_kbps;
    if video_kbps < MIN_VIDEO_KBPS {
        eprintln!("yut: warning: clip is very long for {TARGET_MB} MB, quality will be poor and the size may overshoot");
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

    let log = std::env::temp_dir().join(format!("yut-{}-2pass", std::process::id()));

    // Rate control can overshoot (noisy footage, x265, VP9). If the first attempt lands over
    // the target, retry once with the bitrate scaled down by how far it overshot.
    let mut kbps = video_kbps;
    let mut result = Ok(());
    for attempt in 1..=2 {
        result = two_pass(input, output, fmt, vcodec, kbps, audio_kbps as u64, audio, short_side, &log);
        cleanup(&log);
        if result.is_err() {
            break;
        }
        let out_size = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
        if out_size <= TARGET_BYTES || attempt == 2 {
            break;
        }
        let scaled = kbps as f64 * TARGET_BYTES as f64 / out_size as f64 * 0.95;
        let new_kbps = scaled.max(MIN_VIDEO_KBPS).floor() as u64;
        if new_kbps >= kbps {
            break;
        }
        println!(
            "Came out at {:.1} MB, retrying at {new_kbps} kbps",
            out_size as f64 / 1_000_000.0
        );
        kbps = new_kbps;
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn two_pass(
    input: &Path,
    output: &Path,
    fmt: Format,
    vcodec: VideoCodec,
    video_kbps: u64,
    audio_kbps: u64,
    audio: bool,
    short_side: Option<u32>,
    log: &Path,
) -> Result<()> {
    let video_args = |cmd: &mut Command, pass: &str| {
        cmd.arg("-i").arg(input).args(["-map", "0:v:0", "-sn", "-dn"]);
        match short_side {
            Some(w) => cmd.args(["-vf", &scale_filter(w)]),
            None => cmd.args(["-vf", codec::SCALE_EVEN]),
        };
        codec::video_bitrate(cmd, fmt, vcodec, video_kbps);
        cmd.args(["-pass", pass]).arg("-passlogfile").arg(log);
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
        p2.args(["-map", "0:a:0?"]);
        codec::audio_bitrate(&mut p2, fmt, audio_kbps);
    } else {
        p2.arg("-an");
    }
    codec::container(&mut p2, fmt);
    p2.arg(output);
    ffmpeg::run(p2)
}

/// Limit the shorter side to `w` pixels (never upscale), keep aspect, keep dimensions even.
fn scale_filter(w: u32) -> String {
    format!(
        "scale='if(gt(iw,ih),-2,trunc(min({w},iw)/2)*2)':'if(gt(iw,ih),trunc(min({w},ih)/2)*2,-2)'"
    )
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
