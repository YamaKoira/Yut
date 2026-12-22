use std::path::PathBuf;
use yut::timecode::{self, Microwave};
use yut::{compress, Crop, Format, Job, Result, VideoCodec};

pub fn usage() -> String {
    format!(
        "\
yut {version} - cut a clip out of a video with ffmpeg, or just convert/compress a whole file

USAGE:
    yut <file> <start> <end> [options]    cut a clip
    yut <file> <options>                  whole file (needs dc, a format, h265 or a crop)
    (file, then start and end, always come first and in that order)

TIMESTAMPS ([H][MM]SS, the leading 0 is just padding):
    036    -> 0:36        236   -> 2:36        1036  -> 10:36
    12345  -> 1:23:45     036.5 -> 36.5 s       10:36 and 1:23.5 also work
    Seconds or minutes of 60+ (like 066) are an error. Microwave time.

OPTIONS (any order, after the timestamps):
    <format>  output format; default is the input's own (unknown -> mp4)
                video: mp4 mov mkv webm      audio only: opus flac mp3 m4a ogg wav
    h265      use H.265 instead of H.264 (mp4 mov mkv). webm is always VP9
    c WxH     crop to W x H pixels, centred (also: crop WxH)
    c WxH+X+Y crop to W x H with the top-left corner X px from the left, Y from the top
                odd sizes are rounded down to even; a box past the edge stops at the edge
    ac        copy the audio as it is instead of re-encoding it (also: ca)
                if the output format can't hold that audio, it is re-encoded with a warning
    m         mute: leave the sound out entirely (also: mute). ac does nothing with m
                a whole file with only m keeps its video untouched (no re-encode)
    dc        make a Discord-sized copy (~{mb} MB)
    n         put results in a 'cut' folder next to the input (dc output: cut/dc)
    o         open the finished file with the system default app
    d         move the original file to the trash when everything succeeded
    dd        delete the original permanently instead

AUDIO FILES (mp3, flac, opus, m4a, ogg, wav, aac, wma, aiff...):
    cut and convert them like videos; the output stays audio. Files Yut has no output
    format for become flac (lossless sources) or m4a. Crops, h265 and m are for video.

OUTPUT NAMES:
    cut:          <name>-cut.<ext>      with dc also <name>-cut-dc.<ext>
    whole file:   <name>-conv.<ext>     with dc only <name>-dc.<ext>
    whole + crop: <name>-crop.<ext>     with dc only <name>-crop-dc.<ext>
    whole + m:    <name>-mute.<ext>     with dc only <name>-mute-dc.<ext>
    a name that is taken gets a number: <name>-cut (2).<ext>

EXAMPLES:
    yut file.mp4 036 047
    yut input.mp4 046 053 dd dc n webm o
    yut input.mp4 100 130 opus
    yut clip.mov dc              (compress the whole file)
    yut clip.mkv dc webm o       (compress the whole file as webm and open it)
    yut talk.mp4 mp3             (just the sound, whole file)
    yut file.mp4 035 055 c 470x450+120+40 ac
    yut clip.mp4 crop 1080x1080 dc   (crop the whole file to a centred square)
    yut file.mp4 035 055 m       (a clip without sound)
    yut clip.mp4 m               (the whole file without sound, video untouched)
    yut song.flac 130 215 opus   (cut a piece of a song)
",
        mb = compress::TARGET_MB,
        version = env!("CARGO_PKG_VERSION")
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
    pub crop: Option<Crop>,
    pub audio_copy: bool,
    /// Leave the sound out entirely.
    pub mute: bool,
}

impl Args {
    /// The part the library does (opening and removing are the CLI's own).
    pub fn job(&self) -> Job {
        Job {
            input: self.input.clone(),
            range: self.range,
            dc: self.dc,
            new_folder: self.new,
            format: self.format,
            codec: self.codec,
            crop: self.crop,
            audio_copy: self.audio_copy,
            mute: self.mute,
        }
    }
}

pub enum Parsed {
    Run(Args),
    Help,
    Version,
}

const OPTION_WORDS: &[&str] = &[
    "dc", "n", "new", "o", "open", "d", "trash", "dd", "del", "delete", "h264", "x264", "h265", "x265", "hevc", "c", "crop", "ac", "ca", "m", "mute",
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
    if argv.iter().any(|a| a == "-V" || a == "--version") {
        return Ok(Parsed::Version);
    }
    if argv.is_empty() || argv.iter().any(|a| a == "-h" || a == "--help" || a == "help") {
        return Ok(Parsed::Help);
    }
    if argv.len() < 2 {
        return Err("nothing to do: add <start> <end>, or options like dc or a format (try: yut --help)".into());
    }

    let input = PathBuf::from(&argv[0]);
    let second = &argv[1];

    let (range, opts_from) = if is_option(second) {
        (None, 1)
    } else if second.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ':') {
        if argv.len() < 3 {
            return Err("need both <start> and <end> (try: yut --help)".into());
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
        return Err(format!("unknown option '{second}' (try: yut --help)").into());
    };

    let mut dc = false;
    let mut new = false;
    let mut open = false;
    let mut remove = Remove::Keep;
    let mut format: Option<Format> = None;
    let mut codec: Option<VideoCodec> = None;

    let mut crop: Option<Crop> = None;
    let mut audio_copy = false;
    let mut mute = false;

    let mut opts = argv[opts_from..].iter();
    while let Some(opt) = opts.next() {
        let lower = opt.to_lowercase();
        match lower.as_str() {
            "c" | "crop" => {
                let Some(size) = opts.next() else {
                    return Err(format!("'{opt}' needs a size after it, like {opt} 470x450 or {opt} 470x450+120+40").into());
                };
                if crop.is_some() {
                    return Err("more than one crop given, pick one".into());
                }
                crop = Some(Crop::parse(size)?);
            }
            "ac" | "ca" => audio_copy = true,
            "m" | "mute" => mute = true,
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
                None => return Err(format!("unknown option '{other}' (try: yut --help)").into()),
            },
        }
    }

    let args = Args { input, range, dc, new, open, remove, format, codec, crop, audio_copy, mute };
    args.job().check()?;
    Ok(Parsed::Run(args))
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
            Parsed::Help | Parsed::Version => panic!("got help/version"),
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
    fn crop_and_audio_copy() {
        let a = run(&["a.mp4", "035", "055", "d", "dc", "n", "c", "470x450", "ac"]);
        assert_eq!(a.crop, Some(Crop { w: 470, h: 450, pos: None }));
        assert!(a.audio_copy && a.dc && a.new);
        let a = run(&["a.mp4", "CROP", "470x450+120+40", "ca"]);
        assert!(a.range.is_none());
        assert_eq!(a.crop.unwrap().pos, Some((120, 40)));
        assert!(a.audio_copy);
    }

    #[test]
    fn version() {
        assert!(matches!(p(&["--version"]).unwrap(), Parsed::Version));
        assert!(matches!(p(&["-V"]).unwrap(), Parsed::Version));
    }

    #[test]
    fn mute() {
        let a = run(&["a.mp4", "035", "055", "m"]);
        assert!(a.mute && a.range.is_some());
        // Mute alone is something to do for a whole file.
        assert!(run(&["a.mp4", "MUTE"]).mute);
        // ac is accepted next to m (main ignores it with a note).
        let a = run(&["a.mp4", "035", "055", "m", "ac"]);
        assert!(a.mute && a.audio_copy);
        // Nothing would be left of an audio-only output.
        assert!(p(&["a.mp4", "035", "055", "m", "mp3"]).is_err());
    }

    #[test]
    fn crop_mistakes() {
        assert!(p(&["a.mp4", "036", "047", "c"]).is_err());
        assert!(p(&["a.mp4", "036", "047", "c", "dc"]).is_err());
        assert!(p(&["a.mp4", "c", "4x4", "c", "6x6"]).is_err());
        assert!(p(&["a.mp4", "c", "470x450", "mp3"]).is_err());
        // audio copy alone is not something to do for a whole file
        assert!(p(&["a.mp4", "ac"]).is_err());
    }

    #[test]
    fn job_args_parse_back_the_same() {
        let a = run(&["a.mp4", "036.5", "1047", "dc", "n", "webm", "c", "470x450+120+40", "ac", "m"]);
        let job = a.job();
        let mut argv = vec!["a.mp4".to_string()];
        argv.extend(job.args());
        let back = match parse(argv).unwrap() {
            Parsed::Run(args) => args.job(),
            _ => panic!("got help/version"),
        };
        assert_eq!(back, job);
    }

    #[test]
    fn typos_are_caught() {
        assert!(p(&["a.mp4", "dcc"]).is_err());
        assert!(p(&["a.mp4", "036", "047", "dcc"]).is_err());
    }
}
