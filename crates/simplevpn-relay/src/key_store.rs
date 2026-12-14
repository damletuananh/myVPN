use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use chrono::{Duration as ChronoDuration, Utc};
use simplevpn_core::auth::{
    KeyEntry, ROLE_ADMIN, ROLE_USER, STATUS_ACTIVE, STATUS_REVOKED, generate_access_key,
};
use simplevpn_core::crypto::constant_time_eq;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum KeyError {
    #[error("access key not found")]
    NotFound,

    #[error("access key has been revoked")]
    Revoked,

    #[error("access key has expired")]
    Expired,

    #[error("key name cannot be empty")]
    EmptyName,

    #[error("admin master key cannot be modified or deleted")]
    AdminImmutable,

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

struct StoreInner {
    by_key: HashMap<String, KeyEntry>,
    by_id: HashMap<String, String>, // id -> key
}

pub struct KeyStore {
    path: Option<PathBuf>,
    inner: RwLock<StoreInner>,
    save_lock: Mutex<()>,
}

impl KeyStore {
    pub fn open(path: Option<&Path>, default_admin_key: Option<&str>) -> Result<Self, KeyError> {
        let store = Self {
            path: path.map(Path::to_path_buf),
            inner: RwLock::new(StoreInner {
                by_key: HashMap::new(),
                by_id: HashMap::new(),
            }),
            save_lock: Mutex::new(()),
        };

        if let Some(p) = path
            && p.exists()
        {
            store.load_from(p)?;
            return Ok(store);
        }

        // Seed initial admin master key if missing
        let admin_key = default_admin_key
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("simple-master-{}", generate_access_key(24)));

        let now = Utc::now();
        let admin = KeyEntry {
            id: "admin-01".to_string(),
            name: "Admin Master Key".to_string(),
            description: "Admin Master Key".to_string(),
            role: ROLE_ADMIN.to_string(),
            key: admin_key,
            status: STATUS_ACTIVE.to_string(),
            active: true,
            created_at: now,
            last_seen_at: now,
            expires_at: None,
            bytes_used: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            is_online: false,
        };

        {
            let mut guard = store.inner.write().unwrap_or_else(|e| e.into_inner());
            guard.by_id.insert(admin.id.clone(), admin.key.clone());
            guard.by_key.insert(admin.key.clone(), admin);
        }
        store.save()?;
        Ok(store)
    }

    pub fn validate(&self, key: &str) -> Result<KeyEntry, KeyError> {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let entry = guard.by_key.get_mut(key).ok_or(KeyError::NotFound)?;

        if entry.status != STATUS_ACTIVE || !entry.active {
            return Err(KeyError::Revoked);
        }
        if let Some(exp) = entry.expires_at
            && Utc::now() > exp
        {
            return Err(KeyError::Expired);
        }

        entry.last_seen_at = Utc::now();
        Ok(entry.clone())
    }

    pub fn get_by_key(&self, key: &str) -> Option<KeyEntry> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.by_key.get(key).cloned()
    }

    /// Authenticate an active key for HTTP admin endpoints using constant-time key comparison
    /// and checking active status plus expiration.
    pub fn authenticate_key(&self, token: &str) -> Result<KeyEntry, KeyError> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut matched: Option<KeyEntry> = None;
        for entry in guard.by_key.values() {
            if constant_time_eq(&entry.key, token) {
                matched = Some(entry.clone());
            }
        }
        let entry = matched.ok_or(KeyError::NotFound)?;
        if entry.status != STATUS_ACTIVE || !entry.active {
            return Err(KeyError::Revoked);
        }
        if let Some(exp) = entry.expires_at
            && Utc::now() > exp
        {
            return Err(KeyError::Expired);
        }
        Ok(entry)
    }

    pub fn list(&self) -> Vec<KeyEntry> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut entries: Vec<KeyEntry> = guard.by_key.values().cloned().collect();
        entries.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        entries
    }

    pub fn create(
        &self,
        name: &str,
        description: Option<&str>,
        role: &str,
        expires_in_days: i32,
    ) -> Result<KeyEntry, KeyError> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(KeyError::EmptyName);
        }

        let norm_role = if role.eq_ignore_ascii_case(ROLE_ADMIN) {
            ROLE_ADMIN
        } else {
            ROLE_USER
        };

        let now = Utc::now();
        let id = format!("key-{}", generate_access_key(8).to_ascii_lowercase());
        let key = generate_access_key(12);
        let desc = description
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed_name)
            .to_string();

        let expires_at = if norm_role == ROLE_ADMIN || expires_in_days <= 0 {
            None
        } else {
            Some(now + ChronoDuration::days(i64::from(expires_in_days)))
        };

        let entry = KeyEntry {
            id,
            name: trimmed_name.to_string(),
            description: desc,
            role: norm_role.to_string(),
            key,
            status: STATUS_ACTIVE.to_string(),
            active: true,
            created_at: now,
            last_seen_at: now,
            expires_at,
            bytes_used: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            is_online: false,
        };

        {
            let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
            guard.by_id.insert(entry.id.clone(), entry.key.clone());
            guard.by_key.insert(entry.key.clone(), entry.clone());
        }

        if let Err(err) = self.save() {
            let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
            guard.by_id.remove(&entry.id);
            guard.by_key.remove(&entry.key);
            return Err(err);
        }

        Ok(entry)
    }

    pub fn toggle(&self, id_or_key: &str) -> Result<KeyEntry, KeyError> {
        let updated = {
            let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
            let lookup_key = guard
                .by_id
                .get(id_or_key)
                .cloned()
                .unwrap_or_else(|| id_or_key.to_string());

            let entry = guard
                .by_key
                .get_mut(&lookup_key)
                .ok_or(KeyError::NotFound)?;
            if entry.is_admin() {
                return Err(KeyError::AdminImmutable);
            }

            let next_active = !(entry.status == STATUS_ACTIVE && entry.active);
            entry.active = next_active;
            entry.status = if next_active {
                STATUS_ACTIVE.to_string()
            } else {
                STATUS_REVOKED.to_string()
            };
            entry.clone()
        };

        self.save()?;
        Ok(updated)
    }

    pub fn delete(&self, id_or_key: &str) -> Result<String, KeyError> {
        let removed_key = {
            let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
            let lookup_key = guard
                .by_id
                .get(id_or_key)
                .cloned()
                .unwrap_or_else(|| id_or_key.to_string());

            let entry = guard.by_key.get(&lookup_key).ok_or(KeyError::NotFound)?;
            if entry.is_admin() {
                return Err(KeyError::AdminImmutable);
            }
            let id = entry.id.clone();
            let key = entry.key.clone();
            guard.by_id.remove(&id);
            guard.by_key.remove(&key);
            key
        };

        self.save()?;
        Ok(removed_key)
    }

    pub fn record_usage(&self, key: &str, rx: u64, tx: u64) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.by_key.get_mut(key) {
            entry.rx_bytes = entry.rx_bytes.saturating_add(rx);
            entry.tx_bytes = entry.tx_bytes.saturating_add(tx);
            entry.bytes_used = entry.bytes_used.saturating_add(rx.saturating_add(tx));
            entry.last_seen_at = Utc::now();
        }
    }

    fn load_from(&self, path: &Path) -> Result<(), KeyError> {
        let raw = fs::read_to_string(path)?;
        let entries: Vec<KeyEntry> = serde_json::from_str(&raw)?;

        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.by_key.clear();
        guard.by_id.clear();
        for mut e in entries {
            if e.description.is_empty() {
                e.description = e.name.clone();
            }
            e.active = e.status == STATUS_ACTIVE;
            guard.by_id.insert(e.id.clone(), e.key.clone());
            guard.by_key.insert(e.key.clone(), e);
        }
        Ok(())
    }

    fn save(&self) -> Result<(), KeyError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let _io_guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let entries: Vec<KeyEntry> = {
            let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
            guard.by_key.values().cloned().collect()
        };

        let json = serde_json::to_string_pretty(&entries)?;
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
}
