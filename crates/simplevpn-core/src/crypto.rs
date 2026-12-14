use chacha20poly1305::aead::inout::InOutBuf;
use chacha20poly1305::aead::{Aead, AeadInOut, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce, Tag};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};

use crate::error::CoreError;
use crate::protocol::AUTH_TAG_LEN;

const HKDF_SALT: &[u8] = b"pr4daVPN-hkdf-salt-v1";
const HKDF_INFO: &[u8] = b"pr4daVPN-tunnel-cipher";

/// Constant-time string comparison via SHA-256 digest XOR fold so neither byte values nor
/// lengths leak over timing side channels.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ha = Sha256::digest(a.as_bytes());
    let hb = Sha256::digest(b.as_bytes());
    let mut diff = 0u8;
    for (x, y) in ha.iter().zip(hb.iter()) {
        diff |= x ^ y;
    }
    diff == 0 && a.len() == b.len()
}

/// Sliding 64-packet anti-replay window for UDP tunnel sequence numbers.
/// Call `would_accept(seq)` before decryption and `accept(seq)` strictly AFTER AEAD
/// verification succeeds so unauthenticated spoofed packets cannot shift the window.
#[derive(Debug, Default)]
pub struct ReplayWindow {
    max_seq: u64,
    bitmap: u64,
}

impl ReplayWindow {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn would_accept(&self, seq: u64) -> bool {
        if seq == 0 {
            return false;
        }
        if seq > self.max_seq {
            return true;
        }
        let diff = self.max_seq - seq;
        diff < 64 && (self.bitmap & (1u64 << diff)) == 0
    }

    #[inline]
    pub fn accept(&mut self, seq: u64) -> bool {
        if !self.would_accept(seq) {
            return false;
        }
        if seq > self.max_seq {
            let shift = seq - self.max_seq;
            if shift >= 64 {
                self.bitmap = 1;
            } else {
                self.bitmap = (self.bitmap << shift) | 1;
            }
            self.max_seq = seq;
        } else {
            let diff = self.max_seq - seq;
            self.bitmap |= 1u64 << diff;
        }
        true
    }
}

/// Wraps ChaCha20-Poly1305 AEAD with sequence-based 96-bit nonces and HKDF-SHA256 key derivation.
#[derive(Clone)]
pub struct TunnelCipher {
    aead: ChaCha20Poly1305,
}

impl std::fmt::Debug for TunnelCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TunnelCipher").finish_non_exhaustive()
    }
}

impl TunnelCipher {
    pub fn from_access_key(access_key: &str) -> Result<Self, CoreError> {
        if access_key.is_empty() {
            return Err(CoreError::EmptyAccessKey);
        }

        let hkdf = Hkdf::<Sha256>::new(Some(HKDF_SALT), access_key.as_bytes());
        let mut derived_key = [0u8; 32];
        hkdf.expand(HKDF_INFO, &mut derived_key)
            .map_err(|e| CoreError::KeyDerivationFailed(e.to_string()))?;

        let aead = ChaCha20Poly1305::new_from_slice(&derived_key)
            .map_err(|e| CoreError::KeyDerivationFailed(e.to_string()))?;

        // Zeroize stack copy manually
        derived_key.fill(0);

        Ok(Self { aead })
    }

    #[inline]
    pub fn derive_nonce(seq: u64) -> [u8; 12] {
        let mut nonce = [0u8; 12];
        nonce[4..12].copy_from_slice(&seq.to_be_bytes());
        nonce
    }

    pub fn encrypt(&self, seq: u64, plaintext: &[u8], ad: &[u8]) -> Result<Vec<u8>, CoreError> {
        let nonce_bytes = Self::derive_nonce(seq);
        let nonce = Nonce::from(nonce_bytes);
        self.aead
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: ad,
                },
            )
            .map_err(|_| CoreError::EncryptionFailed)
    }

    pub fn decrypt(
        &self,
        seq: u64,
        ciphertext_with_tag: &[u8],
        ad: &[u8],
    ) -> Result<Vec<u8>, CoreError> {
        if ciphertext_with_tag.len() < AUTH_TAG_LEN {
            return Err(CoreError::ShortPacket);
        }
        let nonce_bytes = Self::derive_nonce(seq);
        let nonce = Nonce::from(nonce_bytes);
        self.aead
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext_with_tag,
                    aad: ad,
                },
            )
            .map_err(|_| CoreError::DecryptionFailed)
    }

    /// Zero-allocation encrypt into `out_buf`, writing ciphertext followed by the 16-byte tag.
    /// Returns the total written byte count (`plaintext.len() + 16`).
    pub fn encrypt_into(
        &self,
        seq: u64,
        plaintext: &[u8],
        ad: &[u8],
        out_buf: &mut [u8],
    ) -> Result<usize, CoreError> {
        let needed = plaintext.len() + AUTH_TAG_LEN;
        if out_buf.len() < needed {
            return Err(CoreError::EncryptionFailed);
        }

        let nonce_bytes = Self::derive_nonce(seq);
        let nonce = Nonce::from(nonce_bytes);
        let (cipher_slice, tag_slice) = out_buf[..needed].split_at_mut(plaintext.len());

        let inout =
            InOutBuf::new(plaintext, cipher_slice).map_err(|_| CoreError::EncryptionFailed)?;
        let tag = self
            .aead
            .encrypt_inout_detached(&nonce, ad, inout)
            .map_err(|_| CoreError::EncryptionFailed)?;
        tag_slice.copy_from_slice(tag.as_slice());

        Ok(needed)
    }

    /// Zero-allocation decrypt from `ciphertext_with_tag` into `out_buf`.
    /// Returns the decrypted plaintext length (`ciphertext_with_tag.len() - 16`).
    pub fn decrypt_into(
        &self,
        seq: u64,
        ciphertext_with_tag: &[u8],
        ad: &[u8],
        out_buf: &mut [u8],
    ) -> Result<usize, CoreError> {
        if ciphertext_with_tag.len() < AUTH_TAG_LEN {
            return Err(CoreError::ShortPacket);
        }

        let plain_len = ciphertext_with_tag.len() - AUTH_TAG_LEN;
        if out_buf.len() < plain_len {
            return Err(CoreError::DecryptionFailed);
        }

        let (cipher_slice, tag_slice) = ciphertext_with_tag.split_at(plain_len);
        let tag = Tag::try_from(tag_slice).map_err(|_| CoreError::DecryptionFailed)?;

        let nonce_bytes = Self::derive_nonce(seq);
        let nonce = Nonce::from(nonce_bytes);
        let inout = InOutBuf::new(cipher_slice, &mut out_buf[..plain_len])
            .map_err(|_| CoreError::DecryptionFailed)?;

        self.aead
            .decrypt_inout_detached(&nonce, ad, inout, &tag)
            .map_err(|_| CoreError::DecryptionFailed)?;

        Ok(plain_len)
    }
}
