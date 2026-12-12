#Requires -Version 5.1
& {
    Set-StrictMode -Version Latest
    $ErrorActionPreference = 'Stop'
    $version = 'v0.1.3'
    $releaseBase = "https://github.com/BeruCrypt02/NightOwl/releases/download/$version/"
    $temporary = Join-Path ([IO.Path]::GetTempPath()) ('nightowl-launch-' + [Guid]::NewGuid().ToString('N'))
    $previousTls = [Net.ServicePointManager]::SecurityProtocol
    try {
        [IO.Directory]::CreateDirectory($temporary) | Out-Null
        [Net.ServicePointManager]::SecurityProtocol = $previousTls -bor [Net.SecurityProtocolType]::Tls12
        $installer = Join-Path $temporary 'install.ps1'
        $manifest = Join-Path $temporary 'SHA256SUMS'
        Invoke-WebRequest -Uri ($releaseBase + 'install.ps1') -OutFile $installer -UseBasicParsing -TimeoutSec 60
        Invoke-WebRequest -Uri ($releaseBase + 'SHA256SUMS') -OutFile $manifest -UseBasicParsing -TimeoutSec 60
        if ((Get-Item -LiteralPath $manifest).Length -gt 64KB) { throw 'Release checksum manifest is too large.' }
        $expected = $null
        $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($line in ([IO.File]::ReadAllText($manifest) -split '\r?\n')) {
            if ($line -eq '') { continue }
            if ($line -cnotmatch '\A([a-fA-F0-9]{64}) [ *]([a-zA-Z0-9][a-zA-Z0-9._-]*)\z') {
                throw 'Malformed release checksum line.'
            }
            if (-not $names.Add($Matches[2])) { throw 'Duplicate release checksum filename.' }
            if ($Matches[2] -ceq 'install.ps1') { $expected = $Matches[1] }
        }
        if ($null -eq $expected) { throw 'Release checksum manifest is missing install.ps1.' }
        $actual = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
        if (-not $actual.Equals($expected, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Installer SHA-256 mismatch; nothing will be executed.'
        }
        & ([scriptblock]::Create([IO.File]::ReadAllText($installer))) -Version $version -Launch -Upgrade
    } finally {
        [Net.ServicePointManager]::SecurityProtocol = $previousTls
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Recurse -Force }
    }
}
