# Instala o PineShot em C:\Program Files\PineShot (pede elevação de administrador).
# Uso:  powershell -ExecutionPolicy Bypass -File installer\install.ps1 [-Exe caminho\PineShot.exe] [-Uninstall] [-NoStartup]
param(
    [string]$Exe,
    [switch]$Uninstall,
    [switch]$NoStartup
)
$ErrorActionPreference = 'Stop'

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    if ($Exe) { $argList += @('-Exe', "`"$((Resolve-Path $Exe).Path)`"") }
    if ($Uninstall) { $argList += '-Uninstall' }
    if ($NoStartup) { $argList += '-NoStartup' }
    Start-Process powershell.exe -Verb RunAs -ArgumentList $argList -Wait
    exit
}

$dest = Join-Path $env:ProgramFiles 'PineShot'
$target = Join-Path $dest 'PineShot.exe'
$menu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\PineShot.lnk'
$uninstKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PineShot'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

Get-Process PineShot -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300

if ($Uninstall) {
    Remove-Item $menu -ErrorAction SilentlyContinue
    Remove-Item $uninstKey -Recurse -ErrorAction SilentlyContinue
    Remove-ItemProperty $runKey -Name PineShot -ErrorAction SilentlyContinue
    Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host 'PineShot removido. (Configurações e histórico em %APPDATA%\PineShot foram mantidos.)'
    exit
}

if (-not $Exe) {
    $candidates = @(
        (Join-Path $PSScriptRoot 'PineShot.exe'),
        (Join-Path $env:LOCALAPPDATA 'PineShot-build\release\PineShot.exe')
    )
    $Exe = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $Exe -or -not (Test-Path $Exe)) { throw 'PineShot.exe não encontrado. Rode "cargo build --release" ou informe -Exe.' }

New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $Exe $target -Force
Copy-Item $PSCommandPath (Join-Path $dest 'install.ps1') -Force

$sh = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
$sh.TargetPath = $target
$sh.WorkingDirectory = $dest
$sh.Description = 'PineShot — Pinheiro Soluções'
$sh.Save()

$version = (Get-Item $target).VersionInfo.ProductVersion
New-Item $uninstKey -Force | Out-Null
$props = @{
    DisplayName     = 'PineShot'
    DisplayVersion  = "$version"
    Publisher       = 'Pinheiro Soluções'
    InstallLocation = $dest
    DisplayIcon     = $target
    UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$dest\install.ps1`" -Uninstall"
}
foreach ($k in $props.Keys) { Set-ItemProperty $uninstKey -Name $k -Value $props[$k] }
Set-ItemProperty $uninstKey -Name NoModify -Value 1 -Type DWord
Set-ItemProperty $uninstKey -Name NoRepair -Value 1 -Type DWord

if (-not $NoStartup) {
    Set-ItemProperty $runKey -Name PineShot -Value "`"$target`" --silent"
}

Write-Host "PineShot instalado em $dest"
# Abre sem privilégios de administrador (via Explorer).
Start-Process explorer.exe "`"$target`""
