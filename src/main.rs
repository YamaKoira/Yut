mod cli;
mod codec;
mod compress;
mod crop;
mod ffmpeg;
mod format;
mod open;
mod paths;
mod remove;
mod timecode;

use cli::Remove;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();

    match run(argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if e.is::<timecode::Microwave>() {
                eprintln!("{e}");
            } else {
                eprintln!("yut: error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(argv: Vec<String>) -> Result<()> {
    let args = match cli::parse(argv)? {
        cli::Parsed::Help => {
            println!("{}", cli::usage());
            return Ok(());
        }
        cli::Parsed::Version => {
            println!("yut {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        cli::Parsed::Run(a) => a,
    };

    if !args.input.is_file() {
        return Err(format!("input file not found: {}", args.input.display()).into());
    }

    // Real video or just sound (album art doesn't count)? Unknown (no ffprobe): treat it as video, as before.
    let has_video = ffmpeg::has_video(&args.input).unwrap_or(true);
    let in_audio = ffmpeg::audio_codec(&args.input);
    let (fmt, codec) = format::resolve(&args.input, args.format, args.codec, has_video, in_audio.as_deref())?;
    if args.mute && fmt.is_audio() {
        return Err("this file has no video, so muting it would leave nothing".into());
    }
    if args.mute && args.audio_copy {
        println!("Note: muting, so ac does nothing");
    }
    if args.crop.is_some() && fmt.is_audio() {
        return Err(format!("can't crop an audio-only output (.{}), pick a video format", fmt.ext()).into());
    }
    // A whole file where only the sound goes: copy the picture as it is.
    let copy_video = args.mute
        && args.range.is_none()
        && args.crop.is_none()
        && args.codec.is_none()
        && format::Format::from_path(&args.input) == Some(fmt);
    let extras = ffmpeg::Extras { crop: args.crop, audio_copy: args.audio_copy && !args.mute, mute: args.mute, copy_video };
    if let Some(c) = &args.crop {
        if c.is_odd() {
            println!("Note: odd crop sizes are rounded down to even ({}x{} -> {}x{})", c.w, c.h, c.w & !1, c.h & !1);
        }
        println!("Cropping to {}", c.describe());
    }
    let muting_only = args.mute && args.format.is_none() && args.codec.is_none();
    let plan = paths::Plan::new(&args.input, args.new, fmt, args.range.is_none(), args.crop.is_some(), muting_only);
    fs::create_dir_all(&plan.cut_dir)?;

    let finished: PathBuf;

    match args.range {
        // Cut a clip, then optionally shrink the clip for Discord
        Some((start, end)) => {
            println!(
                "Cutting {} [{} -> {}]",
                args.input.display(),
                timecode::pretty(start),
                timecode::pretty(end)
            );
            ffmpeg::encode(&args.input, &plan.cut_file, Some((start, end)), fmt, codec, extras)?;
            println!("Created: {}", plan.cut_file.display());
            // The cut file is already cropped: don't crop it twice.
            // Or muted twice, or its picture copied from a different file.
            let dc_extras = ffmpeg::Extras { crop: None, copy_video: false, ..extras };
            finished = if args.dc {
                make_dc(&plan, fmt, codec, Some(end - start), true, &plan.cut_file, dc_extras)?
            } else {
                plan.cut_file.clone()
            };
        }
        // Whole file: compress straight from the original, or just convert
        None => {
            finished = if args.dc {
                make_dc(&plan, fmt, codec, None, false, &args.input, ffmpeg::Extras { copy_video: false, ..extras })?
            } else {
                println!("Converting {} -> .{}", args.input.display(), fmt.ext());
                ffmpeg::encode(&args.input, &plan.cut_file, None, fmt, codec, extras)?;
                println!("Created: {}", plan.cut_file.display());
                plan.cut_file.clone()
            };
        }
    }

    // Open the finished file (a failure here is not worth failing the run over)
    if args.open {
        if let Err(e) = open::open(&finished) {
            eprintln!("yut: warning: {e}");
        }
    }

    // Get rid of the original, only after everything above succeeded
    match args.remove {
        Remove::Keep => {}
        Remove::Trash => {
            remove::trash(&args.input)?;
            println!("Moved original to trash: {}", args.input.display());
        }
        Remove::Delete => {
            remove::delete(&args.input)?;
            println!("Deleted original: {}", args.input.display());
        }
    }

    Ok(())
}

/// Make the Discord-sized file from `source`; returns its path.
fn make_dc(
    plan: &paths::Plan,
    fmt: format::Format,
    codec: format::VideoCodec,
    fallback_secs: Option<f64>,
    trusted: bool,
    source: &std::path::Path,
    extras: ffmpeg::Extras,
) -> Result<PathBuf> {
    if let Some(dir) = plan.dc_file.parent() {
        fs::create_dir_all(dir)?;
    }
    println!("Compressing for Discord ({} MB)...", compress::TARGET_MB);
    compress::compress(source, &plan.dc_file, fmt, codec, fallback_secs, trusted, extras)?;
    println!("Created: {}", plan.dc_file.display());
    Ok(plan.dc_file.clone())
}
