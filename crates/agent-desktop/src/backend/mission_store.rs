use crate::messages::BackendEvent;
use crate::model::MissionMessage;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

const MAX_RETAINED_MISSIONS: usize = 80;
const MAX_DIFF_CHARS: usize = 4000;

/// XDG data directory for desktop mission logs so git workspaces stay clean.
pub fn default_mission_store_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("tuzygent").join("missions"))
}

pub fn mission_history_path_for(base_dir: &Path, workspace: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let raw = canonical.to_string_lossy();
    let hash = fnv1a_64(raw.as_bytes());
    let slug: String = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("workspace")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(24)
        .collect();
    base_dir.join(format!("{slug}-{hash:016x}.jsonl"))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn load_missions_from(path: &Path) -> Vec<MissionMessage> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut list: Vec<MissionMessage> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<MissionMessage>(line).ok())
        .map(|mut m| {
            if m.running {
                m.running = false;
                m.status = "Đã gián đoạn".to_string();
            }
            m
        })
        .collect();
    if list.len() > MAX_RETAINED_MISSIONS {
        let keep_from = list.len() - MAX_RETAINED_MISSIONS;
        list = list.split_off(keep_from);
    }
    list
}

pub fn append_mission_to(path: &Path, msg: &MissionMessage) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let line = serde_json::to_string(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut existing = load_missions_from(path);
    existing.push(msg.clone());
    if existing.len() > MAX_RETAINED_MISSIONS {
        let keep_from = existing.len() - MAX_RETAINED_MISSIONS;
        let trimmed = existing.split_off(keep_from);
        let mut out = String::new();
        for item in &trimmed {
            if let Ok(s) = serde_json::to_string(item) {
                out.push_str(&s);
                out.push('\n');
            }
        }
        return std::fs::write(path, out);
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{line}")
}

pub fn clear_missions_at(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn load_workspace_missions(workspace: &Path) -> BackendEvent {
    let list = default_mission_store_dir()
        .map(|dir| load_missions_from(&mission_history_path_for(&dir, workspace)))
        .unwrap_or_default();
    BackendEvent::MissionsLoaded(list)
}

pub fn append_workspace_mission(workspace: &Path, msg: &MissionMessage) {
    if let Some(dir) = default_mission_store_dir() {
        let path = mission_history_path_for(&dir, workspace);
        let _ = append_mission_to(&path, msg);
    }
}

pub fn clear_workspace_missions(workspace: &Path) -> Vec<BackendEvent> {
    if let Some(dir) = default_mission_store_dir() {
        let path = mission_history_path_for(&dir, workspace);
        if let Err(e) = clear_missions_at(&path) {
            return vec![BackendEvent::StatusMessage {
                ok: false,
                text: format!("Không xóa được lịch sử mission: {e}"),
            }];
        }
    }
    vec![
        BackendEvent::MissionsLoaded(Vec::new()),
        BackendEvent::StatusMessage {
            ok: true,
            text: "Đã xóa lịch sử hội thoại đã lưu cho workspace hiện tại".into(),
        },
    ]
}

async fn run_git_cmd(workspace: &Path, args: &[&str]) -> Option<String> {
    let ws = workspace.to_string_lossy().into_owned();
    let fut = Command::new("git").arg("-C").arg(&ws).args(args).output();
    let out = tokio::time::timeout(Duration::from_secs(3), fut).await.ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Inspect `git status --porcelain` and a compact diff preview in `workspace`.
pub async fn capture_workspace_changes(workspace: &Path) -> (Vec<String>, String) {
    let Some(status_raw) = run_git_cmd(workspace, &["status", "--porcelain"]).await else {
        return (Vec::new(), String::new());
    };
    let files: Vec<String> = status_raw
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .take(40)
        .map(ToString::to_string)
        .collect();
    if files.is_empty() {
        return (files, String::new());
    }

    let diff_raw = if let Some(d) = run_git_cmd(workspace, &["diff", "HEAD", "--stat", "--patch", "--no-color"]).await {
        d
    } else {
        run_git_cmd(workspace, &["diff", "--stat", "--patch", "--no-color"])
            .await
            .unwrap_or_default()
    };
    let mut summary: String = diff_raw.trim().chars().take(MAX_DIFF_CHARS).collect();
    if diff_raw.chars().count() > MAX_DIFF_CHARS {
        summary.push_str("\n... (đã rút gọn diff)");
    }
    (files, summary)
}