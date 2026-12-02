use crate::compress;
use crate::format::{Format, VideoCodec};
use crate::timecode::{self, Microwave};
use crate::Result;
use std::path::PathBuf;

pub fn usage() -> String {
    format!(
        "\
cut - cut a clip out of a video with ffmpeg, or just convert/compress a whole file

USAGE:
    cut <file> <start> <end> [options]    cut a clip
    cut <file> <options>                  whole file (needs dc, a format, or h265)
    (file, then start and end, always come first and in that order)

TIMESTAMPS ([H][MM]SS, the leading 0 is just padding):
    036    -> 0:36        236   -> 2:36        1036  -> 10:36
    12345  -> 1:23:45     036.5 -> 36.5 s       10:36 and 1:23.5 also work
    Seconds or minutes of 60+ (like 066) are an error. Microwave time.

OPTIONS (any order, after the timestamps):
    <format>  output format; default is the input's own (unknown -> mp4)
                video: mp4 mov mkv webm      audio only: opus flac mp3 m4a ogg wav
    h265      use H.265 instead of H.264 (mp4 mov mkv). webm is always VP9
    dc        make a Discord-sized copy (~{mb} MB)
    n         put results in a 'cut' folder next to the input (dc output: cut/dc)
    o         open the finished file with the system default app
    d         move the original file to the trash when everything succeeded
    dd        delete the original permanently instead

OUTPUT NAMES:
    cut:          <name>-cut.<ext>      with dc also <name>-cut-dc.<ext>
    whole file:   <name>-conv.<ext>     with dc only <name>-dc.<ext>

EXAMPLES:
    cut file.mp4 036 047
    cut input.mp4 046 053 dd dc n webm o
    cut input.mp4 100 130 opus
    cut clip.mov dc              (compress the whole file)
    cut clip.mkv dc webm o       (compress the whole file as webm and open it)
    cut talk.mp4 mp3             (just the sound, whole file)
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
    /// Some((start, end)) in seconds, or None for the whole file
    pub range: Option<(f64, f64)>,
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

const OPTION_WORDS: &[&str] = &[
    "dc", "n", "new", "o", "open", "d", "trash", "dd", "del", "delete", "h264", "x264", "h265", "x265", "hevc",
];

fn is_option(tok: &str) -> bool {
    let lower = tok.to_lowercase();
    OPTION_WORDS.contains(&lower.as_str()) || Format::from_name(&lower).is_some()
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
    if argv.len() < 2 {
        return Err("nothing to do: add <start> <end>, or options like dc or a format (try: cut --help)".into());
    }

    let input = PathBuf::from(&argv[0]);
    let second = &argv[1];

    let (range, opts_from) = if is_option(second) {
        (None, 1)
    } else if second.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ':') {
        if argv.len() < 3 {
            return Err("need both <start> and <end> (try: cut --help)".into());
        }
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
        (Some((start, end)), 3)
    } else {
        return Err(format!("unknown option '{second}' (try: cut --help)").into());
    };

    let mut dc = false;
    let mut new = false;
    let mut open = false;
    let mut remove = Remove::Keep;
    let mut format: Option<Format> = None;
    let mut codec: Option<VideoCodec> = None;

    for opt in &argv[opts_from..] {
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
                None if other.starts_with(|c: char| c.is_ascii_digit()) => {
                    return Err(format!(
                        "'{other}' looks like a timestamp - timestamps go right after the file: <file> <start> <end>"
                    )
                    .into())
                }
                None => return Err(format!("unknown option '{other}' (try: cut --help)").into()),
            },
        }
    }

    if range.is_none() && !(dc || format.is_some() || codec.is_some()) {
        return Err("nothing to do: for a whole file add dc, a format (webm, mp3...) or h265, or give <start> <end>".into());
    }

    Ok(Parsed::Run(Args { input, range, dc, new, open, remove, format, codec }))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Parsed> {
        parse(a.iter().map(|s| s.to_string()).collect())
    }

    fn run(a: &[&str]) -> Args {
        match p(a).unwrap() {
            Parsed::Run(args) => args,
            Parsed::Help => panic!("got help"),
        }
    }

    #[test]
    fn cut_mode() {
        let a = run(&["a.mp4", "036", "047", "dc"]);
        assert_eq!(a.range, Some((36.0, 47.0)));
        assert!(a.dc);
    }

    #[test]
    fn whole_file_mode() {
        let a = run(&["a.mp4", "dc", "n"]);
        assert!(a.range.is_none() && a.dc && a.new);
        assert_eq!(run(&["a.mp4", "mp3"]).format, Some(Format::Mp3));
        assert_eq!(run(&["a.mp4", "h265"]).codec, Some(VideoCodec::H265));
    }

    #[test]
    fn whole_file_needs_something_to_do() {
        assert!(p(&["a.mp4"]).is_err());
        assert!(p(&["a.mp4", "n", "o"]).is_err());
    }

    #[test]
    fn timestamps_must_come_right_after_the_file() {
        assert!(p(&["a.mp4", "dc", "036", "047"]).is_err());
        assert!(p(&["a.mp4", "036"]).is_err());
    }

    #[test]
    fn typos_are_caught() {
        assert!(p(&["a.mp4", "dcc"]).is_err());
        assert!(p(&["a.mp4", "036", "047", "dcc"]).is_err());
    }
}
