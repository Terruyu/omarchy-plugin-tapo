use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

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
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let dir = paths::config_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let path = paths::config_path();
        let text =
            serde_json::to_string_pretty(self).map_err(|e| format!("cannot encode config: {e}"))?;
        let result = (|| -> Result<(), String> {
            // A unique name, created exclusively with owner-only permissions:
            // an existing file at this path is never opened or truncated.
            let tmp = dir.join(format!("config.json.{}.tmp", std::process::id()));
            let write = (|| -> Result<(), String> {
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&tmp)
                    .map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
                f.write_all(text.as_bytes())
                    .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
                Ok(())
            })();
            if let Err(e) = write {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            fs::rename(&tmp, &path)
                .map_err(|e| format!("cannot install {}: {e}", path.display()))?;
            Ok(())
        })();
        result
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
