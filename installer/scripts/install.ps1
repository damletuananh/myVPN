param(
    [string]$InstallDir = (Join-Path $env:ProgramFiles "simpleVPN"),
    [switch]$NoPath,
    [switch]$NoDesktopShortcut,
    [switch]$Silent
)

$ErrorActionPreference = "Stop"

# Auto-elevate via UAC if not already Administrator
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = New-Object Security.Principal.WindowsPrincipal($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-InstallDir", "`"$InstallDir`"")
    if ($NoPath) { $argList += "-NoPath" }
    if ($NoDesktopShortcut) { $argList += "-NoDesktopShortcut" }
    if ($Silent) { $argList += "-Silent" }
    Start-Process powershell -Verb RunAs -ArgumentList $argList | Out-Null
    exit 0
}

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  simpleVPN Windows Installer" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

$pkgRoot = $PSScriptRoot
$required = @("simplevpn-app.exe", "simplevpn-service.exe", "wintun.dll", "app.ico")
foreach ($file in $required) {
    if (-not (Test-Path (Join-Path $pkgRoot $file))) {
        throw "Missing required package payload: $file"
    }
}

Write-Host "[1/5] Stopping any running simpleVPN processes..." -ForegroundColor Yellow
foreach ($procName in @("simplevpn-app", "vpn", "simplevpn-service")) {
    Get-Process -Name $procName -ErrorAction SilentlyContinue | ForEach-Object {
        try { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue } catch {}
    }
}
Start-Sleep -Milliseconds 600

Write-Host "[2/5] Copying binaries to $InstallDir..." -ForegroundColor Yellow
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
foreach ($file in ($required + @("uninstall.ps1", "VERSION"))) {
    $src = Join-Path $pkgRoot $file
    if (Test-Path $src) {
        Copy-Item -Force $src (Join-Path $InstallDir $file)
    }
}
$uninstCmd = Join-Path $pkgRoot "Uninstall-SimpleVPN.cmd"
if (Test-Path $uninstCmd) {
    Copy-Item -Force $uninstCmd (Join-Path $InstallDir "Uninstall-SimpleVPN.cmd")
}
$installedApp = Join-Path $InstallDir "simplevpn-app.exe"
$vpnAlias = Join-Path $InstallDir "vpn.exe"
if (Test-Path $vpnAlias) { Remove-Item -Force $vpnAlias }
try {
    New-Item -ItemType HardLink -Path $vpnAlias -Value $installedApp | Out-Null
}
catch {
    Copy-Item -Force $installedApp $vpnAlias
}

Write-Host "[3/5] Initializing %ProgramData%\simpleVPN configuration..." -ForegroundColor Yellow
$cfgDir = Join-Path $env:ProgramData "simpleVPN"
$cfgTarget = Join-Path $cfgDir "config.json"
$cfgSeed = Join-Path $pkgRoot "config.default.json"
$cfgExplicit = Join-Path $pkgRoot "config.json"
New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
if ((Test-Path $cfgExplicit) -and -not (Test-Path $cfgTarget)) {
    Copy-Item -Force $cfgExplicit $cfgTarget
}
elseif ((Test-Path $cfgSeed) -and -not (Test-Path $cfgTarget)) {
    Copy-Item -Force $cfgSeed $cfgTarget
}

Write-Host "[4/5] Creating shortcuts and registering application..." -ForegroundColor Yellow
$ws = New-Object -ComObject WScript.Shell
$appTarget = Join-Path $InstallDir "simplevpn-app.exe"
$iconPath = Join-Path $InstallDir "app.ico"

$startMenuDir = Join-Path ([Environment]::GetFolderPath("CommonPrograms")) "simpleVPN"
New-Item -ItemType Directory -Force -Path $startMenuDir | Out-Null
$smLink = $ws.CreateShortcut((Join-Path $startMenuDir "simpleVPN.lnk"))
$smLink.TargetPath = $appTarget
$smLink.WorkingDirectory = $InstallDir
$smLink.IconLocation = $iconPath
$smLink.Save()

$uninstLink = $ws.CreateShortcut((Join-Path $startMenuDir "Uninstall simpleVPN.lnk"))
$uninstLink.TargetPath = "powershell.exe"
$uninstLink.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $InstallDir 'uninstall.ps1')`""
$uninstLink.WorkingDirectory = $InstallDir
$uninstLink.IconLocation = $iconPath
$uninstLink.Save()

if (-not $NoDesktopShortcut) {
    $deskLink = $ws.CreateShortcut((Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "simpleVPN.lnk"))
    $deskLink.TargetPath = $appTarget
    $deskLink.WorkingDirectory = $InstallDir
    $deskLink.IconLocation = $iconPath
    $deskLink.Save()
}

if (-not $NoPath) {
    $machinePath = [Environment]::GetEnvironmentVariable("Path", "Machine")
    $segments = @($machinePath -split ';' | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    if (-not ($segments | Where-Object { $_.TrimEnd('\') -ieq $InstallDir.TrimEnd('\') })) {
        $nextPath = (($segments + $InstallDir) -join ';')
        [Environment]::SetEnvironmentVariable("Path", $nextPath, "Machine")
    }
}

Write-Host "[5/5] Writing Windows Uninstall registry metadata..." -ForegroundColor Yellow
$verFile = Join-Path $InstallDir "VERSION"
$verInfo = if (Test-Path $verFile) { (Get-Content -Raw $verFile).Trim() } else { "1.0.0" }
if ([string]::IsNullOrWhiteSpace($verInfo)) { $verInfo = "1.0.0" }
$regPath = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\simpleVPN"
New-Item -Path $regPath -Force | Out-Null
Set-ItemProperty -Path $regPath -Name "DisplayName" -Value "simpleVPN (Pure-ASCII TUI VPN)"
Set-ItemProperty -Path $regPath -Name "DisplayVersion" -Value $verInfo
Set-ItemProperty -Path $regPath -Name "Publisher" -Value "simpleVPN"
Set-ItemProperty -Path $regPath -Name "InstallLocation" -Value $InstallDir
Set-ItemProperty -Path $regPath -Name "DisplayIcon" -Value $iconPath
Set-ItemProperty -Path $regPath -Name "UninstallString" -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $InstallDir 'uninstall.ps1')`""
Set-ItemProperty -Path $regPath -Name "NoModify" -Value 1 -Type DWord
Set-ItemProperty -Path $regPath -Name "NoRepair" -Value 1 -Type DWord

Write-Host ""
Write-Host "[+] simpleVPN installed successfully to $InstallDir" -ForegroundColor Green
Write-Host "    Open any Terminal and type 'vpn' (or 'simplevpn-app') to launch." -ForegroundColor Green
if (-not $Silent) {
    Write-Host ""
    pause
}
