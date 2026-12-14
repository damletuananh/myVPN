use std::net::Ipv4Addr;

use crate::error::CoreError;

pub const PROTOCOL_VERSION: u8 = 1;
/// Wire-protocol magic header shared with the deployed relay server.
pub const MAGIC_BYTES: [u8; 4] = *b"PR4D";

pub const PACKET_TYPE_DATA: u8 = 0x01;
pub const PACKET_TYPE_HANDSHAKE_REQ: u8 = 0x02;
pub const PACKET_TYPE_HANDSHAKE_RESP: u8 = 0x03;
pub const PACKET_TYPE_HEARTBEAT: u8 = 0x04;
pub const PACKET_TYPE_DISCONNECT: u8 = 0x05;

pub const STATUS_SUCCESS: u8 = 0x00;
pub const STATUS_INVALID_KEY: u8 = 0x01;
pub const STATUS_REVOKED_KEY: u8 = 0x02;
pub const STATUS_SERVER_FULL: u8 = 0x03;
pub const STATUS_INTERNAL_ERR: u8 = 0x04;

/// 1 byte Type + 2 bytes SessionID + 8 bytes Sequence
pub const DATA_HEADER_LEN: usize = 11;
/// Poly1305 authentication tag length
pub const AUTH_TAG_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandshakeRequest {
    pub version: u8,
    pub key: String,
    pub client_nonce: u64,
}

impl HandshakeRequest {
    pub fn new(key: impl Into<String>, client_nonce: u64) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            key: key.into(),
            client_nonce,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, CoreError> {
        let key_bytes = self.key.as_bytes();
        let key_len = u16::try_from(key_bytes.len())
            .map_err(|_| CoreError::MalformedPacket("access key exceeds u16 length"))?;
        let mut buf = Vec::with_capacity(4 + 1 + 2 + key_bytes.len() + 8);
        buf.extend_from_slice(&MAGIC_BYTES);
        buf.push(self.version);
        buf.extend_from_slice(&key_len.to_be_bytes());
        buf.extend_from_slice(key_bytes);
        buf.extend_from_slice(&self.client_nonce.to_be_bytes());
        Ok(buf)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, CoreError> {
        if buf.len() < 15 {
            return Err(CoreError::MalformedPacket("handshake request too short"));
        }
        if buf[0..4] != MAGIC_BYTES {
            return Err(CoreError::InvalidMagic);
        }
        let version = buf[4];
        let key_len = u16::from_be_bytes([buf[5], buf[6]]) as usize;
        if buf.len() < 7 + key_len + 8 {
            return Err(CoreError::MalformedPacket("truncated handshake request"));
        }
        let key = String::from_utf8(buf[7..7 + key_len].to_vec())
            .map_err(|_| CoreError::MalformedPacket("access key is not valid UTF-8"))?;
        let nonce_start = 7 + key_len;
        let client_nonce = u64::from_be_bytes(
            buf[nonce_start..nonce_start + 8]
                .try_into()
                .map_err(|_| CoreError::MalformedPacket("invalid client nonce slice"))?,
        );
        Ok(Self {
            version,
            key,
            client_nonce,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandshakeResponse {
    pub status: u8,
    pub session_id: u16,
    pub assigned_ip: Ipv4Addr,
    pub subnet_mask: Ipv4Addr,
    pub server_nonce: u64,
}

impl HandshakeResponse {
    pub const ENCODED_LEN: usize = 24;

    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut buf = [0u8; Self::ENCODED_LEN];
        buf[0..4].copy_from_slice(&MAGIC_BYTES);
        buf[4] = PACKET_TYPE_HANDSHAKE_RESP;
        buf[5] = self.status;
        buf[6..8].copy_from_slice(&self.session_id.to_be_bytes());
        buf[8..12].copy_from_slice(&self.assigned_ip.octets());
        buf[12..16].copy_from_slice(&self.subnet_mask.octets());
        buf[16..24].copy_from_slice(&self.server_nonce.to_be_bytes());
        buf
    }

    pub fn decode(buf: &[u8]) -> Result<Self, CoreError> {
        if buf.len() < Self::ENCODED_LEN {
            return Err(CoreError::MalformedPacket("handshake response too short"));
        }
        if buf[0..4] != MAGIC_BYTES || buf[4] != PACKET_TYPE_HANDSHAKE_RESP {
            return Err(CoreError::InvalidMagic);
        }
        let status = buf[5];
        let session_id = u16::from_be_bytes([buf[6], buf[7]]);
        let assigned_ip = Ipv4Addr::new(buf[8], buf[9], buf[10], buf[11]);
        let subnet_mask = Ipv4Addr::new(buf[12], buf[13], buf[14], buf[15]);
        let server_nonce = u64::from_be_bytes(
            buf[16..24]
                .try_into()
                .map_err(|_| CoreError::MalformedPacket("invalid server nonce slice"))?,
        );
        Ok(Self {
            status,
            session_id,
            assigned_ip,
            subnet_mask,
            server_nonce,
        })
    }

    pub fn status_reason(&self) -> &'static str {
        match self.status {
            STATUS_SUCCESS => "Success",
            STATUS_INVALID_KEY => "Access Key is invalid",
            STATUS_REVOKED_KEY => "Access Key has been revoked by admin",
            STATUS_SERVER_FULL => "Relay server is currently full",
            STATUS_INTERNAL_ERR => "Relay server internal error",
            _ => "Handshake rejected by relay server",
        }
    }
}

#[inline]
pub fn encode_data_header(
    packet_type: u8,
    session_id: u16,
    seq: u64,
    out: &mut [u8; DATA_HEADER_LEN],
) {
    out[0] = packet_type;
    out[1..3].copy_from_slice(&session_id.to_be_bytes());
    out[3..11].copy_from_slice(&seq.to_be_bytes());
}

#[inline]
pub fn decode_data_header(buf: &[u8]) -> Result<(u8, u16, u64), CoreError> {
    if buf.len() < DATA_HEADER_LEN {
        return Err(CoreError::MalformedPacket("data header too short"));
    }
    let packet_type = buf[0];
    let session_id = u16::from_be_bytes([buf[1], buf[2]]);
    let seq = u64::from_be_bytes([
        buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9], buf[10],
    ]);
    Ok((packet_type, session_id, seq))
}
