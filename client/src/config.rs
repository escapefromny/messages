//! Client configuration loaded from XDG config dir or `EFNY_MESSAGES_URL`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_DAEMON_URL: &str = "http://127.0.0.1:8742";
pub const CONFIG_FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_daemon_url")]
    pub daemon_url: String,
}

fn default_daemon_url() -> String {
    DEFAULT_DAEMON_URL.to_owned()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            daemon_url: default_daemon_url(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let mut cfg = default_config_path()
            .and_then(|p| Self::load_from_path(&p).ok())
            .unwrap_or_default();
        if let Ok(env_url) = std::env::var("EFNY_MESSAGES_URL") {
            let trimmed = normalize_url(&env_url);
            if !trimmed.is_empty() {
                cfg.daemon_url = trimmed;
            }
        }
        cfg.daemon_url = normalize_url(&cfg.daemon_url);
        cfg
    }

    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let raw = fs::read_to_string(path)?;
        let mut cfg: Self = toml::from_str(&raw)?;
        cfg.daemon_url = normalize_url(&cfg.daemon_url);
        Ok(cfg)
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("escapefromny-messages").join(CONFIG_FILE_NAME));
    }
    let home = std::env::var("HOME").ok()?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("escapefromny-messages")
            .join(CONFIG_FILE_NAME),
    )
}

pub fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_normalizes_daemon_url() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE_NAME);
        fs::write(&path, "daemon_url = \"https://messages.example.com/messages/\"\n").unwrap();
        let cfg = Config::load_from_path(&path).unwrap();
        assert_eq!(cfg.daemon_url, "https://messages.example.com/messages");
    }

    #[test]
    fn defaults_to_localhost() {
        let cfg = Config::default();
        assert_eq!(cfg.daemon_url, DEFAULT_DAEMON_URL);
    }
}
