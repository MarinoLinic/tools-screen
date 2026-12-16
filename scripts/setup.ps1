param([switch]$NoPath)
$ErrorActionPreference = 'Stop'
$screenRoot = Split-Path -Parent $PSScriptRoot
& py -3.12 -X utf8 (Join-Path $screenRoot 'screen_tools.py') doctor --print-json
if ($LASTEXITCODE) { throw 'Missing prerequisites; see doctor result.' }
if (!$NoPath) {
    $screenBin = Join-Path $screenRoot 'bin'
    $screenOldPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $screenParts = @($screenOldPath -split ';' | Where-Object { $_ })
    if ($screenBin.TrimEnd('\') -notin @($screenParts | ForEach-Object { $_.TrimEnd('\') })) {
        $screenSetup = Join-Path $screenRoot '.setup'
        New-Item -ItemType Directory -Path $screenSetup -Force | Out-Null
        @{path=$screenOldPath} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $screenSetup ('path-before-' + (Get-Date -Format yyyyMMdd-HHmmss) + '.json')) -Encoding utf8
        [Environment]::SetEnvironmentVariable('Path', (($screenParts + $screenBin) -join ';'), 'User')
    }
}
Write-Host 'Ready. Use bin\screen.cmd now, or screen in a new terminal.'
