param(
    [string]$RemoteHost = "138.2.78.202",
    [string]$RemoteUser = "ubuntu",
    [string]$KeyPath = $env:SIMPLEVPN_SSH_KEY,
    [int]$TunnelPort = 51820,
    [int]$ApiPort = 51821,
    [string]$TunName = "simple0"
)

$ErrorActionPreference = "Stop"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  simpleVPN Relay Server (Rust) Hardened Deployment" -ForegroundColor Cyan
Write-Host "  Target: $RemoteUser@$RemoteHost" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

if ([string]::IsNullOrWhiteSpace($KeyPath) -or -not (Test-Path $KeyPath)) {
    Write-Error "[-] Pass -KeyPath <path-to-ssh-key> or set `$env:SIMPLEVPN_SSH_KEY (got: '$KeyPath')."
}

$rootDir = Split-Path -Parent $PSScriptRoot
$sshCmd = "ssh"
$scpCmd = "scp"
$sshOpts = @("-i", $KeyPath, "-o", "StrictHostKeyChecking=accept-new", "-o", "ConnectTimeout=10")

function Invoke-RemoteBash {
    param([string]$Script)
    $unixScript = $Script.Replace("`r`n", "`n")
    $bytes = [System.Text.UTF8Encoding]::new($false).GetBytes($unixScript)
    $b64 = [System.Convert]::ToBase64String($bytes)
    & $sshCmd @sshOpts "$RemoteUser@$RemoteHost" "echo '$b64' | base64 -d | bash -se"
    if ($LASTEXITCODE -ne 0) {
        throw "Remote SSH command failed with exit code $LASTEXITCODE"
    }
}

# 1. Create remote build directory & lock /etc/simplevpn permissions to root:root 0700
Write-Host "[1/6] Preparing remote build environment & securing /etc/simplevpn..." -ForegroundColor Yellow
$prepScript = @"
set -e
rm -rf /tmp/simplevpn-build
mkdir -p /tmp/simplevpn-build/crates
sudo mkdir -p /etc/simplevpn
if [ ! -f /etc/simplevpn/keys.json ] && [ -f /etc/pr4da/keys.json ]; then
    sudo cp /etc/pr4da/keys.json /etc/simplevpn/keys.json
    echo "[+] Migrated existing keys from /etc/pr4da/keys.json"
fi
if [ -s /etc/simplevpn/keys.json ] && [ -d /etc/pr4da ]; then
    sudo rm -rf /etc/pr4da
    echo "[+] Removed legacy duplicate /etc/pr4da keystore"
fi
sudo chown root:root /etc/simplevpn
sudo chmod 700 /etc/simplevpn
if [ -f /etc/simplevpn/keys.json ]; then
    sudo chown root:root /etc/simplevpn/keys.json
    sudo chmod 600 /etc/simplevpn/keys.json
fi
"@
Invoke-RemoteBash $prepScript

# 2. Upload Rust relay & core crates + relay workspace Cargo.toml (UTF-8 without BOM)
Write-Host "[2/6] Uploading Rust source code to VPS..." -ForegroundColor Yellow
$relayWorkspaceToml = @"
[workspace]
resolver = "2"
members = [
    "crates/simplevpn-core",
    "crates/simplevpn-relay",
]

[workspace.package]
version = "1.0.0"
edition = "2024"
license = "MIT"
rust-version = "1.88"

