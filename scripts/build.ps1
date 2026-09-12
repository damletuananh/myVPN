param(
    [string]$Configuration = "Release"
)

$ErrorActionPreference = "Stop"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  pr4daVPN v1.0.0 1-Click Unified Production Build Script" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

$rootDir = Split-Path -Parent $PSScriptRoot
$distDir = Join-Path $rootDir "dist"

if (-not (Test-Path $distDir)) {
    New-Item -ItemType Directory -Path $distDir | Out-Null
}
foreach ($sub in @("app", "service", "server")) {
    $p = Join-Path $distDir $sub
    if (-not (Test-Path $p)) {
        New-Item -ItemType Directory -Path $p | Out-Null
    }
}

# 1. Run Tests
Write-Host "`n[1/4] Running automated test suite..." -ForegroundColor Yellow
Push-Location (Join-Path $rootDir "client")
try {
    dotnet test Pr4daVPN.sln -c $Configuration --nologo
    if ($LASTEXITCODE -ne 0) { throw "Unit tests failed!" }
}
finally {
    Pop-Location
}

# 2. Build WPF Application
Write-Host "`n[2/4] Publishing WPF Desktop Application (Pr4daVPN.App)..." -ForegroundColor Yellow
$appCsproj = Join-Path $rootDir "client\src\Pr4daVPN.App\Pr4daVPN.App.csproj"
$appOut = Join-Path $distDir "app"
dotnet publish $appCsproj -c $Configuration -r win-x64 --self-contained false -o $appOut --nologo
if ($LASTEXITCODE -ne 0) { throw "WPF App publish failed!" }

# Ensure wintun.dll is present in app output
$wintunSrc = Join-Path $rootDir "client\native\wintun\wintun.dll"
Copy-Item -Force $wintunSrc (Join-Path $appOut "wintun.dll")

# 3. Build Background Service
Write-Host "`n[3/4] Publishing Windows Background Service (Pr4daVPN.Service)..." -ForegroundColor Yellow
$serviceCsproj = Join-Path $rootDir "client\src\Pr4daVPN.Service\Pr4daVPN.Service.csproj"
$serviceOut = Join-Path $distDir "service"
$serviceRunning = Get-Process "Pr4daVPN.Service" -ErrorAction SilentlyContinue
if ($serviceRunning) {
    Write-Host "[!] Pr4daVPN.Service is currently running. Skipping overwrite of locked service binary." -ForegroundColor DarkYellow
}
else {
    dotnet publish $serviceCsproj -c $Configuration -r win-x64 --self-contained false -o $serviceOut --nologo
    if ($LASTEXITCODE -ne 0) { throw "Service publish failed!" }
    Copy-Item -Force $wintunSrc (Join-Path $serviceOut "wintun.dll")
}

# 4. Build Linux Go Relay Server Binary (if Go installed on host)
Write-Host "`n[4/4] Checking Go toolchain for Relay Server build..." -ForegroundColor Yellow
$goCmd = Get-Command go -ErrorAction SilentlyContinue
if ($goCmd) {
    Write-Host "[+] Cross-compiling Go Relay Server for Linux x86_64..." -ForegroundColor Yellow
    Push-Location (Join-Path $rootDir "relay")
    try {
        $env:GOOS = "linux"
        $env:GOARCH = "amd64"
        $serverOut = Join-Path $distDir "server\pr4da-relay"
        & go build -ldflags="-s -w" -o $serverOut ./cmd/pr4da-relay
        Write-Host "[+] Linux Relay binary created at: $serverOut" -ForegroundColor Green
    }
    finally {
        $env:GOOS = $null
        $env:GOARCH = $null
        Pop-Location
    }
}
else {
    Write-Host "[i] Go CLI not detected on local Windows environment." -ForegroundColor Gray
    Write-Host "    (The Go Relay Server is compiled & deployed directly on the Ubuntu VPS via 'scripts/deploy-relay.ps1')" -ForegroundColor Gray
}

Write-Host "`n==========================================================" -ForegroundColor Green
Write-Host "  Build Completed Successfully!" -ForegroundColor Green
Write-Host "  Outputs created in: $distDir" -ForegroundColor Green
Write-Host "  - Client GUI   : dist\app\Pr4daVPN.App.exe" -ForegroundColor Green
Write-Host "  - Core Service : dist\service\Pr4daVPN.Service.exe" -ForegroundColor Green
Write-Host "  - Relay Server : dist\server\pr4da-relay (Linux x86_64)" -ForegroundColor Green
Write-Host "==========================================================" -ForegroundColor Green
