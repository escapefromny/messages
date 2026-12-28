//! Client configuration loaded from XDG config dir and environment variables.
//!
//! Defaults to embedded `grcs` mode (`daemon_url = None`). Setting `daemon_url` in
//! `config.toml` or `EFNY_MESSAGES_URL` switches the client to remote HTTP/SSE mode.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const APP_DIR_NAME: &str = "escapefromny-messages";
pub const CONFIG_FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<PathBuf>,
}

impl Config {
    pub fn load() -> Self {
        let config_path = default_config_path();
        let env_url = std::env::var("EFNY_MESSAGES_URL").ok();
        let env_data_dir = std::env::var("EFNY_MESSAGES_DATA_DIR").ok();
        Self::load_from_sources(
            config_path.as_deref(),
            env_url.as_deref(),
            env_data_dir.as_deref(),
        )
    }

    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let raw = fs::read_to_string(path)?;
        let cfg: Self = toml::from_str(&raw)?;
        Ok(cfg.normalized())
    }

    pub fn load_from_sources(
        config_path: Option<&Path>,
        env_url: Option<&str>,
        env_data_dir: Option<&str>,
    ) -> Self {
        let mut cfg = config_path
            .and_then(|p| Self::load_from_path(p).ok())
            .unwrap_or_default();

        if let Some(raw_url) = env_url {
            let trimmed = normalize_url(raw_url);
            if !trimmed.is_empty() {
                cfg.daemon_url = Some(trimmed);
            }
        }
        if let Some(raw_dir) = env_data_dir {
            let trimmed = raw_dir.trim();
            if !trimmed.is_empty() {
                cfg.data_dir = Some(PathBuf::from(trimmed));
            }
        }
        cfg.normalized()
    }

    pub fn effective_data_dir(&self) -> anyhow::Result<PathBuf> {
        if let Some(dir) = self
            .data_dir
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
        {
            return Ok(dir.clone());
        }
        default_data_dir().ok_or_else(|| {
            anyhow::anyhow!(
                "unable to resolve data directory: set EFNY_MESSAGES_DATA_DIR, XDG_DATA_HOME, or HOME"
            )
        })
    }

    fn normalized(mut self) -> Self {
        self.daemon_url = self
            .daemon_url
            .as_deref()
            .map(normalize_url)
            .filter(|s| !s.is_empty());
        self.data_dir = self.data_dir.and_then(|p| {
            let trimmed = p.to_string_lossy().trim().to_owned();
            (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
        });
        self
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg.trim()).join(APP_DIR_NAME).join(CONFIG_FILE_NAME));
    }
    let home = std::env::var("HOME").ok()?;
    let trimmed = home.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(trimmed)
            .join(".config")
            .join(APP_DIR_NAME)
            .join(CONFIG_FILE_NAME),
    )
}

pub fn default_data_dir() -> Option<PathBuf> {
    let xdg = std::env::var("XDG_DATA_HOME").ok();
    let home = std::env::var("HOME").ok();
    resolve_default_data_dir(xdg.as_deref(), home.as_deref())
}

pub fn resolve_default_data_dir(xdg_data_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    if let Some(xdg) = xdg_data_home.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(xdg).join(APP_DIR_NAME));
    }
    let home = home.map(str::trim).filter(|s| !s.is_empty())?;
    Some(PathBuf::from(home).join(".local").join("share").join(APP_DIR_NAME))
}

pub fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_embedded_mode() {
        let cfg = Config::default();
        assert_eq!(cfg.daemon_url, None);
        assert_eq!(cfg.data_dir, None);
    }

    #[test]
    fn loads_and_normalizes_daemon_url_and_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE_NAME);
        let custom_data = dir.path().join("store");
        fs::write(
            &path,
            format!(
                "daemon_url = \"https://messages.example.com/messages/\"\ndata_dir = {:?}\n",
                custom_data.to_string_lossy()
            ),
        )
        .unwrap();
        let cfg = Config::load_from_path(&path).unwrap();
        assert_eq!(
            cfg.daemon_url.as_deref(),
            Some("https://messages.example.com/messages")
        );
        assert_eq!(cfg.data_dir.as_deref(), Some(custom_data.as_path()));
        assert_eq!(cfg.effective_data_dir().unwrap(), custom_data);
    }

    #[test]
    fn empty_daemon_url_normalizes_to_embedded_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE_NAME);
        fs::write(&path, "daemon_url = \"   \"\n").unwrap();
        let cfg = Config::load_from_path(&path).unwrap();
        assert_eq!(cfg.daemon_url, None);
    }

    #[test]
    fn env_overrides_file_and_xdg_data_dir_resolves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE_NAME);
        fs::write(&path, "# embedded by default\n").unwrap();

        let env_store = dir.path().join("env-store");
        let cfg = Config::load_from_sources(
            Some(&path),
            Some("http://10.0.0.5:8742/"),
            Some(&env_store.to_string_lossy()),
        );
        assert_eq!(cfg.daemon_url.as_deref(), Some("http://10.0.0.5:8742"));
        assert_eq!(cfg.effective_data_dir().unwrap(), env_store);

        assert_eq!(
            resolve_default_data_dir(Some("/tmp/xdg-data"), Some("/tmp/home")),
            Some(PathBuf::from("/tmp/xdg-data/escapefromny-messages"))
        );
        assert_eq!(
            resolve_default_data_dir(None, Some("/tmp/home")),
            Some(PathBuf::from("/tmp/home/.local/share/escapefromny-messages"))
        );
        assert_eq!(resolve_default_data_dir(Some("  "), Some("")), None);
    }
}
