use crate::config::AppConfig;
use anyhow::{anyhow, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::{Child, Command, Stdio};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
const EMBEDDED_ARIA2C: &[u8] = include_bytes!("../bin/aria2c.exe");

fn resolve_aria2c_path(configured: &str) -> Result<PathBuf> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() && trimmed != "aria2c" {
        let p = PathBuf::from(trimmed);
        if p.exists() {
            return Ok(p);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(dirs) = directories::ProjectDirs::from("com", "rustaria2", "aria2-client") {
            let bin_dir = dirs.data_local_dir().join("bin");
            std::fs::create_dir_all(&bin_dir)?;
            let target = bin_dir.join("aria2c.exe");

            let needs_write = match std::fs::metadata(&target) {
                Ok(meta) => meta.len() != EMBEDDED_ARIA2C.len() as u64,
                Err(_) => true,
            };

            if needs_write {
                std::fs::write(&target, EMBEDDED_ARIA2C)?;
            }
            return Ok(target);
        }
    }

    Ok(PathBuf::from(trimmed))
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UriInfo {
    pub uri: String,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub index: String,
    pub path: String,
    pub length: String,
    pub completed_length: String,
    pub selected: String,
    #[serde(default)]
    pub uris: Vec<UriInfo>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BitTorrentInfo {
    #[serde(default)]
    pub info: Option<BitTorrentMeta>,
    #[serde(default)]
    pub announce_list: Vec<Vec<String>>,
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct BitTorrentMeta {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub gid: String,
    pub status: String, // active, waiting, paused, error, complete, removed
    pub total_length: String,
    pub completed_length: String,
    pub upload_length: String,
    pub download_speed: String,
    pub upload_speed: String,
    #[serde(default)]
    pub connections: String,
    #[serde(default)]
    pub num_seeders: Option<String>,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    #[serde(default)]
    pub files: Vec<FileInfo>,
    #[serde(default)]
    pub bittorrent: Option<BitTorrentInfo>,
}

impl DownloadItem {
    pub fn display_name(&self) -> String {
        if let Some(bt) = &self.bittorrent {
            if let Some(info) = &bt.info {
                if let Some(name) = &info.name {
                    if !name.is_empty() {
                        return name.clone();
                    }
                }
            }
        }
        if let Some(first_file) = self.files.first() {
            if !first_file.path.is_empty() {
                if let Some(name) = std::path::Path::new(&first_file.path)
                    .file_name()
                    .and_then(|n| n.to_str())
                {
                    return name.to_string();
                }
                return first_file.path.clone();
            }
            if let Some(first_uri) = first_file.uris.first() {
                return first_uri.uri.clone();
            }
        }
        format!("Download {}", &self.gid)
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_length.parse().unwrap_or(0)
    }

    pub fn completed_bytes(&self) -> u64 {
        self.completed_length.parse().unwrap_or(0)
    }

    pub fn dl_speed(&self) -> u64 {
        self.download_speed.parse().unwrap_or(0)
    }

    pub fn ul_speed(&self) -> u64 {
        self.upload_speed.parse().unwrap_or(0)
    }

    pub fn progress(&self) -> f32 {
        let total = self.total_bytes();
        if total == 0 {
            if self.status == "complete" {
                1.0
            } else {
                0.0
            }
        } else {
            (self.completed_bytes() as f64 / total as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn eta_seconds(&self) -> Option<u64> {
        let speed = self.dl_speed();
        let total = self.total_bytes();
        let completed = self.completed_bytes();
        if speed == 0 || total <= completed {
            None
        } else {
            Some((total - completed) / speed)
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalStat {
    pub download_speed: String,
    pub upload_speed: String,
    pub num_active: String,
    pub num_waiting: String,
    pub num_stopped: String,
    #[serde(default)]
    pub num_stopped_total: Option<String>,
}

impl GlobalStat {
    pub fn dl_speed(&self) -> u64 {
        self.download_speed.parse().unwrap_or(0)
    }
    pub fn ul_speed(&self) -> u64 {
        self.upload_speed.parse().unwrap_or(0)
    }
}

pub struct Aria2Daemon {
    child: Option<Child>,
}

impl Aria2Daemon {
    pub fn new() -> Self {
        Self { child: None }
    }

    pub fn start(&mut self, cfg: &AppConfig) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }

        let exe_path = resolve_aria2c_path(&cfg.aria2c_path)?;
        let mut cmd = Command::new(&exe_path);
        cmd.arg("--enable-rpc=true")
            .arg("--rpc-listen-all=false")
            .arg(format!("--rpc-listen-port={}", cfg.rpc_port))
            .arg(format!("--dir={}", cfg.download_dir))
            .arg(format!(
                "--max-concurrent-downloads={}",
                cfg.max_concurrent_downloads
            ))
            .arg(format!(
                "--max-connection-per-server={}",
                cfg.max_connection_per_server
            ))
            .arg(format!("--split={}", cfg.split))
            .arg(format!(
                "--max-overall-download-limit={}",
                cfg.max_overall_download_limit
            ))
            .arg(format!(
                "--max-overall-upload-limit={}",
                cfg.max_overall_upload_limit
            ))
            .arg(format!("--seed-ratio={}", cfg.seed_ratio))
            .arg("--continue=true")
            .arg("--bt-enable-lpd=true")
            .arg("--enable-dht=true")
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if !cfg.rpc_secret.is_empty() {
            cmd.arg(format!("--rpc-secret={}", cfg.rpc_secret));
        }

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd.spawn().map_err(|e| {
            anyhow!(
                "Falha ao iniciar '{}': {}. Verifique se o aria2c está instalado e no PATH ou configure o caminho nas Preferências.",
                cfg.aria2c_path,
                e
            )
        })?;

        self.child = Some(child);
        Ok(())
    }

    pub fn is_running(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(None) => true,
                _ => {
                    self.child = None;
                    false
                }
            }
        } else {
            false
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Aria2Daemon {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone)]
pub struct Aria2Client {
    http: reqwest::Client,
    url: String,
    secret: String,
}

impl Aria2Client {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
            url: cfg.rpc_url(),
            secret: cfg.rpc_secret.clone(),
        }
    }

    async fn call<T: for<'de> Deserialize<'de>>(
        &self,
        method: &str,
        mut params: Vec<Value>,
    ) -> Result<T> {
        if !self.secret.is_empty() {
            params.insert(0, json!(format!("token:{}", self.secret)));
        }

        let body = json!({
            "jsonrpc": "2.0",
            "id": "rust-aria2",
            "method": method,
            "params": params,
        });

        let resp = self.http.post(&self.url).json(&body).send().await?;
        let val: Value = resp.json().await?;

        if let Some(err) = val.get("error") {
            let msg = err
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("Erro desconhecido do aria2c");
            return Err(anyhow!("RPC Error: {}", msg));
        }

        let result = val
            .get("result")
            .ok_or_else(|| anyhow!("Resposta RPC sem campo 'result'"))?
            .clone();

        Ok(serde_json::from_value(result)?)
    }

    pub async fn get_global_stat(&self) -> Result<GlobalStat> {
        self.call("aria2.getGlobalStat", vec![]).await
    }

    pub async fn fetch_all_downloads(&self) -> Result<Vec<DownloadItem>> {
        let mut active: Vec<DownloadItem> = self.call("aria2.tellActive", vec![]).await?;
        let mut waiting: Vec<DownloadItem> =
            self.call("aria2.tellWaiting", vec![json!(0), json!(200)]).await?;
        let mut stopped: Vec<DownloadItem> =
            self.call("aria2.tellStopped", vec![json!(0), json!(200)]).await?;

        let mut all = Vec::with_capacity(active.len() + waiting.len() + stopped.len());
        all.append(&mut active);
        all.append(&mut waiting);
        all.append(&mut stopped);
        Ok(all)
    }

    pub async fn add_uri(&self, uris: Vec<String>, dir: Option<String>) -> Result<String> {
        let mut opts = HashMap::new();
        if let Some(d) = dir {
            if !d.trim().is_empty() {
                opts.insert("dir", d);
            }
        }
        self.call("aria2.addUri", vec![json!(uris), json!(opts)])
            .await
    }

    pub async fn add_torrent(&self, torrent_bytes: &[u8], dir: Option<String>) -> Result<String> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(torrent_bytes);
        let mut opts = HashMap::new();
        if let Some(d) = dir {
            if !d.trim().is_empty() {
                opts.insert("dir", d);
            }
        }
        self.call("aria2.addTorrent", vec![json!(encoded), json!([]), json!(opts)])
            .await
    }

    pub async fn pause(&self, gid: &str) -> Result<String> {
        self.call("aria2.pause", vec![json!(gid)]).await
    }

    pub async fn unpause(&self, gid: &str) -> Result<String> {
        self.call("aria2.unpause", vec![json!(gid)]).await
    }

    pub async fn remove(&self, gid: &str) -> Result<String> {
        self.call("aria2.remove", vec![json!(gid)]).await
    }

    pub async fn remove_download_result(&self, gid: &str) -> Result<String> {
        self.call("aria2.removeDownloadResult", vec![json!(gid)])
            .await
    }

    pub async fn purge_download_result(&self) -> Result<String> {
        self.call("aria2.purgeDownloadResult", vec![]).await
    }

    pub async fn change_global_options(&self, cfg: &AppConfig) -> Result<String> {
        let opts = json!({
            "max-concurrent-downloads": cfg.max_concurrent_downloads.to_string(),
            "max-overall-download-limit": cfg.max_overall_download_limit,
            "max-overall-upload-limit": cfg.max_overall_upload_limit,
        });
        self.call("aria2.changeGlobalOption", vec![opts]).await
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_idx = 0;
    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }
    if unit_idx == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else {
        format!("{:.2} {}", size, UNITS[unit_idx])
    }
}

pub fn format_speed(bytes_per_sec: u64) -> String {
    if bytes_per_sec == 0 {
        "0 B/s".to_string()
    } else {
        format!("{}/s", format_bytes(bytes_per_sec))
    }
}

pub fn format_eta(seconds: Option<u64>) -> String {
    match seconds {
        None => "—".to_string(),
        Some(s) => {
            let h = s / 3600;
            let m = (s % 3600) / 60;
            let sec = s % 60;
            if h > 0 {
                format!("{}h {:02}m", h, m)
            } else if m > 0 {
                format!("{}m {:02}s", m, sec)
            } else {
                format!("{}s", sec)
            }
        }
    }
}
