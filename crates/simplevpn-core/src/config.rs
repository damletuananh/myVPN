use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::auth::is_admin_key;
use crate::error::CoreError;

pub const DEFAULT_SERVER_ENDPOINT: &str = "138.2.78.202:51820";
pub const DEFAULT_ADMIN_API_PORT: u16 = 51821;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub enum TunnelMode {
    #[default]
    FullTunnel = 0,
    CustomApp = 1,
}

impl<'de> Deserialize<'de> for TunnelMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct TunnelModeVisitor;

        impl<'de> serde::de::Visitor<'de> for TunnelModeVisitor {
            type Value = TunnelMode;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("0, 1, \"FullTunnel\", \"CustomApp\", or \"GameOnly\"")
            }

            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match v {
                    0 => Ok(TunnelMode::FullTunnel),
                    1 => Ok(TunnelMode::CustomApp),
                    _ => Err(E::custom(format!("unknown TunnelMode integer: {v}"))),
                }
            }

            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match v {
                    0 => Ok(TunnelMode::FullTunnel),
                    1 => Ok(TunnelMode::CustomApp),
                    _ => Err(E::custom(format!("unknown TunnelMode integer: {v}"))),
                }
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match v.trim().to_ascii_lowercase().as_str() {
                    "0" | "fulltunnel" | "full_tunnel" => Ok(TunnelMode::FullTunnel),
                    "1" | "customapp" | "custom_app" | "gameonly" | "game_only" => {
                        Ok(TunnelMode::CustomApp)
                    }
                    other => Err(E::custom(format!("unknown TunnelMode string: {other}"))),
                }
            }
        }

        deserializer.deserialize_any(TunnelModeVisitor)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfig {
    #[serde(default = "default_endpoint", alias = "ServerEndpoint")]
    pub server_endpoint: String,

    #[serde(default, alias = "AccessKey")]
    pub access_key: String,

    #[serde(default, alias = "Mode")]
    pub mode: TunnelMode,

    #[serde(default = "default_custom_apps", alias = "CustomApps")]
    pub custom_apps: Vec<String>,

    #[serde(default = "default_true", alias = "AutoReconnect")]
    pub auto_reconnect: bool,

    #[serde(default, alias = "IsAdminMode")]
    pub is_admin_mode: bool,

    #[serde(default, alias = "AdminMasterKey")]
    pub admin_master_key: Option<String>,

    #[serde(default, alias = "KeyName")]
    pub key_name: String,

    #[serde(default = "default_true", alias = "CloseToTray")]
    pub close_to_tray: bool,
}

fn default_endpoint() -> String {
    DEFAULT_SERVER_ENDPOINT.to_string()
}

fn default_custom_apps() -> Vec<String> {
    vec![
        "RobloxPlayerBeta.exe".to_string(),
        "RobloxPlayerLauncher.exe".to_string(),
        "VALORANT-Win64-Shipping.exe".to_string(),
        "Steam.exe".to_string(),
    ]
}

fn default_true() -> bool {
    true
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            server_endpoint: default_endpoint(),
            access_key: String::new(),
            mode: TunnelMode::FullTunnel,
            custom_apps: default_custom_apps(),
            auto_reconnect: true,
            is_admin_mode: false,
            admin_master_key: None,
            key_name: String::new(),
            close_to_tray: true,
        }
    }
}

impl ClientConfig {
    pub fn config_dir() -> PathBuf {
        #[cfg(windows)]
        {
            if let Ok(program_data) = std::env::var("ProgramData") {
                return PathBuf::from(program_data).join("simpleVPN");
            }
            PathBuf::from(r"C:\ProgramData\simpleVPN")
        }
        #[cfg(not(windows))]
        {
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
                return PathBuf::from(xdg).join("simpleVPN");
            }
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home).join(".config").join("simpleVPN");
            }
            PathBuf::from(".simpleVPN")
        }
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    fn legacy_pr4da_config_path() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var("ProgramData")
                .ok()
                .map(|p| PathBuf::from(p).join("pr4daVPN").join("config.json"))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn load_or_create() -> Self {
        let primary = Self::config_path();
        if let Some(cfg) = Self::try_read_from(&primary) {
            return cfg;
        }

        // Check portable config.json next to executable
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && let Some(cfg) = Self::try_read_from(&dir.join("config.json"))
        {
            let _ = cfg.save();
            return cfg;
        }

        // Migrate from legacy pr4daVPN config if present so existing VPS keys carry over
        if let Some(legacy) = Self::legacy_pr4da_config_path()
            && let Some(cfg) = Self::try_read_from(&legacy)
        {
            let _ = cfg.save();
            return cfg;
        }

        let def = Self::default();
        let _ = def.save();
        def
    }

    fn try_read_from(path: &PathBuf) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        let mut cfg: Self = serde_json::from_str(&raw).ok()?;
        cfg.sanitize_admin_flag();
        Some(cfg)
    }

    pub fn sanitize_admin_flag(&mut self) {
        if !is_admin_key(&self.access_key, self.admin_master_key.as_deref()) {
            self.is_admin_mode = false;
        }
    }

    pub fn save(&self) -> Result<(), CoreError> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn validate_endpoint(endpoint: &str) -> Result<(String, u16), CoreError> {
        let trimmed = endpoint.trim();
        let Some(colon_idx) = trimmed.rfind(':') else {
            return Err(CoreError::InvalidEndpoint(trimmed.to_string()));
        };
        if colon_idx == 0 || colon_idx == trimmed.len() - 1 {
            return Err(CoreError::InvalidEndpoint(trimmed.to_string()));
        }
        let host = trimmed[..colon_idx].trim();
        let port: u16 = trimmed[colon_idx + 1..]
            .parse()
            .map_err(|_| CoreError::InvalidEndpoint(trimmed.to_string()))?;
        if host.is_empty() || port == 0 {
            return Err(CoreError::InvalidEndpoint(trimmed.to_string()));
        }
        Ok((host.to_string(), port))
    }
}
