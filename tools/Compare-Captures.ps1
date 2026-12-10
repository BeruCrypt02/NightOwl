#requires -Version 5.1
<#
.SYNOPSIS
Compares at least three independent PresentMon CSV captures per arm; emits JSON.
.DESCRIPTION
Use PresentMon 2.6.1 console --v1_metrics, without --exclude_dropped. Supported
columns: Application, ProcessID, SwapChainAddress, MsBetweenPresents (milliseconds).
Source: https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md#csv-columns
MsBetweenPresents is the interval from the previous Present() call. CPUFrameTime,
FrameTime, display timing, and other schemas are unsupported. All selected
intervals, including the first, must be finite and positive; none are discarded.

AverageFPS = 1000 / mean(interval). P99FrameTimeMs uses nearest rank ceil(0.99*N).
OnePercentLowFPS = 1000 / mean(slowest ceil(0.01*N) intervals), not 1000/p99.
SampleCount counts intervals. DurationSeconds = sum(interval)/1000, not wall time.
Runs are summarized with unweighted medians and min/max; frames are never pooled.
Improvement/regression requires strictly disjoint ranges in the same direction
for all three metrics. Any overlap, equality, or trade-off is inconclusive.
This heuristic is not a significance test or proof that tuning caused a change.

ProcessName matches the complete Application cell, case-insensitively, without
wildcards. Each selected capture must contain exactly one application/PID/
swapchain. PIDs and swapchain addresses may change between independent runs;
the application must match across all captures. Ambiguous files are rejected.
Keep game, scene, settings, warm-up, capture duration and capture options fixed.
These are presentation intervals, not displayed FPS, latency, or hardware tests.
No capture program is launched. Bad/missing data terminates as unavailable with
no conclusion or partial report. ReportPath creates a new JSON file only.
.EXAMPLE
.\tools\Compare-Captures.ps1 -Before b1.csv,b2.csv,b3.csv -After a1.csv,a2.csv,a3.csv -ProcessName Game.exe -ReportPath comparison.json
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string[]]$Before,
    [Parameter(Mandatory = $true)][string[]]$After,
    [string]$ProcessName,
    [string]$ReportPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-CaptureMetrics([string]$Path) {
    $rows = @(Import-Csv -LiteralPath $Path -Encoding UTF8 -WarningAction Stop)
    if ($rows.Count -eq 0) { throw "'$Path': no data rows." }
    $headers = @($rows[0].PSObject.Properties.Name)
    foreach ($required in @('Application', 'ProcessID', 'SwapChainAddress', 'MsBetweenPresents')) {
        if ($headers -cnotcontains $required) {
            throw "'$Path': missing $required; only --v1_metrics MsBetweenPresents CSV is supported."
        }
    }
    if ($headers -contains 'CPUFrameTime' -or $headers -contains 'FrameTime') {
        throw "'$Path': unsupported timing schema; use --v1_metrics MsBetweenPresents."
    }

    $intervals = New-Object 'System.Collections.Generic.List[double]'
    $stream = $null
    $sum = 0.0
    $rowNumber = 1
    foreach ($row in $rows) {
        $rowNumber++
        $application = [string]$row.Application
        if ([string]::IsNullOrWhiteSpace($application) -or $application -eq '<unknown>') {
            throw "'$Path' row ${rowNumber}: Application must identify a known process."
        }
        if ($ProcessName -and -not [string]::Equals($application, $ProcessName, [StringComparison]::OrdinalIgnoreCase)) {
            continue
        }
        $captureProcessId = [uint32]0
        if (-not [uint32]::TryParse($row.ProcessID, [Globalization.NumberStyles]::None,
                [Globalization.CultureInfo]::InvariantCulture, [ref]$captureProcessId) -or $captureProcessId -eq 0) {
            throw "'$Path' row ${rowNumber}: ProcessID must be a positive integer."
        }
        $swapChain = [string]$row.SwapChainAddress
        if ($swapChain -cnotmatch '^0[xX][0-9a-fA-F]{1,16}$') {
            throw "'$Path' row ${rowNumber}: SwapChainAddress must be a hexadecimal address."
        }
        $swapChainValue = [uint64]::Parse($swapChain.Substring(2), [Globalization.NumberStyles]::AllowHexSpecifier,
            [Globalization.CultureInfo]::InvariantCulture)
        if ($null -eq $stream) {
            $stream = [pscustomobject]@{
                Application = $application
                ProcessID = $captureProcessId
                SwapChainAddress = $swapChainValue
            }
        } elseif (-not [string]::Equals($application, $stream.Application, [StringComparison]::OrdinalIgnoreCase) -or
            $captureProcessId -ne $stream.ProcessID -or $swapChainValue -ne $stream.SwapChainAddress) {
            throw "'$Path': ambiguous stream (multiple applications, PIDs or swapchains). Use -ProcessName or supply a capture containing one stream."
        }

        $interval = 0.0
        if (-not [double]::TryParse($row.MsBetweenPresents, [Globalization.NumberStyles]::Float,
                [Globalization.CultureInfo]::InvariantCulture, [ref]$interval) -or
            [double]::IsNaN($interval) -or [double]::IsInfinity($interval) -or $interval -le 0) {
            throw "'$Path' row ${rowNumber}: MsBetweenPresents must be finite positive milliseconds."
        }
        $intervals.Add($interval)
        $sum += $interval
    }
    if ($intervals.Count -eq 0) { throw "'$Path': no matching data rows for -ProcessName '$ProcessName'." }
    if ([double]::IsInfinity($sum)) { throw "'$Path': interval sum exceeds numeric range." }

    $sorted = $intervals.ToArray()
    [Array]::Sort($sorted)
    $count = $sorted.Length
    $slowCount = [int][math]::Ceiling($count * 0.01)
    $slowSum = 0.0
    for ($index = $count - $slowCount; $index -lt $count; $index++) { $slowSum += $sorted[$index] }
    $averageFPS = 1000.0 / ($sum / $count)
    $lowFPS = 1000.0 / ($slowSum / $slowCount)
    if ([double]::IsInfinity($averageFPS) -or [double]::IsInfinity($lowFPS)) {
        throw "'$Path': FPS exceeds numeric range."
    }
    [pscustomobject][ordered]@{
        Path = $Path
        Application = $stream.Application
        ProcessID = $stream.ProcessID
        SwapChainAddress = ('0x{0:X}' -f $stream.SwapChainAddress)
        IntervalColumn = 'MsBetweenPresents'
        SampleCount = $count
        DurationSeconds = $sum / 1000.0
        AverageFPS = $averageFPS
        P99FrameTimeMs = $sorted[[int][math]::Ceiling($count * 0.99) - 1]
        OnePercentLowFPS = $lowFPS
        SlowestIntervalCount = $slowCount
    }
}

