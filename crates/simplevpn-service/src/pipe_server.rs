#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::sync::Arc;

    use simplevpn_core::config::ClientConfig;
    use simplevpn_core::ipc::{CommandMessage, PIPE_NAME};
    use simplevpn_tunnel::TunnelEngine;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use tokio::sync::watch;
    use tracing::{error, info, warn};
    use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};

    struct OwnedSecurityDescriptor {
        sd: PSECURITY_DESCRIPTOR,
    }

    impl OwnedSecurityDescriptor {
        fn new_for_authenticated_users() -> std::io::Result<Self> {
            // Allow SYSTEM (GA), Builtin Admins (GA), and Authenticated Users (GR+GW)
            const SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)";
            let wide: Vec<u16> = SDDL.encode_utf16().chain(std::iter::once(0)).collect();
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide.as_ptr(),
                    1, // SDDL_REVISION_1
                    &mut sd,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || sd.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self { sd })
        }

        fn as_security_attributes(&self) -> SECURITY_ATTRIBUTES {
            SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: self.sd,
                bInheritHandle: 0,
            }
        }
    }

    impl Drop for OwnedSecurityDescriptor {
        fn drop(&mut self) {
            if !self.sd.is_null() {
                unsafe {
                    let _ = LocalFree(self.sd as HLOCAL);
                }
                self.sd = std::ptr::null_mut();
            }
        }
    }

    fn create_pipe_instance(first: bool) -> std::io::Result<NamedPipeServer> {
        let mut opts = ServerOptions::new();
        opts.first_pipe_instance(first);

        match OwnedSecurityDescriptor::new_for_authenticated_users() {
            Ok(sd) => {
                let mut attrs = sd.as_security_attributes();
                unsafe {
                    opts.create_with_security_attributes_raw(
                        PIPE_NAME,
                        (&mut attrs as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
                    )
                }
            }
            Err(err) => {
                warn!(%err, "failed to build SDDL security descriptor, using default pipe ACL");
                opts.create(PIPE_NAME)
            }
        }
    }

    pub async fn run_pipe_server(
        engine: Arc<TunnelEngine>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        let mut server = match create_pipe_instance(true) {
            Ok(s) => s,
            Err(err) => {
                error!(%err, pipe = PIPE_NAME, "failed to create initial named pipe server");
                return;
            }
        };

        info!(pipe = PIPE_NAME, "Named Pipe server listening");

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                res = server.connect() => {
                    match res {
                        Ok(()) => {
                            let client = server;
                            server = match create_pipe_instance(false) {
                                Ok(next) => next,
                                Err(err) => {
                                    error!(%err, "failed to create next pipe instance");
                                    break;
                                }
                            };
                            let eng = Arc::clone(&engine);
                            let sd_rx = shutdown_rx.clone();
                            tokio::spawn(async move {
                                handle_client(client, eng, sd_rx).await;
                            });
                        }
                        Err(err) => {
                            error!(%err, "pipe accept error");
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        }
                    }
                }
            }
        }
    }

    const MAX_IPC_LINE_BYTES: u64 = 64 * 1024;

    async fn read_bounded_line<R: AsyncBufReadExt + Unpin>(
        reader: &mut R,
        line: &mut String,
    ) -> std::io::Result<usize> {
        line.clear();
        let n = reader.take(MAX_IPC_LINE_BYTES).read_line(line).await?;
        if n as u64 >= MAX_IPC_LINE_BYTES && !line.ends_with('\n') {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "IPC message exceeded 64 KB limit",
            ));
        }
        Ok(n)
    }

    async fn handle_client(
        pipe: NamedPipeServer,
        engine: Arc<TunnelEngine>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        let (read_half, mut write_half) = tokio::io::split(pipe);
        let mut reader = BufReader::new(read_half);
        let mut line = String::new();
        let mut status_rx = engine.subscribe();
        let mut streaming = false;

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                _ = status_rx.changed(), if streaming => {
                    let snap = status_rx.borrow_and_update().clone();
                    if write_status(&mut write_half, &snap).await.is_err() {
                        break;
                    }
                }
                res = read_bounded_line(&mut reader, &mut line) => {
                    match res {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            let cmd: CommandMessage = match serde_json::from_str(trimmed) {
                                Ok(c) => c,
                                Err(err) => {
                                    warn!(%err, "invalid IPC command JSON");
                                    continue;
                                }
                            };
                            match cmd.verb.to_ascii_lowercase().as_str() {
                                "subscribe" => {
                                    streaming = true;
                                    let snap = engine.snapshot();
                                    if write_status(&mut write_half, &snap).await.is_err() {
                                        break;
                                    }
                                }
                                "connect" => {
                                    if let Some(mut cfg) = cmd.config {
                                        if ClientConfig::validate_endpoint(&cfg.server_endpoint).is_err() {
                                            warn!("ignored connect command with invalid server endpoint");
                                        } else {
                                            cfg.sanitize_admin_flag();
                                            let _ = cfg.save();
                                            engine.update_config(cfg);
                                        }
                                    }
                                    let eng = Arc::clone(&engine);
                                    tokio::spawn(async move {
                                        let _ = eng.connect().await;
                                    });
                                    let snap = engine.snapshot();
                                    if write_status(&mut write_half, &snap).await.is_err() {
                                        break;
                                    }
                                }
                                "disconnect" => {
                                    engine.disconnect().await;
                                    let snap = engine.snapshot();
                                    if write_status(&mut write_half, &snap).await.is_err() {
                                        break;
                                    }
                                }
                                "status" => {
                                    let snap = engine.snapshot();
                                    if write_status(&mut write_half, &snap).await.is_err() {
                                        break;
                                    }
                                }
                                "set-config" => {
                                    if let Some(mut cfg) = cmd.config {
                                        if ClientConfig::validate_endpoint(&cfg.server_endpoint).is_err() {
                                            warn!("ignored set-config with invalid server endpoint");
                                        } else {
                                            cfg.sanitize_admin_flag();
                                            let _ = cfg.save();
                                            engine.update_config(cfg);
                                        }
                                    }
                                    let snap = engine.snapshot();
                                    if write_status(&mut write_half, &snap).await.is_err() {
                                        break;
                                    }
                                }
                                other => {
                                    warn!(verb = other, "unknown IPC command verb");
                                    let snap = engine.snapshot();
                                    if write_status(&mut write_half, &snap).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
        }
    }

    async fn write_status<W: AsyncWriteExt + Unpin>(
        writer: &mut W,
        status: &simplevpn_core::ipc::StatusMessage,
    ) -> std::io::Result<()> {
        let mut json = serde_json::to_string(status)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        json.push('\n');
        writer.write_all(json.as_bytes()).await?;
        writer.flush().await
    }
}

#[cfg(windows)]
pub use platform::run_pipe_server;

#[cfg(not(windows))]
pub async fn run_pipe_server(
    _engine: std::sync::Arc<simplevpn_tunnel::TunnelEngine>,
    _shutdown_rx: tokio::sync::watch::Receiver<bool>,
) {
}
