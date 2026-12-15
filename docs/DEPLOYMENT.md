# simpleVPN Deployment & Build Guide

---

## 1. Windows Client Build

Run the unified Rust build script:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```

Outputs:
- `dist\app\simplevpn-app.exe` and `dist\app\vpn.exe` (Pure-ASCII TUI + `vpn` CLI alias)
- `dist\app\simplevpn-service.exe` (Headless Background Tunnel Service)
- `dist\app\wintun.dll` and `dist\app\app.ico`
- `dist\service\simplevpn-service.exe`

To produce a standardized distribution package (`dist/releases/simpleVPN-v<ver>-win-x64.zip` with `Install-SimpleVPN.cmd`, `Uninstall-SimpleVPN.cmd`, `SHA256SUMS.txt`, and `simpleVPN-Setup-v<ver>-win-x64.exe` when Inno Setup 6 is available):

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\package-client.ps1 -ServerEndpoint "138.2.78.202:51820"
```

---

## 2. Linux VPS Relay Deployment

Deploy the Rust `simplevpn-relay` daemon and harden Linux networking/firewall rules:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\deploy-relay.ps1 -RemoteHost "138.2.78.202" -RemoteUser "ubuntu" -KeyPath ".\path\to\ssh.key"
```

The script:
1. Uploads `crates/simplevpn-core` and `crates/simplevpn-relay` to `/tmp/simplevpn-build`, compiles `simplevpn-relay`, and installs it as `root:root` (`0755`).
2. Migrates `/etc/pr4da/keys.json` to `/etc/simplevpn/keys.json` (`0700`/`0600` `root:root`) and removes legacy key duplicates.
3. Configures hardened `sysctl` kernel parameters, disables/masks `rpcbind` (`:111`), configures key-only non-root `sshd`, enables `fail2ban` + `unattended-upgrades`.
4. Configures persistent IPv4 + IPv6 `iptables`/`ip6tables` firewall rules blocking Cloud IMDS (`169.254.0.0/16`), RFC1918/VCN subnets (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), client-to-client forwarding, and non-API tunnel access to the host.
5. Binds the Admin REST API strictly to `10.77.0.1:51821` inside a sandboxed `systemd` unit (`simplevpn-relay.service` with `CAP_NET_ADMIN`, `ProtectSystem=strict`, `MemoryDenyWriteExecute=yes`, `UMask=0077`).
