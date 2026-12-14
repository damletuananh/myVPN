use std::sync::Arc;
use std::time::Duration;

use simplevpn_core::config::ClientConfig;
use simplevpn_core::ipc::{CommandMessage, StatusMessage, TunnelState};
use simplevpn_tunnel::TunnelEngine;
use simplevpn_tunnel::privilege::{
    is_administrator, launch_elevated_binary, launch_elevated_hidden,
};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendMode {
    PipeService,
    DirectAdmin,
    NeedsElevation,
}

impl BackendMode {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::PipeService => "SERVICE IPC",
            Self::DirectAdmin => "DIRECT ADMIN",
            Self::NeedsElevation => "NO ADMIN",
        }
    }
}

pub struct TunnelClient {
    direct_engine: Mutex<Option<Arc<TunnelEngine>>>,
}

impl Default for TunnelClient {
    fn default() -> Self {
        Self::new()
    }
}

impl TunnelClient {
    pub fn new() -> Self {
        Self {
            direct_engine: Mutex::new(None),
        }
    }

    pub async fn get_status(&self, cfg: &ClientConfig) -> (StatusMessage, BackendMode) {
        if let Ok(status) = send_pipe_command(&CommandMessage::status()).await {
            return (status, BackendMode::PipeService);
        }

        let guard = self.direct_engine.lock().await;
        if let Some(engine) = guard.as_ref() {
            return (engine.snapshot(), BackendMode::DirectAdmin);
        }

        let mode = if is_administrator() {
            BackendMode::DirectAdmin
        } else {
            BackendMode::NeedsElevation
        };
        (
            StatusMessage::disconnected(&cfg.server_endpoint, cfg.mode),
            mode,
        )
    }

    pub async fn connect(&self, cfg: ClientConfig) -> (StatusMessage, BackendMode) {
        if let Ok(status) = send_pipe_command(&CommandMessage::connect(cfg.clone())).await {
            return (status, BackendMode::PipeService);
        }

        if is_administrator() {
            let mut guard = self.direct_engine.lock().await;
            let engine = guard
                .get_or_insert_with(|| Arc::new(TunnelEngine::new(cfg.clone())))
                .clone();
            engine.update_config(cfg);
            let eng_spawn = Arc::clone(&engine);
            tokio::spawn(async move {
                let _ = eng_spawn.connect().await;
            });
            return (engine.snapshot(), BackendMode::DirectAdmin);
        }

        // Launch simplevpn-service.exe silently via UAC if located beside the TUI executable
        if tokio::task::spawn_blocking(try_start_elevated_service)
            .await
            .unwrap_or(false)
        {
            for _ in 0..24 {
                tokio::time::sleep(Duration::from_millis(200)).await;
                if let Ok(status) = send_pipe_command(&CommandMessage::connect(cfg.clone())).await {
                    return (status, BackendMode::PipeService);
                }
            }
        }

        let mut fault = StatusMessage::disconnected(&cfg.server_endpoint, cfg.mode);
        fault.state = TunnelState::Faulted;
        fault.detail = "Administrator required".to_string();
        fault.error = Some(
            "Could not start simplevpn-service. Approve UAC prompt or run simplevpn-app.exe as Administrator."
                .to_string(),
        );
        (fault, BackendMode::NeedsElevation)
    }

    pub async fn disconnect(&self, cfg: &ClientConfig) -> (StatusMessage, BackendMode) {
        if let Ok(status) = send_pipe_command(&CommandMessage::disconnect()).await {
            return (status, BackendMode::PipeService);
        }

        let guard = self.direct_engine.lock().await;
        if let Some(engine) = guard.as_ref() {
            engine.disconnect().await;
            return (engine.snapshot(), BackendMode::DirectAdmin);
        }

        (
            StatusMessage::disconnected(&cfg.server_endpoint, cfg.mode),
            if is_administrator() {
                BackendMode::DirectAdmin
            } else {
                BackendMode::NeedsElevation
            },
        )
    }

    pub async fn update_config(&self, cfg: ClientConfig) {
        let _ = send_pipe_command(&CommandMessage::set_config(cfg.clone())).await;
        let guard = self.direct_engine.lock().await;
        if let Some(engine) = guard.as_ref() {
            engine.update_config(cfg);
        }
    }

    pub async fn shutdown_direct(&self) {
        let engine = {
            let mut guard = self.direct_engine.lock().await;
            guard.take()
        };
        if let Some(eng) = engine {
            eng.disconnect().await;
        }
    }
}

pub fn request_service_or_app_elevation() -> bool {
    if try_start_elevated_service() {
        return true;
    }
    if let Ok(exe) = std::env::current_exe() {
        return launch_elevated_binary(&exe, "").is_ok();
    }
    false
}

fn try_start_elevated_service() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let service_exe = dir.join("simplevpn-service.exe");
    if service_exe.is_file() {
        launch_elevated_hidden(&service_exe, "").is_ok()
    } else {
        false
    }
}

#[cfg(windows)]
async fn send_pipe_command(cmd: &CommandMessage) -> Result<StatusMessage, std::io::Error> {
    use simplevpn_core::ipc::PIPE_NAME;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::ClientOptions;

    const ERROR_PIPE_BUSY: i32 = 231;

    tokio::time::timeout(Duration::from_millis(2200), async {
        let client = loop {
            match ClientOptions::new().open(PIPE_NAME) {
                Ok(c) => break c,
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
                Err(e) => return Err(e),
            }
        };

        let (read_half, mut write_half) = tokio::io::split(client);
        let mut payload = serde_json::to_string(cmd)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        payload.push('\n');
        write_half.write_all(payload.as_bytes()).await?;
        write_half.flush().await?;

        let mut reader = BufReader::new(read_half);
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "pipe closed without reply",
            ));
        }
        serde_json::from_str::<StatusMessage>(line.trim())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    })
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "pipe request timed out"))?
}

#[cfg(not(windows))]
async fn send_pipe_command(_cmd: &CommandMessage) -> Result<StatusMessage, std::io::Error> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "named pipes only supported on Windows",
    ))
}