[workspace.dependencies]
anyhow = "1.0"
axum = "0.8"
chacha20poly1305 = { version = "0.11", features = ["alloc"] }
chrono = { version = "0.4", features = ["serde"] }
clap = { version = "4.6", features = ["derive"] }
hkdf = "0.13"
libc = "0.2"
rand = "0.10"
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
sha2 = "0.11"
thiserror = "2.0"
tokio = { version = "1.54", features = ["full"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
"@

$tmpManifest = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($tmpManifest, $relayWorkspaceToml.Replace("`r`n", "`n"), [System.Text.UTF8Encoding]::new($false))
try {
    & $scpCmd @sshOpts $tmpManifest "$($RemoteUser)@$($RemoteHost):/tmp/simplevpn-build/Cargo.toml"
    if ($LASTEXITCODE -ne 0) { throw "SCP Cargo.toml failed" }
}
finally {
    Remove-Item -Force $tmpManifest -ErrorAction SilentlyContinue
}

& $scpCmd @sshOpts -r (Join-Path $rootDir "crates\simplevpn-core") "$($RemoteUser)@$($RemoteHost):/tmp/simplevpn-build/crates/"
if ($LASTEXITCODE -ne 0) { throw "SCP simplevpn-core failed" }
& $scpCmd @sshOpts -r (Join-Path $rootDir "crates\simplevpn-relay") "$($RemoteUser)@$($RemoteHost):/tmp/simplevpn-build/crates/"
if ($LASTEXITCODE -ne 0) { throw "SCP simplevpn-relay failed" }

# 3. Build Rust binary on VPS & install cleanly as root
Write-Host "[3/6] Compiling simplevpn-relay binary on Linux..." -ForegroundColor Yellow
$buildScript = @"
set -e
if [ -f "`$HOME/.cargo/env" ]; then . "`$HOME/.cargo/env"; fi
export PATH="`$HOME/.cargo/bin:`$PATH"
if ! command -v cargo >/dev/null 2>&1; then
    echo "[*] Installing Rust toolchain via rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    . "`$HOME/.cargo/env"
fi
cd /tmp/simplevpn-build
cargo build --release -p simplevpn-relay
sudo install -o root -g root -m 755 target/release/simplevpn-relay /usr/local/bin/simplevpn-relay
rm -rf /tmp/simplevpn-build
/usr/local/bin/simplevpn-relay --version
"@
Invoke-RemoteBash $buildScript

# 4. Harden OS Kernel, Disable Unused Services, SSH, Fail2Ban & Dual-Stack Firewall
Write-Host "[4/6] Hardening OS kernel, SSH, Fail2Ban, and IPv4/IPv6 firewall..." -ForegroundColor Yellow
$hardenScript = @"
set -e

# 4a. Clean stale sysctl configs & apply hardened kernel/network parameters
sudo rm -f /etc/sysctl.d/99-myvpn.conf /etc/sysctl.d/99-pr4da.conf /etc/sysctl.d/99-gpb-relay.conf
cat <<'EOF' | sudo tee /etc/sysctl.d/99-simplevpn.conf > /dev/null
net.ipv4.ip_forward = 1
net.ipv4.conf.all.accept_redirects = 0
net.ipv4.conf.default.accept_redirects = 0
net.ipv4.conf.all.send_redirects = 0
net.ipv4.conf.default.send_redirects = 0
net.ipv4.conf.all.accept_source_route = 0
net.ipv4.conf.default.accept_source_route = 0
net.ipv4.conf.all.log_martians = 1
net.ipv4.tcp_syncookies = 1
net.ipv4.icmp_echo_ignore_broadcasts = 1
net.ipv4.icmp_ignore_bogus_error_responses = 1
net.ipv6.conf.all.accept_redirects = 0
net.ipv6.conf.default.accept_redirects = 0
net.ipv6.conf.all.accept_source_route = 0
kernel.kptr_restrict = 2
kernel.dmesg_restrict = 1
fs.protected_hardlinks = 1
fs.protected_symlinks = 1
EOF
sudo sysctl --system > /dev/null

# 4b. Disable unnecessary exposed RPC portmapper service (port 111)
sudo systemctl stop rpcbind.socket rpcbind 2>/dev/null || true
sudo systemctl disable rpcbind.socket rpcbind 2>/dev/null || true
sudo systemctl mask rpcbind.socket rpcbind 2>/dev/null || true

# 4c. Harden SSH daemon (05-* runs before cloudimg drop-ins under first-match-wins)
sudo rm -f /etc/ssh/sshd_config.d/99-simplevpn-hardening.conf
cat <<'EOF' | sudo tee /etc/ssh/sshd_config.d/05-simplevpn-hardening.conf > /dev/null
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
MaxAuthTries 3
LoginGraceTime 20
X11Forwarding no
AllowAgentForwarding no
ClientAliveInterval 300
ClientAliveCountMax 2
AllowUsers $RemoteUser
EOF
if ! sudo sshd -t; then
    sudo rm -f /etc/ssh/sshd_config.d/05-simplevpn-hardening.conf
    echo "[-] sshd config validation failed; reverted hardening file" >&2
    exit 1
fi
sudo systemctl reload ssh 2>/dev/null || sudo systemctl reload sshd

# 4d. Install & enable Fail2Ban (systemd journal backend) + automatic security upgrades
if ! command -v fail2ban-client >/dev/null 2>&1; then
    echo "[*] Installing fail2ban..."
    sudo DEBIAN_FRONTEND=noninteractive apt-get update -qq
    sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq fail2ban
fi
cat <<'EOF' | sudo tee /etc/fail2ban/jail.d/sshd.local > /dev/null
[DEFAULT]
bantime = 1h
findtime = 10m
maxretry = 4
banaction = iptables-multiport

[sshd]
enabled = true
port = ssh
backend = systemd
journalmatch = _SYSTEMD_UNIT=ssh.service + _COMM=sshd
EOF
sudo systemctl enable --now unattended-upgrades 2>/dev/null || true

# 4e. Rebuild clean IPv4 INPUT & FORWARD chains while preserving OCI InstanceServices in OUTPUT
OUT_IF=`$(ip route get 1.1.1.1 | awk '{print `$5; exit}')
echo "[+] Outward network interface: `$OUT_IF"

if ! sudo iptables -t nat -C POSTROUTING -s 10.77.0.0/24 -o `$OUT_IF -j MASQUERADE 2>/dev/null; then
    sudo iptables -t nat -A POSTROUTING -s 10.77.0.0/24 -o `$OUT_IF -j MASQUERADE
fi

sudo iptables -F INPUT
sudo iptables -P INPUT ACCEPT
sudo iptables -A INPUT -i lo -j ACCEPT
sudo iptables -A INPUT -m state --state RELATED,ESTABLISHED -j ACCEPT
sudo iptables -A INPUT -i $TunName -p tcp --dport $ApiPort -j ACCEPT
sudo iptables -A INPUT -i $TunName -p icmp --icmp-type echo-request -m limit --limit 5/s --limit-burst 10 -j ACCEPT
sudo iptables -A INPUT -i $TunName -j DROP
sudo iptables -A INPUT -p icmp --icmp-type echo-request -m limit --limit 5/s --limit-burst 10 -j ACCEPT
sudo iptables -A INPUT -p udp --dport $TunnelPort -j ACCEPT
sudo iptables -A INPUT -p tcp --dport 22 -m state --state NEW -m hashlimit --hashlimit-above 8/min --hashlimit-burst 12 --hashlimit-mode srcip --hashlimit-name ssh_flood -j DROP
sudo iptables -A INPUT -p tcp --dport 22 -m state --state NEW -j ACCEPT
sudo iptables -A INPUT -j REJECT --reject-with icmp-host-prohibited

sudo iptables -F FORWARD
sudo iptables -P FORWARD ACCEPT
sudo iptables -A FORWARD -i $TunName -o $TunName -j DROP
sudo iptables -A FORWARD -i $TunName -d 169.254.0.0/16 -j DROP
sudo iptables -A FORWARD -i $TunName -d 10.0.0.0/8 -j DROP
sudo iptables -A FORWARD -i $TunName -d 172.16.0.0/12 -j DROP
sudo iptables -A FORWARD -i $TunName -d 192.168.0.0/16 -j DROP
sudo iptables -A FORWARD -i $TunName -d 100.64.0.0/10 -j DROP
sudo iptables -A FORWARD -i $TunName -d 127.0.0.0/8 -j DROP
sudo iptables -A FORWARD -i $TunName -d 224.0.0.0/4 -j DROP
sudo iptables -A FORWARD -i $TunName -o `$OUT_IF -j ACCEPT
sudo iptables -A FORWARD -i `$OUT_IF -o $TunName -m state --state RELATED,ESTABLISHED -j ACCEPT
sudo iptables -A FORWARD -j REJECT --reject-with icmp-host-prohibited

# 4f. Lock down IPv6 firewall (allow SSH & ICMPv6, block unused inbound/forwarding)
sudo ip6tables -F INPUT
sudo ip6tables -F FORWARD
sudo ip6tables -P INPUT ACCEPT
sudo ip6tables -P FORWARD DROP
sudo ip6tables -A INPUT -i lo -j ACCEPT
sudo ip6tables -A INPUT -m state --state RELATED,ESTABLISHED -j ACCEPT
sudo ip6tables -A INPUT -p ipv6-icmp -j ACCEPT
sudo ip6tables -A INPUT -p tcp --dport 22 -m state --state NEW -j ACCEPT
sudo ip6tables -A INPUT -j REJECT --reject-with icmp6-adm-prohibited

# Persist rules across reboots & activate Fail2Ban on top of clean iptables
if command -v netfilter-persistent >/dev/null 2>&1; then
    sudo netfilter-persistent save
fi
sudo systemctl enable --now fail2ban
sudo systemctl restart fail2ban
"@
Invoke-RemoteBash $hardenScript

# 5. Install Sandboxed Systemd Unit (Admin API bound strictly to 10.77.0.1 tunnel IP)
Write-Host "[5/6] Installing sandboxed simplevpn-relay systemd service..." -ForegroundColor Yellow
$serviceUnit = @"
[Unit]
Description=simpleVPN Relay Server & Admin API (Rust)
After=network.target network-online.target
Wants=network-online.target

[Service]
Type=simple
User=root
ExecStart=/usr/local/bin/simplevpn-relay --listen 0.0.0.0:$TunnelPort --api-addr 10.77.0.1:$ApiPort --tun $TunName --subnet 10.77.0.1/24 --keys /etc/simplevpn/keys.json
Restart=always
RestartSec=3
LimitNOFILE=65536
UMask=0077
NoNewPrivileges=yes
ProtectSystem=strict
ReadWritePaths=/etc/simplevpn
ProtectHome=yes
PrivateTmp=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectHostname=yes
ProtectClock=yes
RestrictSUIDSGID=yes
RestrictNamespaces=yes
RestrictRealtime=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
CapabilityBoundingSet=CAP_NET_ADMIN
AmbientCapabilities=CAP_NET_ADMIN
DevicePolicy=closed
DeviceAllow=/dev/net/tun rw
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK

[Install]
WantedBy=multi-user.target
"@.Replace("`r`n", "`n")

$installScript = @"
set -e
sudo systemctl stop myvpn-relay 2>/dev/null || true
sudo systemctl disable myvpn-relay 2>/dev/null || true
sudo systemctl stop pr4da-relay 2>/dev/null || true
sudo systemctl disable pr4da-relay 2>/dev/null || true
sudo systemctl stop relayd 2>/dev/null || true
sudo systemctl disable relayd 2>/dev/null || true
sudo ip link delete myvpn0 2>/dev/null || true
sudo ip link delete pr4da0 2>/dev/null || true
cat <<'EOF' | sudo tee /etc/systemd/system/simplevpn-relay.service > /dev/null
$serviceUnit
EOF
sudo systemctl daemon-reload
sudo systemctl enable simplevpn-relay
sudo systemctl restart simplevpn-relay
sleep 2
sudo systemctl is-active simplevpn-relay
sudo chown root:root /etc/simplevpn
sudo chmod 700 /etc/simplevpn
sudo chown root:root /etc/simplevpn/keys.json 2>/dev/null || true
sudo chmod 600 /etc/simplevpn/keys.json 2>/dev/null || true
"@
Invoke-RemoteBash $installScript

# 6. Verify Service over Tunnel IP & Ensure Friend Key Exists
Write-Host "[6/6] Verifying deployment & permissions..." -ForegroundColor Yellow
$provisionScript = @"
set -e
curl -fsS http://10.77.0.1:$ApiPort/api/v1/status
echo ""

KEYS_JSON=`$(sudo cat /etc/simplevpn/keys.json)
HAS_USER=`$(echo "`$KEYS_JSON" | grep '"role": "user"' || true)

if [ -z "`$HAS_USER" ]; then
    ADMIN_KEY=`$(echo "`$KEYS_JSON" | grep -o '"key": "[^"]*' | head -n1 | cut -d'"' -f4)
    echo "[*] Generating a dedicated Client Key for friends..."
    curl -fsS -X POST http://10.77.0.1:$ApiPort/api/v1/admin/keys \
        -H "Authorization: Bearer `$ADMIN_KEY" \
        -H "Content-Type: application/json" \
        -d '{"name": "Friend Client Key", "description": "Key danh cho ban be", "role": "user"}' > /dev/null
fi

sudo chown root:root /etc/simplevpn
sudo chmod 700 /etc/simplevpn
sudo chown root:root /etc/simplevpn/keys.json
sudo chmod 600 /etc/simplevpn/keys.json
sudo systemctl status simplevpn-relay --no-pager | head -n 15
"@
Invoke-RemoteBash $provisionScript

Write-Host ""
Write-Host "==========================================================" -ForegroundColor Green
Write-Host "  simpleVPN Relay Deployed & Hardened Successfully!" -ForegroundColor Green
Write-Host "  Public Endpoint : $RemoteHost`:$TunnelPort (UDP Tunnel)" -ForegroundColor Green
Write-Host "  Admin API       : 10.77.0.1:$ApiPort (Tunnel-only bind)" -ForegroundColor Green
Write-Host "  Host Security   : SSH hardened + Fail2Ban + IMDS/RFC1918 blocked" -ForegroundColor Green
Write-Host "==========================================================" -ForegroundColor Green
