use crate::codec;
use crate::crop::{self, Crop};
use crate::format::{Format, VideoCodec};
use crate::{timecode, Cancelled, Env, Event, Result, Tools};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

/// A command for a helper program. On Windows no console window flashes up (matters
/// when a GUI program like Yuva runs this).
pub(crate) fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        c.creation_flags(0x0800_0000);
    }
    c
}

/// A path that ffmpeg can only take for a file. By itself it reads `12:30 clip.mp4` as an address (of type "12")
/// and `-clip.mp4` as an option.
pub(crate) fn as_file(path: &Path) -> PathBuf {
    match path.components().next() {
        Some(Component::Normal(_)) => Path::new(".").join(path),
        _ => path.to_path_buf(),
    }
}

/// ffmpeg with our usual quiet-but-with-progress flags.
pub fn base(tools: &Tools) -> Command {
    let mut c = command(&tools.ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-stats", "-y"]);
    c
}

/// Run an ffmpeg command: its progress and messages go to the env's callback, a cancel
/// kills it, and failures become readable errors (with ffmpeg's last words in them).
pub fn run(env: &mut Env, mut cmd: Command) -> Result<()> {
    if env.cancelled() {
        return Err(Box::new(Cancelled));
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(format!(
                "ffmpeg was not found ({}) - install it and make sure it is on your PATH",
                env.tools.ffmpeg.display()
            )
            .into())
        }
        Err(e) => return Err(format!("failed to run ffmpeg: {e}").into()),
    };

    let (tx, rx) = mpsc::channel();
    let reader = child.stderr.take().map(|stderr| std::thread::spawn(move || read_lines(stderr, tx)));

    let mut last_message: Option<String> = None;
    let mut cancelled = false;
    loop {
        if env.cancelled() {
            cancelled = true;
            let _ = child.kill();
            break;
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if is_stats(&line) {
                    let seconds = stats_time(&line);
                    env.emit(Event::Progress { text: line, seconds });
                } else {
                    last_message = Some(line.clone());
                    env.emit(Event::Ffmpeg(line));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = child.wait();
    if let Some(reader) = reader {
        let _ = reader.join();
    }
    if cancelled || env.cancelled() {
        return Err(Box::new(Cancelled));
    }
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => match last_message {
            Some(msg) => Err(format!("ffmpeg failed ({s}): {msg}").into()),
            None => Err(format!("ffmpeg failed ({s})").into()),
        },
        Err(e) => Err(format!("failed to wait for ffmpeg: {e}").into()),
    }
}

/// Reads lines from ffmpeg's stderr. Progress lines end in a carriage return, so both
/// \r and \n end a line.
fn read_lines<R: Read>(mut reader: R, tx: Sender<String>) {
    let mut chunk = [0u8; 4096];
    let mut line: Vec<u8> = Vec::new();
    let send = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line).trim().to_string();
        line.clear();
        if !text.is_empty() {
            let _ = tx.send(text);
        }
    };
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        for &byte in &chunk[..count] {
            if byte == b'\r' || byte == b'\n' {
                if !line.is_empty() {
                    send(&mut line);
                }
            } else {
                line.push(byte);
            }
        }
    }
    if !line.is_empty() {
        send(&mut line);
    }
}

fn is_stats(line: &str) -> bool {
    line.contains("time=") && (line.contains("bitrate=") || line.contains("speed="))
}

/// ffmpeg prints `time=00:00:12.34` while it works. None for `time=N/A`.
pub fn stats_time(line: &str) -> Option<f64> {
    let rest = line.split("time=").nth(1)?;
    let token = rest.split_whitespace().next()?;
    let mut total = 0.0;
    for part in token.split(':') {
        total = total * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(total)
}

/// After a cancel or an error, remove what ffmpeg was halfway through writing.
pub(crate) fn tidy_on_failure(result: Result<()>, output: &Path) -> Result<()> {
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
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
    env: &mut Env,
    input: &Path,
    output: &Path,
    range: Option<(f64, f64)>,
    fmt: Format,
    codec: VideoCodec,
    extras: Extras,
) -> Result<()> {
    let mut cmd = base(env.tools);
    if let Some((start, _)) = range {
        // Seeking before -i is fast and frame accurate when re-encoding.
        cmd.args(["-ss", &timecode::ffmpeg(start)]);
    }
    cmd.arg("-i").arg(as_file(input));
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
    } else if extras.audio_copy && copyable_audio(env, input, fmt) {
        cmd.args(["-c:a", "copy"]);
    } else {
        codec::audio_quality(&mut cmd, fmt);
    }
    codec::container(&mut cmd, fmt);
    cmd.arg(as_file(output));
    tidy_on_failure(run(env, cmd), output)?;

    // Past the end of the video ffmpeg is content to write a file with nothing in it (no length, no streams).
    let written = std::fs::metadata(output).map(|m| m.len() > 0).unwrap_or(false);
    let empty = match duration_text(env.tools, output) {
        Some(text) => !text.parse::<f64>().is_ok_and(|secs| secs > 0.0),
        None => false,
    };
    if !written || empty {
        let _ = std::fs::remove_file(output);
        return Err(match range {
            Some(_) => "nothing came out - is the cut range inside the video?".into(),
            None => "ffmpeg produced no output".into(),
        });
    }
    Ok(())
}

