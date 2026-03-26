use std::path::Path;
use std::process::Command;

/// Open a file in $EDITOR (or vi as fallback).
/// Caller must have already restored the terminal before calling this.
pub fn open_editor(path: &Path) -> anyhow::Result<()> {
    let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
    let status = Command::new(&editor).arg(path).status()?;
    if !status.success() {
        anyhow::bail!("editor exited with status: {}", status);
    }
    Ok(())
}
