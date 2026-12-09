use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Persistent desktop preferences saved between launches.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesktopPrefs {
    #[serde(default)]
    pub last_workspace: Option<PathBuf>,
    #[serde(default)]
    pub server_url: Option<String>,
}

pub fn default_prefs_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("tuzygent").join("desktop.toml"))
}

pub fn load_prefs_from(path: &Path) -> DesktopPrefs {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return DesktopPrefs::default();
    };
    toml::from_str(&raw).unwrap_or_default()
}

pub fn save_prefs_to(path: &Path, prefs: &DesktopPrefs) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = toml::to_string_pretty(prefs)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, body)
}

pub fn load_default_prefs() -> DesktopPrefs {
    default_prefs_path()
        .map(|p| load_prefs_from(&p))
        .unwrap_or_default()
}

pub fn save_default_prefs(workspace: &Path, server_url: &str) {
    let Some(path) = default_prefs_path() else {
        return;
    };
    let prefs = DesktopPrefs {
        last_workspace: Some(workspace.to_path_buf()),
        server_url: (!server_url.trim().is_empty()).then(|| server_url.trim().to_string()),
    };
    let _ = save_prefs_to(&path, &prefs);
}

/// Resolve workspace on startup: explicit CLI arg -> CWD if configured -> saved last_workspace -> CWD.
pub fn resolve_startup_workspace(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return std::fs::canonicalize(&path).unwrap_or(path);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd.join("tuzygent.toml").exists() || cwd.join(".tuzygent.toml").exists() {
        return cwd;
    }
    if let Some(saved) = load_default_prefs().last_workspace {
        if saved.is_dir() {
            return std::fs::canonicalize(&saved).unwrap_or(saved);
        }
    }
    cwd
}

/// Return the resolved executable path if `bin` exists on `PATH` or common user toolchains.
pub fn resolve_binary_in_path(bin: &str) -> Option<PathBuf> {
    let trimmed = bin.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.components().count() > 1 {
        return is_executable_file(direct).then(|| direct.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        dirs.push(h.join(".local/share/mise/shims"));
        dirs.push(h.join(".local/bin"));
        dirs.push(h.join(".cargo/bin"));
        dirs.push(h.join(".npm-global/bin"));
    }
    dirs.into_iter()
        .map(|dir| dir.join(trimmed))
        .find(|cand| is_executable_file(cand))
}

/// Return true if `bin` points to an executable file or is found on `PATH` / user shims.
pub fn check_binary_in_path(bin: &str) -> bool {
    resolve_binary_in_path(bin).is_some()
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
