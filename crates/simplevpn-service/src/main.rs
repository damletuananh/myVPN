#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod pipe_server;

use std::fs::{self, OpenOptions};
use std::sync::Arc;

use clap::Parser;
use simplevpn_core::config::ClientConfig;
use simplevpn_core::ipc::PIPE_NAME;
use simplevpn_tunnel::TunnelEngine;
use simplevpn_tunnel::privilege::{is_administrator, launch_elevated_hidden};
use tokio::sync::watch;
use tracing::{error, info, warn};

#[derive(Debug, Parser)]
#[command(
    name = "simplevpn-service",
    version,
    about = "simpleVPN Windows Core Service"
)]
struct Args {
    /// Auto-connect tunnel immediately on startup
    #[arg(long)]
    connect: bool,
}

fn init_service_logging() {
    let log_dir = ClientConfig::config_dir();
    let _ = fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("service.log");
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    if let Ok(file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(file)
            .with_env_filter(env_filter)
            .try_init();
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_service_logging();

    let args = Args::parse();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "starting simpleVPN Windows Core Service"
    );

    #[cfg(windows)]
    if !is_administrator() {
        warn!(
            "Administrator privileges required for Wintun adapter; requesting hidden UAC elevation..."
        );
        if let Ok(exe) = std::env::current_exe() {
            let arg_str = if args.connect { "--connect" } else { "" };
            if launch_elevated_hidden(&exe, arg_str).is_ok() {
                return Ok(());
            }
        }
        error!(
            "UAC elevation declined or failed. Please run simplevpn-service.exe as Administrator."
        );
        anyhow::bail!("administrator privileges required");
    }

    let config = ClientConfig::load_or_create();
    info!(
        endpoint = %config.server_endpoint,
        mode = ?config.mode,
        "loaded client configuration"
    );

    let engine = Arc::new(TunnelEngine::new(config));
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // Log status changes cleanly off-hot-path
    let mut log_rx = engine.subscribe();
    let log_task = tokio::spawn(async move {
        while log_rx.changed().await.is_ok() {
            let st = log_rx.borrow_and_update().clone();
            let err = st
                .error
                .as_deref()
                .map(|e| format!(" | Error: {e}"))
                .unwrap_or_default();
            info!(
                state = ?st.state,
                ping_ms = st.ping_ms,
                ip = %st.assigned_ip,
                detail = %st.detail,
                "{}",
                err
            );
        }
    });

    let pipe_engine = Arc::clone(&engine);
    let mut pipe_task = tokio::spawn(async move {
        pipe_server::run_pipe_server(pipe_engine, shutdown_rx).await;
    });
    info!(pipe = PIPE_NAME, "service started");

    if args.connect {
        info!("auto-connecting tunnel...");
        let eng = Arc::clone(&engine);
        tokio::spawn(async move {
            let _ = eng.connect().await;
        });
    }

    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            warn!(%err, "ctrl_c listener unavailable in background subsystem");
            std::future::pending::<()>().await;
        }
    };

    tokio::select! {
        _ = ctrl_c => {
            info!("shutdown signal received, stopping simpleVPN service...");
            let _ = shutdown_tx.send(true);
            engine.disconnect().await;
            let _ = pipe_task.await;
        }
        _ = &mut pipe_task => {
            warn!("pipe server exited (another instance may already be active), stopping service...");
            engine.disconnect().await;
        }
    }

    log_task.abort();

    info!("clean shutdown complete");
    Ok(())
}
