# Run Refresh once to build a private preview and create the launchers in build\.
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('Preview', 'Stable', 'Refresh', 'Status')]
    [string]$Mode = 'Status',
    [switch]$Shortcut
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$folder = Join-Path $root '.sandbox\preview'
$preview = Join-Path $folder 'zeta-preview.exe'
$links = Join-Path $root 'build'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Zeta'
$installed = Get-ItemPropertyValue -LiteralPath $registry -Name InstallLocation -ErrorAction SilentlyContinue
if (!$installed) { $installed = Join-Path $env:LOCALAPPDATA 'Programs\Zeta' }
$stable = Join-Path $installed 'zeta.exe'

function Get-ZetaProcess {
    $running = @(Get-Process -Name 'zeta','zeta-preview' -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq [Diagnostics.Process]::GetCurrentProcess().SessionId })
    if ($running.Count -gt 1 -or ($running.Count -and $running[0].Path -notin @($stable, $preview))) {
        throw 'Another Zeta build is running. Quit it from its tray menu before switching.'
    }
    if ($running.Count) { $running[0] }
}

function New-ZetaShortcuts {
    [IO.Directory]::CreateDirectory($links) | Out-Null
    $shell = New-Object -ComObject WScript.Shell
    $hostPath = (Get-Command pwsh.exe -ErrorAction SilentlyContinue).Source
    if (!$hostPath) { $hostPath = (Get-Process -Id $PID).Path }
    foreach ($action in 'Preview','Stable','Refresh') {
        $name = if ($action -eq 'Refresh') { 'Refresh Preview' } else { "Zeta $action" }
        $link = $shell.CreateShortcut((Join-Path $links "$name.lnk"))
        $link.TargetPath = $hostPath
        $link.WorkingDirectory = $root
        $link.IconLocation = if ($action -eq 'Stable') { "$stable,0" } else { "$preview,0" }
        $style = if ($action -eq 'Refresh') { 'Normal' } else { 'Hidden' }
        $link.Arguments = "-NoProfile -WindowStyle $style -File ""$PSCommandPath"" $action -Shortcut"
        $link.Save()
    }
}

function Build-ZetaPreview {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:USERPROFILE\tools\winlibs-mingw64\binutils-only;$env:PATH"
    $outDir = Join-Path $root 'target'
    Push-Location $root
    try {
        cargo build --locked --release --package zeta --target-dir $outDir
        if ($LASTEXITCODE) { throw 'Build failed. The current Zeta is unchanged.' }
        $staging = Join-Path $folder 'staging'
        [IO.Directory]::CreateDirectory($staging) | Out-Null
        $next = Join-Path $staging 'zeta-preview.exe'
        Copy-Item -LiteralPath (Join-Path $outDir 'release\zeta.exe') -Destination $next -Force
        $check = Start-Process -FilePath $next -ArgumentList '--selftest' -WindowStyle Hidden -PassThru -Wait
        if ($check.ExitCode) { throw 'Preview self-test failed. The current Zeta is unchanged.' }
    } finally {
        Pop-Location
    }
}

function Confirm-ZetaCanClose {
    if (!('ZetaSwitch.Windows' -as [type])) {
        Add-Type -Namespace ZetaSwitch -Name Windows -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
public static extern System.IntPtr FindWindow(System.IntPtr className, string title);
'@
    }
    foreach ($title in 'Zeta recording','Zeta screenshot') {
        if ([ZetaSwitch.Windows]::FindWindow([IntPtr]::Zero, $title) -ne [IntPtr]::Zero) {
            throw 'Finish your recording or screenshot before switching builds.'
        }
    }
}

function Start-ZetaCopy([string]$Path) {
    $app = Start-Process -FilePath $Path -ArgumentList '--ui' -WorkingDirectory (Split-Path -Parent $Path) -PassThru
    if ($app.WaitForExit(1500) -and ($app.ExitCode -or (Get-ZetaProcess).Path -ne $Path)) {
        throw "Zeta could not open $Path."
    }
}

function Switch-ZetaCopy {
    $target = if ($Mode -eq 'Stable') { $stable } else { $preview }
    if ($Mode -eq 'Refresh') {
        Build-ZetaPreview
    } elseif (!(Test-Path -LiteralPath $target -PathType Leaf)) {
        throw "Missing $target. Run Refresh for Preview or install the public release for Stable."
    }
    if ($target -eq $preview) {
        [IO.Directory]::CreateDirectory((Join-Path $folder 'PreviewData')) | Out-Null
    }

    $running = Get-ZetaProcess
    $original = $running.Path
    $backup = Join-Path $folder 'previous.exe.bak'
    $replaced = $false
    if ($running -and ($original -ne $target -or $Mode -eq 'Refresh')) {
        Confirm-ZetaCanClose
        $quit = Start-Process -FilePath $running.Path -ArgumentList '--quit' -WindowStyle Hidden -PassThru -Wait
        if ($quit.ExitCode -or !$running.WaitForExit(10000)) {
            throw 'Zeta is still busy. Quit it from the tray when ready and try again.'
        }
    }
    try {
        if ($Mode -eq 'Refresh') {
            $next = Join-Path $folder 'staging\zeta-preview.exe'
            if (Test-Path -LiteralPath $preview) {
                [IO.File]::Replace($next, $preview, $backup)
                $replaced = $true
            } else {
                [IO.File]::Move($next, $preview)
            }
            New-ZetaShortcuts
        }
        Start-ZetaCopy $target
    } catch {
        if (!(Get-ZetaProcess)) {
            if ($replaced) { [IO.File]::Replace($backup, $preview, (Join-Path $folder 'failed.exe.bak')) }
            if ($original) { Start-ZetaCopy $original }
        }
        throw
    }
}

try {
    if ($Mode -eq 'Status') {
        [pscustomobject]@{
            Running = (Get-ZetaProcess).Path
            Stable = $stable
            Preview = $preview
            Built = (Get-Item -LiteralPath $preview -ErrorAction SilentlyContinue).LastWriteTime
        }
        return
    }

    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $oldPath, $data, $legacy = $env:PATH, $env:ZETA_DATA_DIR, $env:ZED_DATA_DIR
    $lock = [IO.File]::Open((Join-Path $folder 'switch.lock'), 'OpenOrCreate', 'Write', 'None')
    try {
        # The installed app must ignore any inherited development overrides.
        Remove-Item Env:ZETA_DATA_DIR, Env:ZED_DATA_DIR -ErrorAction SilentlyContinue
        Switch-ZetaCopy
    } finally {
        $env:PATH, $env:ZETA_DATA_DIR, $env:ZED_DATA_DIR = $oldPath, $data, $legacy
        $lock.Dispose()
    }
} catch {
    if (!$Shortcut) { throw }
    (New-Object -ComObject WScript.Shell).Popup($_.Exception.Message, 0, 'Zeta builds', 16) | Out-Null
    exit 1
}
