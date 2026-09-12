package server

import (
	"encoding/binary"
	"errors"
	"net"
)

const (
	ProtocolVersion = 1
	MagicBytes      = "PR4D" // 4 bytes header magic

	PacketTypeData          = 0x01
	PacketTypeHandshakeReq  = 0x02
	PacketTypeHandshakeResp = 0x03
	PacketTypeHeartbeat     = 0x04
	PacketTypeDisconnect    = 0x05

	StatusSuccess     = 0x00
	StatusInvalidKey  = 0x01
	StatusRevokedKey  = 0x02
	StatusServerFull  = 0x03
	StatusInternalErr = 0x04

	DataHeaderLen = 11 // 1 byte Type + 2 bytes SessionID + 8 bytes Seq
)

var (
	ErrMalformedPacket = errors.New("pr4da: malformed packet buffer")
	ErrInvalidMagic    = errors.New("pr4da: invalid protocol magic bytes")
)

// HandshakeRequest is sent by client to initiate a session.
type HandshakeRequest struct {
	Version     uint8
	Key         string
	ClientNonce uint64
}

// Encode serializes the handshake request.
func (h *HandshakeRequest) Encode() []byte {
	keyBytes := []byte(h.Key)
	buf := make([]byte, 4+1+2+len(keyBytes)+8)
	copy(buf[0:4], MagicBytes)
	buf[4] = h.Version
	binary.BigEndian.PutUint16(buf[5:7], uint16(len(keyBytes)))
	copy(buf[7:7+len(keyBytes)], keyBytes)
	binary.BigEndian.PutUint64(buf[7+len(keyBytes):], h.ClientNonce)
	return buf
}

// DecodeHandshakeRequest parses a handshake request packet.
func DecodeHandshakeRequest(b []byte) (*HandshakeRequest, error) {
	if len(b) < 15 {
		return nil, ErrMalformedPacket
	}
	if string(b[0:4]) != MagicBytes {
		return nil, ErrInvalidMagic
	}
	ver := b[4]
	keyLen := int(binary.BigEndian.Uint16(b[5:7]))
	if len(b) < 7+keyLen+8 {
		return nil, ErrMalformedPacket
	}
	key := string(b[7 : 7+keyLen])
	nonce := binary.BigEndian.Uint64(b[7+keyLen : 7+keyLen+8])

	return &HandshakeRequest{
		Version:     ver,
		Key:         key,
		ClientNonce: nonce,
	}, nil
}

// HandshakeResponse is sent by relay back to client.
type HandshakeResponse struct {
	Status      uint8
	SessionID   uint16
	AssignedIP  net.IP
	SubnetMask  net.IP
	ServerNonce uint64
}

// Encode serializes the handshake response.
func (r *HandshakeResponse) Encode() []byte {
	buf := make([]byte, 4+1+1+2+4+4+8)
	copy(buf[0:4], MagicBytes)
	buf[4] = PacketTypeHandshakeResp
	buf[5] = r.Status
	binary.BigEndian.PutUint16(buf[6:8], r.SessionID)
	copy(buf[8:12], r.AssignedIP.To4())
	copy(buf[12:16], r.SubnetMask.To4())
	binary.BigEndian.PutUint64(buf[16:24], r.ServerNonce)
	return buf
}

// DecodeHandshakeResponse parses a handshake response packet.
func DecodeHandshakeResponse(b []byte) (*HandshakeResponse, error) {
	if len(b) < 24 {
		return nil, ErrMalformedPacket
	}
	if string(b[0:4]) != MagicBytes || b[4] != PacketTypeHandshakeResp {
		return nil, ErrInvalidMagic
	}
	status := b[5]
	sessID := binary.BigEndian.Uint16(b[6:8])
	assignedIP := net.IPv4(b[8], b[9], b[10], b[11])
	subnetMask := net.IPv4(b[12], b[13], b[14], b[15])
	nonce := binary.BigEndian.Uint64(b[16:24])

	return &HandshakeResponse{
		Status:      status,
		SessionID:   sessID,
		AssignedIP:  assignedIP,
		SubnetMask:  subnetMask,
		ServerNonce: nonce,
	}, nil
}
