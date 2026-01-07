use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use sysinfo::{ProcessRefreshKind, RefreshKind, System};

#[derive(Debug, Clone, PartialEq)]
pub enum InstanceStatus {
    Active,      // Running/processing (R state or high CPU)
    Waiting,     // Sleeping, likely waiting for user input (S state, low CPU)
    Unknown,
}

impl InstanceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            InstanceStatus::Active => "Active",
            InstanceStatus::Waiting => "Waiting",
            InstanceStatus::Unknown => "Unknown",
        }
    }

    pub fn symbol(&self) -> &'static str {
        match self {
            InstanceStatus::Active => "●",
            InstanceStatus::Waiting => "○",
            InstanceStatus::Unknown => "?",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClaudeInstance {
    pub pid: u32,
    pub cwd: PathBuf,
    pub repo_name: Option<String>,
    pub branch_name: Option<String>,
    pub cpu_usage: f32,
    pub memory_mb: f64,
    pub status: InstanceStatus,
    pub process_state: String,
}

impl ClaudeInstance {
    /// Extract repo and branch info from path
    /// Handles patterns like: /path/to/repo.git/branch-name
    fn parse_worktree_path(path: &PathBuf) -> (Option<String>, Option<String>) {
        let path_str = path.to_string_lossy();

        // Look for .git in the path which indicates a worktree structure
        if let Some(git_idx) = path_str.find(".git/") {
            let before_git = &path_str[..git_idx];
            let after_git = &path_str[git_idx + 5..]; // Skip ".git/"

            // Get repo name (last component before .git)
            let repo_name = before_git
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(|s| format!("{}.git", s));

            // Get branch/worktree name (first component after .git/)
            let branch_name = after_git
                .split('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(String::from);

            return (repo_name, branch_name);
        }

        // Fallback: try to get git branch from the directory
        (None, None)
    }
}

/// Get working directories for processes using lsof
fn get_process_cwds() -> HashMap<u32, PathBuf> {
    let mut cwds = HashMap::new();

    let output = Command::new("lsof")
        .args(["-c", "claude", "-a", "-d", "cwd", "-Fn"])
        .output();

    if let Ok(output) = output {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut current_pid: Option<u32> = None;

        for line in stdout.lines() {
            if let Some(pid_str) = line.strip_prefix('p') {
                current_pid = pid_str.parse().ok();
            } else if let Some(path) = line.strip_prefix('n') {
                if let Some(pid) = current_pid {
                    cwds.insert(pid, PathBuf::from(path));
                }
            }
        }
    }

    cwds
}

/// Process info from ps command
#[derive(Default)]
pub struct PsInfo {
    pub state: String,
    pub cpu: f32,
}

/// Get process states and CPU using ps command
/// Returns a map of PID -> PsInfo (state like "R+", "S+" and CPU percentage)
fn get_process_info() -> HashMap<u32, PsInfo> {
    let mut info = HashMap::new();

    // ps aux gives us: USER PID %CPU %MEM VSZ RSS TTY STAT START TIME COMMAND
    let output = Command::new("ps")
        .args(["aux"])
        .output();

    if let Ok(output) = output {
        let stdout = String::from_utf8_lossy(&output.stdout);

        for line in stdout.lines().skip(1) {
            // Skip header
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 11 {
                // Check if this is a claude process
                let command = parts[10..].join(" ");
                if command.contains("claude") && !command.contains("monitor") {
                    if let Ok(pid) = parts[1].parse::<u32>() {
                        let cpu = parts[2].parse::<f32>().unwrap_or(0.0);
                        let state = parts[7].to_string();
                        info.insert(pid, PsInfo { state, cpu });
                    }
                }
            }
        }
    }

    info
}

/// Determine instance status from process state and CPU usage
fn determine_status(process_state: &str, cpu_usage: f32) -> InstanceStatus {
    // R = Running (on CPU)
    // S = Sleeping (interruptible)
    // CPU > 5% suggests active work (API calls, processing)

    if process_state.starts_with('R') || cpu_usage > 5.0 {
        InstanceStatus::Active
    } else if process_state.starts_with('S') {
        InstanceStatus::Waiting
    } else {
        InstanceStatus::Unknown
    }
}

/// Discover all running Claude Code instances
pub fn discover_instances() -> Vec<ClaudeInstance> {
    let mut system = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::everything()),
    );
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);

    // Get working directories via lsof
    let cwds = get_process_cwds();

    // Get process states and CPU via ps (more accurate than sysinfo for single-shot)
    let ps_info = get_process_info();

    let mut instances = Vec::new();

    for (pid, process) in system.processes() {
        let name = process.name().to_string_lossy();

        // Match claude processes (but not this monitor if named similarly)
        if name.contains("claude") && !name.contains("monitor") {
            let pid_u32 = pid.as_u32();

            if let Some(cwd) = cwds.get(&pid_u32) {
                let (repo_name, branch_name) = ClaudeInstance::parse_worktree_path(cwd);

                // Use ps for CPU (accurate) and state, sysinfo for memory
                let info = ps_info.get(&pid_u32);
                let cpu_usage = info.map(|i| i.cpu).unwrap_or(0.0);
                let process_state = info.map(|i| i.state.clone()).unwrap_or_default();
                let status = determine_status(&process_state, cpu_usage);

                instances.push(ClaudeInstance {
                    pid: pid_u32,
                    cwd: cwd.clone(),
                    repo_name,
                    branch_name,
                    cpu_usage,
                    memory_mb: process.memory() as f64 / 1024.0 / 1024.0,
                    status,
                    process_state,
                });
            }
        }
    }

    // Sort by repo name, then branch name, then PID for stable ordering
    instances.sort_by(|a, b| {
        match (&a.repo_name, &b.repo_name) {
            (Some(ra), Some(rb)) => ra
                .cmp(rb)
                .then_with(|| a.branch_name.cmp(&b.branch_name))
                .then_with(|| a.pid.cmp(&b.pid)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.cwd.cmp(&b.cwd).then_with(|| a.pid.cmp(&b.pid)),
        }
    });

    instances
}