/// Codec name of the first audio stream. None = no audio stream, or ffprobe failed.
pub fn audio_codec(tools: &Tools, path: &Path) -> Option<String> {
    probe(tools, path, "a:0", "codec_name").and_then(|v| v.into_iter().next())
}

/// For `ac`: true if the audio can be copied into `fmt`. Warns when it can't
/// (and says nothing when there's no audio at all).
pub fn copyable_audio(env: &mut Env, path: &Path, fmt: Format) -> bool {
    match audio_codec(env.tools, path) {
        Some(name) if codec::copy_ok(fmt, &name) => true,
        Some(name) => {
            env.warn(format!("{name} audio can't be copied into .{}, re-encoding it instead", fmt.ext()));
            false
        }
        None => false,
    }
}

/// Average bitrate of the first audio stream in kbps. Uses the stream's bit_rate when the
/// container has one, otherwise adds up the audio packet sizes (mkv/webm often lack it).
pub fn audio_kbps(tools: &Tools, path: &Path, secs: f64) -> Option<f64> {
    if let Some(v) = probe(tools, path, "a:0", "bit_rate") {
        if let Some(bps) = v.first().and_then(|b| b.parse::<f64>().ok()).filter(|b| *b > 0.0) {
            return Some(bps / 1000.0);
        }
    }
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "packet=size", "-of", "csv=p=0"])
        .arg(as_file(path))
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
pub fn probe(tools: &Tools, path: &Path, select: &str, fields: &str) -> Option<Vec<String>> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-select_streams", select])
        .args(["-show_entries", &format!("stream={fields}"), "-of", "csv=p=0"])
        .arg(as_file(path))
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
pub fn duration(tools: &Tools, path: &Path) -> Option<f64> {
    duration_text(tools, path)?.parse().ok()
}

/// What ffprobe says the duration is ("N/A" for a file without anything in it). None if ffprobe is unavailable or
/// can't read the file.
fn duration_text(tools: &Tools, path: &Path) -> Option<String> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration"])
        .args(["-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(as_file(path))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether the file has real video: a video stream that isn't album art (mp3/flac/m4a covers show up as a
/// one-picture video stream). None if ffprobe is unavailable.
pub fn has_video(tools: &Tools, path: &Path) -> Option<bool> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-select_streams", "v"])
        .args(["-show_entries", "stream=codec_type:stream_disposition=attached_pic", "-of", "csv=p=0"])
        .arg(as_file(path))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // One line per video stream: "video,0" (real) or "video,1" (attached picture).
    Some(String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim().ends_with(",0") || l.trim() == "video"))
}

/// Whether the file has an audio stream. None if ffprobe is unavailable.
pub fn has_audio(tools: &Tools, path: &Path) -> Option<bool> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=codec_type", "-of", "csv=p=0"])
        .arg(as_file(path))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_names_stay_files() {
        assert_eq!(as_file(Path::new("12:30 clip.mp4")), Path::new("./12:30 clip.mp4"));
        assert!(as_file(Path::new("-clip.mp4")).to_string_lossy().starts_with('.'));
        assert_eq!(as_file(Path::new("../a.mp4")), Path::new("../a.mp4"));
        let full = std::env::temp_dir().join("a.mp4");
        assert_eq!(as_file(&full), full);
    }

    #[test]
    fn reads_progress_time() {
        let line = "frame=  120 fps= 60 q=28.0 size=     256KiB time=00:01:02.50 bitrate= 335.5kbits/s speed=2.01x";
        assert!(is_stats(line));
        assert_eq!(stats_time(line), Some(62.5));
        assert_eq!(stats_time("size=N/A time=N/A bitrate=N/A"), None);
    }
}
