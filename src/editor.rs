use std::path::Path;
use std::process::Command;

/// Open a file in $EDITOR via shell.
/// $EDITOR is interpreted by shell; the file path is passed as $1 (positional arg),
/// never interpolated into the command string. Safe against shell injection.
pub fn open_editor(path: &Path) -> anyhow::Result<()> {
    let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());

    // sh -c '<editor> "$1"' _ <path>
    // $1 receives the path as a proper argv element, no shell expansion
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{} \"$1\"", editor))
        .arg("_") // $0 placeholder
        .arg(path) // $1 = file path
        .status()?;

    if !status.success() {
        anyhow::bail!("editor exited with status: {}", status);
    }
    Ok(())
}
