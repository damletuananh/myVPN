use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("access key cannot be empty")]
    EmptyAccessKey,

    #[error("failed to derive session key: {0}")]
    KeyDerivationFailed(String),

    #[error("packet is too short to contain authentication tag")]
    ShortPacket,

    #[error("packet decryption or authentication failed")]
    DecryptionFailed,

    #[error("packet encryption failed")]
    EncryptionFailed,

    #[error("malformed protocol packet: {0}")]
    MalformedPacket(&'static str),

    #[error("invalid protocol magic bytes")]
    InvalidMagic,

    #[error("invalid server endpoint '{0}', expected host:port")]
    InvalidEndpoint(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