function Get-MetricRange([double[]]$Values) {
    [Array]::Sort($Values)
    $middle = [int][math]::Floor($Values.Length / 2)
    $median = $Values[$middle]
    if ($Values.Length % 2 -eq 0) { $median = $Values[$middle - 1] / 2.0 + $median / 2.0 }
    [pscustomobject]@{ Median = $median; Min = $Values[0]; Max = $Values[-1] }
}

function Get-ArmSummary([object[]]$Captures) {
    $summary = [ordered]@{}
    foreach ($metric in @('AverageFPS', 'P99FrameTimeMs', 'OnePercentLowFPS', 'SampleCount', 'DurationSeconds')) {
        $summary[$metric] = Get-MetricRange @($Captures | ForEach-Object { $_.$metric })
    }
    [pscustomobject]@{ CaptureCount = $Captures.Count; Summary = [pscustomobject]$summary; Captures = $Captures }
}

try {
    if ($Before.Count -lt 3 -or $After.Count -lt 3) { throw 'Provide at least three independent capture files per arm.' }
    $paths = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    $beforeCaptures = @()
    $afterCaptures = @()
    foreach ($arm in @('Before', 'After')) {
        $files = if ($arm -eq 'Before') { $Before } else { $After }
        $captures = @(foreach ($file in $files) {
            $item = Get-Item -LiteralPath $file
            if ($item.PSProvider.Name -ne 'FileSystem' -or $item.PSIsContainer) { throw "'$file' must be a CSV file." }
            if (-not $paths.Add($item.FullName)) { throw "Duplicate capture path: '$file'." }
            Get-CaptureMetrics $item.FullName
        })
        if ($arm -eq 'Before') { $beforeCaptures = $captures } else { $afterCaptures = $captures }
    }
    $application = $beforeCaptures[0].Application
    foreach ($capture in ($beforeCaptures + $afterCaptures)) {
        if (-not [string]::Equals($capture.Application, $application, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'All captures must target the same application.'
        }
    }
    $beforeSummary = Get-ArmSummary $beforeCaptures
    $afterSummary = Get-ArmSummary $afterCaptures
    $signals = [ordered]@{}
    foreach ($metric in @('AverageFPS', 'P99FrameTimeMs', 'OnePercentLowFPS')) {
        $b = $beforeSummary.Summary.$metric
        $a = $afterSummary.Summary.$metric
        $signal = 'overlap'
        if ($a.Min -gt $b.Max) {
            $signal = if ($metric -eq 'P99FrameTimeMs') { 'regression' } else { 'improvement' }
        } elseif ($a.Max -lt $b.Min) {
            $signal = if ($metric -eq 'P99FrameTimeMs') { 'improvement' } else { 'regression' }
        }
        $signals[$metric] = $signal
    }
    $verdict = 'inconclusive'
    if (@($signals.Values | Where-Object { $_ -ne 'improvement' }).Count -eq 0) { $verdict = 'improvement' }
    if (@($signals.Values | Where-Object { $_ -ne 'regression' }).Count -eq 0) { $verdict = 'regression' }
    $report = [pscustomobject][ordered]@{
        Status = 'available'
        Verdict = $verdict
        VerdictRule = 'Heuristic only: all three run ranges must be strictly disjoint in the same direction; overlap or trade-offs are inconclusive. Not statistical proof or causation.'
        Application = $application
        Metrics = [ordered]@{
            AverageFPS = '1000 / mean(MsBetweenPresents)'
            P99FrameTimeMs = 'Nearest rank: sorted interval at ceil(0.99 * SampleCount)'
            OnePercentLowFPS = 'Reciprocal mean of slowest ceil(1%) intervals: 1000 / mean(slowest intervals); not reciprocal p99'
            DurationSeconds = 'Sum of selected presentation intervals / 1000; not wall-clock capture duration'
        }
        Limitations = @(
            'Presentation intervals only; not displayed FPS, latency, or a hardware performance guarantee.'
            'Independent runs and matching scene, settings, warm-up and capture options must be controlled externally.'
            'CSV contents cannot prove independent captures, capture completeness, or target-PC compatibility.'
            'Small samples make p99 and one-percent tails unstable; three runs is a minimum, not a power calculation.'
        )
        RangeSignals = [pscustomobject]$signals
        Before = $beforeSummary
        After = $afterSummary
    }
    $json = $report | ConvertTo-Json -Depth 8
    if ($ReportPath) { $json | Out-File -LiteralPath $ReportPath -Encoding UTF8 -NoClobber }
    $json
} catch {
    throw "Unavailable: no conclusion. $($_.Exception.Message)"
}
