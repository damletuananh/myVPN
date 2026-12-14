mod workers;

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use simplevpn_core::config::{ClientConfig, TunnelMode};
use simplevpn_core::crypto::TunnelCipher;
use simplevpn_core::ipc::{StatusMessage, TunnelState};
use simplevpn_core::protocol::{
    DATA_HEADER_LEN, HandshakeRequest, HandshakeResponse, PACKET_TYPE_DISCONNECT,
    PACKET_TYPE_HEARTBEAT, STATUS_SUCCESS, encode_data_header,
};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::task::JoinHandle;
use tracing::{error, info};

use crate::error::TunnelError;
use crate::routing::RouteManager;
use workers::{TelemetryCounters, now_epoch_ms};

struct ActiveSession {
    stop_flag: Arc<AtomicBool>,
    session_id: u16,
    udp_socket: Arc<UdpSocket>,
    #[cfg(windows)]
    wintun: crate::wintun_dev::WintunDevice,
    tx_thread: Option<std::thread::JoinHandle<()>>,
    rx_thread: Option<std::thread::JoinHandle<()>>,
    heartbeat_task: JoinHandle<()>,
    watcher_task: Option<JoinHandle<()>>,
}

/// Manages VPN connection lifecycle, handshake, routes, and encrypted Wintun workers.
pub struct TunnelEngine {
    config: Mutex<ClientConfig>,
    route_manager: Arc<RouteManager>,
    counters: Arc<TelemetryCounters>,
    status_tx: watch::Sender<StatusMessage>,
    status_rx: watch::Receiver<StatusMessage>,
    op_lock: AsyncMutex<()>,
    active: Mutex<Option<ActiveSession>>,
    assigned_ip: Mutex<Option<Ipv4Addr>>,
    state: Mutex<TunnelState>,
    detail: Mutex<String>,
    last_error: Mutex<Option<String>>,
}

