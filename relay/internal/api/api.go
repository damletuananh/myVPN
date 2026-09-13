package api

import (
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"strings"
	"time"

	"github.com/pr4d3/pr4daVPN/relay/internal/auth"
	"github.com/pr4d3/pr4daVPN/relay/internal/server"
)

// Server coordinates the Admin REST API.
type Server struct {
	addr        string
	keyManager  *auth.KeyManager
	sessions    *server.SessionManager
	startTime   time.Time
	httpServer  *http.Server
	listenPort  int
	tunName     string
}

// NewServer initializes the Admin REST API server.
func NewServer(
	addr string,
	keyManager *auth.KeyManager,
	sessions *server.SessionManager,
	listenPort int,
	tunName string,
) *Server {
	return &Server{
		addr:       addr,
		keyManager: keyManager,
		sessions:   sessions,
		startTime:  time.Now(),
		listenPort: listenPort,
		tunName:    tunName,
	}
}

// Handler constructs and returns the HTTP handler with all routes and middleware.
func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()

	// Public / Unprotected status & verify endpoints
	mux.HandleFunc("GET /api/v1/status", s.handleStatus)
	mux.HandleFunc("GET /api/v1/auth/verify", s.handleVerifyKey)
	mux.HandleFunc("POST /api/v1/auth/verify", s.handleVerifyKey)

	// Admin-protected endpoints (both /admin/keys and /keys aliases)
	mux.HandleFunc("GET /api/v1/admin/keys", s.authMiddleware(s.handleListKeys))
	mux.HandleFunc("GET /api/v1/keys", s.authMiddleware(s.handleListKeys))

	mux.HandleFunc("POST /api/v1/admin/keys", s.authMiddleware(s.handleCreateKey))
	mux.HandleFunc("POST /api/v1/keys", s.authMiddleware(s.handleCreateKey))

	mux.HandleFunc("PUT /api/v1/admin/keys/{id}/toggle", s.authMiddleware(s.handleToggleKey))
	mux.HandleFunc("PUT /api/v1/admin/keys/{id}", s.authMiddleware(s.handleToggleKey))
	mux.HandleFunc("PUT /api/v1/keys/{id}/toggle", s.authMiddleware(s.handleToggleKey))
	mux.HandleFunc("PUT /api/v1/keys/{id}", s.authMiddleware(s.handleToggleKey))

	mux.HandleFunc("DELETE /api/v1/admin/keys/{id}", s.authMiddleware(s.handleDeleteKey))
	mux.HandleFunc("DELETE /api/v1/keys/{id}", s.authMiddleware(s.handleDeleteKey))

	return s.corsMiddleware(mux)
}

// Start runs the HTTP server.
func (s *Server) Start() error {
	s.httpServer = &http.Server{
		Addr:         s.addr,
		Handler:      s.Handler(),
		ReadTimeout:  10 * time.Second,
		WriteTimeout: 10 * time.Second,
	}

	log.Printf("[pr4da-api] Admin REST API listening on http://%s", s.addr)
	go func() {
		if err := s.httpServer.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
			log.Printf("[-] Admin API server error: %v", err)
		}
	}()
	return nil
}

// Stop shuts down the HTTP server.
func (s *Server) Stop() error {
	if s.httpServer != nil {
		return s.httpServer.Close()
	}
	return nil
}

func (s *Server) corsMiddleware(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Access-Control-Allow-Origin", "*")
		w.Header().Set("Access-Control-Allow-Methods", "GET, POST, PUT, DELETE, OPTIONS")
		w.Header().Set("Access-Control-Allow-Headers", "Authorization, Content-Type")

		if r.Method == http.MethodOptions {
			w.WriteHeader(http.StatusNoContent)
			return
		}
		next.ServeHTTP(w, r)
	})
}

func (s *Server) authMiddleware(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		authHeader := r.Header.Get("Authorization")
		if authHeader == "" {
			s.writeError(w, http.StatusUnauthorized, "missing authorization header")
			return
		}

		parts := strings.SplitN(authHeader, " ", 2)
		if len(parts) != 2 || !strings.EqualFold(parts[0], "Bearer") {
			s.writeError(w, http.StatusUnauthorized, "invalid authorization format, expected Bearer <token>")
			return
		}

		token := strings.TrimSpace(parts[1])
		keyEntry, err := s.keyManager.GetByKey(token)
		if err != nil {
			s.writeError(w, http.StatusUnauthorized, "invalid or revoked admin key")
			return
		}

		if keyEntry.Role != auth.RoleAdmin {
			s.writeError(w, http.StatusForbidden, "admin master key privileges required")
			return
		}

		next(w, r)
	}
}

// GET /api/v1/status
func (s *Server) handleStatus(w http.ResponseWriter, r *http.Request) {
	resp := map[string]any{
		"version":        "1.0.0",
		"status":         "running",
		"uptimeSeconds":  int64(time.Since(s.startTime).Seconds()),
		"listenPort":     s.listenPort,
		"tunDevice":      s.tunName,
		"activeSessions": s.sessions.ActiveCount(),
	}
	s.writeJSON(w, http.StatusOK, resp)
}

