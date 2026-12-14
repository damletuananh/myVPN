use thiserror::Error;

#[derive(Debug, Error)]
pub enum TunnelError {
    #[error("core error: {0}")]
    Core(#[from] simplevpn_core::CoreError),

    #[error("access key cannot be empty")]
    MissingAccessKey,

    #[error("failed to resolve relay server '{0}': {1}")]
    DnsResolution(String, String),

    #[error("relay server did not respond within 5 seconds")]
    HandshakeTimeout,

    #[error("handshake rejected: {0}")]
    HandshakeRejected(String),

    #[error("wintun error: {0}")]
    Wintun(String),

    #[error("routing configuration error: {0}")]
    Routing(String),

    #[error("unsupported platform for Windows Wintun tunnel")]
    UnsupportedPlatform,

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
