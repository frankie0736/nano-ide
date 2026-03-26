# nano-ide

A minimal TUI file browser and git client, built with Rust.

```
┌─────────────┬──────────────────────────┐
│ [Explorer]  │                          │
│ [Git]       │     File Preview         │
│  tab        │     (syntax highlighted) │
│             │                          │
│  file tree  │     or                   │
│  or         │                          │
│  git status │     Side-by-side Diff    │
│             │                          │
└─────────────┴──────────────────────────┘
```

## Features

- **File Explorer** — browse directory trees with `.gitignore` filtering
- **Git Panel** — view staged/unstaged changes, stage/unstage files, commit
- **Side-by-side Diff** — select a changed file in Git tab to see left/right diff
- **Syntax Highlighting** — powered by syntect (base16-ocean.dark theme)
- **External Editor** — press `e` to open any file in `$EDITOR`
- **Catppuccin Mocha** — dark theme with consistent color palette

## Install

From [GitHub Releases](https://github.com/yansircc/nano-ide/releases):

```sh
# macOS (Apple Silicon)
curl -LO https://github.com/yansircc/nano-ide/releases/latest/download/nano-ide-aarch64-apple-darwin.tar.gz
tar xzf nano-ide-aarch64-apple-darwin.tar.gz
sudo mv nano-ide /usr/local/bin/

# macOS (Intel)
curl -LO https://github.com/yansircc/nano-ide/releases/latest/download/nano-ide-x86_64-apple-darwin.tar.gz
tar xzf nano-ide-x86_64-apple-darwin.tar.gz
sudo mv nano-ide /usr/local/bin/

# Linux (x86_64)
curl -LO https://github.com/yansircc/nano-ide/releases/latest/download/nano-ide-x86_64-unknown-linux-gnu.tar.gz
tar xzf nano-ide-x86_64-unknown-linux-gnu.tar.gz
sudo mv nano-ide /usr/local/bin/
```

Or with Cargo:

```sh
cargo install --git https://github.com/yansircc/nano-ide
```

## Usage

```sh
nano-ide           # open current directory
nano-ide ~/code    # open a specific directory
```

### Navigation

| Key | Action |
|-----|--------|
| `↑` `↓` | Move selection |
| `←` `→` | Collapse / expand directory |
| `Enter` | Toggle directory / select file |
| `Tab` | Switch focus: sidebar ↔ preview |
| `Ctrl+1` | Explorer tab |
| `Ctrl+2` | Git tab |
| `e` | Open file in `$EDITOR` |
| `s` / `u` | Stage / unstage (Git tab) |
| `c` | Type commit message (Git tab) |
| `Enter` | Commit (when in commit input) |
| `Esc` | Cancel commit input |
| `q` | Quit |

Mouse: click to select files/tabs, click directories to expand/collapse, scroll wheel to navigate lists and preview.

## Architecture

```
src/
  main.rs          — terminal setup, event loop
  app.rs           — state machine, Action dispatch
  event.rs         — background event polling with pause/resume
  files.rs         — .gitignore-aware directory walker
  git.rs           — git2 operations (status, stage, diff, commit)
  highlight.rs     — syntect syntax highlighting
  editor.rs        — $EDITOR integration via sh -c
  theme.rs         — Catppuccin Mocha color constants
  model/
    workspace.rs   — PlainDir | GitRepo domain model
    file_tree.rs   — tree data structure with flatten/navigate
    repo_snapshot.rs — single source of truth for git state
    selection.rs   — WsPath (normalized workspace-relative identity)
  ui/
    mod.rs         — layout + rendering (explorer, git panel, preview, statusbar)
    hit.rs         — mouse hit-test map
```

## License

[MIT](LICENSE)
