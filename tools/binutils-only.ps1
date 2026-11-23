# Copies only GNU dlltool, as and windres (and the DLLs they load) out of a WinLibs
# MinGW-w64 unpack, so builds get them without putting the full MinGW gcc/ld on
# PATH (that would replace Rust's self-contained linker).
#
#   .\tools\binutils-only.ps1 [-Root $env:USERPROFILE\tools\winlibs-mingw64]

param([string]$Root = (Join-Path $env:USERPROFILE 'tools\winlibs-mingw64'))

$ErrorActionPreference = 'Stop'

$bin = Join-Path $Root 'mingw64\bin'
if (-not (Test-Path (Join-Path $bin 'dlltool.exe'))) {
    throw "No WinLibs unpack at $Root (expected mingw64\bin\dlltool.exe). See README, Environment."
}

$out = Join-Path $Root 'binutils-only'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$files = 'dlltool.exe', 'as.exe', 'windres.exe', 'libintl-8.dll', 'zlib1.dll', 'libzstd.dll',
    'libwinpthread-1.dll', 'libiconv-2.dll'
foreach ($file in $files) {
    Copy-Item -Force (Join-Path $bin $file) $out
}
Write-Host "binutils-only: $out"
