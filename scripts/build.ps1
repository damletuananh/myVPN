param(
    [switch]$DebugBuild
)

$ErrorActionPreference = "Stop"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  simpleVPN 100% Rust Unified Build Script" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

$rootDir = Split-Path -Parent $PSScriptRoot
$distDir = Join-Path $rootDir "dist"
$profileDir = if ($DebugBuild) { "debug" } else { "release" }

# Stop running simpleVPN processes to avoid file locks
$running = Get-Process -Name "simplevpn-app", "vpn", "simplevpn-service" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "[*] Closing active simpleVPN processes..." -ForegroundColor Yellow
    foreach ($proc in $running) {
        try {
            Stop-Process -Id $proc.Id -Force -ErrorAction Stop
        }
        catch {
            Write-Warning "Could not stop $($proc.ProcessName) (PID: $($proc.Id))."
        }
    }
    Start-Sleep -Milliseconds 400
}

Push-Location $rootDir
try {
    # 1. Workspace Tests
    Write-Host "`n[1/3] Running workspace unit & integration tests..." -ForegroundColor Yellow
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "Workspace tests failed!" }

    # 2. Build Windows Client Binaries (Pure-ASCII TUI App + Elevated Service)
    Write-Host "`n[2/3] Building simplevpn-app and simplevpn-service ($profileDir)..." -ForegroundColor Yellow
    if ($DebugBuild) {
        cargo build -p simplevpn-app -p simplevpn-service
    }
    else {
        cargo build --release -p simplevpn-app -p simplevpn-service
    }
    if ($LASTEXITCODE -ne 0) { throw "Client build failed!" }

    $targetBinDir = Join-Path $rootDir "target\$profileDir"
    $appOut = Join-Path $distDir "app"
    $serviceOut = Join-Path $distDir "service"
    New-Item -ItemType Directory -Force -Path $appOut, $serviceOut | Out-Null

    $wintunSrc = Join-Path $rootDir "assets\native\wintun\wintun.dll"
    $icoSrc = Join-Path $rootDir "assets\app.ico"

    $appDest = Join-Path $appOut "simplevpn-app.exe"
    $vpnAliasDest = Join-Path $appOut "vpn.exe"
    if (Test-Path $vpnAliasDest) { Remove-Item -Force $vpnAliasDest }
    Copy-Item -Force (Join-Path $targetBinDir "simplevpn-app.exe") $appDest
    try {
        New-Item -ItemType HardLink -Path $vpnAliasDest -Value $appDest | Out-Null
    }
    catch {
        Copy-Item -Force $appDest $vpnAliasDest
    }
    Copy-Item -Force $icoSrc (Join-Path $appOut "app.ico")

    $serviceRunning = Get-Process "simplevpn-service" -ErrorAction SilentlyContinue
    if (-not $serviceRunning) {
        Copy-Item -Force (Join-Path $targetBinDir "simplevpn-service.exe") (Join-Path $appOut "simplevpn-service.exe")
        Copy-Item -Force $wintunSrc (Join-Path $appOut "wintun.dll")
        Copy-Item -Force (Join-Path $targetBinDir "simplevpn-service.exe") (Join-Path $serviceOut "simplevpn-service.exe")
        Copy-Item -Force $wintunSrc (Join-Path $serviceOut "wintun.dll")
    }
    else {
        Write-Warning "simplevpn-service is still running elevated; skipped overwriting locked simplevpn-service.exe / wintun.dll."
    }

    # 3. Optional Linux Cross-Compilation for Relay if target is installed
    Write-Host "`n[3/3] Checking Rust Linux target for Relay Server..." -ForegroundColor Yellow
    $targets = rustup target list --installed 2>$null
    if ($targets -match "x86_64-unknown-linux-musl") {
        if ($DebugBuild) {
            cargo build --target x86_64-unknown-linux-musl -p simplevpn-relay
        }
        else {
            cargo build --release --target x86_64-unknown-linux-musl -p simplevpn-relay
        }
        if ($LASTEXITCODE -eq 0) {
            $serverOut = Join-Path $distDir "server"
            New-Item -ItemType Directory -Force -Path $serverOut | Out-Null
            Copy-Item -Force (Join-Path $rootDir "target\x86_64-unknown-linux-musl\$profileDir\simplevpn-relay") (Join-Path $serverOut "simplevpn-relay")
            Write-Host "[+] Linux musl Relay binary created at dist\server\simplevpn-relay" -ForegroundColor Green
        }
    }
    else {
        Write-Host "[i] x86_64-unknown-linux-musl target not installed locally." -ForegroundColor Gray
        Write-Host "    (scripts/deploy-relay.ps1 compiles simplevpn-relay directly on the Ubuntu VPS)" -ForegroundColor Gray
    }
}
finally {
    Pop-Location
}

Write-Host "`n==========================================================" -ForegroundColor Green
Write-Host "  simpleVPN Rust Build Completed Successfully!" -ForegroundColor Green
Write-Host "  - Client TUI   : dist\app\simplevpn-app.exe (alias: dist\app\vpn.exe)" -ForegroundColor Green
Write-Host "  - Core Service : dist\service\simplevpn-service.exe" -ForegroundColor Green
Write-Host "==========================================================" -ForegroundColor Green
