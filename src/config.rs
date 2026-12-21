// config.json: created next to the .exe on first run.
use std::path::{Path, PathBuf};
use std::{env, fs};

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub port: u16,
    #[serde(deserialize_with = "string_or_number")]
    pub pin: String,
    pub secret: String,
    pub auto_accept: bool,
    pub league_path: String,
    pub auto_update: bool,
}

impl Default for Config {
    fn default() -> Self {
        let mut r = [0u8; 28];
        let _ = getrandom::getrandom(&mut r);
        let n = u32::from_le_bytes([r[0], r[1], r[2], r[3]]) % 1_000_000;
        Config {
            port: 8765,
            pin: format!("{n:06}"),
            secret: r[4..].iter().map(|b| format!("{b:02x}")).collect(),
            auto_accept: false,
            league_path: String::new(),
            auto_update: true,
        }
    }
}

impl Config {
    /// Reads config.json, filling in whatever is missing, and writes it back.
    pub fn load(dir: &Path) -> Config {
        let cfg = Config::read(dir);
        Config::save(&cfg, dir);
        cfg
    }

    /// config.json as it is, without writing anything.
    pub fn read(dir: &Path) -> Config {
        fs::read_to_string(path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path(dir), s);
        }
    }
}

fn path(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

// a hand-edited "pin": 123456 is as good as "pin": "123456"
fn string_or_number<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        v => v.to_string(),
    })
}

/// Folder that holds config.json and server.log: the .exe's own,
/// or the project root when run from target\debug or target\release.
pub fn app_dir() -> PathBuf {
    let dir = env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    match dir.parent() {
        Some(target) if target.file_name().is_some_and(|n| n == "target") => target.parent().unwrap_or(target).to_path_buf(),
        _ => dir,
    }
}
