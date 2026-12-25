//! Configuration persistence and environment fallback helpers for Pili.

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::models::{
    AppConfig, CURRENT_CONFIG_VERSION, DEFAULT_AZURE_ENDPOINT, DEFAULT_AZURE_REGION,
};

/// Directory under user home for Pili runtime files.
pub const DEFAULT_CONFIG_DIR_NAME: &str = ".pil_translation";

/// Default JSON configuration filename.
pub const DEFAULT_CONFIG_FILE_NAME: &str = "config.json";

/// Errors returned by [`ConfigManager`].
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error accessing config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Returns the default configuration file path (`~/.pil_translation/config.json`).
pub fn default_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DEFAULT_CONFIG_DIR_NAME)
        .join(DEFAULT_CONFIG_FILE_NAME)
}

/// Returns the effective Azure Translator API key from `config`, falling back to
/// the `AZURE_TRANSLATOR_KEY` environment variable when `config.azure_translator_key` is blank.
pub fn effective_azure_key(config: &AppConfig) -> String {
    let cfg_key = config.azure_translator_key.trim();
    if !cfg_key.is_empty() {
        return cfg_key.to_string();
    }
    env::var("AZURE_TRANSLATOR_KEY")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Returns the effective Azure Translator region from `config`, falling back to
/// `AZURE_TRANSLATOR_REGION` when the config region is empty, or when the config
/// uses the default region alongside an empty config key (env-var setup).
pub fn effective_azure_region(config: &AppConfig) -> String {
    let cfg_region = config.azure_translator_region.trim();
    let cfg_key = config.azure_translator_key.trim();
    let env_region = env::var("AZURE_TRANSLATOR_REGION")
        .unwrap_or_default()
        .trim()
        .to_string();

    if !cfg_region.is_empty() && (cfg_region != DEFAULT_AZURE_REGION || !cfg_key.is_empty()) {
        return cfg_region.to_string();
    }
    if !env_region.is_empty() {
        return env_region;
    }
    cfg_region.to_string()
}

/// Returns the effective Azure Translator endpoint from `config`, falling back to
/// `AZURE_TRANSLATOR_ENDPOINT` when the config endpoint is empty or equals the default
/// global endpoint, and finally falling back to [`DEFAULT_AZURE_ENDPOINT`].
pub fn effective_azure_endpoint(config: &AppConfig) -> String {
    let cfg_endpoint = config.azure_translator_endpoint.trim();
    let env_endpoint = env::var("AZURE_TRANSLATOR_ENDPOINT")
        .unwrap_or_default()
        .trim()
        .to_string();

    if !cfg_endpoint.is_empty() && cfg_endpoint != DEFAULT_AZURE_ENDPOINT {
        return cfg_endpoint.to_string();
    }
    if !env_endpoint.is_empty() {
        return env_endpoint;
    }
    DEFAULT_AZURE_ENDPOINT.to_string()
}

/// Manages loading and atomically saving [`AppConfig`] as JSON on disk.
#[derive(Debug, Clone)]
pub struct ConfigManager {
    path: PathBuf,
}

impl ConfigManager {
    /// Creates a new manager targeting `path` (or `~/.pil_translation/config.json` when `None`).
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path: path.unwrap_or_else(default_config_path),
        }
    }

    /// Returns the configuration file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads [`AppConfig`] from disk with forward/backward compatibility.
    ///
    /// Missing files, invalid JSON, or malformed individual fields safely fall back
    /// to [`AppConfig::default()`] values without panicking. Legacy v1 configs are
    /// upgraded smoothly once to the v2 WLOP avatar & free-floating desktop defaults.
    pub fn load(&self) -> AppConfig {
        let raw_text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(_) => return AppConfig::default(),
        };

        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw_text) {
            cfg.clamp_glass_opacity();
            if migrate_legacy_config(&mut cfg) {
                let _ = self.save(&cfg);
            }
            return cfg;
        }

        // Resilient fallback: merge any valid individual fields from a JSON object onto defaults.
        let Ok(Value::Object(raw_map)) = serde_json::from_str::<Value>(&raw_text) else {
            return AppConfig::default();
        };

        let Ok(Value::Object(mut merged)) = serde_json::to_value(AppConfig::default()) else {
            return AppConfig::default();
        };

        for (key, default_val) in merged.clone() {
            if let Some(raw_val) = raw_map.get(&key) {
                if let Some(coerced) = coerce_json_value(&default_val, raw_val) {
                    merged.insert(key, coerced);
                }
            }
        }

        let mut cfg: AppConfig =
            serde_json::from_value(Value::Object(merged)).unwrap_or_default();
        cfg.clamp_glass_opacity();
        cfg
    }

    /// Atomically persists `config` to disk as formatted UTF-8 JSON.
    pub fn save(&self, config: &AppConfig) -> Result<(), ConfigError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let mut sanitized = config.clone();
        sanitized.clamp_glass_opacity();
        let mut payload = serde_json::to_string_pretty(&sanitized)?;
        payload.push('\n');

        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(DEFAULT_CONFIG_FILE_NAME);
        let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));

        let write_result = (|| -> Result<(), std::io::Error> {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(payload.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io(err));
        }

        if let Err(err) = fs::rename(&tmp_path, &self.path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io(err));
        }

        Ok(())
    }

    /// Returns the effective Azure Translator key (config -> `AZURE_TRANSLATOR_KEY`).
    pub fn effective_azure_key(config: &AppConfig) -> String {
        effective_azure_key(config)
    }

    /// Returns the effective Azure Translator region (config -> `AZURE_TRANSLATOR_REGION`).
    pub fn effective_azure_region(config: &AppConfig) -> String {
        effective_azure_region(config)
    }

    /// Returns the effective Azure Translator endpoint (config -> `AZURE_TRANSLATOR_ENDPOINT` -> default).
    pub fn effective_azure_endpoint(config: &AppConfig) -> String {
        effective_azure_endpoint(config)
    }
}

