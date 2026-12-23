# Daily builds update the installed app. A blank profile exists only on request.
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('Status', 'Local', 'UpdateLocal', 'Preview', 'Package')]
    [string]$Mode = 'Status'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Zeta'
$folder = Get-ItemPropertyValue -LiteralPath $registry -Name InstallLocation
$local = Join-Path $folder 'zeta.exe'
$build = Join-Path $root 'target\release\zeta.exe'
$package = Join-Path $root 'dist\Zeta-Setup.exe'
if (!(Test-Path -LiteralPath $local -PathType Leaf)) { throw 'Install Zeta first.' }

function Get-ZetaProcess {
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $running = @(Get-Process -Name 'zeta','zeta-preview' -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $session })
    if ($running.Count -gt 1) { throw 'More than one Zeta process is running. Try again shortly.' }
    if ($running.Count) { $running[0] }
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

function Start-LocalZeta {
    $app = Start-Process -FilePath $local -WorkingDirectory $folder -ArgumentList '--ui' -PassThru
    if ($app.WaitForExit(1500) -and ($app.ExitCode -or (Get-ZetaProcess).Path -ne $local)) {
        throw 'The installed Zeta failed to start.'
    }
}

function Update-LocalZeta {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:USERPROFILE\tools\winlibs-mingw64\binutils-only;$env:PATH"
    Push-Location $root
    try {
        cargo build --locked --release --package zeta --target-dir (Join-Path $root 'target')
        if ($LASTEXITCODE) { throw 'Build failed. The installation is unchanged.' }
    } finally {
        Pop-Location
    }
    $env:ZETA_DATA_DIR = Join-Path $root '.sandbox\selftest'
    try {
        $test = Start-Process -FilePath $build -ArgumentList '--selftest' -WindowStyle Hidden -PassThru -Wait
    } finally {
        Remove-Item Env:ZETA_DATA_DIR -ErrorAction SilentlyContinue
    }
    if ($test.ExitCode) { throw 'Self-test failed. The installation is unchanged.' }
    if ((Get-FileHash -LiteralPath $build).Hash -eq (Get-FileHash -LiteralPath $local).Hash) {
        if (!(Get-ZetaProcess)) { Start-LocalZeta }
        return
    }
    Assert-LocalZeta
    Confirm-ZetaCanClose
    $setup = Start-Process -FilePath $build -ArgumentList '--install','--quiet' -WindowStyle Hidden -PassThru
    $setup.WaitForExit()
    if ($setup.ExitCode -or (Get-FileHash -LiteralPath $build).Hash -ne (Get-FileHash -LiteralPath $local).Hash) {
        throw 'Zeta could not update the installed copy.'
    }
}

function Assert-LocalZeta {
    $running = Get-ZetaProcess
    if ($running -and $running.Path -ne $local) {
        throw 'Quit the test copy from its tray menu first.'
    }
}

function Start-FreshZeta([string]$Source) {
    if (!(Test-Path -LiteralPath $Source -PathType Leaf)) { throw "Missing build at $Source" }
    $running = Get-ZetaProcess
    if ($running) { Confirm-ZetaCanClose }
    $testFolder = Join-Path $root ('.sandbox\checks\' + [guid]::NewGuid().ToString('N'))
    $testExe = Join-Path $testFolder 'zeta.exe'
    [IO.Directory]::CreateDirectory((Join-Path $testFolder 'Data')) | Out-Null
    [IO.File]::Copy($Source, $testExe)
    try {
        if ($running) {
            $quit = Start-Process -FilePath $local -ArgumentList '--quit' -WindowStyle Hidden -PassThru -Wait
            if ($quit.ExitCode -or !$running.WaitForExit(10000)) { throw 'Zeta is still busy.' }
        }
        Write-Host "Fresh profile in $testFolder\Data. Quit from the tray to return to your installation."
        $app = Start-Process -FilePath $testExe -WorkingDirectory $testFolder -ArgumentList '--ui' -PassThru
        $app.WaitForExit()
        if ($app.ExitCode) { throw "The test build exited with code $($app.ExitCode)." }
    } finally {
        if ($running -and !(Get-ZetaProcess)) { Start-LocalZeta }
        Remove-Item -LiteralPath $testExe
    }
}

if ($Mode -eq 'Status') {
    $hash = (Get-FileHash -LiteralPath $local).Hash
    [pscustomobject]@{
        Running = (Get-ZetaProcess).Path
        Installed = $local
        MatchesLocalBuild = (Test-Path -LiteralPath $build) -and (Get-FileHash -LiteralPath $build).Hash -eq $hash
        MatchesPackage = (Test-Path -LiteralPath $package) -and (Get-FileHash -LiteralPath $package).Hash -eq $hash
    }
    return
}

$oldPath, $data, $legacy = $env:PATH, $env:ZETA_DATA_DIR, $env:ZED_DATA_DIR
$lockPath = Join-Path $root '.sandbox\switch.lock'
[IO.Directory]::CreateDirectory((Split-Path -Parent $lockPath)) | Out-Null
$lock = [IO.File]::Open($lockPath, 'OpenOrCreate', 'Write', 'None')
try {
    Remove-Item Env:ZETA_DATA_DIR, Env:ZED_DATA_DIR -ErrorAction SilentlyContinue
    Assert-LocalZeta
    switch ($Mode) {
        'Local'       { Start-LocalZeta }
        'UpdateLocal' { Update-LocalZeta }
        'Preview'     { Start-FreshZeta $local }
        'Package'     { Start-FreshZeta $package }
    }
} finally {
    $env:PATH, $env:ZETA_DATA_DIR, $env:ZED_DATA_DIR = $oldPath, $data, $legacy
    $lock.Dispose()
}
