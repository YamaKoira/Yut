use crate::format::Format;
use crate::Result;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Where everything lives for one run.
pub struct Plan {
    /// Directory the main output is written to (input dir, or <input dir>/cut with `n`).
    pub cut_dir: PathBuf,
    /// Cut mode: <stem>-cut.<ext>    Whole-file mode: <stem>-conv.<ext> (<stem>-crop.<ext> when cropping)
    pub cut_file: PathBuf,
    /// Cut mode: <stem>-cut-dc.<ext> Whole-file mode: <stem>-dc.<ext>
    /// (next to the main output, or in cut/dc with `n`)
    ///
    /// Taken names get a number, the same for both: <stem>-cut (2).<ext>, <stem>-cut-dc (2).<ext>.
    pub dc_file: PathBuf,
}

impl Plan {
    /// `muting`: a whole file whose only change is the sound (named -mute; a crop or format change names it).
    /// `dc`: a Discord copy is made (for a whole file, only that).
    ///
    /// Makes the folders, and takes the names with empty files so nothing that is there already (an earlier clip
    /// from the same video!) is ever written over. [`Plan::clear`] removes them again if the run fails.
    pub fn new(input: &Path, new: bool, fmt: Format, whole_file: bool, cropping: bool, muting: bool, dc: bool) -> Result<Self> {
        let parent = match input.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let stem = input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".into());
        let ext = fmt.ext();
        let (main_suffix, dc_suffix) = match (whole_file, cropping, muting) {
            (false, _, _) => ("cut", "cut-dc"),
            (true, true, _) => ("crop", "crop-dc"),
            (true, false, true) => ("mute", "mute-dc"),
            (true, false, false) => ("conv", "dc"),
        };

        let cut_dir = if new { parent.join("cut") } else { parent };
        let dc_dir = if new { cut_dir.join("dc") } else { cut_dir.clone() };
        let makes_cut = !whole_file || !dc;

        fs::create_dir_all(&cut_dir)?;
        if dc {
            fs::create_dir_all(&dc_dir)?;
        }

        for n in 1.. {
            let number = if n == 1 { String::new() } else { format!(" ({n})") };
            let cut_file = cut_dir.join(format!("{stem}-{main_suffix}{number}.{ext}"));
            let dc_file = dc_dir.join(format!("{stem}-{dc_suffix}{number}.{ext}"));

            if makes_cut && !claim(&cut_file)? {
                continue;
            }
            if dc && !claim(&dc_file)? {
                if makes_cut {
                    let _ = fs::remove_file(&cut_file);
                }
                continue;
            }
            return Ok(Plan { cut_dir, cut_file, dc_file });
        }
        unreachable!("endless names")
    }

    /// After a failed run: the names that were taken but never filled.
    pub fn clear(&self) {
        for file in [&self.cut_file, &self.dc_file] {
            if fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() == 0) {
                let _ = fs::remove_file(file);
            }
        }
    }
}

/// Take a name with an empty file. False: something is there already.
fn claim(path: &Path) -> Result<bool> {
    match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => Ok(true),
        // (Windows says "access denied" when it is a folder.)
        Err(e) if e.kind() == ErrorKind::AlreadyExists || fs::symlink_metadata(path).is_ok() => Ok(false),
        Err(e) => Err(format!("can't write {}: {e}", path.display()).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_names_are_numbered_together() {
        let dir = std::env::temp_dir().join(format!("yut-plan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("clip.mp4");
        let names = |p: &Plan| [&p.cut_file, &p.dc_file].map(|f| f.file_name().unwrap().to_string_lossy().into_owned());

        let first = Plan::new(&input, false, Format::Mp4, false, false, false, false).unwrap();
        assert_eq!(names(&first)[0], "clip-cut.mp4");
        fs::write(&first.cut_file, b"a clip").unwrap();
        // Another clip from the same video, with a Discord copy this time.
        let second = Plan::new(&input, false, Format::Mp4, false, false, false, true).unwrap();
        assert_eq!(names(&second), ["clip-cut (2).mp4", "clip-cut-dc (2).mp4"]);
        second.clear();
        first.clear();
        assert_eq!(fs::read(&first.cut_file).unwrap(), b"a clip");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // A whole file for Discord only makes the one.
        let whole = Plan::new(&input, true, Format::Webm, true, false, false, true).unwrap();
        assert!(whole.dc_file.ends_with("cut/dc/clip-dc.webm") && whole.dc_file.exists() && !whole.cut_file.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
