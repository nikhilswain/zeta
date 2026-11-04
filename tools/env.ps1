# Prepends the per-user Rust toolchain to PATH for this PowerShell session and
# points the app's state at the repo-local sandbox.
#
# Nothing is installed, nothing is elevated, and no machine-wide setting is
# touched: PATH changes live only as long as this window.
#
#   . .\tools\env.ps1        (dot-source it so the variables stick)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$cargo = Join-Path $cargoBin 'cargo.exe'

if (-not (Test-Path $cargo)) {
    throw "cargo not found at $cargo. Install the per-user toolchain first (see README)."
}

$env:PATH = "$cargoBin;$env:PATH"
$sandbox = Join-Path $root '.sandbox'
New-Item -ItemType Directory -Force -Path $sandbox | Out-Null
$env:ZED_DATA_DIR = $sandbox

Write-Host "cargo:   $(& $cargo --version)"
Write-Host "rustc:   $(& (Join-Path $cargoBin 'rustc.exe') -V)"
Write-Host "sandbox: $sandbox"
Write-Host "try:     cargo xtask all"
