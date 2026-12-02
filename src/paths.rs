use std::path::{Path, PathBuf};

/// Where everything lives for one run.
pub struct Plan {
    /// Directory the cut file is written to (input dir, or <input dir>/cut with `n`).
    pub cut_dir: PathBuf,
    /// <stem>-cut.mp4
    pub cut_file: PathBuf,
    /// <stem>-cut-dc.mp4 (next to the cut file, or in cut/dc with `n`)
    pub dc_file: PathBuf,
}

impl Plan {
    pub fn new(input: &Path, new: bool) -> Self {
        let parent = match input.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let stem = input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".into());

        let cut_dir = if new { parent.join("cut") } else { parent };
        let cut_file = cut_dir.join(format!("{stem}-cut.mp4"));
        let dc_dir = if new { cut_dir.join("dc") } else { cut_dir.clone() };
        let dc_file = dc_dir.join(format!("{stem}-cut-dc.mp4"));

        Plan { cut_dir, cut_file, dc_file }
    }
}
