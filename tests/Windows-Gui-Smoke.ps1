#Requires -Version 5.1
param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class NightOwlWindowProbe {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    public delegate bool ChildCallback(IntPtr hwnd, IntPtr state);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hwnd, ChildCallback callback, IntPtr state);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint message, IntPtr wparam, StringBuilder lparam);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam);
}
'@

$null = New-Item -ItemType Directory -Path $OutputDirectory -Force
$process = Start-Process -FilePath $Executable -ArgumentList '--demo','--no-animation' -PassThru
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        $process.Refresh()
        if ($process.HasExited) { throw "GUI exited before its window was ready: $($process.ExitCode)" }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    $window = $process.MainWindowHandle
    if ($window -eq [IntPtr]::Zero) { throw 'No native NightOwl window appeared within 20 seconds' }

    $script:labels = New-Object 'System.Collections.Generic.List[string]'
    $callback = [NightOwlWindowProbe+ChildCallback]{
        param($handle, $state)
        $buffer = New-Object Text.StringBuilder 1024
        [void][NightOwlWindowProbe]::SendMessage($handle, 0x000D, [IntPtr]$buffer.Capacity, $buffer)
        if ($buffer.Length -gt 0) { $script:labels.Add($buffer.ToString()) }
        return $true
    }
    [void][NightOwlWindowProbe]::EnumChildWindows($window, $callback, [IntPtr]::Zero)
    $labels = ($script:labels -join "`n").Replace('&', '')
    [IO.File]::WriteAllText((Join-Path $OutputDirectory 'controls.txt'), $labels)
    $missing = @('Review', 'Restore', 'Hardware') | Where-Object { $labels -notmatch [regex]::Escape($_) }
    if ($missing) {
        $title = New-Object Text.StringBuilder 1024
        [void][NightOwlWindowProbe]::GetWindowText($window, $title, $title.Capacity)
        $class = New-Object Text.StringBuilder 256
        [void][NightOwlWindowProbe]::GetClassName($window, $class, $class.Capacity)
        throw "Native controls missing: $($missing -join ', '); window '$title' class '$class'; controls: $labels"
    }

    $rect = New-Object NightOwlWindowProbe+Rect
    if (-not [NightOwlWindowProbe]::GetWindowRect($window, [ref]$rect)) { throw 'Window bounds unavailable' }
    $bitmap = New-Object Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $hdc = $graphics.GetHdc()
            try {
                if (-not [NightOwlWindowProbe]::PrintWindow($window, $hdc, 2)) { throw 'Native window capture failed' }
            } finally { $graphics.ReleaseHdc($hdc) }
        } finally { $graphics.Dispose() }
        $bitmap.Save((Join-Path $OutputDirectory 'nightowl-window.png'), [Drawing.Imaging.ImageFormat]::Png)
        $hatPixels = 0
        for ($y = 0; $y -lt $bitmap.Height; $y += 3) {
            for ($x = 0; $x -lt [int]($bitmap.Width / 2); $x += 3) {
                $color = $bitmap.GetPixel($x, $y)
                if ($color.R -eq 184 -and $color.G -eq 71 -and $color.B -eq 57) { $hatPixels++ }
            }
        }
        if ($hatPixels -lt 3) { throw 'Captured window does not contain the rendered Santa owl' }
    } finally { $bitmap.Dispose() }
    [void][NightOwlWindowProbe]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $process.WaitForExit(10000)) { throw 'Idle demo window did not close cleanly' }
    if ($process.ExitCode -ne 0) { throw "GUI exit code: $($process.ExitCode)" }
    Write-Output 'Native GUI demo opened, exposed its controls, captured and closed without tuning'
} finally {
    if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
    $process.Dispose()
}
