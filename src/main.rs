mod cli;
mod codec;
mod compress;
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
                eprintln!("microwave");
            } else {
                eprintln!("cut: error: {e}");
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
        cli::Parsed::Run(a) => a,
    };

    if !args.input.is_file() {
        return Err(format!("input file not found: {}", args.input.display()).into());
    }

    let (fmt, codec) = format::resolve(&args.input, args.format, args.codec)?;
    let plan = paths::Plan::new(&args.input, args.new, fmt, args.range.is_none());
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
            ffmpeg::encode(&args.input, &plan.cut_file, Some((start, end)), fmt, codec)?;
            println!("Created: {}", plan.cut_file.display());
            finished = if args.dc {
                make_dc(&plan, fmt, codec, Some(end - start), true, &plan.cut_file)?
            } else {
                plan.cut_file.clone()
            };
        }
        // Whole file: compress straight from the original, or just convert
        None => {
            finished = if args.dc {
                make_dc(&plan, fmt, codec, None, false, &args.input)?
            } else {
                println!("Converting {} -> .{}", args.input.display(), fmt.ext());
                ffmpeg::encode(&args.input, &plan.cut_file, None, fmt, codec)?;
                println!("Created: {}", plan.cut_file.display());
                plan.cut_file.clone()
            };
        }
    }

    // Open the finished file (a failure here is not worth failing the run over)
    if args.open {
        if let Err(e) = open::open(&finished) {
            eprintln!("cut: warning: {e}");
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
) -> Result<PathBuf> {
    if let Some(dir) = plan.dc_file.parent() {
        fs::create_dir_all(dir)?;
    }
    println!("Compressing for Discord ({} MB)...", compress::TARGET_MB);
    compress::compress(source, &plan.dc_file, fmt, codec, fallback_secs, trusted)?;
    println!("Created: {}", plan.dc_file.display());
    Ok(plan.dc_file.clone())
}
