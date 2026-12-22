//! Yut as a library: cut a clip out of a video (or a piece out of a song) with ffmpeg,
//! optionally crop, mute, convert or squash it to Discord size.
//!
//! The `yut` command line program is a thin wrapper around this, and programs like Yuva
//! compile it in directly. Build a [`Job`], then call [`run`] with an [`Env`] that says
//! where ffmpeg is and where the progress messages go.
//!
//! ```no_run
//! let job = yut::Job {
//!     range: Some((36.0, 47.0)),
//!     dc: true,
//!     ..yut::Job::new("clip.mp4")
//! };
//! let tools = yut::Tools::default();
//! let mut report = |event: yut::Event| println!("{event:?}");
//! let finished = yut::run(&job, &mut yut::Env::new(&tools, &mut report)).unwrap();
//! ```

pub mod codec;
pub mod compress;
pub mod crop;
pub mod ffmpeg;
pub mod format;
pub mod open;
pub mod paths;
pub mod timecode;

pub use crop::Crop;
pub use format::{Format, VideoCodec};

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// ---------------------------------------------------------------------------
// What to do
// ---------------------------------------------------------------------------

/// One run of Yut. Opening the result and getting rid of the original are left to the
/// caller (the CLI's `o`, `d` and `dd`), because only the caller knows whether the file
/// is still in use.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub input: PathBuf,
    /// Some((start, end)) in seconds, or None for the whole file.
    pub range: Option<(f64, f64)>,
    /// Also make a Discord-sized copy.
    pub dc: bool,
    /// Put the results in a `cut` folder next to the input.
    pub new_folder: bool,
    /// None = the input's own format.
    pub format: Option<Format>,
    /// None = H.264.
    pub codec: Option<VideoCodec>,
    pub crop: Option<Crop>,
    /// Copy the audio as it is instead of re-encoding it.
    pub audio_copy: bool,
    /// Leave the sound out entirely.
    pub mute: bool,
}

impl Job {
    /// A job for `input` with nothing switched on (not runnable until something is).
    pub fn new(input: impl Into<PathBuf>) -> Self {
        Job {
            input: input.into(),
            range: None,
            dc: false,
            new_folder: false,
            format: None,
            codec: None,
            crop: None,
            audio_copy: false,
            mute: false,
        }
    }

    /// The mistakes that can be seen without looking at the file.
    pub fn check(&self) -> Result<()> {
        if let Some((start, end)) = self.range {
            if end <= start {
                return Err(format!(
                    "end ({}) must be after start ({})",
                    timecode::pretty(end),
                    timecode::pretty(start)
                )
                .into());
            }
        }
        let something = self.range.is_some()
            || self.dc
            || self.format.is_some()
            || self.codec.is_some()
            || self.crop.is_some()
            || self.mute;
        if !something {
            return Err(
                "nothing to do: for a whole file add dc, a format (webm, mp3...), h265, a crop or m, or give <start> <end>".into(),
            );
        }
        if self.mute && self.format.is_some_and(|f| f.is_audio()) {
            return Err("can't mute an audio-only output, nothing would be left (pick a video format)".into());
        }
        if self.crop.is_some() && self.format.is_some_and(|f| f.is_audio()) {
            return Err("can't crop an audio-only output, pick a video format (mp4, mov, mkv, webm)".into());
        }
        Ok(())
    }

    /// The same job as `yut` command line words (without the file), e.g. for showing
    /// what will be run: `0:36.000 0:47.000 dc webm c 470x450+120+40 ac`.
    pub fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some((start, end)) = self.range {
            args.push(timecode::clock(start));
            args.push(timecode::clock(end));
        }
        if self.dc {
            args.push("dc".into());
        }
        if self.new_folder {
            args.push("n".into());
        }
        if let Some(format) = self.format {
            args.push(format.ext().into());
        }
        if let Some(codec) = self.codec {
            args.push(codec.name().into());
        }
        if let Some(crop) = &self.crop {
            args.push("c".into());
            args.push(crop.arg());
        }
        if self.audio_copy {
            args.push("ac".into());
        }
        if self.mute {
            args.push("m".into());
        }
        args
    }
}

// ---------------------------------------------------------------------------
// Where things run, and what is reported
// ---------------------------------------------------------------------------

/// The ffmpeg and ffprobe programs. Default: both found on PATH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into() }
    }
}

