# claude-monitor

A terminal-based dashboard for monitoring running Claude Code instances.

## Features

- Auto-discovery of running Claude processes
- Shows PID, repository, branch/worktree, CPU%, and memory usage
- Status indicators (Active/Waiting) based on process state
- Vim-style navigation and auto-refresh every 2 seconds

## Installation

### From source

```bash
git clone https://github.com/brs98/claude-monitor.git
cd claude-monitor
cargo install --path .
```

### Build and run directly

```bash
cargo run --release
```

## Usage

```bash
claude_monitor
```

### Keybindings

| Key | Action |
|-----|--------|
| `j` / `↓` | Move down |
| `k` / `↑` | Move up |
| `r` | Manual refresh |
| `q` / `Esc` | Quit |

## Requirements

- macOS (uses `lsof` and `ps` for process discovery)
- Rust 1.85+ (edition 2024)

## How it works

The monitor discovers Claude Code instances by:

1. Scanning running processes for ones containing "claude" in the name
2. Using `lsof` to get each process's working directory
3. Parsing worktree paths (e.g., `/path/repo.git/branch-name`) to extract repo and branch info
4. Using `ps` to get accurate CPU usage and process state
5. Inferring status: **Active** (running state or CPU > 5%) vs **Waiting** (sleeping, likely awaiting user input)

## License

MIT
