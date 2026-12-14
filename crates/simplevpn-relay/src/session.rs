use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use simplevpn_core::auth::KeyEntry;
use simplevpn_core::crypto::{ReplayWindow, TunnelCipher};

use crate::key_store::KeyStore;

pub struct Session {
    pub id: u16,
    pub key_entry: KeyEntry,
    remote_addr: RwLock<SocketAddr>,
    pub assigned_ip: Ipv4Addr,
    pub cipher: TunnelCipher,
    pub tx_seq: AtomicU64,
    pub last_seen_secs: AtomicI64,
    pub rx_bytes: AtomicU64,
    pub tx_bytes: AtomicU64,
    flushed_rx_bytes: AtomicU64,
    flushed_tx_bytes: AtomicU64,
    rx_window: Mutex<ReplayWindow>,
}

impl Session {
    pub fn remote_addr(&self) -> SocketAddr {
        *self.remote_addr.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn update_remote_addr(&self, next: SocketAddr) {
        let mut guard = self.remote_addr.write().unwrap_or_else(|e| e.into_inner());
        if *guard != next {
            *guard = next;
        }
    }

    pub fn would_accept_seq(&self, seq: u64) -> bool {
        self.rx_window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .would_accept(seq)
    }

    pub fn accept_seq(&self, seq: u64) -> bool {
        self.rx_window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .accept(seq)
    }

    pub fn touch(&self) {
        self.last_seen_secs.store(now_secs(), Ordering::Relaxed);
    }

    pub fn is_expired(&self, timeout: Duration) -> bool {
        let elapsed = now_secs().saturating_sub(self.last_seen_secs.load(Ordering::Relaxed));
        elapsed > timeout.as_secs() as i64
    }

    /// Flush byte counters not yet committed to `key_store`.
    pub fn flush_usage_to(&self, key_store: &KeyStore) {
        let rx_now = self.rx_bytes.load(Ordering::Relaxed);
        let tx_now = self.tx_bytes.load(Ordering::Relaxed);
        let rx_prev = self.flushed_rx_bytes.swap(rx_now, Ordering::Relaxed);
        let tx_prev = self.flushed_tx_bytes.swap(tx_now, Ordering::Relaxed);
        let drx = rx_now.saturating_sub(rx_prev);
        let dtx = tx_now.saturating_sub(tx_prev);
        if drx > 0 || dtx > 0 {
            key_store.record_usage(&self.key_entry.key, drx, dtx);
        }
    }
}

struct ManagerInner {
    by_id: HashMap<u16, Arc<Session>>,
    by_ip: HashMap<Ipv4Addr, Arc<Session>>,
    by_addr: HashMap<SocketAddr, Arc<Session>>,
    used_octets: HashSet<u8>,
    next_id: u16,
}

pub struct SessionManager {
    inner: RwLock<ManagerInner>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(ManagerInner {
                by_id: HashMap::new(),
                by_ip: HashMap::new(),
                by_addr: HashMap::new(),
                used_octets: HashSet::new(),
                next_id: 1,
            }),
        }
    }

    pub fn create_session(
        &self,
        key_entry: KeyEntry,
        remote_addr: SocketAddr,
        cipher: TunnelCipher,
    ) -> Result<Arc<Session>, &'static str> {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());

        // Remove any stale session from the same remote endpoint first so its IP can be reused cleanly
        if let Some(old) = guard.by_addr.remove(&remote_addr) {
            guard.by_id.remove(&old.id);
            guard.by_ip.remove(&old.assigned_ip);
            guard.used_octets.remove(&old.assigned_ip.octets()[3]);
        }

        let free_octet = (2u8..=254u8)
            .find(|oct| !guard.used_octets.contains(oct))
            .ok_or("virtual IP subnet is fully exhausted")?;

        let mut sess_id = guard.next_id;
        let mut found = false;
        for _ in 0..u16::MAX {
            if sess_id != 0 && !guard.by_id.contains_key(&sess_id) {
                found = true;
                break;
            }
            sess_id = sess_id.wrapping_add(1).max(1);
        }
        if !found {
            return Err("session ID space exhausted");
        }
        guard.next_id = sess_id.wrapping_add(1).max(1);

        let assigned_ip = Ipv4Addr::new(10, 77, 0, free_octet);
        guard.used_octets.insert(free_octet);

        let session = Arc::new(Session {
            id: sess_id,
            key_entry,
            remote_addr: RwLock::new(remote_addr),
            assigned_ip,
            cipher,
            tx_seq: AtomicU64::new(0),
            last_seen_secs: AtomicI64::new(now_secs()),
            rx_bytes: AtomicU64::new(0),
            tx_bytes: AtomicU64::new(0),
            flushed_rx_bytes: AtomicU64::new(0),
            flushed_tx_bytes: AtomicU64::new(0),
            rx_window: Mutex::new(ReplayWindow::new()),
        });

        guard.by_id.insert(sess_id, Arc::clone(&session));
        guard.by_ip.insert(assigned_ip, Arc::clone(&session));
        guard.by_addr.insert(remote_addr, Arc::clone(&session));

        Ok(session)
    }

    pub fn get_by_id(&self, id: u16) -> Option<Arc<Session>> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .by_id
            .get(&id)
            .cloned()
    }

    pub fn get_by_ip(&self, ip: Ipv4Addr) -> Option<Arc<Session>> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .by_ip
            .get(&ip)
            .cloned()
    }

    pub fn remove(&self, id: u16) -> Option<Arc<Session>> {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let sess = guard.by_id.remove(&id)?;
        guard.by_ip.remove(&sess.assigned_ip);
        guard.by_addr.remove(&sess.remote_addr());
        guard.used_octets.remove(&sess.assigned_ip.octets()[3]);
        Some(sess)
    }

    pub fn update_session_remote(&self, id: u16, new_addr: SocketAddr) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(sess) = guard.by_id.get(&id).cloned() else {
            return;
        };
        let old = sess.remote_addr();
        if old != new_addr {
            guard.by_addr.remove(&old);
            sess.update_remote_addr(new_addr);
            guard.by_addr.insert(new_addr, sess);
        }
    }

    pub fn remove_by_key(&self, key: &str) -> usize {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let ids: Vec<u16> = guard
            .by_id
            .iter()
            .filter(|(_, s)| s.key_entry.key == key)
            .map(|(id, _)| *id)
            .collect();
        let count = ids.len();
        for id in ids {
            if let Some(sess) = guard.by_id.remove(&id) {
                guard.by_ip.remove(&sess.assigned_ip);
                guard.by_addr.remove(&sess.remote_addr());
                guard.used_octets.remove(&sess.assigned_ip.octets()[3]);
            }
        }
        count
    }

    pub fn is_key_online(&self, key: &str) -> bool {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .by_id
            .values()
            .any(|s| s.key_entry.key == key)
    }

    pub fn active_count(&self) -> usize {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .by_id
            .len()
    }

    pub fn totals(&self) -> (u64, u64) {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.by_id.values().fold((0u64, 0u64), |(rx, tx), s| {
            (
                rx.saturating_add(s.rx_bytes.load(Ordering::Relaxed)),
                tx.saturating_add(s.tx_bytes.load(Ordering::Relaxed)),
            )
        })
    }

    pub fn flush_all_usage(&self, key_store: &KeyStore) {
        let sessions: Vec<Arc<Session>> = {
            let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
            guard.by_id.values().cloned().collect()
        };
        for sess in sessions {
            sess.flush_usage_to(key_store);
        }
    }

    pub fn sweep_idle(&self, timeout: Duration) -> Vec<Arc<Session>> {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let expired_ids: Vec<u16> = guard
            .by_id
            .iter()
            .filter(|(_, s)| s.is_expired(timeout))
            .map(|(id, _)| *id)
            .collect();

        let mut removed = Vec::with_capacity(expired_ids.len());
        for id in expired_ids {
            if let Some(sess) = guard.by_id.remove(&id) {
                guard.by_ip.remove(&sess.assigned_ip);
                guard.by_addr.remove(&sess.remote_addr());
                guard.used_octets.remove(&sess.assigned_ip.octets()[3]);
                removed.push(sess);
            }
        }
        removed
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
