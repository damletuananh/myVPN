package crypto

import (
	"bytes"
	"crypto/rand"
	"testing"
)

func TestCipher_RoundTrip(t *testing.T) {
	key := "pr4da-master-testkey1234567890abcdef"
	c, err := NewCipher(key)
	if err != nil {
		t.Fatalf("failed to create cipher: %v", err)
	}

	payloadSizes := []int{1, 16, 64, 512, 1400}
	ad := []byte("header-data-v1")

	for i, size := range payloadSizes {
		plaintext := make([]byte, size)
		rand.Read(plaintext)

		seq := uint64(i + 1)
		ciphertext := c.Encrypt(seq, plaintext, ad)

		decrypted, err := c.Decrypt(seq, ciphertext, ad)
		if err != nil {
			t.Fatalf("decryption failed for size %d: %v", size, err)
		}

		if !bytes.Equal(plaintext, decrypted) {
			t.Fatalf("decrypted payload does not match original for size %d", size)
		}
	}
}

func TestCipher_TamperResistance(t *testing.T) {
	key := "pr4da-live-abcdef1234567890abcdef1234"
	c, err := NewCipher(key)
	if err != nil {
		t.Fatalf("failed to create cipher: %v", err)
	}

	plaintext := []byte("secret game packet payload")
	ad := []byte("ad-v1")
	seq := uint64(42)

	ciphertext := c.Encrypt(seq, plaintext, ad)

	// Tamper with ciphertext byte
	tampered := make([]byte, len(ciphertext))
	copy(tampered, ciphertext)
	tampered[0] ^= 0xFF

	_, err = c.Decrypt(seq, tampered, ad)
	if err == nil {
		t.Fatal("expected decryption error on tampered ciphertext, got nil")
	}

	// Tamper with associated data
	_, err = c.Decrypt(seq, ciphertext, []byte("tampered-ad"))
	if err == nil {
		t.Fatal("expected decryption error on tampered associated data, got nil")
	}

	// Wrong sequence number
	_, err = c.Decrypt(seq+1, ciphertext, ad)
	if err == nil {
		t.Fatal("expected decryption error on mismatched sequence number, got nil")
	}
}

func TestCipher_ShortPacket(t *testing.T) {
	key := "pr4da-test"
	c, _ := NewCipher(key)

	shortPacket := []byte{0x01, 0x02, 0x03}
	_, err := c.Decrypt(1, shortPacket, nil)
	if err != ErrShortPacket {
		t.Fatalf("expected ErrShortPacket, got %v", err)
	}
}
