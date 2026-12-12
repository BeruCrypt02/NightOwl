[CmdletBinding()]
param(
    [ValidateSet('Check', 'Stage', 'Install')][string]$Mode = 'Check',
    [string]$Version = $env:NIGHTOWL_UPDATE_VERSION,
    [string]$Digest = $env:NIGHTOWL_UPDATE_DIGEST,
    [long]$Size = 0,
    [string]$Destination = $env:NIGHTOWL_UPDATE_DESTINATION,
    [string]$StageDirectory = $env:NIGHTOWL_UPDATE_STAGE,
    [int]$ParentId = 0,
    [string]$ExpectedCurrentHash = $env:NIGHTOWL_UPDATE_CURRENT_HASH
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

function Assert-UpdatePlatform {
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or
        -not [Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -cne 'AMD64') {
        throw 'x64 Windows PowerShell is required.'
    }
}

function Get-UpdateReleaseBase([string]$Tag) {
    if ($Tag -cnotmatch '\Av(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\z') {
        throw 'Stable vMAJOR.MINOR.PATCH is required.'
    }
    return "https://github.com/BeruCrypt02/NightOwl/releases/download/$Tag/"
}

function Assert-UpdatePath([string]$Path) {
    if ([string]::IsNullOrWhiteSpace($Path) -or -not [IO.Path]::IsPathRooted($Path) -or
        $Path -cne [IO.Path]::GetFullPath($Path) -or $Path.IndexOfAny([char[]]@("`r", "`n", [char]0)) -ge 0) {
        throw 'Canonical path required.'
    }
    if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT -and
        ($Path -cnotmatch '\A[A-Za-z]:\\' -or $Path.Substring(2).Contains(':') -or
        @($Path.Substring(3).Split('\') | Where-Object { $_.EndsWith('.') -or $_.EndsWith(' ') }).Count -gt 0)) {
        throw 'Unsupported Windows path.'
    }
    $current = $Path
    while ($current) {
        $item = Get-Item -LiteralPath $current -Force -ErrorAction SilentlyContinue
        if ($null -ne $item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Linked path.'
        }
        $current = [IO.Path]::GetDirectoryName($current)
    }
}

function Copy-UpdateBounded($InputStream, $OutputStream, [long]$Limit, [DateTime]$Deadline) {
    $buffer = New-Object byte[] 32768
    $total = [long]0
    while ($true) {
        $remaining = [int][Math]::Min([int]::MaxValue, ($Deadline - [DateTime]::UtcNow).TotalMilliseconds)
        if ($remaining -le 0) { throw 'Update download timed out.' }
        if ($InputStream.CanTimeout) { $InputStream.ReadTimeout = $remaining }
        $count = $InputStream.Read($buffer, 0, [int][Math]::Min($buffer.Length, $Limit - $total + 1))
        if ($count -eq 0) { break }
        $total += $count
        if ($total -gt $Limit) { throw 'Response exceeds size limit.' }
        $OutputStream.Write($buffer, 0, $count)
    }
}

function Receive-UpdateResponse([string]$Uri, $OutputStream, [long]$Limit, [int]$TimeoutSec) {
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSec)
    $previousTls = [Net.ServicePointManager]::SecurityProtocol
    try {
        [Net.ServicePointManager]::SecurityProtocol = $previousTls -bor [Net.SecurityProtocolType]::Tls12
        for ($redirect = 0; $redirect -le 5; $redirect++) {
            $url = [Uri]$Uri
            if ($url.Scheme -cne 'https' -or $url.Port -ne 443 -or $url.UserInfo -ne '' -or
                $url.Host -cnotin @('api.github.com', 'github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com')) {
                throw 'Unofficial update transport host.'
            }
            $request = [Net.HttpWebRequest]::Create($url)
            $request.AllowAutoRedirect = $false
            $request.UserAgent = 'NightOwl-Updater/0.1.3'
            $request.Accept = 'application/vnd.github+json'
            $remaining = [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds
            if ($remaining -le 0) { throw 'Update download timed out.' }
            $request.Timeout = $remaining
            $request.ReadWriteTimeout = $remaining
            $response = $null
            try {
                $response = $request.GetResponse()
                $status = [int]$response.StatusCode
                if ($status -in @(301, 302, 303, 307, 308)) {
                    if ($url.Host -ceq 'api.github.com' -or $redirect -eq 5) { throw 'Unexpected update redirect.' }
                    $Uri = ([Uri]::new($url, $response.Headers['Location'])).AbsoluteUri
                    continue
                }
                if ($status -ne 200 -or $response.ContentLength -gt $Limit) { throw 'Invalid or oversized update response.' }
                $stream = $response.GetResponseStream()
                try { Copy-UpdateBounded $stream $OutputStream $Limit $deadline }
                finally { $stream.Dispose() }
                return
            } finally {
                if ($null -ne $response) { $response.Dispose() }
                $request.Abort()
            }
        }
    } finally { [Net.ServicePointManager]::SecurityProtocol = $previousTls }
}

function Receive-UpdateFile([string]$Uri, [string]$Path, [long]$Limit, [int]$TimeoutSec) {
    $file = [IO.File]::Open($Path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try { Receive-UpdateResponse $Uri $file $Limit $TimeoutSec }
    finally { $file.Dispose() }
}

function Get-UpdateArchiveHash([string]$Manifest) {
    if ([Text.Encoding]::UTF8.GetByteCount($Manifest) -gt 64KB) { throw 'Checksum manifest exceeds 64 KiB.' }
    $hash = $null
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($line in ($Manifest -split '\r?\n')) {
        if ($line -ceq '') { continue }
        if ($line -cnotmatch '\A([a-fA-F0-9]{64}) [ *]([a-zA-Z0-9][a-zA-Z0-9._-]*)\z') { throw 'Malformed checksum manifest.' }
        if (-not $seen.Add($Matches[2])) { throw 'Duplicate checksum filename.' }
        if ($Matches[2] -ceq 'nightowl-windows-x86_64.zip') { $hash = $Matches[1] }
    }
    if ($null -eq $hash) { throw 'Missing ZIP checksum.' }
    return $hash
}

function Export-UpdateExecutable([string]$ArchivePath, [string]$Path) {
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($ArchivePath)
    $created = $false
    try {
        $allowed = @('nightowl.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.md', 'README.md', 'tools/',
            'tools/Compare-Captures.ps1', 'scripts/', 'scripts/Install-PresentMon.ps1', 'assets/',
            'assets/owl-small-0.txt', 'assets/owl-small-1.txt', 'assets/owl-small-2.txt', 'assets/owl-small-3.txt',
            'assets/owl-wide-0.txt', 'assets/owl-wide-1.txt', 'assets/owl-wide-2.txt', 'assets/owl-wide-3.txt', 'assets/terminal-preview.svg')
        $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        $executable = $null
        $total = [long]0
        if ($zip.Entries.Count -gt $allowed.Count) { throw 'ZIP entry limit.' }
        foreach ($entry in $zip.Entries) {
            if ($allowed -cnotcontains $entry.FullName -or -not $seen.Add($entry.FullName)) { throw 'Unexpected ZIP path.' }
            $kind = ($entry.ExternalAttributes -shr 16) -band 0xF000
            if ($kind -notin @(0, 0x8000, 0x4000) -or ($entry.ExternalAttributes -band 0x400) -ne 0) { throw 'ZIP links are forbidden.' }
            $total += $entry.Length
            if ($entry.Length -gt 128MB -or $total -gt 160MB) { throw 'Archive exceeds extraction limits.' }
            if ($entry.FullName -ceq 'nightowl.exe') {
                if ($entry.Length -lt 256 -or $kind -eq 0x4000) { throw 'Invalid executable entry.' }
                $executable = $entry
            }
        }
        if ($null -eq $executable) { throw 'Missing nightowl.exe.' }
        $inputStream = $executable.Open()
        try {
            $outputStream = [IO.File]::Open($Path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
            $created = $true
            try { Copy-UpdateBounded $inputStream $outputStream $executable.Length ([DateTime]::UtcNow.AddSeconds(30)) }
            finally { $outputStream.Dispose() }
        } finally { $inputStream.Dispose() }
        if ((Get-Item -LiteralPath $Path).Length -ne $executable.Length) { throw 'Extracted length mismatch.' }
        Test-UpdatePe $Path
    } catch {
        if ($created) { [IO.File]::Delete($Path) }
        throw
    } finally { $zip.Dispose() }
}

function Test-UpdatePe([string]$Path) {
    $file = [IO.File]::OpenRead($Path)
    $reader = [IO.BinaryReader]::new($file)
    try {
        if ($file.Length -lt 256 -or $reader.ReadUInt16() -ne 0x5A4D) { throw 'Invalid MZ.' }
        $file.Position = 60
        $offset = $reader.ReadUInt32()
        if ($offset -lt 64 -or $offset -gt $file.Length - 96) { throw 'Invalid PE.' }
        $file.Position = $offset
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected x64 PE.' }
        $file.Position = $offset + 20
        if ($reader.ReadUInt16() -lt 70 -or ($reader.ReadUInt16() -band 0x2002) -ne 2 -or
            $reader.ReadUInt16() -ne 0x20B) { throw 'Expected PE32+ EXE.' }
        $file.Position = $offset + 92
        if ($reader.ReadUInt16() -ne 3) { throw 'Expected console PE.' }
    } finally { $reader.Dispose(); $file.Dispose() }
}

function Format-UpdateDiagnostic([string]$Text, [int]$Limit = 4096) {
    $text = [regex]::Replace($Text, '\x1B(?:\][^\x07\x1B]*(?:\x07|\x1B\\)|\[[0-?]*[ -/]*[@-~])|[\p{Cc}\p{Cf}]', ' ')
    return $text.Substring(0, [Math]::Min($text.Length, $Limit)).Trim()
}

function Invoke-UpdateCommand([string]$Path, [string]$Argument, [int]$TimeoutSec = 10) {
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo.FileName = $Path
    $process.StartInfo.Arguments = $Argument
    $process.StartInfo.UseShellExecute = $false
    $process.StartInfo.CreateNoWindow = $true
    $process.StartInfo.RedirectStandardOutput = $true
    $process.StartInfo.RedirectStandardError = $true
    try {
        if (-not $process.Start()) { throw 'Command did not start.' }
        $out = New-Object char[] 8193
        $err = New-Object char[] 8193
        $output = $process.StandardOutput.ReadBlockAsync($out, 0, $out.Length)
        $errorOutput = $process.StandardError.ReadBlockAsync($err, 0, $err.Length)
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $reason = ''
        while ($true) {
            if (($output.IsCompleted -and $output.Result -gt 8192) -or ($errorOutput.IsCompleted -and $errorOutput.Result -gt 8192)) { $reason = 'Output limit exceeded'; break }
            if ($process.HasExited -and $output.IsCompleted -and $errorOutput.IsCompleted) { break }
            if ($clock.Elapsed.TotalSeconds -ge $TimeoutSec) { $reason = 'Command timed out'; break }
            Start-Sleep -Milliseconds 20
        }
        if ($reason -and -not $process.HasExited) { $process.Kill(); if (-not $process.WaitForExit(2000)) { $reason += '; child did not exit' } }
        $exit = 'unavailable'
        if ($process.HasExited) {
            $exit = $process.ExitCode
            [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($output, $errorOutput), 2000) | Out-Null
        }
        $stdout = if ($output.IsCompleted) { [string]::new($out, 0, $output.Result) } else { '' }
        $stderr = if ($errorOutput.IsCompleted) { [string]::new($err, 0, $errorOutput.Result) } else { '' }
        if ($reason -or $exit -ne 0) {
            $stderr = Format-UpdateDiagnostic $stderr 1536
            $stdout = Format-UpdateDiagnostic $stdout 1536
            throw (Format-UpdateDiagnostic "$reason Exit $exit. stderr: $stderr stdout: $stdout")
        }
        return $stdout
    } finally { $process.Dispose() }
}

function Get-UpdateVersion([string]$Path) {
    Test-UpdatePe $Path
    $text = Invoke-UpdateCommand $Path '--version'
    if ($text -cnotmatch '\ANightOwl ((0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*))\r?\n?\z') { throw 'Invalid NightOwl version.' }
    return 'v' + $Matches[1]
}

function New-UpdateStage([string]$Path) {
    Assert-UpdatePath $Path
    if (-not [IO.Directory]::Exists($Path) -or @(Get-ChildItem -LiteralPath $Path -Force).Count -ne 0) { throw 'StageDirectory must exist and be empty.' }
}

function Test-UpdateStage([string]$Directory, [string]$Hash, [long]$Length) {
    foreach ($name in @('nightowl-windows-x86_64.zip', 'SHA256SUMS', 'nightowl.exe')) { Assert-UpdatePath (Join-Path $Directory $name) }
    $archive = Join-Path $Directory 'nightowl-windows-x86_64.zip'
    $manifest = Join-Path $Directory 'SHA256SUMS'
    if ((Get-Item -LiteralPath $archive).Length -ne $Length -or (Get-Item -LiteralPath $manifest).Length -gt 64KB -or
        (Get-FileHash -LiteralPath $archive).Hash -ine $Hash -or
        (Get-UpdateArchiveHash ([IO.File]::ReadAllText($manifest))) -ine $Hash) { throw 'Reviewed archive mismatch.' }
}

function Wait-UpdateParent([int]$ProcessId, [string]$Path, [string]$Directory) {
    if ($ProcessId -le 0 -or $ProcessId -eq $PID) { throw 'Invalid parent PID.' }
    try { $parent = [Diagnostics.Process]::GetProcessById($ProcessId) }
    catch [ArgumentException] {
        $ready = [IO.File]::Open((Join-Path $Directory 'ready'), [IO.FileMode]::CreateNew)
        $ready.Dispose()
        return
    }
    try {
        if ($parent.MainModule.FileName -ine $Path) {
            throw 'Parent executable mismatch.'
        }
        $ready = [IO.File]::Open((Join-Path $Directory 'ready'), [IO.FileMode]::CreateNew)
        $ready.Dispose()
        if (-not $parent.WaitForExit(30000)) { throw 'Close NightOwl; wait expired.' }
    } finally { $parent.Dispose() }
}

function Open-UpdateLock([string]$Path) {
    Assert-UpdatePath $Path
    $file = [IO.File]::Open($Path, [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try { $file.Lock(0, 1); return $file }
    catch { $file.Dispose(); throw }
}

function Wait-UpdateClosed([string]$Path, [int]$TimeoutSec = 10) {
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSec)
    do {
        $running = $false
        foreach ($process in (Get-Process -Name nightowl -ErrorAction SilentlyContinue)) {
            try {
                try { $processPath = $process.MainModule.FileName } catch { continue }
                if ($processPath -ieq $Path) { $running = $true }
            }
            finally { $process.Dispose() }
        }
        if (-not $running) {
            try {
                $file = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
                $file.Dispose()
                return
            } catch [IO.IOException] {}
        }
        if ([DateTime]::UtcNow -ge $deadline) { throw 'NightOwl is still running or locked; close it and retry.' }
        Start-Sleep -Milliseconds 100
    } while ($true)
}

function Set-UpdateExecutable([string]$Path, [string]$Payload, [string]$Tag, [string]$CurrentHash) {
    Assert-UpdatePath $Path
    if ((Get-FileHash -LiteralPath $Path).Hash -ine $CurrentHash) { throw 'Installed EXE changed.' }
    $oldVersion = Get-UpdateVersion $Path
    $expected = (Get-FileHash -LiteralPath $Payload).Hash
    $bin = [IO.Path]::GetDirectoryName($Path)
    $candidate = Join-Path $bin ('nightowl-update-' + [Guid]::NewGuid().ToString('N') + '.exe')
    $backup = Join-Path $bin ("nightowl-before-$oldVersion-" + [Guid]::NewGuid().ToString('N') + '.exe')
    [IO.File]::Copy($Payload, $candidate, $false)
    try {
        if ((Get-FileHash -LiteralPath $candidate).Hash -ine $expected) { throw 'Copy hash mismatch.' }
        Assert-UpdatePath $Path
        if ((Get-FileHash -LiteralPath $Path).Hash -ine $CurrentHash) { throw 'Installed EXE changed.' }
        Wait-UpdateClosed $Path
        [IO.File]::Replace($candidate, $Path, $backup)
        if ((Get-FileHash -LiteralPath $Path).Hash -ine $expected -or (Get-UpdateVersion $Path) -cne $Tag) {
            throw 'Installed update verification failed.'
        }
        return $backup
    } catch {
        $failure = $_
        Assert-UpdatePath $Path
        Assert-UpdatePath $backup
        if ([IO.File]::Exists($backup)) {
            if ((Get-FileHash -LiteralPath $backup).Hash -ine $CurrentHash) {
                throw "Backup hash mismatch: $backup. Retained: $Path; $candidate"
            }
            $rollback = Join-Path $bin ('nightowl-rollback-' + [Guid]::NewGuid().ToString('N') + '.exe')
            $failed = Join-Path $bin ('nightowl-failed-' + [Guid]::NewGuid().ToString('N') + '.exe')
            try {
                [IO.File]::Copy($backup, $rollback, $false)
                if ((Get-FileHash -LiteralPath $rollback).Hash -ine $CurrentHash) { throw 'Rollback copy hash mismatch.' }
                if (Test-Path -LiteralPath $Path) {
                    [IO.File]::Replace($rollback, $Path, $failed)
                } else {
                    [IO.File]::Move($rollback, $Path)
                }
                if ((Get-FileHash -LiteralPath $Path).Hash -ine $CurrentHash) { throw 'Restored hash mismatch.' }
            } catch {
                throw "Rollback failed: $($_.Exception.Message) Original: $backup; destination: $Path; rollback: $rollback; failed: $failed; candidate: $candidate"
            }
        } elseif (-not [IO.File]::Exists($Path) -or (Get-FileHash -LiteralPath $Path).Hash -ine $CurrentHash) {
            throw "Original missing or unverified: $Path. Backup unavailable: $backup. Candidate: $candidate. $($failure.Exception.Message)"
        }
        throw "$($failure.Exception.Message) Original executable verified at $Path; backup: $backup; candidate: $candidate"
    }
}

function Open-UpdateConsole([string]$Path) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $Path
    $start.UseShellExecute = $true
    $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Normal
    $process = [Diagnostics.Process]::Start($start)
    if ($null -eq $process) { throw 'Cannot reopen NightOwl.' }
    $process.Dispose()
}

function Write-UpdateResult([string]$Directory, $Value) {
    Assert-UpdatePath $Directory
    $path = Join-Path $Directory 'result.json'
    Assert-UpdatePath $path
    $file = [IO.File]::Open($path, [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try {
        $bytes = [Text.UTF8Encoding]::new($false).GetBytes(($Value | ConvertTo-Json -Compress))
        $file.SetLength(0)
        $file.Write($bytes, 0, $bytes.Length)
    } finally { $file.Dispose() }
}

function Invoke-NightOwlUpdate {
    param([ValidateSet('Check', 'Stage', 'Install')][string]$Mode, [string]$Version, [string]$Digest, [long]$Size,
        [string]$Destination, [string]$StageDirectory, [int]$ParentId = 0, [string]$ExpectedCurrentHash)
    Assert-UpdatePlatform
    if ($Mode -ceq 'Check') {
        $memory = [IO.MemoryStream]::new()
        try {
            Receive-UpdateResponse 'https://api.github.com/repos/BeruCrypt02/NightOwl/releases/latest' $memory 1MB 12
            return [Text.UTF8Encoding]::new($false, $true).GetString($memory.ToArray())
        } finally { $memory.Dispose() }
    }
    $consoleLock = $null
    $recoveryLock = $null
    $handedOff = $false
    $restartAttempted = $false
    $newHash = $null
    try {
        $base = Get-UpdateReleaseBase $Version
        if ($Digest -cnotmatch '\A[a-fA-F0-9]{64}\z' -or $Size -lt 1 -or $Size -gt 128MB) { throw 'Invalid digest or ZIP size.' }
        Assert-UpdatePath $Destination
        Assert-UpdatePath $StageDirectory
        if ([IO.Path]::GetFileName($Destination) -cne 'nightowl.exe') { throw 'Destination must be nightowl.exe.' }
        if ($Mode -ceq 'Stage') {
            Get-UpdateVersion $Destination | Out-Null
            $currentHash = (Get-FileHash -LiteralPath $Destination).Hash
            New-UpdateStage $StageDirectory
            Receive-UpdateFile ($base + 'nightowl-windows-x86_64.zip') (Join-Path $StageDirectory 'nightowl-windows-x86_64.zip') $Size 90
            Receive-UpdateFile ($base + 'SHA256SUMS') (Join-Path $StageDirectory 'SHA256SUMS') 64KB 90
            Test-UpdateStage $StageDirectory $Digest $Size
            $payload = Join-Path $StageDirectory 'nightowl.exe'
            Export-UpdateExecutable (Join-Path $StageDirectory 'nightowl-windows-x86_64.zip') $payload
            if ((Get-UpdateVersion $payload) -cne $Version) { throw 'Staged version mismatch.' }
            if ((Get-FileHash -LiteralPath $Destination).Hash -ine $currentHash) { throw 'Installed EXE changed.' }
            return '{"staged":true,"current_hash":"' + $currentHash.ToLowerInvariant() + '"}'
        }
        if ($ExpectedCurrentHash -cnotmatch '\A[a-fA-F0-9]{64}\z' -or $ParentId -le 0) { throw 'Install requires ExpectedCurrentHash and ParentId.' }
        if ((Get-FileHash -LiteralPath $Destination).Hash -ine $ExpectedCurrentHash) { throw 'Installed EXE changed.' }
        $oldVersion = Get-UpdateVersion $Destination
        Wait-UpdateParent $ParentId $Destination $StageDirectory
        $handedOff = $true
        Test-UpdateStage $StageDirectory $Digest $Size
        $verified = Join-Path $StageDirectory ('verified-' + [Guid]::NewGuid().ToString('N') + '.exe')
        Export-UpdateExecutable (Join-Path $StageDirectory 'nightowl-windows-x86_64.zip') $verified
        $newHash = (Get-FileHash -LiteralPath $verified).Hash
        $payload = Join-Path $StageDirectory 'nightowl.exe'
        if ((Get-FileHash -LiteralPath $payload).Hash -ine $newHash -or
            (Get-UpdateVersion $payload) -cne $Version) { throw 'Staged EXE changed.' }
        Invoke-UpdateCommand $Destination '--stop-background' | Out-Null
        Wait-UpdateClosed $Destination
        if ([string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) { throw 'LOCALAPPDATA missing.' }
        $data = Join-Path $env:LOCALAPPDATA 'NightOwl'
        Assert-UpdatePath $data
        $consoleLock = Open-UpdateLock (Join-Path $data 'console.lock')
        Invoke-UpdateCommand $verified '--update-preflight' | Out-Null
        $recoveryLock = Open-UpdateLock (Join-Path $data 'recovery.lock')
        $backup = Set-UpdateExecutable $Destination $verified $Version $ExpectedCurrentHash
        $consoleLock.Dispose(); $consoleLock = $null
        $recoveryLock.Dispose(); $recoveryLock = $null
        Write-UpdateResult $StageDirectory @{ success = $true; version = $Version; backup = $backup; message = "Updated to $Version. Original: $backup" }
        $restartAttempted = $true
        $env:NIGHTOWL_UPDATE_FAILURE = $null
        Open-UpdateConsole $Destination
    } catch {
        $failure = $_
        if ($Mode -ceq 'Install') {
            if ($null -ne $consoleLock) { $consoleLock.Dispose(); $consoleLock = $null }
            if ($null -ne $recoveryLock) { $recoveryLock.Dispose(); $recoveryLock = $null }
            $message = Format-UpdateDiagnostic $failure.Exception.Message 2048
            try { Write-UpdateResult $StageDirectory @{ success = $false; error = $message; message = $message } }
            catch { $message = Format-UpdateDiagnostic ($message + ' Receipt write failed: ' + (Format-UpdateDiagnostic $_.Exception.Message 1024)) }
            $env:NIGHTOWL_UPDATE_FAILURE = $message
            if ($handedOff -and -not $restartAttempted) {
                try {
                    Assert-UpdatePath $Destination
                    $hash = (Get-FileHash -LiteralPath $Destination).Hash
                    $tag = Get-UpdateVersion $Destination
                    if (($hash -ieq $ExpectedCurrentHash -and $tag -ceq $oldVersion) -or ($null -ne $newHash -and $hash -ieq $newHash -and $tag -ceq $Version)) {
                        Open-UpdateConsole $Destination
                    }
                } catch {
                    $message = Format-UpdateDiagnostic ($message + ' Restart failed: ' + $_.Exception.Message)
                    $env:NIGHTOWL_UPDATE_FAILURE = $message
                    try { Write-UpdateResult $StageDirectory @{ success = $false; error = $message; message = $message } }
                    catch { $message = Format-UpdateDiagnostic ($message + ' Receipt write failed: ' + $_.Exception.Message); $env:NIGHTOWL_UPDATE_FAILURE = $message }
                }
            }
        }
        if ($Mode -ceq 'Install') { throw $message }
        throw $failure
    } finally {
        if ($null -ne $consoleLock) { $consoleLock.Dispose() }
        if ($null -ne $recoveryLock) { $recoveryLock.Dispose() }
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    if ($Size -eq 0 -and $env:NIGHTOWL_UPDATE_SIZE) { $Size = [long]$env:NIGHTOWL_UPDATE_SIZE }
    if ($ParentId -eq 0 -and $env:NIGHTOWL_UPDATE_PARENT) { $ParentId = [int]$env:NIGHTOWL_UPDATE_PARENT }
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $output = Invoke-NightOwlUpdate -Mode $Mode -Version $Version -Digest $Digest -Size $Size -Destination $Destination -StageDirectory $StageDirectory -ParentId $ParentId -ExpectedCurrentHash $ExpectedCurrentHash
    if ($null -ne $output) { [Console]::Write([string]$output) }
}
