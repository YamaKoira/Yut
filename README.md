# yut

A small command line tool for cutting a clip out of a video (or a piece out of a song) with ffmpeg. It can also squash the result down to Discord size, turn it into audio only, or just convert or compress a whole file without cutting anything.

I made it because I was tired of typing out the same long ffmpeg commands and waiting on separate tools just to share a clip.

If you want to use it with a GUI, use [Yuva](https://github.com/YamaKoira/Yuva), which has Yut built in.

## As a library

Yut is also a Rust library (`src/lib.rs`); the `yut` command is a thin wrapper around it. Other programs (Yuva) compile it in straight from GitHub, `yut = { git = "https://github.com/YamaKoira/Yut", branch = "main" }`, build a `yut::Job` and call `yut::run`, which reports progress through a callback and can be cancelled with a `yut::Cancel`.

## What you need

- ffmpeg and ffprobe on your PATH (ffprobe normally comes with ffmpeg)
- Rust, if you want to build it yourself

I use it on Windows. It works on Linux too, but that side is largely untested for now. It should work on macOS as well, but I haven't tried.

## Building

There are scripts for both platforms in the project folder.

- `build-dev.bat` / `build-dev.sh` makes a quick development build
- `build-release.bat` / `build-release.sh` makes the optimized release build

On Linux, start them with bash: `bash build-release.sh`.

The result ends up in `target/debug` or `target/release`. Put `yut` somewhere on your PATH and you're good.

## Basic usage

```
yut <file> <start> <end> [options]
```

The file, start and end always come first and always in that order. Everything after that can be in whatever order you like.

```
yut file.mp4 036 047
yut file.mp4 1036 1146 dc
yut input.mp4 046 053 dd dc n webm o
```

## Timestamps

Timestamps are written as `[H][MM]SS`, and the leading zero is just padding so you don't mix up 36 seconds with the 36 minute mark.

| You type | You get |
| --- | --- |
| `036` | 0:36 |
| `236` | 2:36 |
| `1036` | 10:36 |
| `12345` | 1:23:45 |
| `036.5` | 36.5 seconds |

`10:36` and `1:23.5` work as well if you prefer writing them out.

If the seconds or minutes are 60 or higher (like `066`), it just says `microwave` and quits. Yes, on purpose. A couple of specific seconds values get their own replies too. I'm not telling you which, go find them.

## Options

| Option | What it does |
| --- | --- |
| `dc` | Makes a Discord sized copy, about 19 MB |
| `n` | Puts the results in a `cut` folder next to the input (the Discord copy goes in `cut/dc`) |
| `o` | Opens the finished file in your default app |
| `d` | Moves the original file to the trash once everything worked |
| `dd` | Deletes the original permanently instead |
| `h265` | Uses H.265 instead of H.264 |
| `c WxH` | Crops to W x H pixels from the centre (`crop` works too) |
| `c WxH+X+Y` | Crops to W x H with the top-left corner X pixels from the left and Y from the top |
| `ac` | Copies the audio as it is instead of re-encoding it (`ca` works too) |
| `m` | Mutes: leaves the sound out entirely (`mute` works too). `ac` does nothing with it |
| a format | Picks the output format, see below |

## Formats

By default the output uses the same format as the input, so a mov stays a mov. If the input is something it doesn't know, you get mp4.

- Video: `mp4`, `mov`, `mkv`, `webm`
- Audio only: `opus`, `flac`, `mp3`, `m4a`, `ogg`, `wav`

Video is H.264 with AAC so it plays almost anywhere. Webm is always VP9 with Opus. Even if the input is H.265, you get H.264 unless you ask for `h265`. Webm and the audio formats can't be used with `h265`.

Everything is re-encoded, which keeps cuts frame accurate. It's slower than just copying the streams, but copying can only cut on keyframes and that gets annoying fast with short clips.

## Cropping

```
yut file.mp4 035 055 c 470x450
yut file.mp4 035 055 c 470x450+120+40 ac
yut clip.mp4 crop 1080x1080 dc
```

The size is in pixels of the video as you see it, so phone videos with rotation metadata crop the right way round. Odd sizes are rounded down to even (most video formats need even sizes), and a box that runs past the edge just stops at the edge.

Cropping a whole file without cutting gives `<name>-crop.<ext>` (or `<name>-crop-dc.<ext>` with `dc`).

## Version

`yut --version` (or `-V`) prints the version; the help (`yut --help`) shows it in its first line too.

## Muting

`m` leaves the sound out of the result completely (no silent track). A whole file with nothing but `m` (`yut clip.mp4 m`) keeps its picture exactly as it was, without re-encoding, and is saved as `<name>-mute.<ext>`. With `dc`, the whole size budget goes to the picture. Muting an audio-only output is an error, since nothing would be left.

## Audio files

Songs and other sound files are cut and converted like videos: `yut song.flac 130 215 opus` cuts a piece and makes it opus. Without a format, the output keeps the input's own format when Yut can write it (mp3, flac, opus, m4a, ogg, wav). Others (aac, wma, aiff, m4b...) become flac if the sound is lossless, m4a otherwise. Album art doesn't count as video, and a video format, a crop, `h265` or `m` on a sound-only file is an error.

## Copying the audio

`ac` keeps the original audio untouched. If the output format can't hold it (AAC into webm, for example) you get a warning and it gets re-encoded like normal. With `dc` the copied audio counts against the 19 MB, and if it would eat too much of it (over 40 %) it gets re-encoded smaller instead.

## Discord compression

`dc` does a two pass encode aimed at 19 MB. If the first try comes out too big it tries once more with a lower bitrate. If the file is already small enough and already in the right format, it just copies it. The 19 is hardcoded.

Flac and wav can't be shrunk since they're lossless, so use opus, mp3, m4a or ogg for those.

## Whole files

Leave out the timestamps and put an option right after the file name to work on the entire file.

```
yut clip.mov dc
yut clip.mkv dc webm n o
yut talk.mp4 mp3
```

You need at least `dc`, a format or `h265`, otherwise there's nothing to do.

## Output names

For a cut:

- `videofile-cut.mp4`
- `videofile-cut-dc.mp4` (with `dc`)

For a whole file:

- `videofile-conv.mp4` (convert only)
- `videofile-dc.mp4` (with `dc`, this skips the extra full size file)

A name that's already taken gets a number (`videofile-cut (2).mp4`), so cutting several clips out of the same video never overwrites the earlier ones.

## Notes

- `d` uses the system trash. If that's not available for some reason, use `dd`.
- The original only gets removed after everything else succeeded, and only if the result is as long as it should be. A cut that starts after the end of the video is an error (it used to make an empty file, and `d` / `dd` then removed the original).
- Ctrl+C stops it and removes the half-written file.
- Two pass encoding with VP9 or H.265 can take a while, especially on noisy footage.
