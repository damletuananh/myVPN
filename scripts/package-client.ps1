param(
    [string]$ServerEndpoint = "138.2.78.202:51820",
    [string]$ClientKey = "",
    [string]$Version = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$rootDir = Split-Path -Parent $PSScriptRoot
$cargoTomlPath = Join-Path $rootDir "Cargo.toml"

if ([string]::IsNullOrWhiteSpace($Version)) {
    $tomlText = Get-Content -Raw $cargoTomlPath
    if ($tomlText -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    }
    else {
        $Version = "1.0.0"
    }
}

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  simpleVPN Professional Package Pipeline (v$Version)" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

if (-not $SkipBuild) {
    Write-Host "`n[1/5] Running workspace tests & release build..." -ForegroundColor Yellow
    & (Join-Path $PSScriptRoot "build.ps1")
    if ($LASTEXITCODE -ne 0) { throw "build.ps1 failed" }
}
else {
    Write-Host "`n[1/5] Skipping build (-SkipBuild specified)..." -ForegroundColor Yellow
}

$releaseBinDir = Join-Path $rootDir "target\release"
$wintunSrc = Join-Path $rootDir "assets\native\wintun\wintun.dll"
$icoSrc = Join-Path $rootDir "assets\app.ico"
$installScriptSrc = Join-Path $rootDir "installer\scripts\install.ps1"
$uninstallScriptSrc = Join-Path $rootDir "installer\scripts\uninstall.ps1"
$innoIssPath = Join-Path $rootDir "installer\SimpleVPN.iss"

foreach ($req in @(
    (Join-Path $releaseBinDir "simplevpn-app.exe"),
    (Join-Path $releaseBinDir "simplevpn-service.exe"),
    $wintunSrc,
    $icoSrc,
    $installScriptSrc,
    $uninstallScriptSrc
)) {
    if (-not (Test-Path $req)) {
        throw "Required release artifact missing: $req"
    }
}

$releasesDir = Join-Path $rootDir "dist\releases"
$pkgSlug = "simpleVPN-v$Version-win-x64"
$stageRoot = Join-Path $releasesDir "staging"
$stageDir = Join-Path $stageRoot $pkgSlug

if (Test-Path $stageRoot) { Remove-Item -Recurse -Force $stageRoot }
New-Item -ItemType Directory -Force -Path $releasesDir, $stageDir | Out-Null

Write-Host "[2/5] Staging clean release payload..." -ForegroundColor Yellow
Copy-Item -Force (Join-Path $releaseBinDir "simplevpn-app.exe") (Join-Path $stageDir "simplevpn-app.exe")
Copy-Item -Force (Join-Path $releaseBinDir "simplevpn-service.exe") (Join-Path $stageDir "simplevpn-service.exe")
Copy-Item -Force $wintunSrc (Join-Path $stageDir "wintun.dll")
Copy-Item -Force $icoSrc (Join-Path $stageDir "app.ico")
Copy-Item -Force $installScriptSrc (Join-Path $stageDir "install.ps1")
Copy-Item -Force $uninstallScriptSrc (Join-Path $stageDir "uninstall.ps1")

$utf8NoBom = [System.Text.UTF8Encoding]::new($false)

[System.IO.File]::WriteAllText((Join-Path $stageDir "VERSION"), "$Version`n", $utf8NoBom)
$installCmd = "@echo off`r`npowershell -NoProfile -ExecutionPolicy Bypass -File `"%~dp0install.ps1`"`r`n"
$uninstallCmd = "@echo off`r`npowershell -NoProfile -ExecutionPolicy Bypass -File `"%~dp0uninstall.ps1`"`r`n"
$vpnCmd = "@echo off`r`n`"%~dp0simplevpn-app.exe`" %*`r`n"
[System.IO.File]::WriteAllText((Join-Path $stageDir "Install-SimpleVPN.cmd"), $installCmd, [System.Text.Encoding]::ASCII)
[System.IO.File]::WriteAllText((Join-Path $stageDir "Uninstall-SimpleVPN.cmd"), $uninstallCmd, [System.Text.Encoding]::ASCII)
[System.IO.File]::WriteAllText((Join-Path $stageDir "vpn.cmd"), $vpnCmd, [System.Text.Encoding]::ASCII)

$defaultCfg = ([ordered]@{
    serverEndpoint = $ServerEndpoint
    accessKey      = $ClientKey
    mode           = "FullTunnel"
    autoReconnect  = $true
    closeToTray    = $true
} | ConvertTo-Json -Depth 4).Replace("`r`n", "`n")
[System.IO.File]::WriteAllText((Join-Path $stageDir "config.default.json"), $defaultCfg, $utf8NoBom)

if (-not [string]::IsNullOrWhiteSpace($ClientKey)) {
    [System.IO.File]::WriteAllText((Join-Path $stageDir "config.json"), $defaultCfg, $utf8NoBom)
}

$readmeTxt = @"
===================================================================
                  simpleVPN v$Version (Windows x64)
===================================================================

1. CHAY PORTABLE (KHONG CAN CAI DAT):
   - Mo Terminal / PowerShell va chay 'simplevpn-app.exe'.
   - Khi bam Connect, Windows se hoi UAC de khoi dong 'simplevpn-service.exe'
     chay ngam (khong cua so console).

2. CAI DAT CHINH THUC VAO SYSTEM:
   - Click dup 'Install-SimpleVPN.cmd' de cai vao Program Files, tao lenh 'vpn'
     trong PATH, tao shortcut Desktop / Start Menu va dang ky Add/Remove Programs.
   - Sau khi cai, mo bat ky Terminal nao va go 'vpn' la chay ngay.

3. GO CAI DAT:
   - Chay 'Uninstall-SimpleVPN.cmd' hoac go trong Windows Apps & Features.

4. CAU HINH:
   - Vao tab [3] Config de nhap Access Key va Endpoint ($ServerEndpoint).
   - Quay lai tab [1] Status va nhan [Enter] de ket noi.
===================================================================
"@
[System.IO.File]::WriteAllText((Join-Path $stageDir "README.txt"), $readmeTxt.Replace("`r`n", "`n"), $utf8NoBom)

Write-Host "[3/5] Building portable + installer ZIP bundle..." -ForegroundColor Yellow
$zipOut = Join-Path $releasesDir "$pkgSlug.zip"
if (Test-Path $zipOut) { Remove-Item -Force $zipOut }
Compress-Archive -Path $stageDir -DestinationPath $zipOut -CompressionLevel Optimal

Write-Host "[4/5] Checking Inno Setup (ISCC.exe) for Setup.exe installer..." -ForegroundColor Yellow
$isccCandidates = @(
    (Get-Command "iscc.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
    (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
    (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) -and (Test-Path $_) }

$setupOut = Join-Path $releasesDir "simpleVPN-Setup-v$Version-win-x64.exe"
$builtSetup = $false
if ($isccCandidates.Count -gt 0 -and (Test-Path $innoIssPath)) {
    $iscc = $isccCandidates[0]
    Write-Host "    Found Inno Setup: $iscc" -ForegroundColor DarkGray
    & $iscc "/DAppVersion=$Version" "/DSourceDir=$stageDir" "/DOutputDir=$releasesDir" $innoIssPath
    if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed compiling installer" }
    $builtSetup = Test-Path $setupOut
}
else {
    Write-Host "[i] Inno Setup (ISCC.exe) not installed locally; generated scripted ZIP package instead." -ForegroundColor DarkYellow
}

Write-Host "[5/5] Generating SHA256SUMS.txt & cleaning staging..." -ForegroundColor Yellow
Remove-Item -Recurse -Force $stageRoot -ErrorAction SilentlyContinue

$sumLines = New-Object System.Collections.Generic.List[string]
Get-ChildItem -Path $releasesDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name | ForEach-Object {
    $hash = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumLines.Add("$hash  $($_.Name)")
}
$sumsPath = Join-Path $releasesDir "SHA256SUMS.txt"
[System.IO.File]::WriteAllText($sumsPath, (($sumLines -join "`n") + "`n"), $utf8NoBom)

$zipMb = (Get-Item $zipOut).Length / 1MB
Write-Host ""
Write-Host "==========================================================" -ForegroundColor Green
Write-Host "  simpleVPN Packaging Complete!" -ForegroundColor Green
Write-Host "  Portable/Installer ZIP : $zipOut ($("{0:N2}" -f $zipMb) MB)" -ForegroundColor Green
if ($builtSetup) {
    $setupMb = (Get-Item $setupOut).Length / 1MB
    Write-Host "  Windows Setup EXE      : $setupOut ($("{0:N2}" -f $setupMb) MB)" -ForegroundColor Green
}
Write-Host "  SHA-256 Checksums      : $sumsPath" -ForegroundColor Green
Write-Host "==========================================================" -ForegroundColor Green
