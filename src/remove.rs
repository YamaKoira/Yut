use crate::Result;
use std::fs;
use std::path::Path;

/// Move to the system trash / recycle bin.
pub fn trash(path: &Path) -> Result<()> {
    trash::delete(path)
        .map_err(|e| format!("could not move to trash: {e} (use 'dd' to delete permanently)").into())
}

/// Permanent delete.
pub fn delete(path: &Path) -> Result<()> {
    fs::remove_file(path)?;
    Ok(())
}
