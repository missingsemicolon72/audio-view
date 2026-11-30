<#
.SYNOPSIS
  Watches a running AudioView overlay (spike S1) from the outside. PowerShell-only; Windows.

.DESCRIPTION
  Read-only: it injects no mouse or keyboard input and never touches audio. Start the overlay
  yourself (with an auto-exit timer, G17), then run this while it is up. Once a second it records:
    - CPU and GPU use summed over the overlay process and all its WebView2 child processes;
    - whether the window carries the click-through style (WS_EX_TRANSPARENT);
    - which window Windows would hand a click at the overlay's centre to (WindowFromPoint),
      so "click-through ON" is checked by what actually happens, not just by the style bit;
    - whether the overlay ever became the foreground window (focus theft, G16);
    - topmost / tool-window / no-activate styles and the window rectangle.

.PARAMETER DurationSeconds
  How long to sample. Default 20. Stops early if the overlay exits.

.PARAMETER IntervalSeconds
  Time between samples. Default 1.

.PARAMETER OutFile
  JSON report path, relative to the current folder. Default out/s1-observe.json (gitignored).

.PARAMETER ProcessName
  Executable name without .exe. Default audioview. The overlay is the largest visible top-level
  window owned by that process (found by process id, because the page can change the title).

.PARAMETER NoOverlay
  Baseline mode: the overlay must NOT be running. Samples only the GPU 3D use of the desktop
  compositor (dwm.exe) and of all processes, to compare with a run where the overlay is up.

Every sample also records dwm.exe's 3D-engine use and the system-wide total, because Windows'
compositor does part of the work of blending a transparent window over the desktop.
#>
param(
    [int]$DurationSeconds = 20,
    [double]$IntervalSeconds = 1,
    [string]$OutFile = 'out/s1-observe.json',
    [string]$ProcessName = 'audioview',
    [switch]$NoOverlay
)

$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess) { throw 'Run this in 64-bit PowerShell.' }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class OverlayWin32 {
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X; public int Y; }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);

    // Per-monitor v2 awareness (context -4), so rectangles are true physical pixels on every
    // monitor. Plain SetProcessDPIAware is only system-aware and scales coordinates on monitors
    // whose DPI differs from the primary's.
    public static bool MakePerMonitorAware() {
        try { if (SetProcessDpiAwarenessContext(new IntPtr(-4))) return true; } catch (EntryPointNotFoundException) { }
        return SetProcessDPIAware();
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int index);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder sb, int max);

    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int max);

    public static string TitleOf(IntPtr h) { var sb = new StringBuilder(512); GetWindowText(h, sb, 512); return sb.ToString(); }

    // The largest visible top-level window owned by the process, or zero if there is none.
    public static IntPtr FindOverlay(uint pid) {
        IntPtr best = IntPtr.Zero; long bestArea = -1;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == pid && IsWindowVisible(h)) {
                RECT r; GetWindowRect(h, out r);
                long area = (long)(r.Right - r.Left) * (r.Bottom - r.Top);
                if (area > bestArea) { bestArea = area; best = h; }
            }
            return true;
        }, IntPtr.Zero);
        return best;
    }

    public static uint PidOf(IntPtr h) { uint pid; GetWindowThreadProcessId(h, out pid); return pid; }
    public static string ClassOf(IntPtr h) { var sb = new StringBuilder(256); GetClassName(h, sb, 256); return sb.ToString(); }
    public static long ExStyle(IntPtr h) { return GetWindowLongPtr(h, -20).ToInt64(); }
}
'@

# Physical pixels on every monitor, so the rectangle matches what the overlay was asked to cover.
[void][OverlayWin32]::MakePerMonitorAware()

$WS_EX_TOPMOST = 0x00000008L
$WS_EX_TRANSPARENT = 0x00000020L
$WS_EX_TOOLWINDOW = 0x00000080L
$WS_EX_LAYERED = 0x00080000L
$WS_EX_NOACTIVATE = 0x08000000L
$logicalCpus = [int](Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors

function Get-ProcessTree([int]$rootPid) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $ids = New-Object 'System.Collections.Generic.HashSet[int]'
    [void]$ids.Add($rootPid)
    do {
        $before = $ids.Count
        foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId)) { [void]$ids.Add([int]$p.ProcessId) } }
    } while ($ids.Count -ne $before)
    return $ids
}

