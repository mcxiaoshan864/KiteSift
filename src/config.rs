//! 设置持久化（放在 exe 旁边的 config.json）。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub download_dir: String,
    pub connections: usize,
    #[serde(default)]
    pub limit_mib: u64,
    pub max_tasks: usize,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub preferred_host: Option<String>,
    #[serde(default)]
    pub favorites: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub last_device: Option<String>,
    #[serde(default)]
    pub mute_notifications: bool,
    #[serde(default)]
    pub last_region: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: default_download_dir(),
            connections: 32,
            max_tasks: 2,
            limit_mib: 0,
            theme: Theme::System,
            preferred_host: None,
            favorites: Default::default(),
            last_device: None,
            last_region: String::new(),
            mute_notifications: false,
        }
    }
}

pub fn exe_dir() -> PathBuf {
    let mut path = std::env::current_exe().unwrap_or_default();
    path.pop();
    path
}

pub fn config_path() -> PathBuf {
    exe_dir().join("config.json")
}

/// 新安装优先使用 D 盘。已保存的下载目录继续由 config.json 指定。
pub fn default_download_dir() -> String {
    if std::path::Path::new("D:\\").exists() {
        return "D:\\KiteSift".to_string();
    }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    format!("{home}\\Downloads\\KiteSift")
}

pub fn load() -> Settings {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
        .unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    let path = config_path();
    let tmp = path.with_added_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("无法保存 {}：{e}", path.display())
        })
}

#[test]
fn upgrades_old_settings_without_retaining_proxy() {
    let mut settings: Settings = serde_json::from_str(
        r#"{"download_dir":"D:/ROM","connections":9,"max_tasks":3,"use_system_proxy":true}"#
    ).unwrap();
    assert_eq!(settings.theme, Theme::System);
    assert_eq!(settings.connections, 9);
    settings.favorites.insert("vermeer".into());
    settings.theme = Theme::Dark;
    let json = serde_json::to_string(&settings).unwrap();
    assert!(!json.contains("proxy"));
    let saved: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(saved.theme, Theme::Dark);
    assert!(saved.favorites.contains("vermeer"));
}
