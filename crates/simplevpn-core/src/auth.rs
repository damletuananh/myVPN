use chrono::{DateTime, Utc};
use rand::RngExt;
use serde::{Deserialize, Serialize};

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_USER: &str = "user";

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_REVOKED: &str = "revoked";

const KEY_CHARSET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Checks whether a key grants local admin access based on standard master prefixes
/// or an explicitly configured master key.
pub fn is_admin_key(key: &str, configured_master: Option<&str>) -> bool {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("pr4da-master-") || lower.starts_with("simple-master-") {
        return true;
    }

    if let Some(master) = configured_master {
        let master_trimmed = master.trim();
        if !master_trimmed.is_empty() && crate::crypto::constant_time_eq(trimmed, master_trimmed) {
            return true;
        }
    }

    false
}

/// Generates a random alphanumeric access key (12 characters by default).
pub fn generate_access_key(len: usize) -> String {
    let mut rng = rand::rng();
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        let idx = rng.random_range(0..KEY_CHARSET.len());
        out.push(KEY_CHARSET[idx] as char);
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyEntry {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub role: String,
    pub key: String,
    pub status: String,
    #[serde(default = "default_active")]
    pub active: bool,
    #[serde(default)]
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub last_seen_at: DateTime<Utc>,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub bytes_used: u64,
    #[serde(default)]
    pub rx_bytes: u64,
    #[serde(default)]
    pub tx_bytes: u64,
    #[serde(default)]
    pub is_online: bool,
}

fn default_active() -> bool {
    true
}

impl KeyEntry {
    pub fn is_admin(&self) -> bool {
        self.role.eq_ignore_ascii_case(ROLE_ADMIN) || is_admin_key(&self.key, None)
    }

    pub fn can_modify(&self) -> bool {
        !self.is_admin()
    }

    pub fn display_name(&self) -> &str {
        if !self.description.trim().is_empty() {
            &self.description
        } else if !self.name.trim().is_empty() {
            &self.name
        } else {
            &self.key
        }
    }

    pub fn total_bytes(&self) -> u64 {
        if self.rx_bytes == 0 && self.tx_bytes == 0 {
            self.bytes_used
        } else {
            self.rx_bytes.saturating_add(self.tx_bytes)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyVerifyResult {
    pub valid: bool,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_user_role")]
    pub role: String,
    #[serde(default = "default_active_status")]
    pub status: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default)]
    pub error: Option<String>,
}

fn default_user_role() -> String {
    ROLE_USER.to_string()
}

fn default_active_status() -> String {
    STATUS_ACTIVE.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayServerStatus {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub uptime_seconds: i64,
    #[serde(default)]
    pub listen_port: u16,
    #[serde(default)]
    pub tun_device: String,
    #[serde(default)]
    pub active_sessions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateKeyRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_user_role")]
    pub role: String,
    #[serde(default = "default_expires_days")]
    pub expires_in_days: i32,
}

fn default_expires_days() -> i32 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateKeyRequest {
    pub active: bool,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_speed(bytes_per_sec: u64) -> String {
    let kb = bytes_per_sec as f64 / 1024.0;
    if kb >= 1024.0 {
        format!("{:.1} MB/s", kb / 1024.0)
    } else {
        format!("{:.1} KB/s", kb)
    }
}
