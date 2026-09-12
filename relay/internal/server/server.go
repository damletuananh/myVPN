package server

import (
	"crypto/rand"
	"encoding/binary"
	"fmt"
	"log"
	"net"
	"sync"
	"time"

	"github.com/pr4d3/pr4daVPN/relay/internal/auth"
	"github.com/pr4d3/pr4daVPN/relay/internal/crypto"
	"github.com/pr4d3/pr4daVPN/relay/internal/tun"
)

// Server coordinates the UDP listener, TUN interface, key auth, and packet routing.
type Server struct {
	listenAddr string
	tunDevice  tun.Device
	keyManager *auth.KeyManager
	sessions   *SessionManager
	udpConn    *net.UDPConn
	stopChan   chan struct{}
	wg         sync.WaitGroup
}

// NewServer initializes the relay server.
func NewServer(
	listenAddr string,
	tunDevice tun.Device,
	keyManager *auth.KeyManager,
) *Server {
	return &Server{
		listenAddr: listenAddr,
		tunDevice:  tunDevice,
		keyManager: keyManager,
		sessions:   NewSessionManager(),
		stopChan:   make(chan struct{}),
	}
}

// Start launches the UDP packet listener, TUN forwarder, and session cleanup loops.
func (s *Server) Start() error {
	addr, err := net.ResolveUDPAddr("udp4", s.listenAddr)
	if err != nil {
		return fmt.Errorf("failed to resolve UDP address %s: %w", s.listenAddr, err)
	}

	conn, err := net.ListenUDP("udp4", addr)
	if err != nil {
		return fmt.Errorf("failed to listen on UDP %s: %w", s.listenAddr, err)
	}
	s.udpConn = conn

	log.Printf("[pr4da-relay] UDP tunnel listening on %s (TUN interface: %s)", s.listenAddr, s.tunDevice.Name())

	s.wg.Add(3)
	go s.readUDP()
	go s.readTUN()
	go s.sweepLoop()

	return nil
}

// Stop shuts down the server gracefully.
func (s *Server) Stop() {
	close(s.stopChan)
	if s.udpConn != nil {
		_ = s.udpConn.Close()
	}
	if s.tunDevice != nil {
		_ = s.tunDevice.Close()
	}
	s.wg.Wait()
	log.Printf("[pr4da-relay] Server stopped gracefully")
}

func (s *Server) readUDP() {
	defer s.wg.Done()
	buf := make([]byte, 2048)

	for {
		select {
		case <-s.stopChan:
			return
		default:
		}

		n, remoteAddr, err := s.udpConn.ReadFromUDP(buf)
		if err != nil {
			select {
			case <-s.stopChan:
				return
			default:
				continue
			}
		}

		if n < 4 {
			continue
		}

		// Check if it's a Handshake Request (starts with "PR4D")
		if string(buf[0:4]) == MagicBytes {
			s.handleControlPacket(buf[:n], remoteAddr)
			continue
		}

		// Otherwise, process as Encrypted Data Packet
		if buf[0] == PacketTypeData && n > DataHeaderLen {
			s.handleDataPacket(buf[:n], remoteAddr)
		}
	}
}