// GET or POST /api/v1/auth/verify
func (s *Server) handleVerifyKey(w http.ResponseWriter, r *http.Request) {
	key := strings.TrimSpace(r.URL.Query().Get("key"))
	if key == "" {
		authHeader := r.Header.Get("Authorization")
		if authHeader != "" {
			parts := strings.SplitN(authHeader, " ", 2)
			if len(parts) == 2 && strings.EqualFold(parts[0], "Bearer") {
				key = strings.TrimSpace(parts[1])
			}
		}
	}
	if key == "" && r.Method == http.MethodPost {
		var body struct {
			Key string `json:"key"`
		}
		_ = json.NewDecoder(r.Body).Decode(&body)
		key = strings.TrimSpace(body.Key)
	}
	if key == "" {
		s.writeError(w, http.StatusBadRequest, "missing key parameter")
		return
	}

	entry, err := s.keyManager.GetByKey(key)
	if err != nil {
		s.writeJSON(w, http.StatusOK, map[string]any{
			"valid":   false,
			"error":   "key not found",
			"isAdmin": false,
		})
		return
	}

	s.writeJSON(w, http.StatusOK, map[string]any{
		"valid":       entry.Status == auth.StatusActive,
		"key":         entry.Key,
		"id":          entry.ID,
		"name":        entry.Name,
		"description": entry.Description,
		"role":        entry.Role,
		"status":      entry.Status,
		"active":      entry.Active,
		"isAdmin":     entry.Role == auth.RoleAdmin,
	})
}

type KeyResponse struct {
	*auth.KeyEntry
	IsOnline bool `json:"isOnline"`
}

// GET /api/v1/admin/keys
func (s *Server) handleListKeys(w http.ResponseWriter, r *http.Request) {
	keys := s.keyManager.List()
	resp := make([]KeyResponse, 0, len(keys))

	for _, k := range keys {
		// A key is online if there is an active session registered for it
		online := false
		if s.sessions != nil {
			// Check if any session holds this key
			for sessID := uint16(1); sessID <= 254; sessID++ {
				if sess := s.sessions.GetByID(sessID); sess != nil && sess.KeyEntry.Key == k.Key {
					online = true
					break
				}
			}
		}
		resp = append(resp, KeyResponse{
			KeyEntry: k,
			IsOnline: online,
		})
	}
	s.writeJSON(w, http.StatusOK, resp)
}

type CreateKeyRequest struct {
	Name        string `json:"name"`
	Description string `json:"description,omitempty"`
	Role        string `json:"role"`
}

// POST /api/v1/admin/keys
func (s *Server) handleCreateKey(w http.ResponseWriter, r *http.Request) {
	var req CreateKeyRequest
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		s.writeError(w, http.StatusBadRequest, "invalid request json body")
		return
	}

	name := strings.TrimSpace(req.Name)
	if name == "" {
		name = strings.TrimSpace(req.Description)
	}
	if name == "" {
		s.writeError(w, http.StatusBadRequest, "name or description field cannot be empty")
		return
	}

	role := auth.RoleUser
	if req.Role == auth.RoleAdmin {
		role = auth.RoleAdmin
	}

	entry, err := s.keyManager.Create(name, role)
	if err != nil {
		s.writeError(w, http.StatusInternalServerError, err.Error())
		return
	}

	s.writeJSON(w, http.StatusCreated, entry)
}

// PUT /api/v1/admin/keys/{id}/toggle
func (s *Server) handleToggleKey(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if id == "" {
		s.writeError(w, http.StatusBadRequest, "missing key id in path")
		return
	}

	entry, err := s.keyManager.Toggle(id)
	if err != nil {
		if errors.Is(err, auth.ErrKeyNotFound) {
			s.writeError(w, http.StatusNotFound, "key not found")
			return
		}
		s.writeError(w, http.StatusInternalServerError, err.Error())
		return
	}

	// If key was revoked, terminate any active sessions associated with it
	if entry.Status == auth.StatusRevoked && s.sessions != nil {
		for sessID := uint16(1); sessID <= 254; sessID++ {
			if sess := s.sessions.GetByID(sessID); sess != nil && sess.KeyEntry.Key == entry.Key {
				s.sessions.Remove(sessID)
			}
		}
	}

	s.writeJSON(w, http.StatusOK, entry)
}

// DELETE /api/v1/admin/keys/{id}
func (s *Server) handleDeleteKey(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if id == "" {
		s.writeError(w, http.StatusBadRequest, "missing key id in path")
		return
	}

	// Check if key exists to terminate session first
	keys := s.keyManager.List()
	for _, k := range keys {
		if (k.ID == id || k.Key == id) && s.sessions != nil {
			for sessID := uint16(1); sessID <= 254; sessID++ {
				if sess := s.sessions.GetByID(sessID); sess != nil && sess.KeyEntry.Key == k.Key {
					s.sessions.Remove(sessID)
				}
			}
		}
	}

	if err := s.keyManager.Delete(id); err != nil {
		if errors.Is(err, auth.ErrKeyNotFound) {
			s.writeError(w, http.StatusNotFound, "key not found")
			return
		}
		s.writeError(w, http.StatusInternalServerError, err.Error())
		return
	}

	s.writeJSON(w, http.StatusOK, map[string]any{
		"success": true,
		"message": "key deleted successfully",
	})
}

func (s *Server) writeJSON(w http.ResponseWriter, status int, data any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(data)
}

func (s *Server) writeError(w http.ResponseWriter, status int, msg string) {
	s.writeJSON(w, status, map[string]string{
		"error": msg,
	})
}
