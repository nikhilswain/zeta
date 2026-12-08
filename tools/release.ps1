# Builds the files for a release into dist\: the setup file, a zip of it and
# their SHA-256 sums. It publishes nothing; the last lines say how.
#   powershell -File tools\release.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:USERPROFILE\tools\winlibs-mingw64\binutils-only;$env:PATH"

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"$').Matches[0].Groups[1].Value
$notes = Join-Path $root 'release-notes.md'
if (-not (Select-String -Path $notes -Pattern "^## $([regex]::Escape($version))$" -Quiet)) {
    throw "release-notes.md has no section for $version"
}

cargo xtask dist
if ($LASTEXITCODE -ne 0) { throw 'cargo xtask dist failed' }

$dist = Join-Path $root 'dist'
$setup = Join-Path $dist 'Zeta-Setup.exe'
$zip = Join-Path $dist "Zeta-$version-windows-x64.zip"
$sums = Join-Path $dist 'SHA256SUMS.txt'
$body = Join-Path $dist 'release-body.md'

Remove-Item $zip -ErrorAction SilentlyContinue
Compress-Archive -Path $setup -DestinationPath $zip
Get-FileHash $setup, $zip -Algorithm SHA256 |
    ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path -Leaf $_.Path)" } |
    Set-Content $sums -Encoding ascii

# This version's part of the release notes, without its heading.
$lines = Get-Content $notes -Encoding UTF8
$start = [array]::IndexOf($lines, "## $version") + 1
$rest = $lines[$start..($lines.Count - 1)]
$next = 0
while ($next -lt $rest.Count -and $rest[$next] -notmatch '^## ') { $next++ }
# Written this way so the file starts with no byte-order mark.
[IO.File]::WriteAllText($body, ($rest[0..($next - 1)] -join "`n").Trim() + "`n")

Get-ChildItem $setup, $zip, $sums | ForEach-Object { '{0,-36} {1,8:N1} MB' -f $_.Name, ($_.Length / 1MB) }
''
'To publish (after pushing main):'
"  gh release create v$version dist\Zeta-Setup.exe dist\Zeta-$version-windows-x64.zip dist\SHA256SUMS.txt --title `"Zeta $version`" --notes-file dist\release-body.md"