func (s *Server) handleControlPacket(data []byte, remoteAddr *net.UDPAddr) {
	req, err := DecodeHandshakeRequest(data)
	if err != nil {
		return
	}

	keyEntry, err := s.keyManager.Validate(req.Key)
	if err != nil {
		status := StatusInvalidKey
		if err == auth.ErrKeyRevoked {
			status = StatusRevokedKey
		}
		resp := &HandshakeResponse{
			Status: uint8(status),
		}
		_, _ = s.udpConn.WriteToUDP(resp.Encode(), remoteAddr)
		log.Printf("[pr4da-relay] Handshake rejected from %s: %v", remoteAddr, err)
		return
	}

	cipher, err := crypto.NewCipher(req.Key)
	if err != nil {
		log.Printf("[pr4da-relay] Failed to init cipher for %s: %v", remoteAddr, err)
		return
	}

	session, err := s.sessions.CreateSession(keyEntry, remoteAddr, cipher)
	if err != nil {
		resp := &HandshakeResponse{Status: StatusServerFull}
		_, _ = s.udpConn.WriteToUDP(resp.Encode(), remoteAddr)
		log.Printf("[pr4da-relay] Server full for %s", remoteAddr)
		return
	}

	var srvNonce uint64
	_ = binary.Read(rand.Reader, binary.BigEndian, &srvNonce)

	resp := &HandshakeResponse{
		Status:      StatusSuccess,
		SessionID:   session.ID,
		AssignedIP:  net.IP(session.AssignedIP[:]),
		SubnetMask:  net.IPv4(255, 255, 255, 0),
		ServerNonce: srvNonce,
	}

	_, _ = s.udpConn.WriteToUDP(resp.Encode(), remoteAddr)
	log.Printf("[pr4da-relay] Handshake accepted! Client: %s | User: %s (%s) | IP: %s | Session: #%d",
		remoteAddr, keyEntry.Name, keyEntry.Role, net.IP(session.AssignedIP[:]), session.ID)
}

func (s *Server) handleDataPacket(data []byte, remoteAddr *net.UDPAddr) {
	sessID := binary.BigEndian.Uint16(data[1:3])
	seq := binary.BigEndian.Uint64(data[3:11])
	ciphertext := data[11:]

	session := s.sessions.GetByID(sessID)
	if session == nil {
		return // Unknown or expired session
	}

	session.Touch()
	ad := data[0:11]

	plaintext, err := session.Cipher.Decrypt(seq, ciphertext, ad)
	if err != nil {
		return // Auth tag mismatch or corrupted packet
	}

	session.RxBytes.Add(uint64(len(plaintext)))
	s.keyManager.RecordUsage(session.KeyEntry.Key, uint64(len(plaintext)))

	// Write raw IP packet to Linux TUN device
	_, _ = s.tunDevice.Write(plaintext)
}

func (s *Server) readTUN() {
	defer s.wg.Done()
	buf := make([]byte, 2048)
	headerBuf := make([]byte, DataHeaderLen)

	for {
		select {
		case <-s.stopChan:
			return
		default:
		}

		n, err := s.tunDevice.Read(buf)
		if err != nil {
			select {
			case <-s.stopChan:
				return
			default:
				continue
			}
		}

		if n < 20 { // Min IPv4 header length
			continue
		}

		// Extract IPv4 Destination Address (Bytes 16..20)
		var dstIP [4]byte
		copy(dstIP[:], buf[16:20])

		session := s.sessions.GetByIP(dstIP)
		if session == nil {
			continue // No active tunnel session for this IP
		}

		seq := session.TxSeq.Add(1)

		headerBuf[0] = PacketTypeData
		binary.BigEndian.PutUint16(headerBuf[1:3], session.ID)
		binary.BigEndian.PutUint64(headerBuf[3:11], seq)

		ciphertext := session.Cipher.Encrypt(seq, buf[:n], headerBuf)

		packet := append(headerBuf, ciphertext...)
		_, _ = s.udpConn.WriteToUDP(packet, session.RemoteAddr)

		session.TxBytes.Add(uint64(n))
		s.keyManager.RecordUsage(session.KeyEntry.Key, uint64(n))
	}
}

func (s *Server) sweepLoop() {
	defer s.wg.Done()
	ticker := time.NewTicker(15 * time.Second)
	defer ticker.Stop()

	for {
		select {
		case <-s.stopChan:
			return
		case <-ticker.C:
			expired := s.sessions.SweepIdle(60 * time.Second)
			for _, sess := range expired {
				log.Printf("[pr4da-relay] Session #%d for %s (%s) expired due to inactivity",
					sess.ID, sess.KeyEntry.Name, sess.RemoteAddr)
			}
		}
	}
}

// ActiveSessions returns the number of currently connected clients.
func (s *Server) ActiveSessions() int {
	return s.sessions.ActiveCount()
}
