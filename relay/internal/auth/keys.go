package auth

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"time"
)

const (
	RoleAdmin = "admin"
	RoleUser  = "user"

	StatusActive  = "active"
	StatusRevoked = "revoked"
)

var (
	ErrKeyNotFound = errors.New("pr4da: access key not found")
	ErrKeyRevoked  = errors.New("pr4da: access key has been revoked")
	ErrKeyInvalid  = errors.New("pr4da: access key format is invalid")
)

// KeyEntry represents an access credential for pr4daVPN.
type KeyEntry struct {
	ID          string    `json:"id"`
	Name        string    `json:"name"`
	Description string    `json:"description,omitempty"`
	Role        string    `json:"role"` // "admin" or "user"
	Key         string    `json:"key"`  // e.g. "pr4da-master-..." or "pr4da-live-..."
	Status      string    `json:"status"` // "active" or "revoked"
	Active      bool      `json:"active"`
	CreatedAt   time.Time `json:"createdAt"`
	LastSeenAt  time.Time `json:"lastSeenAt"`
	BytesUsed   uint64    `json:"bytesUsed"`
}

// KeyManager handles persistent, thread-safe access key management.
type KeyManager struct {
	mu     sync.RWMutex
	path   string
	keys   map[string]*KeyEntry // Key string -> KeyEntry
	byID   map[string]*KeyEntry // ID -> KeyEntry
}

// NewKeyManager initializes or loads the keys store from disk.
func NewKeyManager(path string, defaultAdminKey string) (*KeyManager, error) {
	km := &KeyManager{
		path: path,
		keys: make(map[string]*KeyEntry),
		byID: make(map[string]*KeyEntry),
	}

	if err := km.load(); err != nil {
		if errors.Is(err, os.ErrNotExist) {
			// Seed master key if database is missing
			adminKey := defaultAdminKey
			if adminKey == "" {
				adminKey = GenerateKeyString(RoleAdmin)
			}
			admin := &KeyEntry{
				ID:         "admin-01",
				Name:       "Admin Master Key",
				Role:       RoleAdmin,
				Key:        adminKey,
				Status:     StatusActive,
				CreatedAt:  time.Now().UTC(),
				LastSeenAt: time.Now().UTC(),
			}
			km.keys[admin.Key] = admin
			km.byID[admin.ID] = admin
			if err := km.save(); err != nil {
				return nil, fmt.Errorf("failed to save initial keys store: %w", err)
			}
		} else {
			return nil, fmt.Errorf("failed to load keys store: %w", err)
		}
	}

	return km, nil
}

const KeyCharset = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"

// GenerateKeyString generates a secure random 12-character alphanumeric key.
func GenerateKeyString(role string) string {
	b := make([]byte, 12)
	_, _ = rand.Read(b)
	result := make([]byte, 12)
	for i := 0; i < 12; i++ {
		result[i] = KeyCharset[int(b[i])%len(KeyCharset)]
	}
	return string(result)
}

// Validate checks if a key exists and is in active status.
func (km *KeyManager) Validate(key string) (*KeyEntry, error) {
	km.mu.Lock()
	defer km.mu.Unlock()

	entry, ok := km.keys[key]
	if !ok {
		return nil, ErrKeyNotFound
	}
	if entry.Status != StatusActive {
		return nil, ErrKeyRevoked
	}
	entry.LastSeenAt = time.Now().UTC()
	return entry, nil
}

// GetByKey returns the key entry without updating last seen.
func (km *KeyManager) GetByKey(key string) (*KeyEntry, error) {
	km.mu.RLock()
	defer km.mu.RUnlock()

	entry, ok := km.keys[key]
	if !ok {
		return nil, ErrKeyNotFound
	}
	return entry, nil
}

