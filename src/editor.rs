use std::path::Path;
use std::process::Command;

/// Open a file in $EDITOR via shell execution.
/// Delegates to `sh -c "$EDITOR <path>"` so that $EDITOR values with
/// arguments, quoted paths, or shell features work correctly.
/// Falls back to "vi" if $EDITOR is unset.
pub fn open_editor(path: &Path) -> anyhow::Result<()> {
    let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
    let path_str = path.to_string_lossy();

    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{} \"{}\"", editor, path_str))
        .status()?;

    if !status.success() {
        anyhow::bail!("editor exited with status: {}", status);
    }
    Ok(())
}
