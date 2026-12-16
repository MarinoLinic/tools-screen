param(
    [Parameter(Mandatory=$true)][string]$Work,
    [Parameter(Mandatory=$true)][ValidateSet('microphone','system','both')][string]$Mode,
    [Parameter(Mandatory=$true)][int]$Owner,
    [double]$Duration = 0
)
$ErrorActionPreference = 'Stop'
try {
    Add-Type -Path (Join-Path $PSScriptRoot 'wasapi_capture.cs')
    [ScreenAudio.Capture]::Run($Work, $Mode, $Owner, $Duration)
    exit 0
} catch {
    $_ | Out-String | Set-Content -LiteralPath (Join-Path $Work 'error.txt') -Encoding utf8
    exit 1
}
