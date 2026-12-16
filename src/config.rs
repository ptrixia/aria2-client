use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreset {
    Dark,
    Light,
    Midnight,
    Dracula,
    Nord,
}

impl ThemePreset {
    pub fn all() -> &'static [ThemePreset] {
        &[
            ThemePreset::Dark,
            ThemePreset::Light,
            ThemePreset::Midnight,
            ThemePreset::Dracula,
            ThemePreset::Nord,
        ]
    }

    pub fn name(&self) -> &'static str {
        match self {
            ThemePreset::Dark => "Escuro (Padrão)",
            ThemePreset::Light => "Claro",
            ThemePreset::Midnight => "Midnight Blue",
            ThemePreset::Dracula => "Dracula",
            ThemePreset::Nord => "Nord",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    // Aria2c & RPC
    pub aria2c_path: String,
    pub auto_start_daemon: bool,
    pub rpc_host: String,
    pub rpc_port: u16,
    pub rpc_secret: String,

    // Downloads
    pub download_dir: String,
    pub max_concurrent_downloads: u32,
    pub max_connection_per_server: u32,
    pub split: u32,
    pub max_overall_download_limit: String, // e.g. "0", "5M", "500K"
    pub max_overall_upload_limit: String,
    pub seed_ratio: String,

    // Personalização da UI
    pub theme: ThemePreset,
    pub accent_color: [u8; 3],
    pub ui_scale: f32,
    pub show_sidebar: bool,
    pub show_details_panel: bool,
    pub compact_rows: bool,
    pub refresh_interval_ms: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_dl = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(|p| p.to_string_lossy().to_string()))
            .unwrap_or_else(|| "C:\\Downloads".to_string());

        Self {
            aria2c_path: "aria2c".to_string(),
            auto_start_daemon: true,
            rpc_host: "127.0.0.1".to_string(),
            rpc_port: 6800,
            rpc_secret: "rust_aria2_secret".to_string(),

            download_dir: default_dl,
            max_concurrent_downloads: 5,
            max_connection_per_server: 16,
            split: 16,
            max_overall_download_limit: "0".to_string(),
            max_overall_upload_limit: "0".to_string(),
            seed_ratio: "1.0".to_string(),

            theme: ThemePreset::Dark,
            accent_color: [56, 189, 248], // Sky blue
            ui_scale: 1.0,
            show_sidebar: true,
            show_details_panel: true,
            compact_rows: false,
            refresh_interval_ms: 1000,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        ProjectDirs::from("com", "rustaria2", "aria2-client")
            .map(|dirs| dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        if let Some(path) = Self::config_path() {
            if let Ok(content) = fs::read_to_string(&path) {
                if let Ok(cfg) = serde_json::from_str::<AppConfig>(&content) {
                    return cfg;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        if let Some(path) = Self::config_path() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(self)?;
            fs::write(path, json)?;
        }
        Ok(())
    }

    pub fn rpc_url(&self) -> String {
        format!("http://{}:{}/jsonrpc", self.rpc_host, self.rpc_port)
    }
}
