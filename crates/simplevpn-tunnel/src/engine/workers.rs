use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::net::{Ipv4Addr, UdpSocket};
#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use simplevpn_core::crypto::{ReplayWindow, TunnelCipher};
#[cfg(windows)]
use simplevpn_core::protocol::{
    AUTH_TAG_LEN, DATA_HEADER_LEN, PACKET_TYPE_DATA, PACKET_TYPE_HEARTBEAT, decode_data_header,
    encode_data_header,
};
#[cfg(windows)]
use tokio::task::JoinHandle;

#[cfg(windows)]
use crate::error::TunnelError;
#[cfg(windows)]
use crate::routing::RouteManager;
#[cfg(windows)]
use crate::watcher::is_any_target_running;

#[cfg(windows)]
const COMMON_GAME_CIDRS: &[&str] = &[
    "128.116.0.0/16",   // Roblox
    "209.206.40.0/21",  // Roblox
    "43.229.64.0/22",   // Riot Direct SEA
    "45.7.36.0/22",     // Riot Direct SEA
    "162.249.72.0/22",  // Riot Direct SEA
    "162.254.192.0/21", // Valve Steam SEA
];

pub(super) struct TelemetryCounters {
    pub rx_bytes: AtomicU64,
    pub tx_bytes: AtomicU64,
    pub rx_speed_bps: AtomicU64,
    pub tx_speed_bps: AtomicU64,
    pub ping_ms: AtomicI32,
    pub tx_seq: AtomicU64,
}

impl TelemetryCounters {
    pub fn new() -> Self {
        Self {
            rx_bytes: AtomicU64::new(0),
            tx_bytes: AtomicU64::new(0),
            rx_speed_bps: AtomicU64::new(0),
            tx_speed_bps: AtomicU64::new(0),
            ping_ms: AtomicI32::new(-1),
            tx_seq: AtomicU64::new(0),
        }
    }

    pub fn reset(&self) {
        self.rx_bytes.store(0, Ordering::Relaxed);
        self.tx_bytes.store(0, Ordering::Relaxed);
        self.rx_speed_bps.store(0, Ordering::Relaxed);
        self.tx_speed_bps.store(0, Ordering::Relaxed);
        self.ping_ms.store(-1, Ordering::Relaxed);
        self.tx_seq.store(0, Ordering::Relaxed);
    }
}

#[cfg(windows)]
pub(super) fn spawn_wintun_to_udp(
    stop_flag: Arc<AtomicBool>,
    session_id: u16,
    session: Arc<wintun::Session>,
    udp: Arc<UdpSocket>,
    cipher: Arc<TunnelCipher>,
    counters: Arc<TelemetryCounters>,
) -> Result<std::thread::JoinHandle<()>, TunnelError> {
    std::thread::Builder::new()
        .name("simplevpn-wintun-tx".to_string())
        .spawn(move || {
            let mut pkt_buf = [0u8; 2048];
            while !stop_flag.load(Ordering::Relaxed) {
                let packet = match session.receive_blocking() {
                    Ok(p) => p,
                    Err(_) => break,
                };
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }

                let plain = packet.bytes();
                if plain.is_empty() || DATA_HEADER_LEN + plain.len() + AUTH_TAG_LEN > pkt_buf.len()
                {
                    continue;
                }

                let seq = counters.tx_seq.fetch_add(1, Ordering::Relaxed) + 1;
                let (hdr, body) = pkt_buf.split_at_mut(DATA_HEADER_LEN);
                let Ok(hdr_arr): Result<&mut [u8; DATA_HEADER_LEN], _> = hdr.try_into() else {
                    continue;
                };
                encode_data_header(PACKET_TYPE_DATA, session_id, seq, hdr_arr);

                if let Ok(enc_len) = cipher.encrypt_into(seq, plain, hdr_arr, body) {
                    let total_len = DATA_HEADER_LEN + enc_len;
                    if udp.send(&pkt_buf[..total_len]).is_ok() {
                        counters
                            .tx_bytes
                            .fetch_add(total_len as u64, Ordering::Relaxed);
                    }
                }
            }
        })
        .map_err(TunnelError::Io)
}

#[cfg(windows)]
pub(super) fn spawn_udp_to_wintun(
    stop_flag: Arc<AtomicBool>,
    session_id: u16,
    session: Arc<wintun::Session>,
    udp: Arc<UdpSocket>,
    cipher: Arc<TunnelCipher>,
    counters: Arc<TelemetryCounters>,
) -> Result<std::thread::JoinHandle<()>, TunnelError> {
    std::thread::Builder::new()
        .name("simplevpn-udp-rx".to_string())
        .spawn(move || {
            let mut udp_buf = [0u8; 2048];
            let mut plain_buf = [0u8; 2048];
            let mut rx_window = ReplayWindow::new();

            while !stop_flag.load(Ordering::Relaxed) {
                let n = match udp.recv(&mut udp_buf) {
                    Ok(n) => n,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        continue;
                    }
                    Err(_) => break,
                };

                if n < DATA_HEADER_LEN {
                    continue;
                }

                let Ok((ptype, pkt_sess_id, seq)) = decode_data_header(&udp_buf[..DATA_HEADER_LEN])
                else {
                    continue;
                };
                if pkt_sess_id != session_id {
                    continue;
                }

                if ptype == PACKET_TYPE_HEARTBEAT {
                    let now_ms = now_epoch_ms();
                    if now_ms >= seq {
                        let rtt = (now_ms - seq).min(i32::MAX as u64) as i32;
                        counters.ping_ms.store(rtt, Ordering::Relaxed);
                    }
                    continue;
                }

                if ptype != PACKET_TYPE_DATA || n <= DATA_HEADER_LEN + AUTH_TAG_LEN {
                    continue;
                }
                if !rx_window.would_accept(seq) {
                    continue;
                }

                let ad = &udp_buf[..DATA_HEADER_LEN];
                let ciphertext = &udp_buf[DATA_HEADER_LEN..n];
                let Ok(plain_len) = cipher.decrypt_into(seq, ciphertext, ad, &mut plain_buf) else {
                    continue;
                };

                if plain_len < 20 || (plain_buf[0] >> 4) != 4 {
                    continue;
                }
                if !rx_window.accept(seq) {
                    continue;
                }

                if let Ok(mut send_pkt) = session.allocate_send_packet(plain_len as u16) {
                    send_pkt
                        .bytes_mut()
                        .copy_from_slice(&plain_buf[..plain_len]);
                    session.send_packet(send_pkt);
                    counters.rx_bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
        })
        .map_err(TunnelError::Io)
}

#[cfg(windows)]
pub(super) fn spawn_custom_app_watcher(
    stop_flag: Arc<AtomicBool>,
    targets: Vec<String>,
    assigned_ip: Ipv4Addr,
    route_manager: Arc<RouteManager>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut was_running = false;
        while !stop_flag.load(Ordering::Relaxed) {
            let running = is_any_target_running(&targets);
            if running != was_running {
                was_running = running;
                if running {
                    for cidr in COMMON_GAME_CIDRS {
                        route_manager.install_cidr(cidr, assigned_ip);
                    }
                } else {
                    route_manager.clear_routes();
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    })
}

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
