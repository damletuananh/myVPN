use std::path::PathBuf;
use std::sync::Arc;

use tracing::info;

use crate::error::TunnelError;

pub const ADAPTER_NAME: &str = "simpleVPN";
const TUNNEL_TYPE: &str = "simpleVPN Tunnel";
const WINTUN_RING_CAPACITY: u32 = 0x40_0000; // 4 MiB ring buffer

pub struct WintunDevice {
    _wintun: wintun::Wintun,
    _adapter: Arc<wintun::Adapter>,
    session: Arc<wintun::Session>,
}

impl WintunDevice {
    pub fn open_or_create() -> Result<Self, TunnelError> {
        let dll_path = resolve_wintun_dll_path().ok_or_else(|| {
            TunnelError::Wintun(
                "wintun.dll not found next to executable or in assets/native/wintun/wintun.dll"
                    .to_string(),
            )
        })?;

        info!(path = %dll_path.display(), "loading wintun.dll");
        let wintun = unsafe { wintun::load_from_path(&dll_path) }.map_err(|e| {
            TunnelError::Wintun(format!("failed to load {}: {e}", dll_path.display()))
        })?;

        let requested_guid: u128 = 0x7F8A_3B21_4E65_4C3D_9A0B_1E2F_3A4B_5C6D;
        let adapter = match wintun::Adapter::open(&wintun, ADAPTER_NAME) {
            Ok(a) => a,
            Err(_) => wintun::Adapter::create(
                &wintun,
                ADAPTER_NAME,
                TUNNEL_TYPE,
                Some(requested_guid),
            )
            .or_else(|_| wintun::Adapter::create(&wintun, ADAPTER_NAME, TUNNEL_TYPE, None))
            .map_err(|e| {
                TunnelError::Wintun(format!(
                    "failed to create Wintun adapter '{ADAPTER_NAME}' (run as Administrator): {e}"
                ))
            })?,
        };

        let session = adapter
            .start_session(WINTUN_RING_CAPACITY)
            .map_err(|e| TunnelError::Wintun(format!("failed to start Wintun session: {e}")))?;

        Ok(Self {
            _wintun: wintun,
            _adapter: adapter,
            session: Arc::new(session),
        })
    }

    pub fn session(&self) -> Arc<wintun::Session> {
        Arc::clone(&self.session)
    }

    pub fn shutdown(&self) {
        let _ = self.session.shutdown();
    }
}

pub fn resolve_wintun_dll_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("wintun.dll"));
        candidates.push(dir.join("native").join("wintun").join("wintun.dll"));
        // Workspace dev path when running `cargo run` from target/debug
        candidates.push(
            dir.join("..")
                .join("..")
                .join("assets")
                .join("native")
                .join("wintun")
                .join("wintun.dll"),
        );
    }

    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("wintun.dll"));
        candidates.push(
            cwd.join("assets")
                .join("native")
                .join("wintun")
                .join("wintun.dll"),
        );
    }

    candidates.into_iter().find(|p| p.is_file())
}
