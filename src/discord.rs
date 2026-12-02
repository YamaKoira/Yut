use crate::Result;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// Hardcoded target size in MB.
pub const SIZE_MB: u32 = 19;

/// Runs `discordcompressor --size 19 <file>` inside the file's directory and
/// returns the path of the file it produced (<stem>-19.<ext>, next to the input).
pub fn compress(file: &Path) -> Result<PathBuf> {
    let dir = match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = file.file_name().ok_or("bad file name")?;
    let size = SIZE_MB.to_string();

    let run = |program: &str, pre: &[&str]| -> std::io::Result<ExitStatus> {
        Command::new(program)
            .args(pre)
            .args(["--size", &size])
            .arg(name)
            .current_dir(&dir)
            .status()
    };

    let status = match run("discordcompressor", &[]) {
        // On Windows it may be a .cmd/.bat shim, which needs cmd to launch it.
        Err(e) if e.kind() == ErrorKind::NotFound && cfg!(windows) => {
            run("cmd", &["/C", "discordcompressor"])
        }
        other => other,
    }
    .map_err(|e| {
        if e.kind() == ErrorKind::NotFound {
            "discordcompressor was not found - make sure it is on your PATH".to_string()
        } else {
            format!("failed to run discordcompressor: {e}")
        }
    })?;

    if !status.success() {
        return Err(format!("discordcompressor failed ({status})").into());
    }

    let stem = file.file_stem().ok_or("bad file name")?.to_string_lossy();
    let ext = file.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let expected = dir.join(format!("{stem}-{SIZE_MB}.{ext}"));

    if !expected.is_file() {
        return Err(format!("expected compressed file not found: {}", expected.display()).into());
    }
    Ok(expected)
}
