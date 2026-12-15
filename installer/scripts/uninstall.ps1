param(
    [string]$InstallDir = (Join-Path $env:ProgramFiles "simpleVPN"),
    [switch]$PurgeData,
    [switch]$Silent
)

$ErrorActionPreference = "Stop"

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = New-Object Security.Principal.WindowsPrincipal($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-InstallDir", "`"$InstallDir`"")
    if ($PurgeData) { $argList += "-PurgeData" }
    if ($Silent) { $argList += "-Silent" }
    Start-Process powershell -Verb RunAs -ArgumentList $argList | Out-Null
    exit 0
}

Write-Host "==========================================================" -ForegroundColor Yellow
Write-Host "  simpleVPN Windows Uninstaller" -ForegroundColor Yellow
Write-Host "==========================================================" -ForegroundColor Yellow

foreach ($procName in @("simplevpn-app", "vpn", "simplevpn-service")) {
    Get-Process -Name $procName -ErrorAction SilentlyContinue | ForEach-Object {
        try { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue } catch {}
    }
}
Start-Sleep -Milliseconds 600

# Remove Machine PATH entry
$machinePath = [Environment]::GetEnvironmentVariable("Path", "Machine")
$segments = @($machinePath -split ';' | Where-Object {
    -not [string]::IsNullOrWhiteSpace($_) -and ($_.TrimEnd('\') -ine $InstallDir.TrimEnd('\'))
})
[Environment]::SetEnvironmentVariable("Path", ($segments -join ';'), "Machine")

# Remove shortcuts
$startMenuDir = Join-Path ([Environment]::GetFolderPath("CommonPrograms")) "simpleVPN"
if (Test-Path $startMenuDir) {
    Remove-Item -Recurse -Force $startMenuDir -ErrorAction SilentlyContinue
}
$deskLink = Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "simpleVPN.lnk"
if (Test-Path $deskLink) {
    Remove-Item -Force $deskLink -ErrorAction SilentlyContinue
}

# Remove Uninstall registry key
$regPath = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\simpleVPN"
if (Test-Path $regPath) {
    Remove-Item -Recurse -Force $regPath -ErrorAction SilentlyContinue
}

if ($PurgeData) {
    $cfgDir = Join-Path $env:ProgramData "simpleVPN"
    if (Test-Path $cfgDir) {
        Remove-Item -Recurse -Force $cfgDir -ErrorAction SilentlyContinue
    }
}

if (Test-Path $InstallDir) {
    $escapedDir = $InstallDir.Replace('"', '""')
    Start-Process -FilePath "cmd.exe" -ArgumentList "/c ping -n 2 127.0.0.1 >nul & rd /s /q `"$escapedDir`"" -WindowStyle Hidden
}

Write-Host "[+] simpleVPN uninstalled cleanly." -ForegroundColor Green
if (-not $Silent) {
    Write-Host ""
    pause
}
