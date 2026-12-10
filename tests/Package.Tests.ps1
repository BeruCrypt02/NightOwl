#Requires -Version 5.1
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$project = Split-Path $PSScriptRoot -Parent
$packageScript = Join-Path $project 'scripts/Package-Release.ps1'
. (Join-Path $project 'install.ps1')
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$metadataText = & cargo metadata --locked --offline --no-deps --format-version 1 --manifest-path (Join-Path $project 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$metadata = ($metadataText -join "`n") | ConvertFrom-Json
$package = @($metadata.packages | Where-Object name -eq 'nightowl')
if ($package.Count -ne 1) { throw 'Expected one NightOwl package' }
$version = "v$($package[0].version)"
$script:checks = 0

function Assert-True([bool]$Condition, [string]$Label) {
    if (-not $Condition) { throw "Assertion failed: $Label" }
    $script:checks++
}

function Assert-Fails([scriptblock]$Action, [string]$ExpectedMessage) {
    $message = $null
    try { & $Action | Out-Null } catch { $message = $_.Exception.Message }
    Assert-True ($null -ne $message -and $message.Contains($ExpectedMessage)) "Expected rejection: $ExpectedMessage"
}

$scratch = Join-Path ([IO.Path]::GetTempPath()) ('nightowl-package-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($scratch) | Out-Null
try {
    $executable = Join-Path $scratch 'fixture.exe'
    [IO.File]::WriteAllText($executable, 'MZpackage-fixture-only')
    $output = Join-Path $scratch 'release'
    & $packageScript -Version $version -Executable $executable -OutputDirectory $output
    $assets = @('SHA256SUMS', 'install.cmd', 'install.ps1', 'nightowl-windows-x86_64.zip')
    $actual = @(Get-ChildItem -LiteralPath $output | ForEach-Object Name | Sort-Object)
    Assert-True (($actual -join '|') -ceq (($assets | Sort-Object) -join '|')) 'Only release assets are produced'
    $archivePath = Join-Path $output 'nightowl-windows-x86_64.zip'
    $zip = [IO.Compression.ZipFile]::OpenRead($archivePath)
    try {
        $expected = @('LICENSE', 'README.md', 'THIRD-PARTY-NOTICES.md', 'nightowl.exe', 'tools/Compare-Captures.ps1')
        $entries = @($zip.Entries | Where-Object { -not $_.FullName.EndsWith('/') } | ForEach-Object FullName | Sort-Object)
        Assert-True (($entries -join '|') -ceq (($expected | Sort-Object) -join '|')) 'ZIP contains only the five public release files'
        Assert-True (@($zip.Entries | Where-Object { $_.FullName.StartsWith('docs/', [StringComparison]::OrdinalIgnoreCase) }).Count -eq 0) 'ZIP excludes private documentation'
    } finally { $zip.Dispose() }
    $manifest = [IO.File]::ReadAllText((Join-Path $output 'SHA256SUMS'))
    Test-NightOwlArchiveHash $archivePath $manifest
    $script:checks++
    $lines = @($manifest -split '\r?\n' | Where-Object { $_ -ne '' })
    Assert-True ($lines.Count -eq 3) 'Checksum manifest covers archive and both installers'
    foreach ($line in $lines) {
        $parts = $line -split '  ', 2
        $hash = (Get-FileHash -LiteralPath (Join-Path $output $parts[1]) -Algorithm SHA256).Hash
        Assert-True ($hash -ieq $parts[0]) "Checksum matches $($parts[1])"
    }
    $extracted = Join-Path $scratch 'extracted.exe'
    Export-NightOwlExecutable $archivePath $extracted
    Assert-True ((Get-FileHash -LiteralPath $extracted).Hash -ceq (Get-FileHash -LiteralPath $executable).Hash) 'Packaged executable matches its input without execution'
    $originalManifest = $manifest
    Assert-Fails { & $packageScript -Version $version -Executable $executable -OutputDirectory $output } 'already exists'
    Assert-True ([IO.File]::ReadAllText((Join-Path $output 'SHA256SUMS')) -ceq $originalManifest) 'Existing release assets remain unchanged'
    $rejectedOutput = Join-Path $scratch 'rejected'
    $wrongVersion = if ($version -ceq 'v999.0.0') { 'v998.0.0' } else { 'v999.0.0' }
    Assert-Fails { & $packageScript -Version $wrongVersion -Executable $executable -OutputDirectory $rejectedOutput } 'Tag differs from Cargo package version'
    Assert-True (-not (Test-Path -LiteralPath $rejectedOutput)) 'Version mismatch creates no output directory'
    Assert-Fails { & $packageScript -Version 'latest' -Executable $executable -OutputDirectory $rejectedOutput } 'Version must be a stable tag'
    Assert-Fails { & $packageScript -Version $version -Executable (Join-Path $scratch 'missing.exe') -OutputDirectory $rejectedOutput } 'missing.exe'
    Assert-True (-not (Test-Path -LiteralPath $rejectedOutput)) 'Missing input creates no output directory'
    $invalidExecutable = Join-Path $scratch 'invalid.exe'
    [IO.File]::WriteAllText($invalidExecutable, 'invalid')
    Assert-Fails { & $packageScript -Version $version -Executable $invalidExecutable -OutputDirectory $rejectedOutput } 'MZ header'
    Assert-True (@(Get-ChildItem -LiteralPath $rejectedOutput -Force).Count -eq 0) 'Failed packaging removes staged files and partial assets'
    Write-Host "Package checks passed: $script:checks ($($PSVersionTable.PSVersion)); synthetic executable was not run."
} finally { Remove-Item -LiteralPath $scratch -Recurse -Force }
