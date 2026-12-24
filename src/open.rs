use crate::Result;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

/// Open a file with the system's default application (whatever is set in the OS
/// settings for that file type). Does not wait for the app to close.
///   Windows: shell open via url.dll FileProtocolHandler (same as ShellExecute "open")
///   macOS:   open
///   Linux:   xdg-open
pub fn open(path: &Path) -> Result<()> {
    let path = absolute(path)?;

    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = Command::new("xdg-open");

    // Whatever the program has to say doesn't belong in this terminal.
    let mut child = cmd
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not open {}: {e}", path.display()))?;
    // A program that keeps running (Yuva) has to take note when it ends, or Linux keeps its remains around.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Absolute path without stray "." components.
fn absolute(path: &Path) -> Result<PathBuf> {
    let full = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir()?.join(path) };
    Ok(full.components().filter(|c| !matches!(c, Component::CurDir)).collect())
}
