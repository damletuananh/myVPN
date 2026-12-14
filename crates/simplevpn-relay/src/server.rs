use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use simplevpn_core::crypto::TunnelCipher;
use simplevpn_core::protocol::{
    AUTH_TAG_LEN, DATA_HEADER_LEN, HandshakeRequest, HandshakeResponse, MAGIC_BYTES,
    PACKET_TYPE_DATA, PACKET_TYPE_DISCONNECT, PACKET_TYPE_HEARTBEAT, STATUS_INVALID_KEY,
    STATUS_REVOKED_KEY, STATUS_SERVER_FULL, STATUS_SUCCESS, decode_data_header, encode_data_header,
};
use tokio::net::UdpSocket;
use tracing::{info, warn};

use crate::key_store::{KeyError, KeyStore};
use crate::session::SessionManager;
use crate::tun_dev::TunDevice;

const REJECT_COOLDOWN: Duration = Duration::from_secs(2);
const MAX_TRACKED_REJECT_IPS: usize = 2048;

struct RejectRateLimiter {
    recent: Mutex<HashMap<IpAddr, Instant>>,
}

impl RejectRateLimiter {
    fn new() -> Self {
        Self {
            recent: Mutex::new(HashMap::new()),
        }
    }

    fn allow(&self, ip: IpAddr, now: Instant) -> bool {
        let mut map = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&last) = map.get(&ip)
            && now.saturating_duration_since(last) < REJECT_COOLDOWN
        {
            return false;
        }
        if map.len() >= MAX_TRACKED_REJECT_IPS {
            map.retain(|_, ts| now.saturating_duration_since(*ts) < REJECT_COOLDOWN);
            if map.len() >= MAX_TRACKED_REJECT_IPS {
                map.clear();
            }
        }
        map.insert(ip, now);
        true
    }
}

pub struct RelayServer {
    listen_addr: String,
    key_store: Arc<KeyStore>,
    sessions: Arc<SessionManager>,
    reject_limiter: RejectRateLimiter,
}

impl RelayServer {
    pub fn new(listen_addr: String, key_store: Arc<KeyStore>) -> Self {
        Self {
            listen_addr,
            key_store,
            sessions: Arc::new(SessionManager::new()),
            reject_limiter: RejectRateLimiter::new(),
        }
    }

    pub fn sessions(&self) -> Arc<SessionManager> {
        Arc::clone(&self.sessions)
    }

    pub async fn run(&self, tun_dev: TunDevice, stop_flag: Arc<AtomicBool>) -> anyhow::Result<()> {
        let udp = Arc::new(UdpSocket::bind(&self.listen_addr).await?);
        info!(addr = %self.listen_addr, tun = %tun_dev.name(), "UDP tunnel listening");

        let mut tun_writer = tun_dev.try_clone()?;
        let mut tun_reader = tun_dev;

        // 1. TUN -> UDP thread (blocking read on /dev/net/tun)
        let tun_sessions = Arc::clone(&self.sessions);
        let tun_udp = Arc::clone(&udp);
        let tun_stop = Arc::clone(&stop_flag);

        let tun_thread = std::thread::Builder::new()
            .name("relay-tun-rx".to_string())
            .spawn(move || {
                let mut raw_buf = [0u8; 2048];
                let mut out_buf = [0u8; 2048];

                while !tun_stop.load(Ordering::Relaxed) {
                    let n = match tun_reader.read(&mut raw_buf) {
                        Ok(n) => n,
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                            ) =>
                        {
                            continue;
                        }
                        Err(_) => {
                            if tun_stop.load(Ordering::Relaxed) {
                                break;
                            }
                            continue;
                        }
                    };
                    if n < 20 || (raw_buf[0] >> 4) != 4 {
                        continue;
                    }
                    let dst_ip = Ipv4Addr::new(raw_buf[16], raw_buf[17], raw_buf[18], raw_buf[19]);
                    let Some(sess) = tun_sessions.get_by_ip(dst_ip) else {
                        continue;
                    };

                    let seq = sess.tx_seq.fetch_add(1, Ordering::Relaxed) + 1;
                    let (hdr, body) = out_buf.split_at_mut(DATA_HEADER_LEN);
                    let hdr_arr: &mut [u8; DATA_HEADER_LEN] = match hdr.try_into() {
                        Ok(arr) => arr,
                        Err(_) => continue,
                    };
                    encode_data_header(PACKET_TYPE_DATA, sess.id, seq, hdr_arr);

                    if let Ok(enc_len) = sess.cipher.encrypt_into(seq, &raw_buf[..n], hdr_arr, body)
                    {
                        let total_len = DATA_HEADER_LEN + enc_len;
                        if tun_udp
                            .try_send_to(&out_buf[..total_len], sess.remote_addr())
                            .is_ok()
                        {
                            sess.tx_bytes.fetch_add(n as u64, Ordering::Relaxed);
                        }
                    }
                }
            })?;

