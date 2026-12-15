# simpleVPN

A lightweight, 100% Rust anti-censorship UDP tunnel built with **Ratatui** (Pure-ASCII TUI), **Wintun**, **Tokio**, **Axum**, and **ChaCha20-Poly1305**.

---

## Modular Cargo Workspace

`simpleVPN` is organized as a modular 5-crate Rust workspace:

- [`crates/simplevpn-core`](crates/simplevpn-core) — Shared wire protocol (`PR4D` handshake & data packets), `ChaCha20-Poly1305` + `HKDF-SHA256` cipher, configuration, IPC contracts, and auth/key models.
- [`crates/simplevpn-tunnel`](crates/simplevpn-tunnel) — Windows tunnel engine, `wintun` Layer-3 adapter wrapper, dual `/1` route manager, IPv6 (`ms_tcpip6`) leak guard, and process watcher.
- [`crates/simplevpn-service`](crates/simplevpn-service) — Elevated Windows service daemon (`simplevpn-service.exe`) exposing Named Pipe `\\.\pipe\simpleVPN` with Authenticated Users ACLs and QuickEdit freeze immunity.
- [`crates/simplevpn-app`](crates/simplevpn-app) — Pure-ASCII Terminal TUI client built with **Ratatui + Crossterm** (`simplevpn-app.exe`) featuring keyboard + mouse controls for Dashboard, Settings, and role-gated Admin key management, connecting via Named Pipe or direct-engine fallback when elevated.
- [`crates/simplevpn-relay`](crates/simplevpn-relay) — Linux VPS UDP tunnel relay (`simplevpn-relay`) with native `/dev/net/tun` support and an Axum Admin REST API (`:51821`).

---

## Two Tunnel Modes

1. **Full Tunnel (`0.0.0.0/0`):** Injects a `/32` host route for the VPS endpoint + dual `/1` routes (`0.0.0.0/1` and `128.0.0.0/1`) over Wintun, enforces DNS (`1.1.1.1` / `8.8.8.8`), and unbinds `ms_tcpip6` on active physical adapters to eliminate IPv6 leaks.
2. **Custom App (`CustomApp`):** Monitors target `.exe` processes and routes only matching traffic CIDRs through the tunnel.

---

## Quick Start

### Requirements
- **Toolchain:** Rust `1.88+` (`cargo`, `rustc`)
- **Client OS:** Windows 10 / 11 (`x86_64`) with `wintun.dll` (bundled in [`assets/native/wintun/wintun.dll`](assets/native/wintun/wintun.dll))
- **Relay Server:** Linux VPS (Ubuntu 22.04 / 24.04)

### Build & Test Everything

```powershell
cargo test --workspace
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```

Release binaries are staged to `dist/app/` (`simplevpn-app.exe`, `simplevpn-service.exe`, `wintun.dll`, `app.ico`) and `dist/service/`.

### Running the Client

1. Run `vpn` from any terminal (after adding `dist\app` to `PATH` or installing via `Install-SimpleVPN.cmd`), or run `dist\app\simplevpn-app.exe` directly.
2. When connecting, Windows prompts UAC once to launch `simplevpn-service.exe` silently in the background (zero console popup).
3. Press `3` (or click `[3] Config`) to verify your **Server Endpoint** (`138.2.78.202:51820`) and **Access Key**, then press `1` (`[1] Status`) and press `Enter` to connect.

---

## Documentation

- [Architecture & Protocol Specification](docs/ARCHITECTURE.md)
- [Admin REST API Reference](docs/API.md)
- [Deployment & Packaging Guide](docs/DEPLOYMENT.md)
- [Testing & Verification](docs/TESTING.md)

## License

This project is licensed under the [MIT License](LICENSE).
