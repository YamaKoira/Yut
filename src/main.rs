mod cli;
mod discord;
mod ffmpeg;
mod paths;
mod timecode;

use std::fs;
use std::process::ExitCode;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();

    match run(argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cut: error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(argv: Vec<String>) -> Result<()> {
    let args = match cli::parse(argv)? {
        cli::Parsed::Help => {
            println!("{}", cli::USAGE);
            return Ok(());
        }
        cli::Parsed::Run(a) => a,
    };

    if !args.input.is_file() {
        return Err(format!("input file not found: {}", args.input.display()).into());
    }

    let plan = paths::Plan::new(&args.input, args.new);
    fs::create_dir_all(&plan.cut_dir)?;

    // 1) Cut
    println!(
        "Cutting {} [{} -> {}]",
        args.input.display(),
        timecode::pretty(args.start),
        timecode::pretty(args.end)
    );
    ffmpeg::cut(&args.input, &plan.cut_file, args.start, args.end)?;
    println!("Created: {}", plan.cut_file.display());

    // 2) Discord compression
    if args.dc {
        println!("Compressing for Discord ({} MB)...", discord::SIZE_MB);
        let produced = discord::compress(&plan.cut_file)?;

        let final_path = if args.new {
            fs::create_dir_all(&plan.dc_dir)?;
            let dest = plan.dc_dir.join(produced.file_name().ok_or("bad compressor output name")?);
            fs::rename(&produced, &dest)?;
            dest
        } else {
            produced
        };
        println!("Created: {}", final_path.display());
    }

    // 3) Delete the original, only after everything above succeeded
    if args.delete {
        fs::remove_file(&args.input)?;
        println!("Deleted original: {}", args.input.display());
    }

    Ok(())
}