// Create generates and stores a new key entry.
func (km *KeyManager) Create(name, role string) (*KeyEntry, error) {
	km.mu.Lock()
	defer km.mu.Unlock()

	if name == "" {
		return nil, errors.New("key name cannot be empty")
	}
	if role != RoleAdmin && role != RoleUser {
		role = RoleUser
	}

	id := fmt.Sprintf("key-%d", time.Now().UnixNano()%1000000)
	keyStr := GenerateKeyString(role)

	entry := &KeyEntry{
		ID:          id,
		Name:        name,
		Description: name,
		Role:        role,
		Key:         keyStr,
		Status:      StatusActive,
		Active:      true,
		CreatedAt:   time.Now().UTC(),
		LastSeenAt:  time.Now().UTC(),
	}

	km.keys[entry.Key] = entry
	km.byID[entry.ID] = entry

	if err := km.save(); err != nil {
		delete(km.keys, entry.Key)
		delete(km.byID, entry.ID)
		return nil, fmt.Errorf("failed to persist key: %w", err)
	}

	return entry, nil
}

// Toggle switches the status between active and revoked.
func (km *KeyManager) Toggle(id string) (*KeyEntry, error) {
	km.mu.Lock()
	defer km.mu.Unlock()

	entry, ok := km.byID[id]
	if !ok {
		entry, ok = km.keys[id]
	}
	if !ok {
		return nil, ErrKeyNotFound
	}

	if entry.Role == RoleAdmin {
		return nil, errors.New("admin master key cannot be revoked or modified")
	}

	if entry.Status == StatusActive {
		entry.Status = StatusRevoked
		entry.Active = false
	} else {
		entry.Status = StatusActive
		entry.Active = true
	}
	if entry.Description == "" {
		entry.Description = entry.Name
	}

	if err := km.save(); err != nil {
		return nil, fmt.Errorf("failed to save key status: %w", err)
	}
	return entry, nil
}

// Delete permanently removes a key.
func (km *KeyManager) Delete(id string) error {
	km.mu.Lock()
	defer km.mu.Unlock()

	entry, ok := km.byID[id]
	if !ok {
		entry, ok = km.keys[id]
	}
	if !ok {
		return ErrKeyNotFound
	}

	if entry.Role == RoleAdmin {
		return errors.New("admin master key cannot be deleted")
	}

	delete(km.keys, entry.Key)
	delete(km.byID, entry.ID)

	return km.save()
}

// List returns a slice of all stored keys.
func (km *KeyManager) List() []*KeyEntry {
	km.mu.RLock()
	defer km.mu.RUnlock()

	list := make([]*KeyEntry, 0, len(km.byID))
	for _, entry := range km.byID {
		copyEntry := *entry
		if copyEntry.Description == "" {
			copyEntry.Description = copyEntry.Name
		}
		copyEntry.Active = (copyEntry.Status == StatusActive)
		list = append(list, &copyEntry)
	}
	return list
}

// RecordUsage increments the byte counter for the specified key.
func (km *KeyManager) RecordUsage(key string, bytes uint64) {
	km.mu.Lock()
	defer km.mu.Unlock()

	if entry, ok := km.keys[key]; ok {
		entry.BytesUsed += bytes
		entry.LastSeenAt = time.Now().UTC()
	}
}

func (km *KeyManager) load() error {
	if km.path == "" {
		return os.ErrNotExist
	}
	data, err := os.ReadFile(km.path)
	if err != nil {
		return err
	}

	var entries []*KeyEntry
	if err := json.Unmarshal(data, &entries); err != nil {
		return err
	}

	for _, e := range entries {
		if e.Description == "" {
			e.Description = e.Name
		}
		e.Active = (e.Status == StatusActive)
		km.keys[e.Key] = e
		km.byID[e.ID] = e
	}
	return nil
}

func (km *KeyManager) save() error {
	if km.path == "" {
		return nil // In-memory mode
	}

	dir := filepath.Dir(km.path)
	if err := os.MkdirAll(dir, 0700); err != nil {
		return err
	}

	entries := make([]*KeyEntry, 0, len(km.byID))
	for _, e := range km.byID {
		entries = append(entries, e)
	}

	data, err := json.MarshalIndent(entries, "", "  ")
	if err != nil {
		return err
	}

	tmp := km.path + ".tmp"
	if err := os.WriteFile(tmp, data, 0600); err != nil {
		return err
	}
	return os.Rename(tmp, km.path)
}
