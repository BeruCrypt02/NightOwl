#requires -Version 5.1
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSDefaultParameterValues = @{ 'Export-Csv:WarningAction' = 'SilentlyContinue' }

$compareScript = Join-Path (Split-Path $PSScriptRoot -Parent) 'tools/Compare-Captures.ps1'
$testRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('nightowl-captures-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $testRoot
$script:passed = 0

function Assert-Equal($Actual, $Expected) {
    if ($Actual -cne $Expected) { throw "Expected '$Expected', got '$Actual'." }
}

function Assert-Near([double]$Actual, [double]$Expected) {
    if ([double]::IsNaN($Actual) -or [double]::IsInfinity($Actual) -or
        [math]::Abs($Actual - $Expected) -gt 0.00000001) {
        throw "Expected $Expected, got $Actual."
    }
}

function Test-Case([string]$Name, [scriptblock]$Body) {
    & $Body
    $script:passed++
    Write-Output "PASS $Name"
}

function New-Capture {
    param(
        [string]$Name,
        [string[]]$Values,
        [string]$Application = 'Game.exe',
        [int]$CaptureProcessId = 100,
        [string]$SwapChain = '0x1',
        [string]$IntervalHeader = 'MsBetweenPresents'
    )
    $file = Join-Path $testRoot ($Name + '.csv')
    $rows = foreach ($value in $Values) {
        $row = [ordered]@{
            Application = $Application
            ProcessID = $CaptureProcessId
            SwapChainAddress = $SwapChain
        }
        $row[$IntervalHeader] = $value
        [pscustomobject]$row
    }
    $rows | Export-Csv -LiteralPath $file -NoTypeInformation -Encoding UTF8
    return $file
}

function Compare-TestCaptures {
    param([string[]]$BeforeFiles = $before, [string[]]$AfterFiles = $after, [string]$Name)
    $arguments = @{ Before = $BeforeFiles; After = $AfterFiles }
    if ($Name) { $arguments.ProcessName = $Name }
    & $compareScript @arguments | ConvertFrom-Json
}

function Assert-Rejected {
    param([scriptblock]$Body, [string]$Message)
    $output = New-Object 'System.Collections.Generic.List[object]'
    $caught = $null
    try { & $Body | ForEach-Object { $output.Add($_) } }
    catch { $caught = $_.Exception.Message }
    if (-not $caught -or $caught -notlike '*Unavailable: no conclusion.*' -or
        $caught -notlike "*$Message*") { throw "Expected unavailable ($Message), got '$caught'." }
    Assert-Equal $output.Count 0
}

try {
    $before = @(1..3 | ForEach-Object {
        New-Capture "before-$_" (@('10') * 198 + @('20', '40')) -CaptureProcessId (100 + $_)
    })
    $after = @(1..3 | ForEach-Object {
        New-Capture "after-$_" (@('5') * 200) -CaptureProcessId (200 + $_) -SwapChain "0x$_"
    })

    Test-Case 'known metrics use intervals, nearest rank, and slowest one percent' {
        $result = Compare-TestCaptures
        Assert-Equal $result.Status 'available'
        Assert-Equal $result.Verdict 'improvement'
        $run = $result.Before.Captures[0]
        Assert-Equal $run.SampleCount 200
        Assert-Near $run.DurationSeconds 2.04
        Assert-Near $run.AverageFPS 98.0392156862745
        Assert-Near $run.P99FrameTimeMs 10
        Assert-Near $run.OnePercentLowFPS 33.3333333333333
        Assert-Equal $run.SlowestIntervalCount 2
        Assert-Equal $result.Before.CaptureCount 3
    }

    Test-Case 'aggregate uses per-capture median and range, never pooled samples' {
        $files = @(
            (New-Capture 'median-a' @('10')),
            (New-Capture 'median-b' (@('20') * 100)),
            (New-Capture 'median-c' @('40'))
        )
        $result = Compare-TestCaptures -BeforeFiles $files
        Assert-Near $result.Before.Summary.AverageFPS.Median 50
        Assert-Near $result.Before.Summary.AverageFPS.Min 25
        Assert-Near $result.Before.Summary.AverageFPS.Max 100
        Assert-Near $result.Before.Summary.DurationSeconds.Median 0.04
    }

    Test-Case 'even run median and ceiling slowest count are correct' {
        $files = @(
            (New-Capture 'even-a' @('10')),
            (New-Capture 'even-b' @('20')),
            (New-Capture 'even-c' @('40')),
            (New-Capture 'even-d' (@('10') * 100 + @('30')))
        )
        $result = Compare-TestCaptures -BeforeFiles $files
        Assert-Near $result.Before.Summary.AverageFPS.Median 74.0291262135922
        Assert-Equal $result.Before.Captures[3].SlowestIntervalCount 2
        Assert-Near $result.Before.Captures[3].OnePercentLowFPS 50
    }

    Test-Case 'quoted commas and escaped quotes survive CSV parsing' {
        $files = @(1..6 | ForEach-Object {
            New-Capture "quoted-$_" @('10') -Application 'Game, "Deluxe".exe'
        })
        $result = Compare-TestCaptures $files[0..2] $files[3..5] 'Game, "Deluxe".exe'
        Assert-Equal $result.Application 'Game, "Deluxe".exe'
        Assert-Near $result.Before.Captures[0].AverageFPS 100
        Assert-Equal $result.Verdict 'inconclusive'
    }

    Test-Case 'v2 CPUFrameTime and FrameTime are explicitly unsupported' {
        foreach ($header in @('CPUFrameTime', 'FrameTime')) {
            $bad = New-Capture "v2-$header" @('10') -IntervalHeader $header
            Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } 'MsBetweenPresents'
        }
    }

    Test-Case 'missing header, header-only, empty, and missing files are unavailable' {
        $bad = New-Capture 'bad-header' @('10') -IntervalHeader 'Fps'
        Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } 'MsBetweenPresents'
        $headerOnly = Join-Path $testRoot 'header-only.csv'
        'Application,ProcessID,SwapChainAddress,MsBetweenPresents' | Set-Content -LiteralPath $headerOnly
        Assert-Rejected { Compare-TestCaptures @($headerOnly, $before[1], $before[2]) } 'no data'
        $empty = Join-Path $testRoot 'empty.csv'
        Set-Content -LiteralPath $empty -Value ''
        Assert-Rejected { Compare-TestCaptures @($empty, $before[1], $before[2]) } 'no data'
        Assert-Rejected { Compare-TestCaptures @((Join-Path $testRoot 'missing.csv'), $before[1], $before[2]) } 'missing.csv'
    }

    Test-Case 'missing stream identity is rejected' {
        foreach ($column in @('Application', 'ProcessID', 'SwapChainAddress')) {
            $bad = Join-Path $testRoot "missing-$column.csv"
            Import-Csv -LiteralPath $before[0] | Select-Object * -ExcludeProperty $column |
                Export-Csv -LiteralPath $bad -NoTypeInformation
            Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } $column
        }
    }

    Test-Case 'multiple applications require an exact process filter' {
        $mixed = Join-Path $testRoot 'mixed-apps.csv'
        $other = New-Capture 'other-app' @('1') -Application 'Other.exe'
        @(Import-Csv -LiteralPath $before[0]; Import-Csv -LiteralPath $other) |
            Export-Csv -LiteralPath $mixed -NoTypeInformation
        Assert-Rejected { Compare-TestCaptures @($mixed, $before[1], $before[2]) } 'stream'
        $result = Compare-TestCaptures @($mixed, $before[1], $before[2]) $after 'game.exe'
        Assert-Equal $result.Before.Captures[0].SampleCount 200
        Assert-Near $result.Before.Captures[0].AverageFPS 98.0392156862745
        Assert-Rejected { Compare-TestCaptures -Name 'Game*' } 'no matching'
    }

    Test-Case 'process filtering cannot pool PIDs or swapchains' {
        foreach ($kind in @('pid', 'swapchain')) {
            $extra = if ($kind -eq 'pid') {
                New-Capture 'extra-pid' @('10') -CaptureProcessId 999
            } else { New-Capture 'extra-chain' @('10') -CaptureProcessId 101 -SwapChain '0xB' }
            $mixed = Join-Path $testRoot "mixed-$kind.csv"
            @(Import-Csv -LiteralPath $before[0]; Import-Csv -LiteralPath $extra) |
                Export-Csv -LiteralPath $mixed -NoTypeInformation
            Assert-Rejected { Compare-TestCaptures @($mixed, $before[1], $before[2]) $after 'Game.exe' } 'stream'
        }
    }

    Test-Case 'different application between captures is rejected' {
        $bad = New-Capture 'wrong-application' @('10') -Application 'Other.exe'
        Assert-Rejected { Compare-TestCaptures -AfterFiles @($bad, $after[1], $after[2]) } 'same application'
    }

    Test-Case 'blank first or later, nonpositive, nonfinite, and nonnumeric intervals are rejected' {
        foreach ($value in @('', ' ', '0', '-1', 'NaN', 'Infinity', '-Infinity', '1e309', 'NA', 'abc', '10,5')) {
            $bad = New-Capture 'invalid' @($value, '10')
            Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } 'finite positive'
        }
        $bad = New-Capture 'later-blank' @('10', '')
        Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } 'finite positive'
    }

    Test-Case 'invalid or unknown stream identifiers are rejected' {
        foreach ($property in @('Application', 'ProcessID', 'SwapChainAddress')) {
            $bad = Join-Path $testRoot "blank-$property.csv"
            $row = Import-Csv -LiteralPath $before[0] | Select-Object -First 1
            $row.$property = ''
            $row | Export-Csv -LiteralPath $bad -NoTypeInformation
            Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } $property
        }
        $bad = New-Capture 'unknown-app' @('10') -Application '<unknown>'
        Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } 'Application'
    }

    Test-Case 'numeric overflow cannot produce a misleading report' {
        foreach ($values in @(@('1e308', '1e308'), @('1e-320'))) {
            $bad = New-Capture 'overflow' $values
            Assert-Rejected { Compare-TestCaptures @($bad, $before[1], $before[2]) } 'range'
        }
    }

    Test-Case 'invariant decimal parsing ignores host culture' {
        $originalCulture = [System.Threading.Thread]::CurrentThread.CurrentCulture
        try {
            [System.Threading.Thread]::CurrentThread.CurrentCulture = [cultureinfo]'de-DE'
            $files = @(1..3 | ForEach-Object { New-Capture "decimal-$_" @('12.5', '1.25e1') })
            $result = Compare-TestCaptures -BeforeFiles $files
            Assert-Near $result.Before.Captures[0].AverageFPS 80
        } finally { [System.Threading.Thread]::CurrentThread.CurrentCulture = $originalCulture }
    }

    Test-Case 'each arm requires at least three captures' {
        Assert-Rejected { Compare-TestCaptures $before[0..1] $after } 'three'
        Assert-Rejected { Compare-TestCaptures $before $after[0..1] } 'three'
    }

    Test-Case 'duplicate normalized paths within or across arms are rejected' {
        Assert-Rejected { Compare-TestCaptures @($before[0], $before[0], $before[2]) } 'Duplicate'
        Assert-Rejected { Compare-TestCaptures -AfterFiles @($before[0], $after[1], $after[2]) } 'Duplicate'
        $alias = Join-Path $testRoot './before-1.csv'
        Assert-Rejected { Compare-TestCaptures -AfterFiles @($alias, $after[1], $after[2]) } 'Duplicate'
    }

    Test-Case 'overlapping spread stays inconclusive despite a higher median FPS' {
        $files = @(
            (New-Capture 'overlap-a' @('8')),
            (New-Capture 'overlap-b' @('10')),
            (New-Capture 'overlap-c' @('30'))
        )
        $result = Compare-TestCaptures -AfterFiles $files
        Assert-Equal $result.Verdict 'inconclusive'
    }

    Test-Case 'disjoint worse results are a heuristic regression' {
        $result = Compare-TestCaptures $after $before
        Assert-Equal $result.Verdict 'regression'
    }

    Test-Case 'average improvement with a worse tail stays inconclusive' {
        $files = @(1..3 | ForEach-Object { New-Capture "tradeoff-$_" (@('5') * 198 + @('100', '100')) })
        $result = Compare-TestCaptures -AfterFiles $files
        Assert-Equal $result.Verdict 'inconclusive'
    }

    Test-Case 'optional JSON report round-trips and never overwrites files' {
        $reportFile = Join-Path $testRoot 'report.json'
        $result = & $compareScript -Before $before -After $after -ReportPath $reportFile | ConvertFrom-Json
        $saved = Get-Content -LiteralPath $reportFile -Raw | ConvertFrom-Json
        Assert-Equal $saved.Verdict $result.Verdict
        Assert-Near $saved.Before.Captures[0].P99FrameTimeMs 10
        Assert-Rejected { & $compareScript -Before $before -After $after -ReportPath $before[0] } 'exists'
        Assert-Equal @(Import-Csv -LiteralPath $before[0]).Count 200
        Assert-Rejected { & $compareScript -Before $before -After $after -ReportPath $reportFile } 'exists'
    }

    Write-Output "$script:passed tests passed (synthetic CSV only)."
} finally {
    Remove-Item -LiteralPath $testRoot -Recurse -Force
}
