use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use clap::Parser;
use simplevpn_relay::api::{ApiState, build_router};
use simplevpn_relay::key_store::KeyStore;
use simplevpn_relay::server::RelayServer;
use simplevpn_relay::tun_dev::TunDevice;
use tracing::{error, info};

#[derive(Debug, Parser)]
#[command(
    name = "simplevpn-relay",
    version,
    about = "simpleVPN Linux Relay Server"
)]
struct Args {
    #[arg(long, default_value = "0.0.0.0:51820")]
    listen: String,

    #[arg(long = "api-addr", default_value = "10.77.0.1:51821")]
    api_addr: String,

    #[arg(long, default_value = "simple0")]
    tun: String,

    #[arg(long, default_value = "10.77.0.1/24")]
    subnet: String,

    #[arg(long, default_value = "/etc/simplevpn/keys.json")]
    keys: PathBuf,

    #[arg(long = "admin-key")]
    admin_key: Option<String>,
}

fn normalize_bind_addr(addr: &str) -> String {
    let trimmed = addr.trim();
    if trimmed.starts_with(':') {
        format!("0.0.0.0{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn parse_port(addr: &str, default_port: u16) -> u16 {
    addr.rsplit(':')
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(default_port)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let listen_addr = normalize_bind_addr(&args.listen);
    let api_addr = normalize_bind_addr(&args.api_addr);
    let listen_port = parse_port(&listen_addr, 51820);

    info!(
        version = env!("CARGO_PKG_VERSION"),
        "starting simpleVPN Relay Server"
    );

    let key_store = Arc::new(KeyStore::open(Some(&args.keys), args.admin_key.as_deref())?);
    info!(count = key_store.list().len(), "key store initialized");

    for entry in key_store.list() {
        if entry.is_admin() {
            let prefix_len = entry.key.len().min(8);
            info!(
                id = %entry.id,
                key_hint = %format!("{}...", &entry.key[..prefix_len]),
                "active Admin Master Key loaded"
            );
            break;
        }
    }

    let tun_dev = TunDevice::open(&args.tun, &args.subnet)?;
    info!(
        tun = %tun_dev.name(),
        subnet = %args.subnet,
        mtu = tun_dev.mtu(),
        "TUN interface opened"
    );

    let relay = Arc::new(RelayServer::new(listen_addr, Arc::clone(&key_store)));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let api_task = if !api_addr.is_empty() {
        let state = ApiState {
            key_store: Arc::clone(&key_store),
            sessions: relay.sessions(),
            start_time: Instant::now(),
            listen_port,
            tun_name: tun_dev.name().to_string(),
        };
        let router = build_router(state);
        let listener = tokio::net::TcpListener::bind(&api_addr).await?;
        info!(addr = %api_addr, "Admin REST API listening");
        Some(tokio::spawn(async move {
            if let Err(err) = axum::serve(listener, router).await {
                error!(%err, "Admin REST API error");
            }
        }))
    } else {
        None
    };

    let relay_stop = Arc::clone(&stop_flag);
    let relay_handle = tokio::spawn(async move {
        if let Err(err) = relay.run(tun_dev, relay_stop).await {
            error!(%err, "relay server exited with error");
        }
    });

    wait_for_shutdown_signal().await;
    info!("shutdown signal received");
    stop_flag.store(true, Ordering::SeqCst);

    if let Some(t) = api_task {
        t.abort();
    }
    let _ = relay_handle.await;

    info!("simplevpn-relay shutdown complete");
    Ok(())
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
