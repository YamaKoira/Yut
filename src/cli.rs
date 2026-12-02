use crate::compress;
use crate::timecode;
use crate::Result;
use std::path::PathBuf;

pub fn usage() -> String {
    format!(
        "\
cut - cut a clip out of a video with ffmpeg

USAGE:
    cut <file> <start> <end> [options]

TIMESTAMPS ([H][MM]SS, the leading 0 is just padding):
    036    -> 0:36        236   -> 2:36        1036  -> 10:36
    12345  -> 1:23:45     036.5 -> 36.5 s       10:36 and 1:23.5 also work

OPTIONS (any order, after the timestamps):
    dc      also make a Discord-sized copy (~{mb} MB): <name>-cut-dc.mp4
    n       put results in a 'cut' folder next to the input (dc output: cut/dc)
    o       open the finished file in the default media player
    d       move the original file to the trash when everything succeeded
    dd      delete the original permanently instead

EXAMPLES:
    cut file.mp4 036 047
    cut file.mp4 1036 1146 dc
    cut file.mp4 045 058 n dc o d
",
        mb = compress::TARGET_MB
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remove {
    Keep,
    Trash,
    Delete,
}

#[derive(Debug)]
pub struct Args {
    pub input: PathBuf,
    pub start: f64,
    pub end: f64,
    pub dc: bool,
    pub new: bool,
    pub open: bool,
    pub remove: Remove,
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

    let (mut dc, mut new, mut open) = (false, false, false);
    let mut remove = Remove::Keep;
    for opt in &argv[3..] {
        match opt.to_lowercase().as_str() {
            "dc" => dc = true,
            "n" | "new" => new = true,
            "o" | "open" => open = true,
            "d" | "trash" => {
                if remove == Remove::Keep {
                    remove = Remove::Trash;
                }
            }
            "dd" | "del" | "delete" => remove = Remove::Delete,
            other => return Err(format!("unknown option '{other}' (try: cut --help)").into()),
        }
    }

    Ok(Parsed::Run(Args { input, start, end, dc, new, open, remove }))
}
