#Requires -Version 5.1
[CmdletBinding()]
param([string]$Installer = (Join-Path (Split-Path $PSScriptRoot -Parent) 'install.ps1'))

$ErrorActionPreference = 'Stop'
. $Installer
$script:checks = 0

function Assert-True([bool]$Condition, [string]$Label) {
    if (-not $Condition) { throw "Assertion failed: $Label" }
    $script:checks++
}

function Assert-Fails([scriptblock]$Action, [string]$Label) {
    $failed = $false
    try { & $Action | Out-Null } catch { $failed = $true }
    Assert-True $failed $Label
}

function New-FixtureZip([string]$Path, [string[]]$Names, [string]$Content = 'MZfixture') {
    $zip = [IO.Compression.ZipFile]::Open($Path, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in $Names) {
            $stream = $zip.CreateEntry($name).Open()
            try {
                $bytes = [Text.Encoding]::UTF8.GetBytes($Content)
                $stream.Write($bytes, 0, $bytes.Length)
            } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
}

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('nightowl-installer-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($scratch) | Out-Null
try {
    Assert-True ((Get-NightOwlReleaseBase 'v0.1.0') -ceq 'https://github.com/BeruCrypt02/NightOwl/releases/download/v0.1.0/') 'Pinned HTTPS repository'
    foreach ($invalid in @('latest', 'v1.2', 'v01.2.3', 'V1.2.3', 'v1.2.3-beta', 'v1.2.3/evil', "v1.2.3`n", 'https://evil.invalid/v1.2.3')) {
        Assert-Fails { Get-NightOwlReleaseBase $invalid } "Reject version $invalid"
    }
    Assert-Fails { Install-NightOwl '../bad' } 'Invalid installation version fails before filesystem/network work'
    $zip = Join-Path $scratch 'valid.zip'
    New-FixtureZip $zip @('nightowl.exe', 'LICENSE', 'README.md', 'tools/Compare-Captures.ps1')
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
    $manifest = "$hash  nightowl-windows-x86_64.zip`r`n"
    Assert-True ((Get-NightOwlArchiveHash $manifest) -ceq $hash) 'Exact archive checksum'
    Assert-True ((Get-NightOwlArchiveHash "$hash *nightowl-windows-x86_64.zip") -ceq $hash) 'Binary checksum marker'
    Test-NightOwlArchiveHash $zip $manifest
    $script:checks++
    foreach ($bad in @('', "$hash  other.zip", "$hash  ./nightowl-windows-x86_64.zip", "bad  nightowl-windows-x86_64.zip", "$manifest$manifest", "$manifest$hash  NIGHTOWL-WINDOWS-X86_64.ZIP", "$hash  nightowl-windows-x86_64.zip.extra")) {
        Assert-Fails { Get-NightOwlArchiveHash $bad } 'Reject missing/malformed/duplicate/non-exact checksum'
    }
    Assert-Fails { Test-NightOwlArchiveHash $zip (('0' * 64) + '  nightowl-windows-x86_64.zip') } 'Reject incorrect digest'
    $exe = Join-Path $scratch 'nightowl.exe'
    Export-NightOwlExecutable $zip $exe
    Assert-True ([IO.File]::ReadAllText($exe) -ceq 'MZfixture') 'Extract known executable only'
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $scratch 'LICENSE'))) 'Do not extract archive companions'
    Assert-Fails { Export-NightOwlExecutable $zip $exe } 'Refuse overwrite'
    Assert-True ([IO.File]::ReadAllText($exe) -ceq 'MZfixture') 'Preserve existing executable'
    $index = 0
    foreach ($names in @(@('../nightowl.exe'), @('nightowl.exe', '../escape'), @('nightowl.exe', 'nightowl.exe'), @('NightOwl.exe'), @('README.md'), @('nightowl.exe', 'payload.dll'), @('nightowl.exe', 'tools/../escape'), @('nightowl.exe', 'docs/private.md'))) {
        $badZip = Join-Path $scratch "bad-$index.zip"
        $badOutput = Join-Path $scratch "bad-$index.exe"
        New-FixtureZip $badZip $names
        Assert-Fails { Export-NightOwlExecutable $badZip $badOutput } 'Reject unsafe/unknown/duplicate/missing or private-document ZIP entries'
        Assert-True (-not (Test-Path -LiteralPath $badOutput)) 'No output from rejected archive'
        $index++
    }
    $badZip = Join-Path $scratch 'not-pe.zip'
    New-FixtureZip $badZip @('nightowl.exe') 'not an executable'
    Assert-Fails { Export-NightOwlExecutable $badZip (Join-Path $scratch 'not-pe.exe') } 'Reject missing executable MZ header'
    $linkZip = Join-Path $scratch 'link.zip'
    $archive = [IO.Compression.ZipFile]::Open($linkZip, [IO.Compression.ZipArchiveMode]::Create)
    try {
        $entry = $archive.CreateEntry('nightowl.exe')
        $entry.ExternalAttributes = -1610612736
    } finally { $archive.Dispose() }
    Assert-Fails { Export-NightOwlExecutable $linkZip (Join-Path $scratch 'link.exe') } 'Reject symbolic link entry'
    $cleanupOutput = Join-Path $scratch 'cleanup.exe'
    function Get-Item {
        param([string]$LiteralPath)
        throw 'Injected post-copy metadata failure'
    }
    try {
        Assert-Fails { Export-NightOwlExecutable $zip $cleanupOutput } 'Propagate post-copy failure'
        Assert-True (-not (Test-Path -LiteralPath $cleanupOutput)) 'Clean up newly created output on failure'
    } finally { Remove-Item Function:\Get-Item }
    Write-Host "Installer checks passed: $script:checks ($($PSVersionTable.PSVersion))"
} finally { Remove-Item -LiteralPath $scratch -Recurse -Force }
