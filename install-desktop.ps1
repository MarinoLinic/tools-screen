param(
    [switch]$SkipBuild,
    [switch]$NoDesktopShortcut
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
    Publish-File $source $exe
} catch [System.IO.IOException] {
    throw "Could not replace Shutterpane. Close any running Shutterpane window and retry setup. $($_.Exception.Message)"
}

[IO.File]::WriteAllText((Join-Path $installDir 'repo_path.txt'), $PSScriptRoot, [Text.UTF8Encoding]::new($false))

$shell = New-Object -ComObject WScript.Shell
function Write-Shortcut([string]$file) {
    $parent = Split-Path -Parent $file
    if ($parent) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    $shortcut = $shell.CreateShortcut($file)
    $shortcut.TargetPath = $exe
    $shortcut.Arguments = ''
    $shortcut.WorkingDirectory = $installDir
    $shortcut.IconLocation = "$exe,0"
    $shortcut.Description = 'Shutterpane screenshots, markup, and screen recording'
    $shortcut.Save()
}

Write-Shortcut (Join-Path $PSScriptRoot 'Shutterpane.lnk')
Write-Shortcut (Join-Path ([Environment]::GetFolderPath('Programs')) 'Shutterpane.lnk')
if (-not $NoDesktopShortcut) {
    Write-Shortcut (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Shutterpane.lnk')
}

Write-Output "Installed Shutterpane: $exe"
