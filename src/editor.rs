use std::path::Path;
use std::process::Command;

/// Open a file in $EDITOR.
/// Parses $EDITOR as a shell-style command (supports "code -w", "nvim -u NORC", etc.).
/// Falls back to "vi" if $EDITOR is unset.
pub fn open_editor(path: &Path) -> anyhow::Result<()> {
    let editor_var = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
    let parts: Vec<&str> = editor_var.split_whitespace().collect();
    if parts.is_empty() {
        anyhow::bail!("$EDITOR is empty");
    }

    let status = Command::new(parts[0])
        .args(&parts[1..])
        .arg(path)
        .status()?;

    if !status.success() {
        anyhow::bail!("editor exited with status: {}", status);
    }
    Ok(())
}
