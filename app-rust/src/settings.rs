// Settings, persisted as JSON with exactly the same shape and location the
// Electron v1.x app used (%APPDATA%\kizuna-mirror\settings.json on Windows),
// so upgrading to the Rust build keeps every preference.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AndroidSettings {
    pub conn: String,   // usb | wifi
    pub preset: String, // a720p60 | 1080p60 | 1080p120 | native
    pub codec: String,  // h264 | h265
    pub audio: bool,
    pub control: bool,
    pub fullscreen: bool,
    pub screen_off: bool,
    pub stay_awake: bool,
    pub record: bool,
    pub wifi_ip: String,
}

impl Default for AndroidSettings {
    fn default() -> Self {
        Self {
            conn: "usb".into(),
            preset: "1080p60".into(),
            codec: "h264".into(),
            audio: true,
            control: true,
            fullscreen: false,
            screen_off: false,
            stay_awake: true,
            record: false,
            wifi_ip: String::new(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub receiver_name: String,
    pub conn: String,   // wifi | usb (iPhone connection path)
    pub preset: String, // 720p60 | 1080p30 | 1080p60 | 4k60
    pub mode: String,   // window | obs
    pub fullscreen: bool,
    pub hw_decode: bool,
    pub low_latency: bool, // Mode Lancar
    pub audio: bool,
    pub pin_enabled: bool,
    pub pin_code: String,
    pub fps_data: bool,
    pub android: AndroidSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            receiver_name: "Kizuna Mirror".into(),
            conn: "wifi".into(),
            preset: "1080p60".into(),
            mode: "window".into(),
            fullscreen: false,
            hw_decode: true,
            low_latency: true,
            audio: true,
            pin_enabled: false,
            pin_code: String::new(),
            fps_data: true,
            android: AndroidSettings::default(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("kizuna-mirror").join("settings.json")
}

pub fn load() -> Settings {
    let path = settings_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

pub fn save(s: &Settings) {
    let path = settings_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(&path, text);
    }
}
