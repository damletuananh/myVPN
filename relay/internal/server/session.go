package server

import (
	"errors"
	"net"
	"sync"
	"sync/atomic"
	"time"

	"github.com/pr4d3/pr4daVPN/relay/internal/auth"
	"github.com/pr4d3/pr4daVPN/relay/internal/crypto"
)

// Session represents an active client tunnel session.
type Session struct {
	ID         uint16
	KeyEntry   *auth.KeyEntry
	RemoteAddr *net.UDPAddr
	AssignedIP [4]byte
	Cipher     *crypto.Cipher
	TxSeq      atomic.Uint64
	LastSeen   atomic.Int64 // Unix timestamp in seconds
	TxBytes    atomic.Uint64
	RxBytes    atomic.Uint64
}

func (s *Session) Touch() {
	s.LastSeen.Store(time.Now().Unix())
}

func (s *Session) IsExpired(timeout time.Duration) bool {
	last := time.Unix(s.LastSeen.Load(), 0)
	return time.Since(last) > timeout
}

// SessionManager manages active client sessions and virtual IP assignments.
type SessionManager struct {
	mu       sync.RWMutex
	byID     map[uint16]*Session
	byIP     map[[4]byte]*Session
	byAddr   map[string]*Session
	nextID   uint16
	usedIPs  map[byte]bool // Last octet of 10.77.0.x
}

func NewSessionManager() *SessionManager {
	return &SessionManager{
		byID:    make(map[uint16]*Session),
		byIP:    make(map[[4]byte]*Session),
		byAddr:  make(map[string]*Session),
		nextID:  1,
		usedIPs: make(map[byte]bool),
	}
}

// Allocate assigns a new virtual IP and session ID.
func (sm *SessionManager) CreateSession(
	key *auth.KeyEntry,
	addr *net.UDPAddr,
	cipher *crypto.Cipher,
) (*Session, error) {
	sm.mu.Lock()
	defer sm.mu.Unlock()

	// Find free IP in 10.77.0.2 - 10.77.0.254
	var freeOctet byte
	for oct := byte(2); oct <= 254; oct++ {
		if !sm.usedIPs[oct] {
			freeOctet = oct
			break
		}
	}
	if freeOctet == 0 {
		return nil, errors.New("pr4da: virtual IP subnet is fully exhausted")
	}

	// Generate session ID
	sessID := sm.nextID
	sm.nextID++
	if sm.nextID == 0 {
		sm.nextID = 1
	}

	ip := [4]byte{10, 77, 0, freeOctet}
	sm.usedIPs[freeOctet] = true

	// If old session existed for this remote address, clean it up
	if old, ok := sm.byAddr[addr.String()]; ok {
		delete(sm.byID, old.ID)
		delete(sm.byIP, old.AssignedIP)
		delete(sm.usedIPs, old.AssignedIP[3])
	}

	session := &Session{
		ID:         sessID,
		KeyEntry:   key,
		RemoteAddr: addr,
		AssignedIP: ip,
		Cipher:     cipher,
	}
	session.Touch()

	sm.byID[sessID] = session
	sm.byIP[ip] = session
	sm.byAddr[addr.String()] = session

	return session, nil
}

func (sm *SessionManager) GetByIP(ip [4]byte) *Session {
	sm.mu.RLock()
	defer sm.mu.RUnlock()
	return sm.byIP[ip]
}

func (sm *SessionManager) GetByID(id uint16) *Session {
	sm.mu.RLock()
	defer sm.mu.RUnlock()
	return sm.byID[id]
}

func (sm *SessionManager) GetByAddr(addr string) *Session {
	sm.mu.RLock()
	defer sm.mu.RUnlock()
	return sm.byAddr[addr]
}

func (sm *SessionManager) Remove(id uint16) {
	sm.mu.Lock()
	defer sm.mu.Unlock()

	if sess, ok := sm.byID[id]; ok {
		delete(sm.byID, id)
		delete(sm.byIP, sess.AssignedIP)
		delete(sm.byAddr, sess.RemoteAddr.String())
		delete(sm.usedIPs, sess.AssignedIP[3])
	}
}

func (sm *SessionManager) SweepIdle(timeout time.Duration) []*Session {
	sm.mu.Lock()
	defer sm.mu.Unlock()

	var expired []*Session
	for id, sess := range sm.byID {
		if sess.IsExpired(timeout) {
			expired = append(expired, sess)
			delete(sm.byID, id)
			delete(sm.byIP, sess.AssignedIP)
			delete(sm.byAddr, sess.RemoteAddr.String())
			delete(sm.usedIPs, sess.AssignedIP[3])
		}
	}
	return expired
}

func (sm *SessionManager) ActiveCount() int {
	sm.mu.RLock()
	defer sm.mu.RUnlock()
	return len(sm.byID)
}
