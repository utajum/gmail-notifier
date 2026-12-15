//! Settings in `~/.config/gmail-notifier/settings.json`, password in the system keyring.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

pub const APP_NAME: &str = "Gmail Notifier";
pub const APP_ID: &str = "gmail-notifier";
pub const KEYRING_SERVICE: &str = "gmail-notifier";
pub const DEFAULT_GMAIL_URL: &str = "https://mail.google.com";
pub const DEFAULT_INTERVAL: u64 = 300;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn config_dir() -> PathBuf {
    home().join(".config/gmail-notifier")
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

pub fn icon_path() -> PathBuf {
    config_dir().join("gmail.png")
}

pub fn autostart_path() -> PathBuf {
    home().join(".config/autostart/gmail-notifier.desktop")
}

pub fn ensure_config_dir() {
    let _ = fs::create_dir_all(config_dir());
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_interval", deserialize_with = "number_as_u64")]
    pub check_interval: u64,
    #[serde(default = "default_url")]
    pub gmail_url: String,
    #[serde(default)]
    pub last_check_time: f64,
    #[serde(default)]
    pub username: String,
    /// Keys this version does not use (for example `last_uid`). They are written back unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    #[serde(skip)]
    pub password: Option<String>,
}

fn default_interval() -> u64 {
    DEFAULT_INTERVAL
}

fn default_url() -> String {
    DEFAULT_GMAIL_URL.into()
}

fn number_as_u64<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let v = f64::deserialize(d)?;
    Ok(if v.is_finite() && v > 0.0 {
        v as u64
    } else {
        DEFAULT_INTERVAL
    })
}

impl Default for Settings {
    fn default() -> Self {
        let mut extra = Map::new();
        extra.insert("last_uid".into(), Value::from(0));
        Settings {
            check_interval: DEFAULT_INTERVAL,
            gmail_url: default_url(),
            last_check_time: 0.0,
            username: String::new(),
            extra,
            password: None,
        }
    }
}

impl Settings {
    pub fn gmail_url(&self) -> &str {
        if self.gmail_url.is_empty() {
            DEFAULT_GMAIL_URL
        } else {
            &self.gmail_url
        }
    }
}

/// Loads settings and reads the password from the keyring. Blocks on the keyring.
pub fn load_settings() -> Settings {
    let Ok(text) = fs::read_to_string(settings_path()) else {
        return Settings::default();
    };
    let Ok(mut settings) = serde_json::from_str::<Settings>(&text) else {
        eprintln!("Settings file corrupted. Loading defaults.");
        return Settings::default();
    };
    if !settings.username.is_empty() {
        match get_password(&settings.username) {
            Ok(p) => settings.password = p,
            Err(e) => eprintln!("Could not retrieve password from keyring: {e}"),
        }
    }
    settings
}

/// Writes the settings without the password.
pub fn save_settings(settings: &Settings) {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    if settings.serialize(&mut ser).is_err() {
        return;
    }
    let path = settings_path();
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, &out).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn get_password(username: &str) -> keyring::Result<Option<String>> {
    match keyring::Entry::new(KEYRING_SERVICE, username)?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn set_password(username: &str, password: &str) -> keyring::Result<()> {
    keyring::Entry::new(KEYRING_SERVICE, username)?.set_password(password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_settings_and_keeps_unknown_keys() {
        let text = r#"{"check_interval": 300, "gmail_url": "https://mail.google.com",
            "last_check_time": 1793015937.45, "last_uid": 0, "username": "a@b.c", "x": [1]}"#;
        let s: Settings = serde_json::from_str(text).unwrap();
        assert_eq!(s.check_interval, 300);
        assert_eq!(s.username, "a@b.c");
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["last_uid"], 0);
        assert_eq!(back["x"][0], 1);
        assert!(back.get("password").is_none());
    }

    #[test]
    fn missing_keys_use_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.check_interval, 300);
        assert_eq!(s.gmail_url(), DEFAULT_GMAIL_URL);
    }

    #[test]
    fn float_interval_is_accepted() {
        let s: Settings = serde_json::from_str(r#"{"check_interval": 600.0}"#).unwrap();
        assert_eq!(s.check_interval, 600);
    }
}