        // 2. Idle session sweeper & batched usage accounting
        let sweep_sessions = Arc::clone(&self.sessions);
        let sweep_keys = Arc::clone(&self.key_store);
        let sweep_stop = Arc::clone(&stop_flag);
        let sweep_task = tokio::spawn(async move {
            while !sweep_stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(15)).await;
                if sweep_stop.load(Ordering::Relaxed) {
                    break;
                }
                for sess in sweep_sessions.sweep_idle(Duration::from_secs(60)) {
                    sess.flush_usage_to(&sweep_keys);
                    info!(
                        session_id = sess.id,
                        user = %sess.key_entry.name,
                        remote = %sess.remote_addr(),
                        "expired idle session"
                    );
                }
                sweep_sessions.flush_all_usage(&sweep_keys);
            }
        });

        // 3. UDP -> TUN receive loop
        let mut buf = [0u8; 2048];
        let mut plain_buf = [0u8; 2048];

        while !stop_flag.load(Ordering::Relaxed) {
            let recv = tokio::select! {
                res = udp.recv_from(&mut buf) => res,
                _ = tokio::time::sleep(Duration::from_millis(250)) => continue,
            };

            let (n, remote_addr) = match recv {
                Ok(v) => v,
                Err(_) => continue,
            };

            if n < 4 {
                continue;
            }

            if buf[0..4] == MAGIC_BYTES {
                self.handle_handshake(&udp, &buf[..n], remote_addr).await;
                continue;
            }

            if n < DATA_HEADER_LEN {
                continue;
            }

            let Ok((ptype, sess_id, seq)) = decode_data_header(&buf[..DATA_HEADER_LEN]) else {
                continue;
            };

            match ptype {
                PACKET_TYPE_HEARTBEAT => {
                    if let Some(sess) = self.sessions.get_by_id(sess_id)
                        && sess.remote_addr() == remote_addr
                    {
                        sess.touch();
                        let _ = udp.send_to(&buf[..DATA_HEADER_LEN], remote_addr).await;
                    }
                }
                PACKET_TYPE_DISCONNECT => {
                    if let Some(sess) = self.sessions.get_by_id(sess_id)
                        && sess.remote_addr() == remote_addr
                    {
                        if let Some(removed) = self.sessions.remove(sess_id) {
                            removed.flush_usage_to(&self.key_store);
                        }
                        info!(session_id = sess_id, %remote_addr, "client disconnected");
                    }
                }
                PACKET_TYPE_DATA if n > DATA_HEADER_LEN + AUTH_TAG_LEN => {
                    let Some(sess) = self.sessions.get_by_id(sess_id) else {
                        continue;
                    };
                    if !sess.would_accept_seq(seq) {
                        continue;
                    }

                    let ad = &buf[..DATA_HEADER_LEN];
                    let ciphertext = &buf[DATA_HEADER_LEN..n];
                    let Ok(plain_len) =
                        sess.cipher
                            .decrypt_into(seq, ciphertext, ad, &mut plain_buf)
                    else {
                        continue;
                    };

                    // Reject non-IPv4 packets and source-IP spoofing inside the virtual subnet
                    if plain_len < 20 || (plain_buf[0] >> 4) != 4 {
                        continue;
                    }
                    let inner_src =
                        Ipv4Addr::new(plain_buf[12], plain_buf[13], plain_buf[14], plain_buf[15]);
                    if inner_src != sess.assigned_ip {
                        continue;
                    }

                    // Commit replay window strictly after AEAD auth + source check succeed
                    if !sess.accept_seq(seq) {
                        continue;
                    }

                    if sess.remote_addr() != remote_addr {
                        self.sessions.update_session_remote(sess_id, remote_addr);
                    }
                    sess.touch();
                    sess.rx_bytes.fetch_add(plain_len as u64, Ordering::Relaxed);
                    let _ = tun_writer.write(&plain_buf[..plain_len]);
                }
                _ => {}
            }
        }

        sweep_task.abort();
        let _ = tun_thread.join();
        self.sessions.flush_all_usage(&self.key_store);
        Ok(())
    }

    async fn handle_handshake(&self, udp: &UdpSocket, data: &[u8], remote_addr: SocketAddr) {
        if data.len() > 512 {
            return;
        }
        let Ok(req) = HandshakeRequest::decode(data) else {
            return;
        };

        let key_entry = match self.key_store.validate(&req.key) {
            Ok(k) => k,
            Err(err) => {
                if !self.reject_limiter.allow(remote_addr.ip(), Instant::now()) {
                    return;
                }
                let status = match err {
                    KeyError::Revoked | KeyError::Expired => STATUS_REVOKED_KEY,
                    _ => STATUS_INVALID_KEY,
                };
                let resp = HandshakeResponse {
                    status,
                    session_id: 0,
                    assigned_ip: Ipv4Addr::UNSPECIFIED,
                    subnet_mask: Ipv4Addr::UNSPECIFIED,
                    server_nonce: 0,
                };
                let _ = udp.send_to(&resp.encode(), remote_addr).await;
                warn!(%remote_addr, %err, "handshake rejected");
                return;
            }
        };

        let Ok(cipher) = TunnelCipher::from_access_key(&req.key) else {
            return;
        };

        let session = match self
            .sessions
            .create_session(key_entry.clone(), remote_addr, cipher)
        {
            Ok(s) => s,
            Err(_) => {
                let resp = HandshakeResponse {
                    status: STATUS_SERVER_FULL,
                    session_id: 0,
                    assigned_ip: Ipv4Addr::UNSPECIFIED,
                    subnet_mask: Ipv4Addr::UNSPECIFIED,
                    server_nonce: 0,
                };
                let _ = udp.send_to(&resp.encode(), remote_addr).await;
                return;
            }
        };

        let resp = HandshakeResponse {
            status: STATUS_SUCCESS,
            session_id: session.id,
            assigned_ip: session.assigned_ip,
            subnet_mask: Ipv4Addr::new(255, 255, 255, 0),
            server_nonce: rand::random::<u64>(),
        };

        let _ = udp.send_to(&resp.encode(), remote_addr).await;
        info!(
            %remote_addr,
            user = %key_entry.name,
            role = %key_entry.role,
            assigned_ip = %session.assigned_ip,
            session_id = session.id,
            "handshake accepted"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    #[test]
    fn reject_rate_limiter_throttles_repeat_failures() {
        let limiter = RejectRateLimiter::new();
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10));
        let t0 = Instant::now();
        assert!(limiter.allow(ip, t0));
        assert!(!limiter.allow(ip, t0 + Duration::from_millis(200)));
        assert!(limiter.allow(ip, t0 + REJECT_COOLDOWN));
    }
}
