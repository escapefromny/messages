//! Client configuration loaded from XDG config dir and environment variables.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const APP_DIR_NAME: &str = "escapefromny-messages";
pub const CONFIG_FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<PathBuf>,
}

impl Config {
    pub fn load() -> Self {
        let env_data_dir = std::env::var("EFNY_MESSAGES_DATA_DIR").ok();
        Self::load_from_sources(default_config_path().as_deref(), env_data_dir.as_deref())
    }

    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let raw = fs::read_to_string(path)?;
        let cfg: Self = toml::from_str(&raw)?;
        Ok(cfg.normalized())
    }

    pub fn load_from_sources(config_path: Option<&Path>, env_data_dir: Option<&str>) -> Self {
        let mut cfg = config_path
            .and_then(|p| Self::load_from_path(p).ok())
            .unwrap_or_default();

        if let Some(raw_dir) = env_data_dir {
            let trimmed = raw_dir.trim();
            if !trimmed.is_empty() {
                cfg.data_dir = Some(PathBuf::from(trimmed));
            }
        }
        cfg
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_data_dir_and_lets_the_environment_override_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE_NAME);
        fs::write(&path, "data_dir = \" /srv/store \"\n").unwrap();

        let cfg = Config::load_from_sources(Some(&path), None);
        assert_eq!(cfg.effective_data_dir().unwrap(), Path::new("/srv/store"));
        let cfg = Config::load_from_sources(Some(&path), Some("  "));
        assert_eq!(cfg.effective_data_dir().unwrap(), Path::new("/srv/store"));
        let cfg = Config::load_from_sources(Some(&path), Some("/srv/other"));
        assert_eq!(cfg.effective_data_dir().unwrap(), Path::new("/srv/other"));
    }

    #[test]
    fn a_config_from_before_remote_mode_was_removed_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE_NAME);
        fs::write(&path, "daemon_url = \"http://x\"\ndata_dir = \"/srv/store\"\n").unwrap();
        let cfg = Config::load_from_path(&path).unwrap();
        assert_eq!(cfg.data_dir.as_deref(), Some(Path::new("/srv/store")));
    }

    #[test]
    fn default_data_dir_follows_xdg_then_home() {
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
