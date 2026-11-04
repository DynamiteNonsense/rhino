//! Настройки редактора. Хранятся у пользователя, а не в проекте,
//! потому что здесь лежат ключи API и личные предпочтения.

use std::path::PathBuf;

use rhino_ai::ProviderConfig;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub providers: Vec<ProviderConfig>,
    pub active_provider: usize,
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    pub grid_size: f32,
    pub snap: bool,
    #[serde(default)]
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            providers: ProviderConfig::presets(),
            active_provider: 0,
            mcp_enabled: true,
            mcp_port: rhino_mcp::DEFAULT_PORT,
            grid_size: 16.0,
            snap: true,
            recent: Vec::new(),
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("rhino").join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        config_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = config_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn provider(&self) -> Option<&ProviderConfig> {
        self.providers.get(self.active_provider)
    }

    pub fn remember(&mut self, path: PathBuf) {
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(8);
    }
}
