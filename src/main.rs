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
    let plan = paths::Plan::new(&args.input, args.new, fmt);
    fs::create_dir_all(&plan.cut_dir)?;

    // 1) Cut
    println!(
        "Cutting {} [{} -> {}]",
        args.input.display(),
        timecode::pretty(args.start),
        timecode::pretty(args.end)
    );
    ffmpeg::cut(&args.input, &plan.cut_file, args.start, args.end, fmt, codec)?;
    println!("Created: {}", plan.cut_file.display());

    // 2) Discord-sized copy
    let mut finished = plan.cut_file.clone();
    if args.dc {
        if let Some(dir) = plan.dc_file.parent() {
            fs::create_dir_all(dir)?;
        }
        println!("Compressing for Discord ({} MB)...", compress::TARGET_MB);
        compress::compress(&plan.cut_file, &plan.dc_file, fmt, codec, args.end - args.start)?;
        println!("Created: {}", plan.dc_file.display());
        finished = plan.dc_file.clone();
    }

    // 3) Open the finished file (a failure here is not worth failing the run over)
    if args.open {
        if let Err(e) = open::open(&finished) {
            eprintln!("cut: warning: {e}");
        }
    }

    // 4) Get rid of the original, only after everything above succeeded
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
