use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use crate::paths;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct DeviceEntry {
    pub id: String,
    pub ip: String,
    pub model: String,
    pub nickname: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub email: String,
    pub key_store: String,
    pub password: String,
    pub devices: Vec<DeviceEntry>,
    pub aliases: BTreeMap<String, String>,
    pub hidden: Vec<String>,
    pub groups: BTreeMap<String, Vec<String>>,
    pub follow_theme: Vec<String>,
    pub discovery_target: String,
}

impl Config {
    pub fn load() -> Config {
        match fs::read_to_string(paths::config_path()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = paths::config_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let path = paths::config_path();
        let text =
            serde_json::to_string_pretty(self).map_err(|e| format!("cannot encode config: {e}"))?;
        fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot protect {}: {e}", path.display()))?;
        Ok(())
    }

    pub fn device(&self, id: &str) -> Option<&DeviceEntry> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn upsert_device(&mut self, entry: DeviceEntry) {
        match self.devices.iter_mut().find(|d| d.id == entry.id) {
            Some(existing) => *existing = entry,
            None => self.devices.push(entry),
        }
    }

    pub fn remove_device(&mut self, id: &str) {
        self.devices.retain(|d| d.id != id);
        self.aliases.remove(id);
        self.hidden.retain(|h| h != id);
        for members in self.groups.values_mut() {
            members.retain(|m| m != id);
        }
        self.groups.retain(|_, members| !members.is_empty());
        self.follow_theme.retain(|f| f != id);
    }

    pub fn configured(&self) -> bool {
        !self.email.is_empty() && !self.key_store.is_empty()
    }
}
