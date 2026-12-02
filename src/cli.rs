use crate::compress;
use crate::format::{Format, VideoCodec};
use crate::timecode::{self, Microwave};
use crate::Result;
use std::path::PathBuf;

pub fn usage() -> String {
    format!(
        "\
cut - cut a clip out of a video with ffmpeg

USAGE:
    cut <file> <start> <end> [options]
    (file, start and end must come first, in that order)

TIMESTAMPS ([H][MM]SS, the leading 0 is just padding):
    036    -> 0:36        236   -> 2:36        1036  -> 10:36
    12345  -> 1:23:45     036.5 -> 36.5 s       10:36 and 1:23.5 also work
    Seconds or minutes of 60+ (like 066) are an error. Microwave time.

OPTIONS (any order, after the timestamps):
    <format>  output format; default is the input's own (unknown -> mp4)
                video: mp4 mov mkv webm      audio only: opus flac mp3 m4a ogg wav
    h265      use H.265 instead of H.264 (mp4 mov mkv). webm is always VP9
    dc        also make a Discord-sized copy (~{mb} MB): <name>-cut-dc.<ext>
    n         put results in a 'cut' folder next to the input (dc output: cut/dc)
    o         open the finished file with the system default app
    d         move the original file to the trash when everything succeeded
    dd        delete the original permanently instead

EXAMPLES:
    cut file.mp4 036 047
    cut file.mp4 1036 1146 dc
    cut input.mp4 046 053 dd dc n webm o
    cut input.mp4 100 130 opus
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
    /// None = inherit from the input
    pub format: Option<Format>,
    /// None = default (h264)
    pub codec: Option<VideoCodec>,
}

pub enum Parsed {
    Run(Args),
    Help,
}

fn stamp(label: &str, raw: &str) -> Result<f64> {
    timecode::parse(raw).map_err(|e| {
        if e.is::<Microwave>() {
            e
        } else {
            format!("{label} time: {e}").into()
        }
    })
}

pub fn parse(argv: Vec<String>) -> Result<Parsed> {
    if argv.is_empty() || argv.iter().any(|a| a == "-h" || a == "--help" || a == "help") {
        return Ok(Parsed::Help);
    }
    if argv.len() < 3 {
        return Err("need at least: <file> <start> <end>  (try: cut --help)".into());
    }

    let input = PathBuf::from(&argv[0]);
    let start = stamp("start", &argv[1])?;
    let end = stamp("end", &argv[2])?;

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
    let mut format: Option<Format> = None;
    let mut codec: Option<VideoCodec> = None;

    for opt in &argv[3..] {
        let lower = opt.to_lowercase();
        match lower.as_str() {
            "dc" => dc = true,
            "n" | "new" => new = true,
            "o" | "open" => open = true,
            "d" | "trash" => {
                if remove == Remove::Keep {
                    remove = Remove::Trash;
                }
            }
            "dd" | "del" | "delete" => remove = Remove::Delete,
            "h264" | "x264" => set_codec(&mut codec, VideoCodec::H264)?,
            "h265" | "x265" | "hevc" => set_codec(&mut codec, VideoCodec::H265)?,
            other => match Format::from_name(other) {
                Some(f) => match format {
                    Some(prev) if prev != f => {
                        return Err(format!("more than one output format ({}, {})", prev.ext(), f.ext()).into())
                    }
                    _ => format = Some(f),
                },
                None => return Err(format!("unknown option '{other}' (try: cut --help)").into()),
            },
        }
    }

    Ok(Parsed::Run(Args { input, start, end, dc, new, open, remove, format, codec }))
}

fn set_codec(slot: &mut Option<VideoCodec>, new: VideoCodec) -> Result<()> {
    match slot {
        Some(prev) if *prev != new => Err(format!("both {} and {} given, pick one", prev.name(), new.name()).into()),
        _ => {
            *slot = Some(new);
            Ok(())
        }
    }
}
