# simpleVPN Testing & Verification

---

## 1. Automated Rust Workspace Tests

Run all unit and integration tests across all 5 crates:

```powershell
cargo test --workspace
```

Run static checks with Clippy:

```powershell
cargo clippy --workspace --all-targets
```

### Covered Automated Suites
- **`simplevpn-core` (`tests/core_tests.rs`):**
  - `HandshakeRequest` / `HandshakeResponse` binary round-trip encoding & decoding
  - `TunnelCipher` (`HKDF-SHA256` + `ChaCha20-Poly1305`) allocating and zero-alloc `encrypt_into`/`decrypt_into` round-trips
  - Tampered tag, mismatched sequence nonce, wrong AAD, and short-packet rejection
  - 11-byte `DataHeader` round-trip
  - `ClientConfig` defaults and legacy PascalCase / integer `TunnelMode` deserialization compatibility
  - Admin key prefix validation (`pr4da-master-*`, `simple-master-*`) and random key generation
  - 64-packet `ReplayWindow` sliding anti-replay and constant-time string comparison (`constant_time_eq`)
- **`simplevpn-relay` (`tests/relay_tests.rs`):**
  - `KeyStore` lifecycle, persistence, revocation, usage tracking, and reload
  - `SessionManager` IP allocation (`10.77.0.2..254`), anti-replay window, remote roaming update, and removal by key
  - Axum HTTP API auth gates (`401` on missing/revoked, `403` on non-admin, `200`, `201`), verify non-reflection, and key CRUD
- **`simplevpn-tunnel` (`tests/tunnel_tests.rs`):**
  - `TunnelEngine` initial state snapshot
  - Process watcher boundary behavior
- **`simplevpn-app` (`src/app.rs`):**
  - Pure 7-bit ASCII role badge sanitization (`NO KEY`, `ADMIN`, `USER`)
  - Mouse hit-map region overlap resolution (`HitMap::hit_test`)
