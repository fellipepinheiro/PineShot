# Gera dist\PineShot-<versão>-x64.msi com o WiX 5.
# Uso: powershell -ExecutionPolicy Bypass -File installer\build-msi.ps1 [-SkipBuild]
# O WiX é procurado no PATH (wix.exe) ou em %LOCALAPPDATA%\PineShot-tools (pacote NuGet "wix" 5.0.2 extraído).
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'

$repo = Split-Path $PSScriptRoot -Parent
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $env:LOCALAPPDATA 'PineShot-build' }
$version = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

if (-not $SkipBuild) {
    $env:CARGO_TARGET_DIR = $target
    Push-Location $repo
    try { cargo build --release; if ($LASTEXITCODE) { throw 'cargo build falhou' } } finally { Pop-Location }
}
$exe = Join-Path $target 'release\PineShot.exe'
if (-not (Test-Path $exe)) { throw "Não encontrei $exe" }

$tools = Join-Path $env:LOCALAPPDATA 'PineShot-tools'
$wixCmd = Get-Command wix -ErrorAction SilentlyContinue
if ($wixCmd) {
    $wix = @($wixCmd.Source)
} else {
    $dll = Get-ChildItem (Join-Path $tools 'wix\tools') -Recurse -Filter wix.dll -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $dll) { throw 'WiX 5 não encontrado (instale "wix" ou extraia o pacote NuGet em %LOCALAPPDATA%\PineShot-tools\wix).' }
    $env:DOTNET_ROLL_FORWARD = 'Major'
    $wix = @('dotnet', $dll.FullName)
}
$util = Get-ChildItem (Join-Path $tools 'wixtoolset.util.wixext') -Recurse -Filter WixToolset.Util.wixext.dll -ErrorAction SilentlyContinue | Select-Object -First 1
$utilExt = if ($util) { $util.FullName } else { 'WixToolset.Util.wixext' }

$dist = Join-Path $repo 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$out = Join-Path $dist "PineShot-$version-x64.msi"

$cmd = $wix[0]
$wixArgs = @($wix | Select-Object -Skip 1) + @(
    'build', (Join-Path $PSScriptRoot 'PineShot.wxs'),
    '-arch', 'x64',
    '-ext', $utilExt,
    '-d', "Version=$version",
    '-d', "ExePath=$exe",
    '-d', "RepoDir=$repo",
    '-o', $out
)
& $cmd @wixArgs
if ($LASTEXITCODE) { throw 'wix build falhou' }
Get-Item $out | Select-Object FullName, Length
