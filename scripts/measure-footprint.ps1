# Measures FrameCulprit's real footprint: the app plus every process it started (WebView2, sidecars).
# CPU is the share of all logical processors; RAM is private working set (Task Manager's "Memory" column).
#
# Usage: scripts/measure-footprint.ps1 [-Seconds 60] [-ProcessName frameculprit] [-Id <pid>]

param(
    [int]$Seconds = 60,
    [string]$ProcessName = 'frameculprit',
    [int]$Id = 0
)

$ErrorActionPreference = 'Stop'

function Get-Tree([int]$rootPid) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CreationDate
    $byParent = $all | Group-Object ParentProcessId -AsHashTable -AsString
    $root = $all | Where-Object ProcessId -eq $rootPid
    $tree = @($root)
    $queue = [System.Collections.Generic.Queue[object]]::new()
    $queue.Enqueue($root)
    while ($queue.Count -gt 0) {
        $p = $queue.Dequeue()
        foreach ($c in @($byParent["$($p.ProcessId)"])) {
            if ($c -and $c.CreationDate -ge $p.CreationDate) { $tree += $c; $queue.Enqueue($c) }
        }
    }
    $tree
}

function Get-PrivateWs([int[]]$pids) {
    $set = [System.Collections.Generic.HashSet[int]]::new([int[]]$pids)
    $total = 0
    foreach ($r in Get-CimInstance Win32_PerfRawData_PerfProc_Process) {
        if ($set.Contains([int]$r.IDProcess)) { $total += [int64]$r.WorkingSetPrivate }
    }
    $total
}

$root = if ($Id) { Get-Process -Id $Id -ErrorAction SilentlyContinue }
        else { Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Sort-Object StartTime | Select-Object -First 1 }
if (-not $root) { throw "$ProcessName is not running" }

$tree = Get-Tree $root.Id
$pids = @($tree | ForEach-Object { [int]$_.ProcessId })
Write-Host "Measuring $($pids.Count) processes for $Seconds s:"
$tree | ForEach-Object { Write-Host ("  {0,-28} {1}" -f $_.Name, $_.ProcessId) }

$logical = [Environment]::ProcessorCount
# CPU time comes from the performance counters (100 ns units), which need no process handle, so this also works
# when FrameCulprit runs as admin and this script doesn't.
function Get-CpuTime {
    $set = [System.Collections.Generic.HashSet[int]]::new([int[]]$pids)
    $total = 0
    foreach ($r in Get-CimInstance Win32_PerfRawData_PerfProc_Process) {
        if ($set.Contains([int]$r.IDProcess)) { $total += [int64]$r.PercentProcessorTime }
    }
    $total / 10000
}

$cpu0 = Get-CpuTime
$sw = [Diagnostics.Stopwatch]::StartNew()
$ramSamples = @()
while ($sw.Elapsed.TotalSeconds -lt $Seconds) {
    $ramSamples += (Get-PrivateWs $pids) / 1MB
    Start-Sleep -Seconds 5
}
$cpu1 = Get-CpuTime
$elapsedMs = $sw.Elapsed.TotalMilliseconds

$cpuPct = ($cpu1 - $cpu0) / ($elapsedMs * $logical) * 100
$ram = $ramSamples | Measure-Object -Average -Maximum

Write-Host ''
Write-Host ("CPU  average: {0:N2} % of {1} logical processors" -f $cpuPct, $logical)
Write-Host ("RAM  average: {0:N0} MB   peak: {1:N0} MB (private working set)" -f $ram.Average, $ram.Maximum)
Write-Host ''
Write-Host 'Per process (private working set, MB):'
foreach ($r in Get-CimInstance Win32_PerfRawData_PerfProc_Process) {
    if ($pids -contains [int]$r.IDProcess) { Write-Host ("  {0,-28} {1,6:N1}" -f $r.Name, ($r.WorkingSetPrivate / 1MB)) }
}
