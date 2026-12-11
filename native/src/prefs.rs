use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 与旧版 localStorage 快照共用 config/storage.json，保证升级和备份恢复后偏好不丢失。
#[derive(Debug, Clone)]
pub struct Preferences {
    path: PathBuf,
    values: HashMap<String, String>,
}

impl Preferences {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("config").join("storage.json");
        let values = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, values }
    }

    pub fn values(&self) -> &HashMap<String, String> {
        &self.values
    }

    pub fn get_string(&self, key: &str, default: &str) -> String {
        self.values
            .get(key)
            .cloned()
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.values
            .get(key)
            .map(|v| matches!(v.as_str(), "1" | "true" | "yes"))
            .unwrap_or(default)
    }

    pub fn get_i64(&self, key: &str, default: i64) -> i64 {
        self.values
            .get(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    pub fn get_json<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.values
            .get(key)
            .and_then(|v| serde_json::from_str(v).ok())
    }

    pub fn set_string(&mut self, key: &str, value: String) {
        self.values.insert(key.to_string(), value);
        let _ = self.save();
    }

    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.set_string(key, if value { "1" } else { "0" }.to_string());
    }

    pub fn set_i64(&mut self, key: &str, value: i64) {
        self.set_string(key, value.to_string());
    }

    pub fn set_json<T: Serialize>(&mut self, key: &str, value: &T) -> Result<(), String> {
        let encoded = serde_json::to_string(value).map_err(|e| e.to_string())?;
        self.values.insert(key.to_string(), encoded);
        self.save()
    }

    pub fn replace_all(&mut self, values: HashMap<String, String>) {
        self.values = values;
        let _ = self.save();
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let data = serde_json::to_vec_pretty(&self.values).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, data).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_roundtrip_and_replace() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Preferences::load(tmp.path());
        assert!(p.get_bool("missing", true));
        p.set_bool("glassCanvas.update.auto", false);
        p.set_json("order", &vec![3_i64, 1, 2]).unwrap();
        let p2 = Preferences::load(tmp.path());
        assert!(!p2.get_bool("glassCanvas.update.auto", true));
        assert_eq!(p2.get_json::<Vec<i64>>("order"), Some(vec![3, 1, 2]));
    }
}