impl TunnelEngine {
    pub fn new(config: ClientConfig) -> Self {
        let initial = StatusMessage::disconnected(&config.server_endpoint, config.mode);
        let (status_tx, status_rx) = watch::channel(initial);
        Self {
            config: Mutex::new(config),
            route_manager: Arc::new(RouteManager::new("simpleVPN")),
            counters: Arc::new(TelemetryCounters::new()),
            status_tx,
            status_rx,
            op_lock: AsyncMutex::new(()),
            active: Mutex::new(None),
            assigned_ip: Mutex::new(None),
            state: Mutex::new(TunnelState::Disconnected),
            detail: Mutex::new("Disconnected".to_string()),
            last_error: Mutex::new(None),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<StatusMessage> {
        self.status_rx.clone()
    }

    pub fn update_config(&self, new_config: ClientConfig) {
        if let Ok(mut guard) = self.config.lock() {
            *guard = new_config;
        }
        self.publish_snapshot();
    }

    pub fn config_snapshot(&self) -> ClientConfig {
        self.config.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn snapshot(&self) -> StatusMessage {
        let cfg = self.config_snapshot();
        let state = *self.state.lock().unwrap_or_else(|e| e.into_inner());
        let detail = self
            .detail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let error = self
            .last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let assigned_ip = self
            .assigned_ip
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|ip| ip.to_string())
            .unwrap_or_default();

        StatusMessage {
            v: simplevpn_core::ipc::IPC_PROTOCOL_VERSION,
            state,
            detail,
            ping_ms: self.counters.ping_ms.load(Ordering::Relaxed),
            assigned_ip,
            endpoint: cfg.server_endpoint,
            mode: cfg.mode,
            rx_bytes: self.counters.rx_bytes.load(Ordering::Relaxed),
            tx_bytes: self.counters.tx_bytes.load(Ordering::Relaxed),
            rx_speed_bps: self.counters.rx_speed_bps.load(Ordering::Relaxed),
            tx_speed_bps: self.counters.tx_speed_bps.load(Ordering::Relaxed),
            active_routes: self.route_manager.active_route_count(),
            error,
        }
    }

    fn set_state(&self, state: TunnelState, detail: impl Into<String>, error: Option<String>) {
        if let Ok(mut g) = self.state.lock() {
            *g = state;
        }
        if let Ok(mut g) = self.detail.lock() {
            *g = detail.into();
        }
        if let Ok(mut g) = self.last_error.lock() {
            *g = error;
        }
        self.publish_snapshot();
    }

    fn publish_snapshot(&self) {
        let _ = self.status_tx.send(self.snapshot());
    }

    pub async fn connect(&self) -> Result<(), TunnelError> {
        let _guard = self.op_lock.lock().await;

        {
            let st = *self.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(st, TunnelState::Connected | TunnelState::Connecting) {
                return Ok(());
            }
        }

        let cfg = self.config_snapshot();
        if cfg.access_key.trim().is_empty() {
            let err = TunnelError::MissingAccessKey;
            self.set_state(
                TunnelState::Faulted,
                "Missing Access Key",
                Some(err.to_string()),
            );
            return Err(err);
        }

        self.counters.reset();
        self.set_state(
            TunnelState::Connecting,
            "Connecting to relay server...",
            None,
        );

        match self.connect_inner(&cfg).await {
            Ok(()) => Ok(()),
            Err(err) => {
                error!(%err, "tunnel connect failed");
                self.teardown_active().await;
                self.set_state(
                    TunnelState::Faulted,
                    "Connection failed",
                    Some(err.to_string()),
                );
                Err(err)
            }
        }
    }

    async fn connect_inner(&self, cfg: &ClientConfig) -> Result<(), TunnelError> {
        let (host, port) = ClientConfig::validate_endpoint(&cfg.server_endpoint)?;
        let remote_ip = resolve_ipv4(&host, port).await?;
        let remote_addr = SocketAddrV4::new(remote_ip, port);

        let udp = UdpSocket::bind("0.0.0.0:0")?;
        udp.connect(remote_addr)?;
        udp.set_read_timeout(Some(Duration::from_secs(5)))?;

        self.set_state(
            TunnelState::Connecting,
            "Performing ChaCha20-Poly1305 handshake...",
            None,
        );

        let req = HandshakeRequest::new(cfg.access_key.trim(), rand::random::<u64>());
        let req_bytes = req.encode()?;

        let sw = Instant::now();
        let resp = tokio::task::spawn_blocking({
            let udp = udp.try_clone()?;
            move || -> Result<HandshakeResponse, TunnelError> {
                udp.send(&req_bytes)?;
                let mut buf = [0u8; 1024];
                let n = udp.recv(&mut buf).map_err(|e| {
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) {
                        TunnelError::HandshakeTimeout
                    } else {
                        TunnelError::Io(e)
                    }
                })?;
                Ok(HandshakeResponse::decode(&buf[..n])?)
            }
        })
        .await
        .map_err(|e| TunnelError::Io(std::io::Error::other(e)))??;

        let rtt_ms = sw.elapsed().as_millis().min(i32::MAX as u128) as i32;
        self.counters.ping_ms.store(rtt_ms, Ordering::Relaxed);

        if resp.status != STATUS_SUCCESS {
            return Err(TunnelError::HandshakeRejected(
                resp.status_reason().to_string(),
            ));
        }
        if resp.session_id == 0 {
            return Err(TunnelError::HandshakeRejected(
                "Relay server returned invalid session ID".to_string(),
            ));
        }

        let cipher = Arc::new(TunnelCipher::from_access_key(cfg.access_key.trim())?);
        if let Ok(mut g) = self.assigned_ip.lock() {
            *g = Some(resp.assigned_ip);
        }

        udp.set_read_timeout(Some(Duration::from_millis(250)))?;
        let udp = Arc::new(udp);

        #[cfg(not(windows))]
        {
            let _ = (cipher, udp, remote_ip);
            Err(TunnelError::UnsupportedPlatform)
        }

        #[cfg(windows)]
        {
            self.set_state(
                TunnelState::Connecting,
                "Initializing Wintun L3 adapter...",
                None,
            );

            let wintun = crate::wintun_dev::WintunDevice::open_or_create()?;
            self.route_manager
                .configure_interface(resp.assigned_ip, resp.subnet_mask, 1400)?;

            let mut watcher_task = None;
            let stop_flag = Arc::new(AtomicBool::new(false));

            if cfg.mode == TunnelMode::FullTunnel {
                self.set_state(
                    TunnelState::Connecting,
                    "Configuring Full Tunnel routes (0.0.0.0/0)...",
                    None,
                );
                self.route_manager
                    .install_full_tunnel(remote_ip, resp.assigned_ip);
            } else {
                self.set_state(
                    TunnelState::Connecting,
                    "Starting Custom App process watcher...",
                    None,
                );
                watcher_task = Some(workers::spawn_custom_app_watcher(
                    Arc::clone(&stop_flag),
                    cfg.custom_apps.clone(),
                    resp.assigned_ip,
                    Arc::clone(&self.route_manager),
                ));
            }

            let session = wintun.session();
            let tx_thread = workers::spawn_wintun_to_udp(
                Arc::clone(&stop_flag),
                resp.session_id,
                Arc::clone(&session),
                Arc::clone(&udp),
                Arc::clone(&cipher),
                Arc::clone(&self.counters),
            )?;
            let rx_thread = workers::spawn_udp_to_wintun(
                Arc::clone(&stop_flag),
                resp.session_id,
                Arc::clone(&session),
                Arc::clone(&udp),
                Arc::clone(&cipher),
                Arc::clone(&self.counters),
            )?;
            let heartbeat_task = self.spawn_heartbeat_task(
                Arc::clone(&stop_flag),
                resp.session_id,
                Arc::clone(&udp),
            );

            {
                let mut active_guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
                *active_guard = Some(ActiveSession {
                    stop_flag,
                    session_id: resp.session_id,
                    udp_socket: udp,
                    wintun,
                    tx_thread: Some(tx_thread),
                    rx_thread: Some(rx_thread),
                    heartbeat_task,
                    watcher_task,
                });
            }

            info!(
                endpoint = %cfg.server_endpoint,
                assigned_ip = %resp.assigned_ip,
                session_id = resp.session_id,
                ping_ms = rtt_ms,
                "tunnel connected"
            );
            self.set_state(
                TunnelState::Connected,
                format!("Connected to {}", cfg.server_endpoint),
                None,
            );
            Ok(())
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn spawn_heartbeat_task(
        &self,
        stop_flag: Arc<AtomicBool>,
        session_id: u16,
        udp: Arc<UdpSocket>,
    ) -> JoinHandle<()> {
        let counters = Arc::clone(&self.counters);
        let status_tx = self.status_tx.clone();
        let config_snapshot = self.config_snapshot();
        let route_manager = Arc::clone(&self.route_manager);
        let assigned_ip_str = self
            .assigned_ip
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|ip| ip.to_string())
            .unwrap_or_default();

        tokio::spawn(async move {
            let mut last_rx = counters.rx_bytes.load(Ordering::Relaxed);
            let mut last_tx = counters.tx_bytes.load(Ordering::Relaxed);
            let mut hb_buf = [0u8; DATA_HEADER_LEN];

            while !stop_flag.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }

                let cur_rx = counters.rx_bytes.load(Ordering::Relaxed);
                let cur_tx = counters.tx_bytes.load(Ordering::Relaxed);
                counters
                    .rx_speed_bps
                    .store(cur_rx.saturating_sub(last_rx) / 2, Ordering::Relaxed);
                counters
                    .tx_speed_bps
                    .store(cur_tx.saturating_sub(last_tx) / 2, Ordering::Relaxed);
                last_rx = cur_rx;
                last_tx = cur_tx;

                let ts_ms = now_epoch_ms();
                encode_data_header(PACKET_TYPE_HEARTBEAT, session_id, ts_ms, &mut hb_buf);
                let _ = udp.send(&hb_buf);

                let snap = StatusMessage {
                    v: simplevpn_core::ipc::IPC_PROTOCOL_VERSION,
                    state: TunnelState::Connected,
                    detail: format!("Protected via {}", config_snapshot.server_endpoint),
                    ping_ms: counters.ping_ms.load(Ordering::Relaxed),
                    assigned_ip: assigned_ip_str.clone(),
                    endpoint: config_snapshot.server_endpoint.clone(),
                    mode: config_snapshot.mode,
                    rx_bytes: cur_rx,
                    tx_bytes: cur_tx,
                    rx_speed_bps: counters.rx_speed_bps.load(Ordering::Relaxed),
                    tx_speed_bps: counters.tx_speed_bps.load(Ordering::Relaxed),
                    active_routes: route_manager.active_route_count(),
                    error: None,
                };
                let _ = status_tx.send(snap);
            }
        })
    }

