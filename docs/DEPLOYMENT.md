# pr4daVPN Server Deployment & Operations Guide 🐧

This guide walks through deploying, configuring, and optimizing the **pr4daVPN Relay Server** on Linux VPS instances.

---

## 1. System Requirements

- **OS:** Ubuntu 22.04 LTS or Ubuntu 24.04 LTS (x86_64).
- **Compute:** 1 vCPU, 512 MB RAM, 10 GB Disk.
- **Network:** 1 Public IPv4 address.
- **Firewall Ports:**
  - `51820 UDP` (Encrypted Tunnel Traffic).
  - `51821 TCP` (Admin REST API).
  - `22 TCP` (SSH Administration).

---

## 2. Automated 1-Click Deployment (Recommended)

From your Windows development workstation, run the bundled PowerShell automation script:

```powershell
.\scripts\deploy-relay.ps1 -Host "138.2.78.202" -User "ubuntu" -KeyPath ".\scripts\ssh-key-2026-09-11.key"
```

The script will automatically:
1. Cross-compile `pr4da-relay` for Linux `GOOS=linux GOARCH=amd64`.
2. Securely transfer binaries and configs to the VPS via SSH/SCP.
3. Configure `sysctl` kernel forwarding and UDP buffer optimizations.
4. Setup iptables `MASQUERADE` for IPv4 forwarding.
5. Create and enable the systemd service `pr4da-relay.service`.

---

## 3. Manual Server Configuration

### 3.1 Kernel Network Tuning
Create `/etc/sysctl.d/99-pr4da.conf` with optimized UDP and routing buffers:

```ini
# Enable IPv4 packet forwarding
net.ipv4.ip_forward = 1

# Increase max UDP socket receive & send buffers for low jitter
net.core.rmem_max = 16777216
net.core.wmem_max = 16777216
net.core.rmem_default = 2097152
net.core.wmem_default = 2097152

# BBR Congestion Control for low latency
net.core.default_qdisc = fq
net.ipv4.tcp_congestion_control = bbr
```

Apply immediately:
```bash
sudo sysctl --system
```

### 3.2 Network Address Translation (NAT)
Enable IP Masquerading on the outward interface (e.g. `eth0` or `ens3`):

```bash
sudo iptables -t nat -A POSTROUTING -s 10.77.0.0/24 -o ens3 -j MASQUERADE
sudo iptables-save | sudo tee /etc/iptables/rules.v4
```

### 3.3 Systemd Service Setup
Create `/etc/systemd/system/pr4da-relay.service`:

```ini
[Unit]
Description=pr4daVPN Relay Daemon
After=network.target network-online.target
Wants=network-online.target

[Service]
Type=simple
User=root
ExecStart=/usr/local/bin/pr4da-relay --config /etc/pr4da/config.json
Restart=always
RestartSec=3
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
```

Enable and start:
```bash
sudo systemctl daemon-reload
sudo systemctl enable pr4da-relay
sudo systemctl start pr4da-relay
```

---

## 4. Monitoring & Diagnostics

```bash
# Check service status
sudo systemctl status pr4da-relay

# Inspect live log stream
sudo journalctl -u pr4da-relay -f

# Verify TUN interface
ip addr show pr4da0

# Inspect NAT packet counters
sudo iptables -t nat -L -v -n
```

---

## 5. Client 1-Click Production Build Pipeline

The repository provides a single-command PowerShell build script that executes all unit tests and packages production-ready client binaries:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```

The build pipeline performs:
1. **Automated Test Validation:** Runs all 13 xUnit tests across `Pr4daVPN.Core`, `Pr4daVPN.Service`, and `Pr4daVPN.App`.
2. **WPF Desktop Client Publishing:** Builds and publishes `dist\app\Pr4daVPN.App.exe` (.NET 9 win-x64).
3. **Wintun Driver Bundling:** Automatically packages the official signed `wintun.dll` into `dist\app\`.
4. **Background Service Publishing:** Builds and publishes `dist\service\Pr4daVPN.Service.exe`.
5. **Cross-Platform Server Compilation:** Checks for Go toolchains and cross-compiles `pr4da-relay` to `dist\server\pr4da-relay` (Linux x86_64).
