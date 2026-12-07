use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v).join("eld-tapo"),
        _ => home().join(".config").join("eld-tapo"),
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn state_dir() -> PathBuf {
    match std::env::var_os("XDG_STATE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v).join("eld-tapo"),
        _ => home().join(".local").join("state").join("eld-tapo"),
    }
}

pub fn state_path() -> PathBuf {
    state_dir().join("state.json")
}

pub fn lock_path() -> PathBuf {
    state_dir().join("lock")
}