    pub async fn disconnect(&self) {
        let _guard = self.op_lock.lock().await;
        self.teardown_active().await;
        self.counters.reset();
        if let Ok(mut g) = self.assigned_ip.lock() {
            *g = None;
        }
        self.set_state(TunnelState::Disconnected, "Disconnected", None);
    }

    async fn teardown_active(&self) {
        let session = {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            active.take()
        };

        if let Some(mut sess) = session {
            sess.stop_flag.store(true, Ordering::SeqCst);

            let mut bye = [0u8; DATA_HEADER_LEN];
            encode_data_header(PACKET_TYPE_DISCONNECT, sess.session_id, 0, &mut bye);
            let _ = sess.udp_socket.send(&bye);

            sess.heartbeat_task.abort();
            if let Some(w) = sess.watcher_task {
                w.abort();
            }

            #[cfg(windows)]
            sess.wintun.shutdown();

            let tx = sess.tx_thread.take();
            let rx = sess.rx_thread.take();
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(h) = tx {
                    let _ = h.join();
                }
                if let Some(h) = rx {
                    let _ = h.join();
                }
            })
            .await;
        }

        self.route_manager.clear_routes();
    }
}

impl Drop for TunnelEngine {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active.lock()
            && let Some(sess) = guard.take()
        {
            sess.stop_flag.store(true, Ordering::SeqCst);
            sess.heartbeat_task.abort();
            if let Some(w) = sess.watcher_task {
                w.abort();
            }
            #[cfg(windows)]
            sess.wintun.shutdown();
        }
        self.route_manager.clear_routes();
    }
}

async fn resolve_ipv4(host: &str, port: u16) -> Result<Ipv4Addr, TunnelError> {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Ok(ip);
    }

    let lookup = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| TunnelError::DnsResolution(host.to_string(), "DNS lookup timed out".to_string()))?
    .map_err(|e| TunnelError::DnsResolution(host.to_string(), e.to_string()))?;

    for addr in lookup {
        if let SocketAddr::V4(v4) = addr {
            return Ok(*v4.ip());
        }
    }

    Err(TunnelError::DnsResolution(
        host.to_string(),
        "no IPv4 address returned".to_string(),
    ))
}