impl Tools {
    /// Use this ffmpeg, and the ffprobe in the same folder when there is one there
    /// (otherwise ffprobe from PATH). A bare name like `ffmpeg` means PATH for both.
    pub fn with_ffmpeg(ffmpeg: impl Into<PathBuf>) -> Self {
        let ffmpeg: PathBuf = ffmpeg.into();
        let name = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
        let ffprobe = ffmpeg
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(|dir| dir.join(name))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("ffprobe"));
        Tools { ffmpeg, ffprobe }
    }
}

/// Flip it from any thread to stop a running job; ffmpeg is killed and the half-written
/// file removed. The run then fails with [`Cancelled`].
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The error a cancelled run ends with.
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// What a run tells you as it goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// What is happening ("Cutting ...", "Pass 1/2", notes).
    Info(String),
    /// Not quite what was asked, but the run goes on.
    Warning(String),
    /// An ffmpeg progress line; `seconds` is how far it is into the current encode.
    Progress { text: String, seconds: Option<f64> },
    /// Anything else ffmpeg printed (with Yut's quiet flags: its errors).
    Ffmpeg(String),
    /// A file was written. The last one is the finished file.
    Created(PathBuf),
}

/// Where a run happens: the tools, the progress callback and an optional cancel switch.
pub struct Env<'a> {
    pub(crate) tools: &'a Tools,
    cancel: Option<&'a Cancel>,
    report: &'a mut dyn FnMut(Event),
}

impl<'a> Env<'a> {
    pub fn new(tools: &'a Tools, report: &'a mut dyn FnMut(Event)) -> Self {
        Env { tools, cancel: None, report }
    }

    pub fn with_cancel(mut self, cancel: &'a Cancel) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub fn tools(&self) -> &Tools {
        self.tools
    }

    pub(crate) fn emit(&mut self, event: Event) {
        (self.report)(event);
    }

    pub(crate) fn info(&mut self, text: impl Into<String>) {
        self.emit(Event::Info(text.into()));
    }

    pub(crate) fn warn(&mut self, text: impl Into<String>) {
        self.emit(Event::Warning(text.into()));
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.is_some_and(Cancel::is_cancelled)
    }
}

