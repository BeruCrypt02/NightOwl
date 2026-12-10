#Requires -Version 5.1
[CmdletBinding()]
param([string]$Version = 'v0.1.0')

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-NightOwlReleaseBase([string]$ReleaseVersion) {
    if ($ReleaseVersion -cnotmatch '\Av(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\z') {
        throw 'Version must be a stable tag such as v0.1.0; latest and arbitrary URLs are not accepted.'
    }
    $uri = [Uri]("https://github.com/BeruCrypt02/NightOwl/releases/download/$ReleaseVersion/")
    if ($uri.Scheme -cne 'https' -or $uri.Host -cne 'github.com' -or
        $uri.Port -ne 443 -or $uri.UserInfo -ne '' -or
        $uri.AbsolutePath -cne "/BeruCrypt02/NightOwl/releases/download/$ReleaseVersion/") {
        throw 'Release URL is outside the NightOwl HTTPS allowlist.'
    }
    return $uri.AbsoluteUri
}

function Get-NightOwlArchiveHash([string]$Manifest) {
    $archiveHash = $null
    $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($line in ($Manifest -split '\r?\n')) {
        if ($line -eq '') { continue }
        if ($line -cnotmatch '\A([a-fA-F0-9]{64}) [ *]([a-zA-Z0-9][a-zA-Z0-9._-]*)\z') {
            throw 'Malformed SHA256SUMS line.'
        }
        $hash = $Matches[1]
        $name = $Matches[2]
        if (-not $names.Add($name)) { throw 'Duplicate checksum filename.' }
        if ($name -ceq 'nightowl-windows-x86_64.zip') { $archiveHash = $hash }
    }
    if ($null -eq $archiveHash) { throw 'SHA256SUMS must contain exactly nightowl-windows-x86_64.zip.' }
    return $archiveHash
}

function Test-NightOwlArchiveHash([string]$ArchivePath, [string]$Manifest) {
    $expected = Get-NightOwlArchiveHash $Manifest
    $actual = (Get-FileHash -LiteralPath $ArchivePath -Algorithm SHA256).Hash
    if (-not $actual.Equals($expected, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Release archive SHA-256 mismatch; nothing will be installed.'
    }
}

function Export-NightOwlExecutable([string]$ArchivePath, [string]$Destination) {
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($ArchivePath)
    $created = $false
    try {
        $allowed = @('nightowl.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.md', 'README.md',
            'tools/', 'tools/Compare-Captures.ps1')
        $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        $executable = $null
        $total = [long]0
        if ($zip.Entries.Count -gt $allowed.Count) { throw 'Unexpected archive entry count.' }
        foreach ($entry in $zip.Entries) {
            if ($allowed -cnotcontains $entry.FullName -or -not $seen.Add($entry.FullName)) {
                throw "Unexpected or duplicate archive path: $($entry.FullName)"
            }
            $kind = ($entry.ExternalAttributes -shr 16) -band 0xF000
            if ($kind -notin @(0, 0x8000, 0x4000) -or ($entry.ExternalAttributes -band 0x400) -ne 0) {
                throw 'Archive links and special files are not supported.'
            }
            $total += $entry.Length
            if ($entry.Length -gt 128MB -or $total -gt 160MB) { throw 'Archive exceeds size limits.' }
            if ($entry.FullName -ceq 'nightowl.exe') {
                if ($entry.Length -lt 2 -or $kind -eq 0x4000) { throw 'Invalid executable entry.' }
                $executable = $entry
            }
        }
        if ($null -eq $executable) { throw 'Archive is missing root nightowl.exe.' }
        $inputStream = $executable.Open()
        try {
            if ($inputStream.ReadByte() -ne 0x4D -or $inputStream.ReadByte() -ne 0x5A) {
                throw 'Executable is missing its MZ header.'
            }
        } finally { $inputStream.Dispose() }
        $inputStream = $executable.Open()
        try {
            $outputStream = [IO.File]::Open($Destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
            $created = $true
            try { $inputStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
        } finally { $inputStream.Dispose() }
        if ((Get-Item -LiteralPath $Destination).Length -ne $executable.Length) {
            throw 'Extracted executable length does not match the archive.'
        }
    } catch {
        if ($created) { [IO.File]::Delete($Destination) }
        throw
    } finally { $zip.Dispose() }
}

function Install-NightOwl([string]$ReleaseVersion) {
    $releaseBase = Get-NightOwlReleaseBase $ReleaseVersion
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or
        -not [Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
        throw 'Use 64-bit PowerShell on x64 Windows.'
    }
    $local = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    if ([string]::IsNullOrWhiteSpace($local) -or -not [IO.Path]::IsPathRooted($local)) {
        throw 'LocalApplicationData is unavailable.'
    }
    $root = Join-Path $local 'NightOwl'
    $bin = Join-Path $root 'bin'
    foreach ($directory in @($root, $bin)) {
        if (Test-Path -LiteralPath $directory) {
            $item = Get-Item -LiteralPath $directory -Force
            if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "Installation directory must be a regular directory: $directory"
            }
        }
    }
    $destination = Join-Path $bin 'nightowl.exe'
    if (Test-Path -LiteralPath $destination) {
        throw 'nightowl.exe already exists. Close NightOwl, restore outstanding changes with that version, then move only bin\nightowl.exe aside before reinstalling. Keep all recovery files.'
    }
    $temporary = Join-Path ([IO.Path]::GetTempPath()) ('nightowl-install-' + [Guid]::NewGuid().ToString('N'))
    $previousTls = [Net.ServicePointManager]::SecurityProtocol
    try {
        [IO.Directory]::CreateDirectory($temporary) | Out-Null
        [Net.ServicePointManager]::SecurityProtocol = $previousTls -bor [Net.SecurityProtocolType]::Tls12
        $archivePath = Join-Path $temporary 'nightowl-windows-x86_64.zip'
        $manifestPath = Join-Path $temporary 'SHA256SUMS'
        Invoke-WebRequest -Uri ($releaseBase + 'nightowl-windows-x86_64.zip') -OutFile $archivePath -UseBasicParsing -TimeoutSec 120
        Invoke-WebRequest -Uri ($releaseBase + 'SHA256SUMS') -OutFile $manifestPath -UseBasicParsing -TimeoutSec 60
        if ((Get-Item -LiteralPath $manifestPath).Length -gt 64KB) { throw 'Checksum manifest is too large.' }
        Test-NightOwlArchiveHash $archivePath ([IO.File]::ReadAllText($manifestPath))
        [IO.Directory]::CreateDirectory($bin) | Out-Null
        Export-NightOwlExecutable $archivePath $destination
        Write-Host "Installed NightOwl $ReleaseVersion to $destination"
        Write-Host 'No tuning was applied. Recovery files were left untouched. Launch it yourself when ready.'
    } finally {
        [Net.ServicePointManager]::SecurityProtocol = $previousTls
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Recurse -Force }
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    try { Install-NightOwl $Version } catch { Write-Error $_; exit 1 }
}
