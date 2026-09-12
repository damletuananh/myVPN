package crypto

import (
	"crypto/cipher"
	"crypto/sha256"
	"encoding/binary"
	"errors"
	"fmt"
	"io"

	"golang.org/x/crypto/chacha20poly1305"
	"golang.org/x/crypto/hkdf"
)

var (
	ErrDecryptionFailed = errors.New("pr4da: packet decryption or authentication failed")
	ErrShortPacket      = errors.New("pr4da: packet is too short to contain auth tag")
	hkdfSalt            = []byte("pr4daVPN-hkdf-salt-v1")
	hkdfInfo            = []byte("pr4daVPN-tunnel-cipher")
)

// Cipher wraps ChaCha20-Poly1305 AEAD with sequence-based nonces.
type Cipher struct {
	aead cipher.AEAD
	key  [32]byte
}

// NewCipher derives a 32-byte key from the provided access key string using HKDF-SHA256
// and returns an initialized ChaCha20-Poly1305 AEAD cipher.
func NewCipher(accessKey string) (*Cipher, error) {
	if len(accessKey) == 0 {
		return nil, errors.New("access key cannot be empty")
	}

	reader := hkdf.New(sha256.New, []byte(accessKey), hkdfSalt, hkdfInfo)
	var derivedKey [32]byte
	if _, err := io.ReadFull(reader, derivedKey[:]); err != nil {
		return nil, fmt.Errorf("failed to derive key: %w", err)
	}

	aead, err := chacha20poly1305.New(derivedKey[:])
	if err != nil {
		return nil, fmt.Errorf("failed to initialize chacha20poly1305: %w", err)
	}

	return &Cipher{
		aead: aead,
		key:  derivedKey,
	}, nil
}

// DeriveNonce builds a 12-byte (96-bit) nonce from a 64-bit sequence number.
// First 4 bytes are constant 0x00, followed by 8 bytes big-endian sequence.
func DeriveNonce(seq uint64) [12]byte {
	var nonce [12]byte
	binary.BigEndian.PutUint64(nonce[4:], seq)
	return nonce
}

// Encrypt encrypts and authenticates plaintext using ChaCha20-Poly1305 with sequence nonce.
func (c *Cipher) Encrypt(seq uint64, plaintext, ad []byte) []byte {
	nonce := DeriveNonce(seq)
	return c.aead.Seal(nil, nonce[:], plaintext, ad)
}

// Decrypt verifies the Poly1305 tag and decrypts ciphertext using sequence nonce.
func (c *Cipher) Decrypt(seq uint64, ciphertext, ad []byte) ([]byte, error) {
	if len(ciphertext) < chacha20poly1305.Overhead {
		return nil, ErrShortPacket
	}

	nonce := DeriveNonce(seq)
	plaintext, err := c.aead.Open(nil, nonce[:], ciphertext, ad)
	if err != nil {
		return nil, ErrDecryptionFailed
	}
	return plaintext, nil
}
