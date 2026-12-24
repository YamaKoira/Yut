//! The `yut` command: a thin wrapper around the yut library (src/lib.rs).
mod cli;
mod interrupt;
mod remove;

use cli::Remove;
use std::io::Write;
use std::process::ExitCode;
use yut::{Event, Result};

fn main() -> ExitCode {
    // (Lossy: a name that isn't proper Unicode then just isn't found, instead of a crash.)
    let argv: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();

    match run(argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if e.is::<yut::timecode::Microwave>() {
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

    // ffmpeg's progress stays on one line, like when it printed straight to the terminal.
    let mut on_progress_line = false;
    let mut report = |event: Event| {
        if !matches!(event, Event::Progress { .. }) && on_progress_line {
            eprintln!();
            on_progress_line = false;
        }
        match event {
            Event::Info(text) => println!("{text}"),
            Event::Warning(text) => eprintln!("yut: warning: {text}"),
            Event::Ffmpeg(text) => eprintln!("{text}"),
            Event::Created(path) => println!("Created: {}", path.display()),
            Event::Progress { text, .. } => {
                eprint!("\r{text}");
                let _ = std::io::stderr().flush();
                on_progress_line = true;
            }
        }
    };

    let tools = yut::Tools::default();
    let cancel = interrupt::watch();
    let result = yut::run(&args.job(), &mut yut::Env::new(&tools, &mut report).with_cancel(&cancel));
    if on_progress_line {
        eprintln!();
    }
    let finished = result?;

    // Open the finished file (a failure here is not worth failing the run over)
    if args.open {
        if let Err(e) = yut::open::open(&finished) {
            eprintln!("yut: warning: {e}");
        }
    }

    // Get rid of the original, only after everything above succeeded and all of it is there
    if args.remove != Remove::Keep {
        if let Err(why) = yut::is_complete(&args.job(), &tools, &finished) {
            return Err(format!("kept the original: {why}").into());
        }
    }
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
