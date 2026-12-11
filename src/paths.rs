use crate::format::Format;
use std::path::{Path, PathBuf};

/// Where everything lives for one run.
pub struct Plan {
    /// Directory the main output is written to (input dir, or <input dir>/cut with `n`).
    pub cut_dir: PathBuf,
    /// Cut mode: <stem>-cut.<ext>    Whole-file mode: <stem>-conv.<ext> (<stem>-crop.<ext> when cropping)
    pub cut_file: PathBuf,
    /// Cut mode: <stem>-cut-dc.<ext> Whole-file mode: <stem>-dc.<ext>
    /// (next to the main output, or in cut/dc with `n`)
    pub dc_file: PathBuf,
}

impl Plan {
    /// `muting`: a whole file whose only change is the sound (named -mute; a crop or format change names it).
    pub fn new(input: &Path, new: bool, fmt: Format, whole_file: bool, cropping: bool, muting: bool) -> Self {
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
        let cut_file = cut_dir.join(format!("{stem}-{main_suffix}.{ext}"));
        let dc_dir = if new { cut_dir.join("dc") } else { cut_dir.clone() };
        let dc_file = dc_dir.join(format!("{stem}-{dc_suffix}.{ext}"));

        Plan { cut_dir, cut_file, dc_file }
    }
}
