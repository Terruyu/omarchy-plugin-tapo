use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::color;
use crate::config::{Config, DeviceEntry};
use crate::device::{classify, ModelClass};
use crate::paths;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn read() -> Value {
    fs::read_to_string(paths::state_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .and_then(|v: Value| if v.is_object() { Some(v) } else { None })
        .unwrap_or_else(|| json!({}))
}

pub fn write(state: &Value) -> Result<(), String> {
    let dir = paths::state_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = paths::state_path();
    let tmp = dir.join("state.json.tmp");
    let text =
        serde_json::to_string_pretty(state).map_err(|e| format!("cannot encode state: {e}"))?;
    fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644))
        .map_err(|e| format!("cannot set permissions on {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(())
}

pub fn record_error(message: &str) -> Result<(), String> {
    let mut state = read();
    state["error"] = json!({"message": message, "at": now()});
    write(&state)
}

fn get_u64(info: &Value, key: &str) -> Option<u64> {
    info.get(key).and_then(|v| v.as_u64())
}

pub fn device_view(cfg: &Config, entry: &DeviceEntry, info: Option<&Value>, online: bool) -> Value {
    let class = classify(&entry.model);
    let id = info
        .and_then(|i| i.get("device_id").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or(&entry.id)
        .to_string();
    let model = info
        .and_then(|i| i.get("model").and_then(|v| v.as_str()))
        .unwrap_or(&entry.model)
        .to_string();
    let nickname = info
        .and_then(|i| i.get("nickname").and_then(|v| v.as_str()))
        .unwrap_or(&entry.nickname)
        .to_string();
    let name = cfg
        .aliases
        .get(&id)
        .filter(|a| !a.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            if nickname.is_empty() {
                model.clone()
            } else {
                nickname
            }
        });
    let power = info.and_then(|i| i.get("device_on").and_then(|v| v.as_bool()));
    let brightness = get_u64(info.unwrap_or(&Value::Null), "brightness")
        .map(|b| b.min(100) as u64);
    let hue = get_u64(info.unwrap_or(&Value::Null), "hue");
    let sat = get_u64(info.unwrap_or(&Value::Null), "saturation");
    let temp = get_u64(info.unwrap_or(&Value::Null), "color_temp");
    let (color, mode) = match (hue, sat) {
        (Some(h), Some(s)) if s > 0 => (
            Some(color::hsv_to_hex(h.min(360) as u16, s.min(100) as u8)),
            Some("color".to_string()),
        ),
        _ => (None, temp.filter(|t| *t > 0).map(|_| "temp".to_string())),
    };
    let (supports_color, supports_temp, temp_range) = match class {
        Some(ModelClass::ColorLight) => (true, true, (2500u16, 9000u16)),
        Some(ModelClass::WhiteLight) => (false, false, (2700, 6500)),
        _ => (false, false, (2700, 6500)),
    };
    json!({
        "id": id,
        "sku": model,
        "name": name,
        "kind": class.map(|c| c.kind()).unwrap_or("light"),
        "ip": entry.ip,
        "lan": true,
        "cloud": false,
        "via": if online { "lan" } else { "" },
        "online": online,
        "power": power,
        "brightness": brightness,
        "mode": mode,
        "color": color,
        "colorTemp": temp.filter(|t| *t > 0),
        "supports": {
            "power": true,
            "brightness": class.map(|c| c.supports_brightness()).unwrap_or(false),
            "color": supports_color,
            "temp": supports_temp,
            "scenes": false,
        },
        "brightnessRange": [1, 100],
        "tempRange": [temp_range.0, temp_range.1],
        "snapshots": [],
        "hidden": cfg.hidden.iter().any(|h| h == &id),
        "followsTheme": cfg.follow_theme.iter().any(|f| f == &id || f == "all"),
        "updatedAt": if online { now() } else { 0 },
    })
}

pub fn group_views(cfg: &Config, devices: &[Value]) -> Vec<Value> {
    let by_id: std::collections::HashMap<&str, &Value> = devices
        .iter()
        .filter_map(|d| d.get("id").and_then(|v| v.as_str()).map(|id| (id, d)))
        .collect();
    let mut groups = Vec::new();
    for (name, members) in &cfg.groups {
        let present: Vec<&Value> = members
            .iter()
            .filter_map(|m| by_id.get(m.as_str()).copied())
            .collect();
        let on: Vec<&Value> = present
            .iter()
            .copied()
            .filter(|d| d.get("power").and_then(|v| v.as_bool()).unwrap_or(false))
            .collect();
        let levels: Vec<u64> = on
            .iter()
            .filter_map(|d| d.get("brightness").and_then(|v| v.as_u64()))
            .collect();
        let supports = |key: &str| {
            present.iter().any(|d| {
                d.get("supports")
                    .and_then(|s| s.get(key))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            })
        };
        groups.push(json!({
            "name": name,
            "members": present.iter().filter_map(|d| d.get("id").cloned()).collect::<Vec<_>>(),
            "power": !on.is_empty(),
            "onCount": on.len(),
            "brightness": if levels.is_empty() {
                Value::Null
            } else {
                json!((levels.iter().sum::<u64>() / levels.len() as u64).min(100))
            },
            "supports": {
                "power": true,
                "brightness": supports("brightness"),
                "color": supports("color"),
                "temp": supports("temp"),
                "scenes": false,
            },
            "followsTheme": cfg.follow_theme.iter().any(|f| f.as_str() == format!("group:{name}") || f == "all"),
        }));
    }
    groups.sort_by_key(|g| {
        g.get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase()
    });
    groups
}

pub fn compose(cfg: &Config, devices: Vec<Value>, error: Value) -> Value {
    let configured = cfg.configured();
    json!({
        "configured": configured,
        "keyStore": if cfg.key_store.is_empty() { "none" } else { &cfg.key_store },
        "devices": devices,
        "groups": group_views(cfg, &devices),
        "error": error,
        "updatedAt": now(),
        "cloud": false,
        "cloudError": Value::Null,
        "lanError": Value::Null,
        "lanHint": "",
        "usage": Value::Null,
        "demo": false,
        "theme": Value::Null,
    })
}
