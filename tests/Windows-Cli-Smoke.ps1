#Requires -Version 5.1
param([Parameter(Mandatory = $true)][string]$Executable)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('nightowl-cli-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $scratch
$cases = @(
    @{ Arguments = @('--version'); Code = 0; Output = 'NightOwl'; ErrorText = '' },
    @{ Arguments = @('--help'); Code = 0; Output = '--terminal'; ErrorText = '' },
    @{ Arguments = @('--list'); Code = 0; Output = 'cpu-max-100'; ErrorText = '' },
    @{ Arguments = @('--scan'); Code = 0; Output = 'memory_gib'; ErrorText = '' },
    @{ Arguments = @('--preview'); Code = 0; Output = 'NightOwl'; ErrorText = '' },
    @{ Arguments = @('--terminal','--demo'); Code = 1; Output = ''; ErrorText = 'redirected' },
    @{ Arguments = @('--preview','--width','bad','--no-animation'); Code = 1; Output = ''; ErrorText = 'Invalid number' },
    @{ Arguments = @('--bogus'); Code = 1; Output = ''; ErrorText = 'Unknown option' }
)
try {
    for ($index = 0; $index -lt $cases.Count; $index++) {
        $case = $cases[$index]
        $output = Join-Path $scratch "$index.out"
        $errors = Join-Path $scratch "$index.err"
        $process = Start-Process -FilePath $Executable -ArgumentList $case.Arguments -RedirectStandardOutput $output -RedirectStandardError $errors -PassThru
        try {
            if (-not $process.WaitForExit(45000)) {
                $process.Kill()
                $process.WaitForExit()
                throw "CLI hung or opened a modal dialog: $($case.Arguments -join ' ')"
            }
            if ($process.ExitCode -ne $case.Code) { throw "Unexpected exit code $($process.ExitCode): $($case.Arguments -join ' ')" }
            if ($case.Output -and [IO.File]::ReadAllText($output) -notmatch [regex]::Escape($case.Output)) { throw 'Expected stdout was lost' }
            if ($case.ErrorText -and [IO.File]::ReadAllText($errors) -notmatch [regex]::Escape($case.ErrorText)) { throw 'Expected stderr was lost' }
            Write-Output "PASS CLI: $($case.Arguments -join ' ')"
        } finally { $process.Dispose() }
    }
} finally { Remove-Item -LiteralPath $scratch -Recurse -Force }
