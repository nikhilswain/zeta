# Prepends the per-user Rust toolchain to PATH for this PowerShell session.
#
# By default the app uses its real state in %LOCALAPPDATA%\zed. Pass -Sandbox to
# point it at the repo-local sandbox instead, which keeps throwaway test data
# away from your real settings.
#
# Nothing is installed, nothing is elevated, and no machine-wide setting is
# touched: PATH changes live only as long as this window.
#
#   . .\tools\env.ps1             (dot-source it so the variables stick)
#   . .\tools\env.ps1 -Sandbox    (throwaway state)

param([switch]$Sandbox)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$cargo = Join-Path $cargoBin 'cargo.exe'

if (-not (Test-Path $cargo)) {
    throw "cargo not found at $cargo. Install the per-user toolchain first (see README)."
}

$binutils = Join-Path $env:USERPROFILE 'tools\winlibs-mingw64\binutils-only'
if (-not (Test-Path (Join-Path $binutils 'dlltool.exe'))) {
    throw "GNU dlltool not found in $binutils. See README, Environment (WinLibs + tools\binutils-only.ps1)."
}

$env:PATH = "$binutils;$cargoBin;$env:PATH"
$sandboxDir = Join-Path $root '.sandbox'
New-Item -ItemType Directory -Force -Path $sandboxDir | Out-Null

if ($Sandbox) {
    $env:ZETA_DATA_DIR = $sandboxDir
    Write-Host "state:   $sandboxDir (sandbox)"
} else {
    Remove-Item Env:ZETA_DATA_DIR -ErrorAction SilentlyContinue
    Write-Host "state:   $env:LOCALAPPDATA\Zeta (real)"
}

Write-Host "cargo:   $(& $cargo --version)"
Write-Host "rustc:   $(& (Join-Path $cargoBin 'rustc.exe') -V)"
Write-Host "try:     cargo xtask all"