function Get-Stats($values) {
    $v = @($values | Where-Object { $null -ne $_ } | Sort-Object)
    if ($v.Count -eq 0) { return $null }
    $rank = [math]::Max(0, [math]::Ceiling(0.95 * $v.Count) - 1)
    return [ordered]@{
        mean = [math]::Round((($v | Measure-Object -Average).Average), 2)
        p95  = [math]::Round($v[$rank], 2)
        max  = [math]::Round($v[$v.Count - 1], 2)
    }
}

$root = $null
$hwnd = [IntPtr]::Zero
if ($NoOverlay) {
    if (Get-Process -Name $ProcessName -ErrorAction SilentlyContinue) { throw "-NoOverlay is a baseline: close $ProcessName.exe first." }
    Write-Host "Sampling the GPU baseline (no overlay) for $DurationSeconds s ..."
} else {
    # Wait for the overlay to be up (started separately, see the .SYNOPSIS).
    $deadline = (Get-Date).AddSeconds(15)
    while ((Get-Date) -lt $deadline) {
        $root = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($root) { $hwnd = [OverlayWin32]::FindOverlay([uint32]$root.Id) }
        if ($root -and $hwnd -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 250
    }
    if (-not $root -or $hwnd -eq [IntPtr]::Zero) { throw "Overlay not found: start $ProcessName.exe first (no visible window owned by process '$ProcessName')." }
    Write-Host "Observing pid $($root.Id) for $DurationSeconds s ..."
}
$dwmPids = New-Object 'System.Collections.Generic.HashSet[int]'
foreach ($d in @(Get-Process -Name dwm -ErrorAction SilentlyContinue)) { [void]$dwmPids.Add($d.Id) }

function Round2($x) { if ($null -ne $x) { return [math]::Round($x, 2) } return $null }

$samples = New-Object System.Collections.Generic.List[object]
$end = (Get-Date).AddSeconds($DurationSeconds)
$first = $true
while ((Get-Date) -lt $end) {
    if ($NoOverlay) {
        $tree = New-Object 'System.Collections.Generic.HashSet[int]'
    } else {
        if (-not (Get-Process -Id $root.Id -ErrorAction SilentlyContinue)) { Write-Host 'Overlay exited.'; break }
        $tree = Get-ProcessTree $root.Id
    }
    $cpu = $null; $gpu3d = $null; $gpuAny = $null; $dwm3d = $null; $system3d = $null
    try {
        $cpuSum = 0.0
        foreach ($p in (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $tree.Contains([int]$_.IDProcess) })) { $cpuSum += [double]$p.PercentProcessorTime }
        $cpu = $cpuSum / $logicalCpus
    } catch { }
    try {
        $byType = @{}
        $dwmSum = 0.0; $systemSum = 0.0
        foreach ($e in @(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine)) {
            if ($e.Name -notmatch 'pid_(\d+)_.*engtype_(\w+)') { continue }
            $enginePid = [int]$Matches[1]; $engineType = $Matches[2]; $u = [double]$e.UtilizationPercentage
            if ($engineType -eq '3D') {
                $systemSum += $u
                if ($dwmPids.Contains($enginePid)) { $dwmSum += $u }
            }
            if ($tree.Contains($enginePid)) { $byType[$engineType] = [double]$byType[$engineType] + $u }
        }
        $gpu3d = [double]$byType['3D']
        $gpuAny = if ($byType.Count -gt 0) { ($byType.Values | Measure-Object -Maximum).Maximum } else { 0.0 }
        $dwm3d = $dwmSum; $system3d = $systemSum
    } catch { }
    $t = [math]::Round(((Get-Date) - $end).TotalSeconds + $DurationSeconds, 1)

    if ($NoOverlay) {
        if (-not $first) { $samples.Add([pscustomobject][ordered]@{ t = $t; dwm3dPercent = Round2 $dwm3d; system3dPercent = Round2 $system3d }) }
        $first = $false
        Start-Sleep -Milliseconds ([int]($IntervalSeconds * 1000))
        continue
    }

    $hwnd = [OverlayWin32]::FindOverlay([uint32]$root.Id)
    if ($hwnd -ne [IntPtr]::Zero) {
        $r = New-Object OverlayWin32+RECT
        [void][OverlayWin32]::GetWindowRect($hwnd, [ref]$r)
        $ex = [OverlayWin32]::ExStyle($hwnd)
        $pt = New-Object OverlayWin32+POINT
        $pt.X = [int](($r.Left + $r.Right) / 2); $pt.Y = [int](($r.Top + $r.Bottom) / 2)
        $hit = [OverlayWin32]::WindowFromPoint($pt)
        $hitPid = if ($hit -ne [IntPtr]::Zero) { [int][OverlayWin32]::PidOf($hit) } else { 0 }
        $fg = [OverlayWin32]::GetForegroundWindow()
        $fgPid = if ($fg -ne [IntPtr]::Zero) { [int][OverlayWin32]::PidOf($fg) } else { 0 }
        $sample = [ordered]@{
            t = $t
            cpuPercentOfAllCores = Round2 $cpu
            gpu3dPercent = Round2 $gpu3d
            gpuBusiestEnginePercent = Round2 $gpuAny
            dwm3dPercent = Round2 $dwm3d
            system3dPercent = Round2 $system3d
            visible = [OverlayWin32]::IsWindowVisible($hwnd)
            title = [OverlayWin32]::TitleOf($hwnd)
            rect = @($r.Left, $r.Top, $r.Right, $r.Bottom)
            styleClickThrough = (($ex -band $WS_EX_TRANSPARENT) -ne 0)
            styleLayered = (($ex -band $WS_EX_LAYERED) -ne 0)
            styleTopmost = (($ex -band $WS_EX_TOPMOST) -ne 0)
            styleToolWindow = (($ex -band $WS_EX_TOOLWINDOW) -ne 0)
            styleNoActivate = (($ex -band $WS_EX_NOACTIVATE) -ne 0)
            clickAtCentreGoesToOverlay = $tree.Contains($hitPid)
            clickAtCentreWindowClass = if ($hit -ne [IntPtr]::Zero) { [OverlayWin32]::ClassOf($hit) } else { '' }
            overlayIsForeground = $tree.Contains($fgPid)
        }
        if (-not $first) { $samples.Add([pscustomobject]$sample) }
    }
    $first = $false   # the first perf-counter sample is unreliable, so it is dropped
    Start-Sleep -Milliseconds ([int]($IntervalSeconds * 1000))
}

