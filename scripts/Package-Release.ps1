#Requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$Executable,
    [string]$OutputDirectory = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
. (Join-Path $project 'install.ps1') -Version $Version
Get-NightOwlReleaseBase $Version | Out-Null
$metadataText = & cargo metadata --locked --offline --no-deps --format-version 1 --manifest-path (Join-Path $project 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$metadata = ($metadataText -join "`n") | ConvertFrom-Json
$package = @($metadata.packages | Where-Object name -eq 'nightowl')
if ($package.Count -ne 1 -or "v$($package[0].version)" -cne $Version) {
    throw 'Tag differs from Cargo package version'
}
$inputFile = Get-Item -LiteralPath $Executable
if ($inputFile.PSProvider.Name -ne 'FileSystem' -or $inputFile.PSIsContainer) {
    throw 'Executable must be a file.'
}
$output = [IO.Path]::GetFullPath($OutputDirectory)
$assetNames = @('nightowl-windows-x86_64.zip', 'SHA256SUMS', 'install.ps1', 'install.cmd')
foreach ($name in $assetNames) {
    if (Test-Path -LiteralPath (Join-Path $output $name)) {
        throw "Release asset already exists: $name"
    }
}
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Directory]::CreateDirectory($output) | Out-Null
$temporary = Join-Path $output ('.nightowl-package-' + [Guid]::NewGuid().ToString('N'))
$created = [Collections.Generic.List[string]]::new()
try {
    $stage = Join-Path $temporary 'stage'
    $assets = Join-Path $temporary 'assets'
    [IO.Directory]::CreateDirectory((Join-Path $stage 'tools')) | Out-Null
    [IO.Directory]::CreateDirectory($assets) | Out-Null
    Copy-Item -LiteralPath $inputFile.FullName -Destination (Join-Path $stage 'nightowl.exe')
    foreach ($name in @('LICENSE', 'THIRD-PARTY-NOTICES.md', 'README.md', 'tools/Compare-Captures.ps1')) {
        Copy-Item -LiteralPath (Join-Path $project $name) -Destination (Join-Path $stage $name)
    }
    $archivePath = Join-Path $assets 'nightowl-windows-x86_64.zip'
    $zip = [IO.Compression.ZipFile]::Open($archivePath, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in @('nightowl.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.md', 'README.md', 'tools/Compare-Captures.ps1')) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zip, (Join-Path $stage $name), $name, [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $zip.Dispose() }
    $checkedExecutable = Join-Path $temporary 'checked.exe'
    Export-NightOwlExecutable $archivePath $checkedExecutable
    if ((Get-FileHash -LiteralPath $checkedExecutable -Algorithm SHA256).Hash -cne
        (Get-FileHash -LiteralPath $inputFile.FullName -Algorithm SHA256).Hash) {
        throw 'Packaged executable differs from its input.'
    }
    foreach ($name in @('install.ps1', 'install.cmd')) {
        Copy-Item -LiteralPath (Join-Path $project $name) -Destination (Join-Path $assets $name)
    }
    $lines = foreach ($name in @('nightowl-windows-x86_64.zip', 'install.ps1', 'install.cmd')) {
        $hash = (Get-FileHash -LiteralPath (Join-Path $assets $name) -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $name"
    }
    $manifestPath = Join-Path $assets 'SHA256SUMS'
    [IO.File]::WriteAllText($manifestPath, (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
    Test-NightOwlArchiveHash $archivePath ([IO.File]::ReadAllText($manifestPath))
    foreach ($name in $assetNames) {
        $destination = Join-Path $output $name
        [IO.File]::Move((Join-Path $assets $name), $destination)
        $created.Add($destination)
    }
    Write-Host "Packaged NightOwl $Version in $output"
} catch {
    foreach ($path in $created) { Remove-Item -LiteralPath $path -Force }
    throw
} finally {
    if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Recurse -Force }
}
