# simpleVPN Architecture & Protocol Specification

This document describes the 100% Rust modular architecture, cryptographic wire protocol, Windows routing mechanics, and Linux relay daemon powering **simpleVPN**.

---

## 1. Crate Modularity

```text
simpleVPN (Cargo Workspace)
├── crates/simplevpn-core      # Protocol, ReplayWindow, HKDF+ChaCha20-Poly1305, Config, IPC, Auth
├── crates/simplevpn-tunnel    # Engine lifecycle + Wintun workers, Adapter enumeration, RouteManager
├── crates/simplevpn-service   # Headless background daemon + bounded Named Pipe server (\\.\pipe\simpleVPN)
├── crates/simplevpn-app       # Modular Ratatui pure-ASCII TUI (app/{mod,input,actions}, ui/*) + Admin REST
└── crates/simplevpn-relay     # Linux TUN + UDP multiplexer + rate-limited handshake + Axum Admin API
```

---

## 2. Cryptographic & Wire Protocol

- **AEAD Cipher:** `ChaCha20-Poly1305` (RFC 8439)
- **Key Derivation:** `HKDF-SHA256` with salt `pr4daVPN-hkdf-salt-v1` and info `pr4daVPN-tunnel-cipher` (maintains wire compatibility with existing deployed relays)
- **Nonce:** 12 bytes (`[0x00, 0x00, 0x00, 0x00] || seq_be_u64`) with 64-packet sliding-window anti-replay verification (`ReplayWindow`)
- **Magic Header:** `PR4D` (`[0x50, 0x52, 0x34, 0x44]`)
- **Data Packet Header (11 bytes, used as AEAD AAD):**
  - Byte `0`: Packet Type (`0x01` Data, `0x04` Heartbeat, `0x05` Disconnect)
  - Bytes `1..3`: `SessionID` (`u16` big-endian)
  - Bytes `3..11`: `Sequence` (`u64` big-endian, or epoch ms in heartbeats)
  - Bytes `11..`: Encrypted IPv4 packet || 16-byte Poly1305 tag

---

## 3. Windows Client Process Separation

1. **`simplevpn-service.exe` (Background Service, Windows GUI Subsystem):**
   - Runs invisibly without allocating a console window (`windows_subsystem = "windows"`), logging to `%ProgramData%\simpleVPN\service.log`.
   - Owns `wintun.dll` ring buffer (`simpleVPN` adapter, 4 MiB ring capacity).
   - Manages IP Helper queries (`GetAdaptersAddresses`), `/32` relay host route, dual `/1` routes (`0.0.0.0/1`, `128.0.0.0/1`), DNS enforcement (`1.1.1.1`, `8.8.8.8`), and numeric `InterfaceIndex` `ms_tcpip6` leak protection.
   - Exposes `\\.\pipe\simpleVPN` with an SDDL DACL allowing Authenticated Users (`AU`) read/write access and bounded 64 KB message framing.
2. **`simplevpn-app.exe` (Pure-ASCII Terminal TUI via Ratatui + Crossterm):**
   - Standard-user console TUI connecting to `\\.\pipe\simpleVPN` (supports mouse clicks + keyboard shortcuts with QuickEdit freeze immunity) and live ASCII throughput/RTT telemetry graphs.
   - Automatically falls back to an in-process `TunnelEngine` if launched as Administrator, or launches `simplevpn-service.exe` hidden via UAC elevation.
   - Loads/migrates configuration atomically from `%ProgramData%\simpleVPN\config.json`.
   - Sends Admin REST API requests strictly over the encrypted `10.77.0.1` tunnel gateway or localhost.

---

## 4. Linux Relay Server (`simplevpn-relay`)

- Opens `/dev/net/tun` with `IFF_TUN | IFF_NO_PI` (`MTU = 1400`, default `simple0`, subnet `10.77.0.1/24`).
- Allocates client virtual IPs `10.77.0.2` – `10.77.0.254` and expires idle sessions after 60 seconds.
- Enforces 64-packet anti-replay checks, inner IPv4 source-IP anti-spoofing, and endpoint binding for control packets.
- Exposes Axum HTTP REST API on TCP `:51821` (no wildcard CORS, 64 KB body limit, constant-time active/non-expired `Bearer` admin verification, isolated to localhost/tunnel interface in `deploy-relay.ps1`).
