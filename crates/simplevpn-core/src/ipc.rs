use serde::{Deserialize, Serialize};

use crate::config::{ClientConfig, TunnelMode};

pub const PIPE_NAME: &str = r"\\.\pipe\simpleVPN";
pub const IPC_PROTOCOL_VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TunnelState {
    #[default]
    Disconnected = 0,
    Connecting = 1,
    Connected = 2,
    Faulted = 3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandMessage {
    #[serde(default = "default_ipc_version")]
    pub v: u8,
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<ClientConfig>,
}

impl CommandMessage {
    pub fn connect(config: ClientConfig) -> Self {
        Self {
            v: IPC_PROTOCOL_VERSION,
            verb: "connect".to_string(),
            config: Some(config),
        }
    }

    pub fn disconnect() -> Self {
        Self {
            v: IPC_PROTOCOL_VERSION,
            verb: "disconnect".to_string(),
            config: None,
        }
    }

    pub fn status() -> Self {
        Self {
            v: IPC_PROTOCOL_VERSION,
            verb: "status".to_string(),
            config: None,
        }
    }

    pub fn set_config(config: ClientConfig) -> Self {
        Self {
            v: IPC_PROTOCOL_VERSION,
            verb: "set-config".to_string(),
            config: Some(config),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusMessage {
    #[serde(default = "default_ipc_version")]
    pub v: u8,
    pub state: TunnelState,
    pub detail: String,
    pub ping_ms: i32,
    pub assigned_ip: String,
    pub endpoint: String,
    pub mode: TunnelMode,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_speed_bps: u64,
    pub tx_speed_bps: u64,
    pub active_routes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl StatusMessage {
    pub fn disconnected(endpoint: impl Into<String>, mode: TunnelMode) -> Self {
        Self {
            v: IPC_PROTOCOL_VERSION,
            state: TunnelState::Disconnected,
            detail: "Disconnected".to_string(),
            ping_ms: -1,
            assigned_ip: String::new(),
            endpoint: endpoint.into(),
            mode,
            rx_bytes: 0,
            tx_bytes: 0,
            rx_speed_bps: 0,
            tx_speed_bps: 0,
            active_routes: 0,
            error: None,
        }
    }
}

fn default_ipc_version() -> u8 {
    IPC_PROTOCOL_VERSION
}
