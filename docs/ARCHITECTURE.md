# pr4daVPN Architecture & Protocol Specification 🏛️

This document outlines the complete architectural design, cryptographic protocols, packet layouts, and routing mechanics powering **pr4daVPN**.

---

## 1. System Overview

**pr4daVPN** operates as a high-performance, userspace-to-kernel UDP tunneling system. It bridges a virtual network adapter on the client side with a virtual network adapter on the server side over an encrypted UDP transport.

```
+-------------------+                    Encrypted UDP                     +-------------------+
|  Client Device    |                    Port 51820                        |  Relay Server     |
|                   |  ──────────────────────────────────────────────────►  |                   |
|  [pr4daVPN Wintun]|                                                      |  [pr4da0 TUN]     |
|   10.77.0.2/24    |  ◄──────────────────────────────────────────────────  |   10.77.0.1/24    |
+-------------------+                                                      +---------+---------+
                                                                                     |
                                                                               NAT Masquerade
                                                                                     |
                                                                                     v
                                                                             Internet / Games
```

---

## 2. Cryptographic Security Architecture

### 2.1 Cipher Suite
- **Symmetric Cipher:** `ChaCha20-Poly1305` (RFC 8439) Authenticated Encryption with Associated Data (AEAD).
- **Key Derivation:** HKDF-SHA256 (RFC 5869).
- **Nonce Scheme:** 96-bit (12 bytes) monotonically increasing counter per session direction to prevent replay attacks.

### 2.2 Access Key Authentication
Authentication is mediated via **Access Keys** formatted as:
`pr4da-<role>-<random_hex_32_bytes>`
- `pr4da-master-...`: Designates the Administrator key.
- `pr4da-live-...`: Designates a Regular User key.

### 2.3 Handshake Protocol
```
Client                                                              Server
  |                                                                   |
  |  1. Handshake Request: { Version, KeyHash, ClientNonce, Timestamp }|
  | ────────────────────────────────────────────────────────────────► |
  |                                                                   | Validate Key
  |                                                                   | Check Revocation
  |  2. Handshake Response: { Status, AssignedIP, ServerNonce, HMAC } | Derive Session Keys
  | ◄──────────────────────────────────────────────────────────────── |
  |                                                                   |
  |  3. Encrypted IP Packets (ChaCha20-Poly1305)                      |
  | ◄═══════════════════════════════════════════════════════════════► |
```

---

## 3. Packet Wire Format

Every UDP datagram exchanged over port `51820` adheres to the following memory layout:

### 3.1 Data Packet
```
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  Type (0x01)  |    Flags      |           Session ID          |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                         Sequence Number                       |
|                            (8 bytes)                          |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
|                 Encrypted Payload (IPv4 Packet)               |
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                      Poly1305 Auth Tag                        |
|                           (16 bytes)                          |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- **Type (1 byte):** `0x01` (Data), `0x02` (Handshake Request), `0x03` (Handshake Response), `0x04` (Heartbeat).
- **Session ID (2 bytes):** Identifies active tunnel session on the server.
- **Sequence Number (8 bytes):** Monotonically incrementing index used as the AEAD nonce base.
- **Payload:** Raw IPv4 packet captured from Wintun / TUN.
- **Auth Tag (16 bytes):** Poly1305 MAC ensuring integrity and authenticity.

---

## 4. Windows Client Architecture

### 4.1 Process Separation
1. **`Pr4daVPN.Service` (LocalSystem Privilege):**
   - Holds exclusive control over `wintun.dll`.
   - Modifies Windows Kernel IP Forwarding Tables.
   - Listens on Named Pipe `\\.\pipe\pr4daVPN`.
2. **`Pr4daVPN.App` (Standard User Privilege):**
   - WPF Desktop Graphical Interface.
   - Never requires UAC prompts after initial installation.
   - Communicates with the service via strict JSON IPC protocol.

### 4.2 Routing Engine
- **Full VPN Mode (Unblock):**
  - Installs two `/1` default routes: `0.0.0.0/1` and `128.0.0.0/1` with metric `5`.
  - This covers the entire IPv4 space without overwriting the default gateway route (`0.0.0.0/0`), ensuring seamless disconnect recovery.
- **Custom App Selector Mode (Split-Tunnel):**
  - Uses `GameProcessWatcher` to inspect target executables.
  - Injects specific CIDRs associated with the target game/application.
  - Non-matching destination traffic continues routing over the physical adapter.

---

## 5. Linux Server Relay Architecture

### 5.1 Virtual TUN Driver
- Creates a virtual device `pr4da0` operating at Layer 3 (IP).
- MTU is configured to `1400` bytes to accommodate UDP + ChaCha20 encapsulation without fragmentation over standard 1500-byte WAN paths.

### 5.2 NAT Masquerade
Linux kernel IP forwarding is enabled (`net.ipv4.ip_forward=1`).
Incoming client packets (`10.77.0.0/24`) are rewritten via iptables:
```bash
iptables -t nat -A POSTROUTING -s 10.77.0.0/24 -o eth0 -j MASQUERADE
```
The server handles outward connections transparently, making client packets appear as originating from the VPS public IP.
