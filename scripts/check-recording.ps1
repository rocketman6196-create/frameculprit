# Checks that a recording shows as many different pictures as it has frames: a file can have the right number of
# frames and still stutter, because some pictures are in it several times and others not at all.
#
#   .\scripts\check-recording.ps1 "C:\Users\me\Videos\FrameCulprit\x recording.mp4" [-From 60] [-Seconds 20]
#   .\scripts\check-recording.ps1 test.mp4 -Numbered     # recorded from `cargo run --example test-window`
#
# With -Numbered it reads the number in each picture, so skipped pictures are counted too. Without it, a frame that
# equals the one before counts as a repeat; a game that stands still (a menu) repeats pictures by nature.
# Needs ffmpeg on the PATH.
param(
    [Parameter(Mandatory)][string]$Path,
    [double]$From = 0,
    [double]$Seconds = 20,
    [switch]$Numbered
)
$ErrorActionPreference = 'Stop'
$file = (Resolve-Path -LiteralPath $Path).Path
$work = Join-Path ([IO.Path]::GetTempPath()) "check-recording-$([guid]::NewGuid())"
New-Item -ItemType Directory $work | Out-Null
try {
    $cut = @('-v', 'error', '-ss', "$From", '-t', "$Seconds", '-i', $file, '-an', '-fps_mode', 'passthrough')
    if ($Numbered) {
        # 16 blocks across the top 64 rows, lowest bit first, white for 1.
        $raw = Join-Path $work 'bits.raw'
        ffmpeg @cut -vf 'crop=iw:32:0:16,scale=16:1:flags=area,format=gray' -f rawvideo $raw
        $bytes = [IO.File]::ReadAllBytes($raw)
        $numbers = for ($i = 0; $i + 16 -le $bytes.Length; $i += 16) {
            $n = 0
            for ($b = 0; $b -lt 16; $b++) { if ($bytes[$i + $b] -gt 127) { $n += 1 -shl $b } }
            $n
        }
        $steps = for ($i = 1; $i -lt $numbers.Count; $i++) { $numbers[$i] - $numbers[$i - 1] }
        $same = @($steps | ForEach-Object { $_ -eq 0 })
        $skipped = @($steps | Where-Object { $_ -gt 1 }).Count
    }
    else {
        # ffmpeg can't take a Windows path inside a filter, so it writes into the current folder.
        Push-Location $work
        try {
            ffmpeg @cut -vf 'scale=640:360,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=diff.txt' -f null -
        }
        finally { Pop-Location }
        $values = Select-String -Path (Join-Path $work 'diff.txt') -Pattern 'YAVG=([\d.]+)' | ForEach-Object {
            [double]::Parse($_.Matches[0].Groups[1].Value, [Globalization.CultureInfo]::InvariantCulture)
        }
        $same = @($values | ForEach-Object { $_ -lt 0.15 })
        $skipped = $null
    }
    if ($same.Count -eq 0) { throw "No frames read from $file." }
    $repeats = @($same | Where-Object { $_ }).Count
    $hold = 1; $longest = 1
    foreach ($s in $same) { if ($s) { $hold++; $longest = [Math]::Max($longest, $hold) } else { $hold = 1 } }
    [pscustomobject]@{
        Frames        = $same.Count + 1
        Repeats       = $repeats
        RepeatPercent = [Math]::Round(100 * $repeats / $same.Count, 1)
        LongestHold   = $longest
        Skips         = $skipped
    }
}
finally { Remove-Item $work -Recurse -Force }
