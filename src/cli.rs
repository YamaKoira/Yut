use crate::timecode;
use crate::Result;
use std::path::PathBuf;

pub const USAGE: &str = "\
cut - cut a clip out of a video with ffmpeg

USAGE:
    cut <file> <start> <end> [options]

TIMESTAMPS:
    3 digits or fewer = seconds with hundredths   036  -> 0.36 s
    4 digits          = MMSS                      1036 -> 10:36
    5-6 digits        = HMMSS / HHMMSS            12345 -> 1:23:45
    Explicit forms also work: 1:23.5  10:36  12.5

OPTIONS (any order, after the timestamps):
    dc      compress the result for Discord (discordcompressor --size 19)
    n       put results in a 'cut' folder next to the input (dc output: cut/dc)
    d       delete the original file after everything succeeded

EXAMPLES:
    cut file.mp4 036 047
    cut file.mp4 1036 1146 dc
    cut file.mp4 045 058 n dc d
";

#[derive(Debug)]
pub struct Args {
    pub input: PathBuf,
    pub start: f64,
    pub end: f64,
    pub dc: bool,
    pub new: bool,
    pub delete: bool,
}

pub enum Parsed {
    Run(Args),
    Help,
}

pub fn parse(argv: Vec<String>) -> Result<Parsed> {
    if argv.is_empty() || argv.iter().any(|a| a == "-h" || a == "--help" || a == "help") {
        return Ok(Parsed::Help);
    }
    if argv.len() < 3 {
        return Err("need at least: <file> <start> <end>  (try: cut --help)".into());
    }

    let input = PathBuf::from(&argv[0]);
    let start = timecode::parse(&argv[1]).map_err(|e| format!("start time: {e}"))?;
    let end = timecode::parse(&argv[2]).map_err(|e| format!("end time: {e}"))?;

    if end <= start {
        return Err(format!(
            "end ({}) must be after start ({})",
            timecode::pretty(end),
            timecode::pretty(start)
        )
        .into());
    }

    let (mut dc, mut new, mut delete) = (false, false, false);
    for opt in &argv[3..] {
        match opt.to_lowercase().as_str() {
            "dc" => dc = true,
            "n" | "new" => new = true,
            "d" | "del" | "delete" => delete = true,
            other => return Err(format!("unknown option '{other}' (try: cut --help)").into()),
        }
    }

    Ok(Parsed::Run(Args { input, start, end, dc, new, delete }))
}
