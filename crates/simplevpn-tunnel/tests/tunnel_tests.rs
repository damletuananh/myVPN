use simplevpn_core::config::{ClientConfig, TunnelMode};
use simplevpn_core::ipc::TunnelState;
use simplevpn_tunnel::TunnelEngine;
use simplevpn_tunnel::watcher::is_any_target_running;

#[test]
fn engine_initial_snapshot_is_disconnected() {
    let cfg = ClientConfig::default();
    let engine = TunnelEngine::new(cfg.clone());
    let snap = engine.snapshot();

    assert_eq!(snap.state, TunnelState::Disconnected);
    assert_eq!(snap.endpoint, cfg.server_endpoint);
    assert_eq!(snap.mode, TunnelMode::FullTunnel);
    assert_eq!(snap.ping_ms, -1);
}

#[test]
fn watcher_empty_targets_returns_false() {
    assert!(!is_any_target_running(&[]));
}
