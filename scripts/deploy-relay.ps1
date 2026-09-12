param(
    [string]$RemoteHost = "138.2.78.202",
    [string]$RemoteUser = "ubuntu",
    [string]$KeyPath = "D:\Workspace\lessLag\ssh-key-2026-09-11.key",
    [int]$TunnelPort = 51820,
    [int]$ApiPort = 51821
)

$ErrorActionPreference = "Stop"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  pr4daVPN Relay Server 1-Click Deployment Automation" -ForegroundColor Cyan
Write-Host "  Target: $RemoteUser@$RemoteHost" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

if (-not (Test-Path $KeyPath)) {
    Write-Error "[-] SSH Private key not found at: $KeyPath"
}

$sshCmd = "ssh"
$scpCmd = "scp"
$sshOpts = @("-i", $KeyPath, "-o", "StrictHostKeyChecking=no", "-o", "ConnectTimeout=10")

# 1. Create remote build directory
Write-Host "[1/6] Preparing remote build environment..." -ForegroundColor Yellow
& $sshCmd @sshOpts "$RemoteUser@$RemoteHost" "mkdir -p /tmp/pr4da-build/relay && sudo mkdir -p /etc/pr4da && sudo chown -R ubuntu:ubuntu /etc/pr4da"

# 2. Upload relay source code
Write-Host "[2/6] Uploading Go source code to VPS..." -ForegroundColor Yellow
$relayDir = Join-Path $PSScriptRoot "..\relay\*"
$remoteDest = "$($RemoteUser)@$($RemoteHost):/tmp/pr4da-build/relay/"
& $scpCmd @sshOpts -r $relayDir $remoteDest

# 3. Build binary on VPS
Write-Host "[3/6] Compiling pr4da-relay binary on Linux..." -ForegroundColor Yellow
$buildScript = @"
set -e
cd /tmp/pr4da-build/relay
go mod tidy
go build -ldflags='-s -w' -o /tmp/pr4da-relay ./cmd/pr4da-relay
sudo mv /tmp/pr4da-relay /usr/local/bin/pr4da-relay
sudo chmod +x /usr/local/bin/pr4da-relay
/usr/local/bin/pr4da-relay -version
"@
& $sshCmd @sshOpts "$RemoteUser@$RemoteHost" $buildScript

# 4. Configure Linux Networking (IP forwarding & iptables NAT)
Write-Host "[4/6] Optimizing Linux kernel & iptables NAT..." -ForegroundColor Yellow
$netScript = @"
set -e
sudo sysctl -w net.ipv4.ip_forward=1
echo 'net.ipv4.ip_forward = 1' | sudo tee /etc/sysctl.d/99-pr4da.conf > /dev/null
sudo sysctl -p /etc/sysctl.d/99-pr4da.conf

# Detect outward default interface
OUT_IF=`$(ip route get 1.1.1.1 | awk '{print `$5; exit}')
echo "[+] Outward network interface: `$OUT_IF"

# Ensure NAT Masquerade rule exists
if ! sudo iptables -t nat -C POSTROUTING -s 10.77.0.0/24 -o `$OUT_IF -j MASQUERADE 2>/dev/null; then
    sudo iptables -t nat -A POSTROUTING -s 10.77.0.0/24 -o `$OUT_IF -j MASQUERADE
    echo "[+] Added iptables MASQUERADE rule"
fi

# Open firewall if ufw is active
if sudo ufw status | grep -q 'Status: active'; then
    sudo ufw allow $TunnelPort/udp comment 'pr4daVPN Tunnel'
    sudo ufw allow $ApiPort/tcp comment 'pr4daVPN Admin API'
    echo "[+] Configured ufw firewall"
fi
"@
& $sshCmd @sshOpts "$RemoteUser@$RemoteHost" $netScript

# 5. Install & Restart Systemd Service
Write-Host "[5/6] Installing pr4da-relay systemd service..." -ForegroundColor Yellow
$serviceUnit = @"
[Unit]
Description=pr4daVPN Relay Server & Admin API
After=network.target network-online.target
Wants=network-online.target

[Service]
Type=simple
User=root
ExecStart=/usr/local/bin/pr4da-relay -listen :$TunnelPort -api-addr :$ApiPort -tun pr4da0 -subnet 10.77.0.1/24 -keys /etc/pr4da/keys.json
Restart=always
RestartSec=3
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
"@

$installScript = @"
set -e
sudo systemctl stop relayd 2>/dev/null || true
sudo systemctl disable relayd 2>/dev/null || true
echo '$serviceUnit' | sudo tee /etc/systemd/system/pr4da-relay.service > /dev/null
sudo systemctl daemon-reload
sudo systemctl enable pr4da-relay
sudo systemctl restart pr4da-relay
sleep 2
sudo systemctl is-active pr4da-relay
"@
& $sshCmd @sshOpts "$RemoteUser@$RemoteHost" $installScript

# 6. Verify Service & Fetch Admin Master Key
Write-Host "[6/6] Verifying deployment & fetching Admin Master Key..." -ForegroundColor Yellow
$verifyScript = @"
curl -s http://127.0.0.1:$ApiPort/api/v1/status || exit 1
echo \"\"
cat /etc/pr4da/keys.json
"@
$rawJson = & $sshCmd @sshOpts "$RemoteUser@$RemoteHost" $verifyScript

Write-Host ""
Write-Host "==========================================================" -ForegroundColor Green
Write-Host "  🎉 pr4daVPN Relay Deployed Successfully!" -ForegroundColor Green
Write-Host "  Endpoint    : $RemoteHost`:$TunnelPort (UDP Tunnel)" -ForegroundColor Green
Write-Host "  Admin API   : http://$RemoteHost`:$ApiPort" -ForegroundColor Green
Write-Host "==========================================================" -ForegroundColor Green
Write-Host ""
Write-Host "Current Keys in Database:" -ForegroundColor Cyan
Write-Host $rawJson
