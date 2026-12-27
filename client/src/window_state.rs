//! Persisted UI geometry (sidebar width and window size) stored under XDG state dir.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const STATE_FILE_NAME: &str = "ui-state.toml";

pub const DEFAULT_SIDEBAR_WIDTH: f32 = 300.0;
pub const MIN_SIDEBAR_WIDTH: f32 = 200.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 520.0;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1080.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 720.0;
pub const MIN_WINDOW_WIDTH: f32 = 760.0;
pub const MIN_WINDOW_HEIGHT: f32 = 480.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiState {
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_window_width")]
    pub window_width: f32,
    #[serde(default = "default_window_height")]
    pub window_height: f32,
}

fn default_sidebar_width() -> f32 {
    DEFAULT_SIDEBAR_WIDTH
}
fn default_window_width() -> f32 {
    DEFAULT_WINDOW_WIDTH
}
fn default_window_height() -> f32 {
    DEFAULT_WINDOW_HEIGHT
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
        }
    }
}

impl UiState {
    pub fn clamp(mut self) -> Self {
        self.sidebar_width = clamp_sidebar_width(self.sidebar_width);
        self.window_width = self.window_width.max(MIN_WINDOW_WIDTH).round();
        self.window_height = self.window_height.max(MIN_WINDOW_HEIGHT).round();
        self
    }

    pub fn load() -> Self {
        default_state_path()
            .and_then(|p| Self::load_from_path(&p).ok())
            .unwrap_or_default()
            .clamp()
    }

    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let raw = fs::read_to_string(path)?;
        let state: Self = toml::from_str(&raw)?;
        Ok(state.clamp())
    }

    pub fn save(&self) {
        if let Some(path) = default_state_path() {
            let _ = self.save_to_path(&path);
        }
    }

    pub fn save_to_path(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(&self.clamp())?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, encoded)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}

pub fn clamp_sidebar_width(w: f32) -> f32 {
    if !w.is_finite() {
        return DEFAULT_SIDEBAR_WIDTH;
    }
    w.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH).round()
}

pub fn default_state_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.is_empty()
    {
        return Some(
            PathBuf::from(xdg)
                .join("escapefromny-messages")
                .join(STATE_FILE_NAME),
        );
    }
    let home = std::env::var("HOME").ok()?;
    Some(
        PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("escapefromny-messages")
            .join(STATE_FILE_NAME),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_and_clamps_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STATE_FILE_NAME);
        let original = UiState {
            sidebar_width: 342.4,
            window_width: 1280.0,
            window_height: 820.0,
        };
        original.save_to_path(&path).unwrap();
        let loaded = UiState::load_from_path(&path).unwrap();
        assert_eq!(loaded.sidebar_width, 342.0);
        assert_eq!(loaded.window_width, 1280.0);
        assert_eq!(loaded.window_height, 820.0);
    }

    #[test]
    fn clamps_out_of_range_values() {
        let clamped = UiState {
            sidebar_width: 50.0,
            window_width: 100.0,
            window_height: 100.0,
        }
        .clamp();
        assert_eq!(clamped.sidebar_width, MIN_SIDEBAR_WIDTH);
        assert_eq!(clamped.window_width, MIN_WINDOW_WIDTH);
        assert_eq!(clamped.window_height, MIN_WINDOW_HEIGHT);
    }
}
