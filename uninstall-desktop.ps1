param(
    [switch]$RemoveSettings
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'This uninstaller is for Windows.' }

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Shutterpane'
$exe = Join-Path $installDir 'Shutterpane.exe'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class UninstallerWin32 {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowW(IntPtr lpClassName, string lpWindowName);
    [DllImport("user32.dll")]
    public static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
}
"@
$trayHwnd = [UninstallerWin32]::FindWindowW([IntPtr]::Zero, 'Shutterpane Tray')
if ($trayHwnd -ne [IntPtr]::Zero) {
    [void][UninstallerWin32]::PostMessageW($trayHwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    $deadline = [DateTime]::UtcNow.AddMilliseconds(1500)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ([UninstallerWin32]::FindWindowW([IntPtr]::Zero, 'Shutterpane Tray') -eq [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 100
    }
}

Get-Process Shutterpane -ErrorAction SilentlyContinue |
    Where-Object { -not $_.Path -or $_.Path -like "$installDir\*" } |
    Stop-Process -Force -ErrorAction SilentlyContinue

$shortcuts = @(
    (Join-Path $PSScriptRoot 'Shutterpane.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Shutterpane.lnk'),
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Shutterpane.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Startup')) 'Shutterpane.lnk')
)
foreach ($shortcut in $shortcuts) {
    Remove-Item -LiteralPath $shortcut -Force -ErrorAction SilentlyContinue
}

if (Test-Path -LiteralPath $installDir) {
    Remove-Item -LiteralPath $installDir -Recurse -Force
}
if ($RemoveSettings) {
    $settingsDir = Join-Path $env:LOCALAPPDATA 'Shutterpane'
    if (Test-Path -LiteralPath $settingsDir) {
        Remove-Item -LiteralPath $settingsDir -Recurse -Force
    }
}

Write-Output "Uninstalled Shutterpane from $installDir"
