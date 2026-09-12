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

### 4.2 Advanced Routing Engine
- **VPS Host Route (Loop Prevention):**
  - Before redirecting global traffic, `RouteManager` discovers the physical default gateway and injects a host route `/32` specifically targeting the Relay VPS IP via the physical gateway interface:
    `route add <relay_ip> mask 255.255.255.255 <physical_gateway> metric 1 IF <physical_if_index>`
  - This ensures encrypted UDP encapsulation packets never loop back into the Wintun adapter.
- **Dual `/1` Route Metric Override (0.0.0.0/0 Bypass):**
  - Rather than overwriting the system default gateway (`0.0.0.0/0`), `RouteManager` injects two `/1` routes:
    `route add 0.0.0.0 mask 128.0.0.0 <assigned_ip> metric 1 IF <wintun_if_index>`
    `route add 128.0.0.0 mask 128.0.0.0 <assigned_ip> metric 1 IF <wintun_if_index>`
  - Because `/1` is more specific than `/0`, Windows routes 100% of IPv4 Internet traffic into Wintun. If the process is terminated abruptly, the physical gateway `/0` remains intact without bricking connectivity.
- **Wintun DNS Enforcement:**
  - Enforces `1.1.1.1` (Cloudflare) and `8.8.8.8` (Google) statically onto the Wintun adapter with `validate=no` to eliminate ISP DNS poisoning.
- **Custom App Selector Mode (Split-Tunnel):**
  - Uses `GameProcessWatcher` to inspect target executables (`.exe`).
  - Dynamically injects specific CIDRs associated with the target application (Roblox, Riot Direct, Steam SEA).
  - Domestic traffic remains on the physical gateway interface untouched.

### 4.3 IPv6 Leak Prevention Architecture
- **Problem Statement:** In dual-stack environments (common with VNPT, Viettel, FPT), browsers use the Happy Eyeballs algorithm (RFC 8305) to race IPv4 vs IPv6 connections. Because domestic ISPs assign native IPv6 addresses, sites that support IPv6 will route through the ISP's IPv6 gateway, completely leaking user identity and failing anti-censorship bypass.
- **Implementation Strategy:**
  - During Full Tunnel activation, `RouteManager` scans all active physical network adapters (`ni.OperationalStatus == OperationalStatus.Up` excluding Loopback and Wintun).
  - Dynamically unbinds TCP/IPv6 (`ms_tcpip6`) using elevated PowerShell cmdlets:
    `powershell -NoProfile -ExecutionPolicy Bypass -Command "Disable-NetAdapterBinding -Name '<AdapterName>' -ComponentID ms_tcpip6 -ErrorAction Stop"`
  - When `ms_tcpip6` is unbound, the physical adapter ceases IPv6 connectivity, forcing the Windows networking stack to fall back 100% to IPv4 through the encrypted Wintun tunnel.
- **Automatic Restoration Mechanism:**
  - Upon user disconnect or process termination (`AppDomain.CurrentDomain.ProcessExit`), `RouteManager.ClearRoutes()` automatically calls `Enable-NetAdapterBinding` for all disabled adapters, restoring native IPv6 instantly.

### 4.4 Console Host Resilience & Reliability Engine
- **Windows Console QuickEdit Immunity:**
  - By default, Windows Console Host (`conhost.exe`) enters text selection mode (`Select` in title bar) when a user clicks the terminal, suspending all threads that call `Console.WriteLine()`.
  - `Program.cs` disables QuickEdit mode at startup via Win32 API:
    `SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), mode & ~ENABLE_QUICK_EDIT_MODE | ENABLE_EXTENDED_FLAGS)`.
  - Furthermore, `StateChanged` console logging is dispatched onto background threads (`Task.Run`), ensuring the network tunnel engine is never blocked by console I/O.
- **Handshake Timeout & Direct IP Fast-Path:**
  - IP endpoints bypass DNS resolution entirely (`IPAddress.TryParse`), initiating handshakes in <0.1ms.
  - Handshake UDP reception uses a 5-second linked `CancellationTokenSource`, preventing infinite hangs and surfacing actionable user-facing errors.

### 4.5 Role-Based Access Control (RBAC)
- Access keys follow the structured prefix pattern:
  - `pr4da-master-*`: Evaluated as `role: admin`. Dynamically unlocks the hidden **[ 👑 Quản Trị Hệ Thống ]** dashboard tab in `Pr4daVPN.App` and authorizes bearer token requests to the REST API (`:51821`).
  - `pr4da-live-*`: Evaluated as `role: user`. Standard user mode; hides admin tabs and grants tunnel access exclusively.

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
