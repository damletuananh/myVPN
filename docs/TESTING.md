# pr4daVPN Testing & Quality Assurance Suite 🧪

This document outlines the testing strategies, automated test suites, manual verification procedures, and acceptance criteria across all 6 development phases of **pr4daVPN**.

---

## 1. Testing Philosophy: Zero-Bug Policy

Every phase of pr4daVPN must pass its dedicated test gates before code is merged or committed. Testing spans three tiers:
1. **Unit Tests:** Verify individual cryptographic, parsing, and data manipulation functions in isolation.
2. **Integration Tests:** Verify inter-process communication (IPC) between UI and Service, and REST API communication between Client and Relay.
3. **End-to-End (E2E) Real-World Verification:** Verify live packet tunneling, route table injection, anti-censorship bypass, and latency stability against real WAN targets.

---

## 2. Phase-by-Phase Test Scenarios

### 2.1 Phase 1: Repository Foundation & Driver Integrity
- **Test 1.1 - Wintun Driver Check:**
  - Verify official Wintun x64 driver SHA256 matches the release artifact.
- **Test 1.2 - Gitignore Leak Protection:**
  - Ensure private keys (`*.key`, `*.pem`) and compiled binaries (`*.exe`, `*.obj`) are ignored by Git.

### 2.2 Phase 2: Relay Tunnel Engine (Go)
- **Test 2.1 - Cryptographic Correctness:**
  - Run `go test ./internal/crypto/...`
  - Validates ChaCha20-Poly1305 encryption/decryption round-trip with random payloads (16 B to 1400 B).
  - Validates authentication tag mismatch triggers immediate packet drop.
- **Test 2.2 - Access Key Authentication Gate:**
  - Run `go test ./internal/auth/...`
  - Validates key generation format `pr4da-<role>-<hex>`.
  - Validates revoked key returns `ErrKeyRevoked` and drops handshakes.
- **Test 2.3 - NAT Session Memory:**
  - Validates client IP allocation (`10.77.0.2` through `10.77.0.254`).
  - Validates session expiry after inactivity timeout.

### 2.3 Phase 3: Admin REST API & Security Verification
- **Test 3.1 - Unauthorized Rejection (HTTP 401):**
  - Query `GET /api/v1/admin/keys` without `Authorization` header.
  - Assert response code is strictly `401 Unauthorized`.
- **Test 3.2 - Forbidden Role Rejection (HTTP 403):**
  - Query `POST /api/v1/admin/keys` with a Regular User Key (`pr4da-live-...`).
  - Assert response code is strictly `403 Forbidden`.
- **Test 3.3 - Admin CRUD Operations (HTTP 200/201):**
  - Query endpoints with `Admin Master Key` (`pr4da-master-...`).
  - Create key -> List keys -> Toggle revoke -> Delete key. Assert database updates accurately.

### 2.4 Phase 4: Client Core Engine (.NET 9)
- **Test 4.1 - Wintun Adapter Lifecycle:**
  - Initialize Wintun adapter named "pr4daVPN".
  - Verify adapter appears under `Get-NetAdapter` in PowerShell.
  - Verify graceful cleanup upon service shutdown.
- **Test 4.2 - Route Injection:**
  - Trigger Full VPN mode. Verify two `/1` routes (`0.0.0.0/1` and `128.0.0.0/1`) are installed into the Windows routing table.
  - Trigger Disconnect. Verify routes are purged with zero leftover route corruption.

### 2.5 Phase 5: Modern WPF UI & Automated Test Suite
- **Automated xUnit Test Suite (13/13 Passing):**
  - Execute: `dotnet test client/Pr4daVPN.sln -c Release --nologo`
  - Validates `HandshakeRequest_EncodeDecode_RoundTrip`.
  - Validates `TunnelCipher_EncryptDecrypt_RoundTrip`.
  - Validates `TunnelCipher_TamperedCiphertext_ThrowsCryptographicException`.
  - Validates `ClientConfig_Defaults_Valid`.
  - Validates `RelayKeyModel_RoleEvaluation_AdminVsUser`.
  - Validates `Converters_RoleToBadge_CorrectBadgeOutput`.
  - Validates `Converters_TabToVisibility_MatchesTarget`.
  - Validates `Converters_BooleanToVisibilityInverted_FlipsCorrectly`.
  - Validates `MasterKey_PrefixValidation` across admin, live, and invalid keys.
- **Interactive UI Verification:**
  - Role-based tab visibility: `pr4da-master-*` unlocks `[ 👑 Quản Trị Hệ Thống ]`.
  - REST client CRUD: Key generation, clipboard copy, toggle revocation, and delete.

### 2.6 Phase 6: Real-World E2E Acceptance & Reliability
- **Test 6.1 - Roblox & Steam International Bypass Test:**
  - Enable Full Tunnel mode.
  - Navigate to `roblox.com` or launch Roblox client.
  - Verify complete bypass of ISP-level DNS/SNI blocking without connection drops.
- **Test 6.2 - Real-Time Kill Switch (Revocation):**
  - Client A connects using User Key.
  - Admin revokes User Key from the Admin Dashboard.
  - Verify Client A is immediately disconnected within 1 second.
- **Test 6.3 - IPv6 Leak Prevention Verification:**
  - Enable Full Tunnel mode.
  - Run PowerShell: `Get-NetAdapterBinding -ComponentID ms_tcpip6`
  - Assert physical adapter (e.g. `Wi-Fi`) has `Enabled: False`.
  - Open browser to [ipleak.net](https://ipleak.net) or [test-ipv6.com](https://test-ipv6.com).
  - Assert IPv6 is reported as `Not detected` / `None`, while IPv4 shows Relay IP (`138.2.78.202`).
  - Disconnect tunnel: Assert `ms_tcpip6` is re-enabled (`Enabled: True`) automatically.
- **Test 6.4 - Windows Console QuickEdit Freeze Immunity:**
  - Launch `Pr4daVPN.Service.exe` in a console window.
  - Mouse click and drag inside the terminal.
  - Assert process does not enter `Select` freeze state and tunnel remains fully active.