fn coerce_json_value(default_val: &Value, raw_val: &Value) -> Option<Value> {
    if raw_val.is_null() {
        return None;
    }

    match default_val {
        Value::Bool(_) => match raw_val {
            Value::Bool(b) => Some(Value::Bool(*b)),
            Value::Number(n) => n.as_i64().map(|v| Value::Bool(v != 0)),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Some(Value::Bool(true)),
                "false" | "0" | "no" | "off" => Some(Value::Bool(false)),
                _ => None,
            },
            _ => None,
        },
        Value::Number(def_num) => {
            if def_num.is_f64() {
                match raw_val {
                    Value::Number(n) => n.as_f64().and_then(|f| {
                        serde_json::Number::from_f64(f).map(Value::Number)
                    }),
                    Value::String(s) => s
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .and_then(|f| serde_json::Number::from_f64(f).map(Value::Number)),
                    _ => None,
                }
            } else {
                match raw_val {
                    Value::Number(n) => n.as_u64().map(|u| Value::Number(u.into())),
                    Value::String(s) => s
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .map(|u| Value::Number(u.into())),
                    _ => None,
                }
            }
        }
        Value::String(_) => match raw_val {
            Value::String(s) => Some(Value::String(s.clone())),
            Value::Number(n) => Some(Value::String(n.to_string())),
            Value::Bool(b) => Some(Value::String(b.to_string())),
            _ => None,
        },
        Value::Array(_) => match raw_val {
            Value::Array(items) => {
                let strings: Vec<Value> = items
                    .iter()
                    .filter_map(|item| match item {
                        Value::String(s) if !s.trim().is_empty() => Some(Value::String(s.clone())),
                        Value::Number(n) => Some(Value::String(n.to_string())),
                        _ => None,
                    })
                    .collect();
                Some(Value::Array(strings))
            }
            _ => None,
        },
        _ => None,
    }
}

fn migrate_legacy_config(cfg: &mut AppConfig) -> bool {
    if cfg.config_version >= CURRENT_CONFIG_VERSION {
        return false;
    }
    if cfg.config_version < 2 {
        if cfg.pet_skin == "mochi_cat" && cfg.custom_skin_dir.trim().is_empty() {
            cfg.pet_skin = "wlop_1".to_string();
        }
        cfg.pet_wander = false;
        cfg.pet_gravity = false;
    }
    if cfg.config_version < 3 && cfg.pet_size == 96 {
        cfg.pet_size = 74;
    }
    cfg.config_version = CURRENT_CONFIG_VERSION;
    true
}
