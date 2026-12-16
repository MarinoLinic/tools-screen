param(
    [switch]$SkipBuild,
    [switch]$NoDesktopShortcut,
    [switch]$NoStartup,
    [switch]$NoLaunchTray,
    [switch]$ClaimPrintScreen
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'This installer is for Windows.' }

$previousTarget = $env:CARGO_TARGET_DIR
$previousPath = $env:PATH
Push-Location -LiteralPath $PSScriptRoot
try {
    $target = if ($previousTarget) {
        [IO.Path]::GetFullPath($previousTarget)
    } else {
        Join-Path $env:LOCALAPPDATA 'Shutterpane\cargo-target'
    }
    if (-not $SkipBuild) {
        $cargo = Get-Command cargo.exe -ErrorAction SilentlyContinue
        $cargoExe = if ($cargo) { $cargo.Source } else {
            Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
        }
        if (-not (Test-Path -LiteralPath $cargoExe -PathType Leaf)) {
            throw 'Install Rust with rustup before running desktop setup.'
        }
        $env:CARGO_TARGET_DIR = $target
        $mingw = Join-Path $env:SystemDrive 'msys64\mingw64\bin'
        if (-not (Get-Command gcc.exe -ErrorAction SilentlyContinue) -and
            (Test-Path -LiteralPath (Join-Path $mingw 'gcc.exe') -PathType Leaf)) {
            $env:PATH = "$mingw;$env:PATH"
        }
        & $cargoExe build --locked --release
        if ($LASTEXITCODE -ne 0) { throw 'Shutterpane build failed. Any installed copy was preserved.' }
    }
} finally {
    Pop-Location
    $env:PATH = $previousPath
    $env:CARGO_TARGET_DIR = $previousTarget
}

$source = Join-Path $target 'release\shutterpane.exe'
if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
    throw 'The release executable is missing. Run install-desktop.ps1 without -SkipBuild.'
}

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Shutterpane'
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
$exe = Join-Path $installDir 'Shutterpane.exe'

# Gracefully close an active tray resident so the executable can be upgraded cleanly.
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class InstallerWin32 {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowW(IntPtr lpClassName, string lpWindowName);
    [DllImport("user32.dll")]
    public static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
}
"@
$trayHwnd = [InstallerWin32]::FindWindowW([IntPtr]::Zero, 'Shutterpane Tray')
if ($trayHwnd -ne [IntPtr]::Zero) {
    [void][InstallerWin32]::PostMessageW($trayHwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    $deadline = [DateTime]::UtcNow.AddMilliseconds(1500)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ([InstallerWin32]::FindWindowW([IntPtr]::Zero, 'Shutterpane Tray') -eq [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 100
    }
}
foreach ($app in (Get-Process Shutterpane -ErrorAction SilentlyContinue)) {
    if ($app.Path -eq $exe -and -not $app.WaitForExit(2000)) {
        throw 'Finish any recording and close Shutterpane windows before updating. The installed app was preserved.'
    }
}

function Publish-File([string]$path, [string]$destination) {
    $staged = "$destination.$([guid]::NewGuid().ToString('N')).new"
    Copy-Item -LiteralPath $path -Destination $staged
    if (Test-Path -LiteralPath $destination -PathType Leaf) {
        [IO.File]::Replace($staged, $destination, [NullString]::Value)
    } else {
        [IO.File]::Move($staged, $destination)
    }
}

try {
    $icon = Join-Path $installDir 'Shutterpane.ico'
    Publish-File (Join-Path $PSScriptRoot 'screen-tools.ico') $icon
    Publish-File $source $exe
} catch [System.IO.IOException] {
    throw "Could not replace Shutterpane. Close any running Shutterpane window and retry setup. $($_.Exception.Message)"
}

[IO.File]::WriteAllText((Join-Path $installDir 'repo_path.txt'), $PSScriptRoot, [Text.UTF8Encoding]::new($false))

$shell = New-Object -ComObject WScript.Shell
function Write-Shortcut([string]$file, [string]$arguments = '') {
    $parent = Split-Path -Parent $file
    if ($parent) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    $shortcut = $shell.CreateShortcut($file)
    $shortcut.TargetPath = $exe
    $shortcut.Arguments = $arguments
    $shortcut.WorkingDirectory = $installDir
    $shortcut.IconLocation = "$icon,0"
    $shortcut.Description = 'Shutterpane screenshots, markup, and screen recording'
    $shortcut.Save()
}

Write-Shortcut (Join-Path $PSScriptRoot 'Shutterpane.lnk')
Write-Shortcut (Join-Path ([Environment]::GetFolderPath('Programs')) 'Shutterpane.lnk')
if (-not $NoDesktopShortcut) {
    Write-Shortcut (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Shutterpane.lnk')
}
if (-not $NoStartup) {
    Write-Shortcut (Join-Path ([Environment]::GetFolderPath('Startup')) 'Shutterpane.lnk') '--tray'
}
if ($ClaimPrintScreen) {
    $kbPath = 'HKCU:\Control Panel\Keyboard'
    if (Test-Path -LiteralPath $kbPath) {
        Set-ItemProperty -Path $kbPath -Name 'PrintScreenKeyForSnippingEnabled' -Value 0 -Type DWord -Force
    }
}
if (-not $NoLaunchTray) {
    Start-Process -FilePath $exe -ArgumentList '--tray' -WorkingDirectory $installDir
}

Write-Output "Installed Shutterpane: $exe"
