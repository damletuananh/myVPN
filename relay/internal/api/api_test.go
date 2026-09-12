package api

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	"github.com/pr4d3/pr4daVPN/relay/internal/auth"
	"github.com/pr4d3/pr4daVPN/relay/internal/server"
)

func setupTestAPIServer(t *testing.T) (*Server, string, string, func()) {
	tempDir, err := os.MkdirTemp("", "pr4da-api-test-*")
	if err != nil {
		t.Fatalf("failed to create temp dir: %v", err)
	}

	dbPath := filepath.Join(tempDir, "keys.json")
	adminKey := "pr4da-master-test-admin-key"

	km, err := auth.NewKeyManager(dbPath, adminKey)
	if err != nil {
		t.Fatalf("failed to init key manager: %v", err)
	}

	userEntry, err := km.Create("User_Test", auth.RoleUser)
	if err != nil {
		t.Fatalf("failed to create test user: %v", err)
	}

	sm := server.NewSessionManager()
	apiSrv := NewServer(":51821", km, sm, 51820, "pr4da0")

	cleanup := func() {
		_ = os.RemoveAll(tempDir)
	}

	return apiSrv, adminKey, userEntry.Key, cleanup
}

func TestAPI_PublicStatus(t *testing.T) {
	apiSrv, _, _, cleanup := setupTestAPIServer(t)
	defer cleanup()

	handler := apiSrv.Handler()

	req := httptest.NewRequest(http.MethodGet, "/api/v1/status", nil)
	rec := httptest.NewRecorder()

	handler.ServeHTTP(rec, req)

	if rec.Code != http.StatusOK {
		t.Fatalf("expected status 200, got %d", rec.Code)
	}

	var body map[string]any
	if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
		t.Fatalf("failed to parse json response: %v", err)
	}

	if body["status"] != "running" || body["listenPort"] != float64(51820) {
		t.Fatalf("unexpected status response body: %+v", body)
	}
}

func TestAPI_AuthenticationGates(t *testing.T) {
	apiSrv, adminKey, userKey, cleanup := setupTestAPIServer(t)
	defer cleanup()

	handler := apiSrv.Handler()

	// 1. Missing Authorization Header -> 401 Unauthorized
	req1 := httptest.NewRequest(http.MethodGet, "/api/v1/admin/keys", nil)
	rec1 := httptest.NewRecorder()
	handler.ServeHTTP(rec1, req1)
	if rec1.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 on missing auth, got %d", rec1.Code)
	}

	// 2. Regular User Key -> 403 Forbidden
	req2 := httptest.NewRequest(http.MethodGet, "/api/v1/admin/keys", nil)
	req2.Header.Set("Authorization", "Bearer "+userKey)
	rec2 := httptest.NewRecorder()
	handler.ServeHTTP(rec2, req2)
	if rec2.Code != http.StatusForbidden {
		t.Fatalf("expected 403 on non-admin user key, got %d", rec2.Code)
	}

	// 3. Admin Master Key -> 200 OK
	req3 := httptest.NewRequest(http.MethodGet, "/api/v1/admin/keys", nil)
	req3.Header.Set("Authorization", "Bearer "+adminKey)
	rec3 := httptest.NewRecorder()
	handler.ServeHTTP(rec3, req3)
	if rec3.Code != http.StatusOK {
		t.Fatalf("expected 200 on admin key, got %d", rec3.Code)
	}
}

func TestAPI_AdminCRUDOperations(t *testing.T) {
	apiSrv, adminKey, _, cleanup := setupTestAPIServer(t)
	defer cleanup()

	handler := apiSrv.Handler()

	// 1. Create a new key
	createPayload := []byte(`{"name": "Nam_NewFriend"}`)
	createReq := httptest.NewRequest(http.MethodPost, "/api/v1/admin/keys", bytes.NewReader(createPayload))
	createReq.Header.Set("Authorization", "Bearer "+adminKey)
	createReq.Header.Set("Content-Type", "application/json")
	createRec := httptest.NewRecorder()

	handler.ServeHTTP(createRec, createReq)
	if createRec.Code != http.StatusCreated {
		t.Fatalf("expected 201 on create key, got %d (body: %s)", createRec.Code, createRec.Body.String())
	}

	var createdKey auth.KeyEntry
	if err := json.Unmarshal(createRec.Body.Bytes(), &createdKey); err != nil {
		t.Fatalf("failed to decode created key: %v", err)
	}
	if createdKey.Name != "Nam_NewFriend" || createdKey.Status != auth.StatusActive {
		t.Fatalf("unexpected created key state: %+v", createdKey)
	}

	// 2. Toggle status to Revoked
	toggleReq := httptest.NewRequest(http.MethodPut, "/api/v1/admin/keys/"+createdKey.ID+"/toggle", nil)
	toggleReq.Header.Set("Authorization", "Bearer "+adminKey)
	toggleRec := httptest.NewRecorder()

	handler.ServeHTTP(toggleRec, toggleReq)
	if toggleRec.Code != http.StatusOK {
		t.Fatalf("expected 200 on toggle, got %d", toggleRec.Code)
	}

	var toggledKey auth.KeyEntry
	_ = json.Unmarshal(toggleRec.Body.Bytes(), &toggledKey)
	if toggledKey.Status != auth.StatusRevoked {
		t.Fatalf("expected revoked status after toggle, got %s", toggledKey.Status)
	}

	// 3. Delete key
	delReq := httptest.NewRequest(http.MethodDelete, "/api/v1/admin/keys/"+createdKey.ID, nil)
	delReq.Header.Set("Authorization", "Bearer "+adminKey)
	delRec := httptest.NewRecorder()

	handler.ServeHTTP(delRec, delReq)
	if delRec.Code != http.StatusOK {
		t.Fatalf("expected 200 on delete, got %d", delRec.Code)
	}
}
