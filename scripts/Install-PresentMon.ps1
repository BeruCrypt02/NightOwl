#Requires -Version 5.1
[CmdletBinding()]
param([string]$InstallDirectory = '', [switch]$VerifyOnly)

$ErrorActionPreference = 'Stop'

function Test-NightOwlPresentMonHash {
    param([string]$Path)
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'PresentMon must be a regular file, not a directory or link.'
    }
    $expected = '809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a'
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ine $expected) {
        throw "PresentMon SHA256 verification failed: $Path. Remove this file manually and enable the overlay again."
    }
}

function Install-NightOwlPresentMon {
    param([string]$InstallDirectory, [switch]$VerifyOnly)
    if (-not $InstallDirectory) {
        if (-not $env:LOCALAPPDATA) { throw 'LOCALAPPDATA is not available.' }
        $InstallDirectory = Join-Path $env:LOCALAPPDATA 'NightOwl/tools/PresentMon/2.6.1'
    }
    $InstallDirectory = [IO.Path]::GetFullPath($InstallDirectory)
    [IO.Directory]::CreateDirectory($InstallDirectory) | Out-Null
    $executable = Join-Path $InstallDirectory 'PresentMon-2.6.1-x64.exe'
    $lock = [IO.File]::Open((Join-Path $InstallDirectory 'install.lock'), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try {
        if (Test-Path -LiteralPath $executable) {
            Test-NightOwlPresentMonHash $executable
            return $executable
        }
        if ($VerifyOnly) { throw 'PresentMon is not installed. Enable FPS capture first to prepare the verified dependency.' }
        $download = Join-Path $InstallDirectory ([Guid]::NewGuid().ToString('N') + '.download')
        $previousTls = [Net.ServicePointManager]::SecurityProtocol
        try {
            [Net.ServicePointManager]::SecurityProtocol = $previousTls -bor [Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -Uri 'https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe' -OutFile $download -UseBasicParsing -TimeoutSec 30
            Test-NightOwlPresentMonHash $download
            [IO.File]::Move($download, $executable)
            return $executable
        } finally {
            [Net.ServicePointManager]::SecurityProtocol = $previousTls
            if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download -Force }
        }
    } finally { $lock.Dispose() }
}

if ($MyInvocation.InvocationName -ne '.') {
    Install-NightOwlPresentMon -InstallDirectory $InstallDirectory -VerifyOnly:$VerifyOnly
}
