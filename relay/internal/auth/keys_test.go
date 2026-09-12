package auth

import (
	"os"
	"path/filepath"
	"testing"
)

func TestKeyManager_Lifecycle(t *testing.T) {
	tempDir, err := os.MkdirTemp("", "pr4da-test-*")
	if err != nil {
		t.Fatalf("failed to create temp dir: %v", err)
	}
	defer os.RemoveAll(tempDir)

	dbPath := filepath.Join(tempDir, "keys.json")
	defaultAdmin := "pr4da-master-custom-admin-key"

	// 1. Initialize and verify auto-seed of Admin Master Key
	km, err := NewKeyManager(dbPath, defaultAdmin)
	if err != nil {
		t.Fatalf("failed to initialize KeyManager: %v", err)
	}

	admin, err := km.Validate(defaultAdmin)
	if err != nil {
		t.Fatalf("failed to validate seeded admin key: %v", err)
	}
	if admin.Role != RoleAdmin {
		t.Fatalf("expected role %s, got %s", RoleAdmin, admin.Role)
	}

	// 2. Create a regular user key
	user, err := km.Create("Friend_Hoang", RoleUser)
	if err != nil {
		t.Fatalf("failed to create user key: %v", err)
	}
	if user.Role != RoleUser || user.Status != StatusActive {
		t.Fatalf("unexpected user key state: %+v", user)
	}

	// 3. Validate user key
	if _, err := km.Validate(user.Key); err != nil {
		t.Fatalf("validation failed for active user key: %v", err)
	}

	// 4. Toggle user key to Revoked
	toggled, err := km.Toggle(user.ID)
	if err != nil {
		t.Fatalf("failed to toggle key status: %v", err)
	}
	if toggled.Status != StatusRevoked {
		t.Fatalf("expected revoked status, got %s", toggled.Status)
	}

	// 5. Assert validation fails with ErrKeyRevoked
	if _, err := km.Validate(user.Key); err != ErrKeyRevoked {
		t.Fatalf("expected ErrKeyRevoked, got %v", err)
	}

	// 6. Record usage
	km.RecordUsage(admin.Key, 1048576)
	refreshedAdmin, _ := km.GetByKey(admin.Key)
	if refreshedAdmin.BytesUsed != 1048576 {
		t.Fatalf("expected 1MB used, got %d", refreshedAdmin.BytesUsed)
	}

	// 7. Reload from disk and verify persistence
	km2, err := NewKeyManager(dbPath, "")
	if err != nil {
		t.Fatalf("failed to reload KeyManager from disk: %v", err)
	}
	if len(km2.List()) != 2 {
		t.Fatalf("expected 2 keys after reload, got %d", len(km2.List()))
	}

	// 8. Delete user key
	if err := km2.Delete(user.ID); err != nil {
		t.Fatalf("failed to delete key: %v", err)
	}
	if _, err := km2.Validate(user.Key); err != ErrKeyNotFound {
		t.Fatalf("expected ErrKeyNotFound after deletion, got %v", err)
	}
}
