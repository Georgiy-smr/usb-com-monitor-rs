param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Archive
)

$ErrorActionPreference = 'Stop'
$expectedHash = '87A7EDF9BBBCF07B5F4373D9A192A6770D2FF3ADD7AA1E276E82E38582CCB622'
if ((Get-FileHash -LiteralPath $Installer).Hash -ne $expectedHash) {
    throw 'Unexpected USBPcap installer SHA-256'
}

$repo = Split-Path -Parent $PSScriptRoot
$release = Join-Path $repo 'target/release'
$tempRoot = (Get-Item -LiteralPath $env:TEMP).FullName
$staging = (New-Item -ItemType Directory -Path (Join-Path $tempRoot ([guid]::NewGuid()))).FullName
try {
    $tools = (New-Item -ItemType Directory -Path (Join-Path $staging 'tools')).FullName
    Copy-Item -LiteralPath (Join-Path $release 'usb-com-monitor-window.exe') -Destination (Join-Path $staging 'usb-com-monitor-rs.exe')
    Copy-Item -LiteralPath (Join-Path $release 'usb-com-monitor-rs.exe') -Destination (Join-Path $tools 'usb-com-monitor-cli.exe')
    Copy-Item -LiteralPath (Join-Path $repo 'README.md') -Destination $staging
    Copy-Item -LiteralPath $Installer -Destination (Join-Path $staging 'USBPcapSetup-1.5.4.0.exe')
    Compress-Archive -Path (Join-Path $staging '*') -DestinationPath $Archive
} finally {
    if ((Split-Path -Parent $staging) -eq $tempRoot) {
        Remove-Item -LiteralPath $staging -Recurse
    }
}