/// True if `error` is a cancelled run.
pub fn is_cancelled(error: &(dyn std::error::Error + 'static)) -> bool {
    error.is::<Cancelled>()
}

/// Is everything that should be in `finished` there? For deciding whether the original can go. A damaged video can
/// end ffmpeg's work early without that counting as an error. Err says what is missing (also when it can't be
/// checked, without ffprobe).
pub fn is_complete(job: &Job, tools: &Tools, finished: &Path) -> std::result::Result<(), String> {
    let length = |path: &Path| ffmpeg::duration(tools, path).filter(|d| *d > 0.0);
    let Some(made) = length(finished) else {
        return Err(format!("couldn't check {}", finished.display()));
    };
    let source = length(&job.input);
    let wanted = match (job.range, source) {
        (Some((start, end)), Some(source)) => end.min(source) - start,
        (Some((start, end)), None) => end - start,
        (None, Some(source)) => source,
        (None, None) => return Err(format!("couldn't check {}", finished.display())),
    };
    // The length in the file is never exact; two seconds or 5 % is.
    if made + (wanted * 0.05).max(2.0) < wanted {
        return Err(format!("the result is {} long, not {}", timecode::pretty(made), timecode::pretty(wanted)));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------

/// Do the job. Returns the finished file: the cut (or converted) file, or with `dc` the
/// Discord-sized copy.
pub fn run(job: &Job, env: &mut Env) -> Result<PathBuf> {
    job.check()?;
    if !job.input.is_file() {
        return Err(format!("input file not found: {}", job.input.display()).into());
    }

    // Real video or just sound (album art doesn't count)? Unknown (no ffprobe): treat it as video.
    let has_video = ffmpeg::has_video(env.tools, &job.input).unwrap_or(true);
    let in_audio = ffmpeg::audio_codec(env.tools, &job.input);
    let (fmt, codec) = format::resolve(&job.input, job.format, job.codec, has_video, in_audio.as_deref())?;
    if job.mute && fmt.is_audio() {
        return Err("this file has no video, so muting it would leave nothing".into());
    }
    if job.mute && job.audio_copy {
        env.info("Note: muting, so ac does nothing");
    }
    if job.crop.is_some() && fmt.is_audio() {
        return Err(format!("can't crop an audio-only output (.{}), pick a video format", fmt.ext()).into());
    }
    // A whole file where only the sound goes: copy the picture as it is.
    let copy_video = job.mute
        && job.range.is_none()
        && job.crop.is_none()
        && job.codec.is_none()
        && Format::from_path(&job.input) == Some(fmt);
    let extras = ffmpeg::Extras { crop: job.crop, audio_copy: job.audio_copy && !job.mute, mute: job.mute, copy_video };
    if let Some(c) = &job.crop {
        if c.is_odd() {
            env.info(format!(
                "Note: odd crop sizes are rounded down to even ({}x{} -> {}x{})",
                c.w,
                c.h,
                c.w & !1,
                c.h & !1
            ));
        }
        env.info(format!("Cropping to {}", c.describe()));
    }
    let muting_only = job.mute && job.format.is_none() && job.codec.is_none();
    if let Some((start, _)) = job.range {
        if let Some(length) = ffmpeg::duration(env.tools, &job.input).filter(|d| *d > 0.0 && start >= *d) {
            return Err(format!(
                "the cut starts at {}, but the file is only {} long",
                timecode::pretty(start),
                timecode::pretty(length)
            )
            .into());
        }
    }

    let plan = paths::Plan::new(&job.input, job.new_folder, fmt, job.range.is_none(), job.crop.is_some(), muting_only, job.dc)?;
    let result = write_files(job, env, &plan, fmt, codec, extras);
    if result.is_err() {
        plan.clear();
    }
    result
}

/// The files themselves; their names are already taken (see [`paths::Plan`]).
fn write_files(
    job: &Job,
    env: &mut Env,
    plan: &paths::Plan,
    fmt: Format,
    codec: VideoCodec,
    extras: ffmpeg::Extras,
) -> Result<PathBuf> {
    match job.range {
        // Cut a clip, then optionally shrink the clip for Discord.
        Some((start, end)) => {
            env.info(format!(
                "Cutting {} [{} -> {}]",
                job.input.display(),
                timecode::pretty(start),
                timecode::pretty(end)
            ));
            ffmpeg::encode(env, &job.input, &plan.cut_file, Some((start, end)), fmt, codec, extras)?;
            env.emit(Event::Created(plan.cut_file.clone()));
            if !job.dc {
                return Ok(plan.cut_file.clone());
            }
            // The cut file is already cropped: don't crop it twice.
            // Or muted twice, or its picture copied from a different file.
            let dc_extras = ffmpeg::Extras { crop: None, copy_video: false, ..extras };
            make_dc(env, plan, fmt, codec, Some(end - start), true, &plan.cut_file, dc_extras)
        }
        // Whole file: compress straight from the original, or just convert.
        None if job.dc => {
            make_dc(env, plan, fmt, codec, None, false, &job.input, ffmpeg::Extras { copy_video: false, ..extras })
        }
        None => {
            env.info(format!("Converting {} -> .{}", job.input.display(), fmt.ext()));
            ffmpeg::encode(env, &job.input, &plan.cut_file, None, fmt, codec, extras)?;
            env.emit(Event::Created(plan.cut_file.clone()));
            Ok(plan.cut_file.clone())
        }
    }
}

/// Make the Discord-sized file from `source`; returns its path.
#[allow(clippy::too_many_arguments)]
fn make_dc(
    env: &mut Env,
    plan: &paths::Plan,
    fmt: Format,
    codec: VideoCodec,
    fallback_secs: Option<f64>,
    trusted: bool,
    source: &Path,
    extras: ffmpeg::Extras,
) -> Result<PathBuf> {
    env.info(format!("Compressing for Discord ({} MB)...", compress::TARGET_MB));
    compress::compress(env, source, &plan.dc_file, fmt, codec, fallback_secs, trusted, extras)?;
    env.emit(Event::Created(plan.dc_file.clone()));
    Ok(plan.dc_file.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_read_like_the_cli() {
        let job = Job {
            range: Some((36.0, 47.5)),
            dc: true,
            format: Some(Format::Webm),
            crop: Some(Crop { w: 470, h: 450, pos: Some((120, 40)) }),
            audio_copy: true,
            ..Job::new("a.mp4")
        };
        assert_eq!(job.args(), ["0:36.000", "0:47.500", "dc", "webm", "c", "470x450+120+40", "ac"]);
    }

    #[test]
    fn check_catches_the_usual() {
        assert!(Job::new("a.mp4").check().is_err());
        assert!(Job { range: Some((5.0, 5.0)), ..Job::new("a.mp4") }.check().is_err());
        assert!(Job { mute: true, format: Some(Format::Mp3), ..Job::new("a.mp4") }.check().is_err());
        assert!(Job { dc: true, ..Job::new("a.mp4") }.check().is_ok());
    }

    #[test]
    fn tools_with_bare_name_use_path() {
        let t = Tools::with_ffmpeg("ffmpeg");
        assert_eq!(t.ffprobe, PathBuf::from("ffprobe"));
    }
}