$n = $samples.Count
$cp = @($samples | Where-Object { $_.styleClickThrough })
$op = @($samples | Where-Object { -not $_.styleClickThrough })
$summary = [ordered]@{
    samples = $n
    logicalCpus = $logicalCpus
    cpuPercentOfAllCores = Get-Stats ($samples | ForEach-Object { $_.cpuPercentOfAllCores })
    gpu3dPercent = Get-Stats ($samples | ForEach-Object { $_.gpu3dPercent })
    gpuBusiestEnginePercent = Get-Stats ($samples | ForEach-Object { $_.gpuBusiestEnginePercent })
    dwm3dPercent = Get-Stats ($samples | ForEach-Object { $_.dwm3dPercent })
    system3dPercent = Get-Stats ($samples | ForEach-Object { $_.system3dPercent })
    samplesWithClickThroughStyle = $cp.Count
    samplesWithoutClickThroughStyle = $op.Count
    clickThroughStyleButClickStillHitsOverlay = @($cp | Where-Object { $_.clickAtCentreGoesToOverlay }).Count
    noStyleAndClickMissesOverlay = @($op | Where-Object { -not $_.clickAtCentreGoesToOverlay }).Count
    samplesWhereOverlayWasForeground = @($samples | Where-Object { $_.overlayIsForeground }).Count
    samplesNotTopmost = @($samples | Where-Object { -not $_.styleTopmost }).Count
    samplesNotVisible = @($samples | Where-Object { -not $_.visible }).Count
    allDistinctRects = @($samples | ForEach-Object { $_.rect -join ',' } | Select-Object -Unique)
    allHitClasses = @($samples | ForEach-Object { $_.clickAtCentreWindowClass } | Select-Object -Unique)
    windowTitles = @($samples | ForEach-Object { $_.title } | Select-Object -Unique)
}
$report = [ordered]@{ summary = $summary; samples = $samples }
$dir = Split-Path -Parent $OutFile
if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }
$report | ConvertTo-Json -Depth 6 | Set-Content -Path $OutFile -Encoding UTF8
Write-Host "Report written to $OutFile"
$summary | ConvertTo-Json -Depth 4
