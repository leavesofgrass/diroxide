<#
.SYNOPSIS
  Runs chosen tests many times with nextest's hunt profile, to catch a
  hang, and stops at the first round that fails.

.DESCRIPTION
  For the Hang hunt workflow on GitHub's Windows runner (see
  docs/dev/building.md, "When a test hangs"). Not for a person's own
  computer: it runs the tests hundreds of times.

  Its inputs come from environment variables:

  HUNT_COUNT    the number of rounds, a whole number from 1 to 5000.
  HUNT_FILTER   a nextest filter; empty means the two tests that hung.
  HUNT_THREADS  nextest's test threads; empty means nextest's own count.

  Each round runs cargo nextest run --workspace --all-features --profile
  hunt with the filter, the same flags as CI's test job, so the test
  programs are the ones CI runs. A round's output goes to a file and is
  shown only when the round fails, so a long hunt's log stays short.

  Beside the rounds a sampler looks every 10 seconds at the running test
  programs (each one's command line holds --exact, as nextest starts it)
  and writes a line for each that is older than 20 seconds: the time, the
  test's name, the process id, its age, its processor seconds and its
  thread count. A stuck test whose processor seconds climb is spinning; one
  whose processor seconds stand still is waiting on something. The lines
  go to samples.txt in the hunt folder under the runner's temporary
  folder, which the workflow uploads.

  Every message puts its meaning first, in words, with no color and no
  symbol that carries meaning. The last line says Pass or Stopped.
#>
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# The two tests that hung, each tied to its package so that nextest need
# not list the other test programs.
$defaultFilter = '(package(diroxide-tui) & test(=group_colors::without_color_and_in_high_contrast_the_rows_stay_plain)) | (package(diroxide-gui) & test(=every_purpose::every_dialog_purpose_opens_part_three))'

$rawCount = "$env:HUNT_COUNT".Trim()
if ($rawCount -notmatch '^[0-9]{1,4}$' -or [int] $rawCount -lt 1 -or [int] $rawCount -gt 5000) {
    Write-Output "Refused: the count must be a whole number from 1 to 5000, not '$rawCount'."
    exit 2
}
$count = [int] $rawCount

$filter = "$env:HUNT_FILTER".Trim()
if ($filter -eq '') {
    $filter = $defaultFilter
    $filterWords = 'the two tests that hung'
}
else {
    $filterWords = $filter
}

$rawThreads = "$env:HUNT_THREADS".Trim()
$threads = 0
if ($rawThreads -ne '') {
    if ($rawThreads -notmatch '^[0-9]{1,3}$' -or [int] $rawThreads -lt 1 -or [int] $rawThreads -gt 256) {
        Write-Output "Refused: the threads must be empty or a whole number from 1 to 256, not '$rawThreads'."
        exit 2
    }
    $threads = [int] $rawThreads
}
$threadWords = if ($threads -gt 0) { "$threads" } else { "nextest's own count" }

$temp = $env:RUNNER_TEMP
if ([string]::IsNullOrEmpty($temp)) {
    $temp = [System.IO.Path]::GetTempPath()
}
$huntDir = Join-Path $temp 'hang-hunt'
New-Item -ItemType Directory -Force -Path $huntDir | Out-Null
$samplesFile = Join-Path $huntDir 'samples.txt'
$roundLog = Join-Path $huntDir 'round.txt'
Set-Content -LiteralPath $samplesFile -Value 'Samples of test programs older than 20 seconds:' -Encoding utf8

Write-Output "Hang hunt: $count rounds of $filterWords."
Write-Output "Test threads: $threadWords."
Write-Output "Samples go to: $samplesFile"

$sampler = Start-Job -ArgumentList $samplesFile -ScriptBlock {
    param($out)
    while ($true) {
        $now = Get-Date
        $procs = @()
        try {
            $procs = @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop |
                    Where-Object { $_.CommandLine -and $_.CommandLine.Contains('--exact') })
        }
        catch {
            $procs = @()
        }
        foreach ($p in $procs) {
            if (-not $p.CreationDate) {
                continue
            }
            $age = [int] ($now - $p.CreationDate).TotalSeconds
            if ($age -lt 20) {
                continue
            }
            # Kernel and user time are counted in units of 100 ns.
            $cpu = [math]::Round(([double] $p.KernelModeTime + [double] $p.UserModeTime) / 10000000, 1)
            # The test's name: the first word after the program that is not
            # a flag. Every test program is named it-HASH.exe, so the
            # program's name alone tells nothing.
            $words = @($p.CommandLine -split ' +' | Select-Object -Skip 1 |
                    Where-Object { $_ -and -not $_.StartsWith('-') })
            $name = if ($words.Count -gt 0) { $words[0] } else { 'unknown test' }
            $fields = @($now.ToString('HH:mm:ss'), $name, $p.ProcessId, $age, $cpu, $p.ThreadCount)
            $line = '{0} {1}, process {2}, age {3} s, processor {4} s, threads {5}' -f $fields
            Add-Content -LiteralPath $out -Value $line -Encoding utf8
        }
        Start-Sleep -Seconds 10
    }
}

$cargoArgs = @(
    'nextest', 'run', '--workspace', '--all-features', '--profile', 'hunt',
    '--status-level', 'slow', '--final-status-level', 'slow',
    '-E', $filter
)
if ($threads -gt 0) {
    $cargoArgs += @('--test-threads', "$threads")
}

$clock = [System.Diagnostics.Stopwatch]::StartNew()
$failed = 0
try {
    for ($round = 1; $round -le $count; $round++) {
        # Cargo writes its progress to standard error; a round is judged by
        # its exit code alone.
        $ErrorActionPreference = 'Continue'
        & cargo @cargoArgs *> $roundLog
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code -ne 0) {
            $failed = $round
            break
        }
        if ($round -eq 1) {
            # Says once what a round runs, from nextest's own summary, so a
            # filter that chose the wrong tests is seen at the start of a
            # long hunt and not after it.
            $ran = @(Select-String -LiteralPath $roundLog -SimpleMatch 'tests run:' |
                    ForEach-Object { $_.Line.Trim() })
            if ($ran.Count -gt 0) {
                Write-Output ('Round 1 ran: ' + $ran[-1])
            }
            else {
                Write-Output 'Round 1 passed, but nextest gave no summary line.'
            }
        }
        if ($round % 25 -eq 0 -and $round -lt $count) {
            $seconds = [int] $clock.Elapsed.TotalSeconds
            Write-Output "Round $round of $count passed, $seconds s so far."
        }
    }
}
finally {
    Stop-Job -Job $sampler -ErrorAction SilentlyContinue
    Remove-Job -Job $sampler -Force -ErrorAction SilentlyContinue
}

$seconds = [int] $clock.Elapsed.TotalSeconds
if ($failed -gt 0) {
    Write-Output "Stopped at round $failed of ${count}: a test failed or hung."
    Write-Output "Time so far: $seconds s. The round's output, from nextest:"
    Get-Content -LiteralPath $roundLog
    Write-Output 'The sampler, last 60 lines:'
    Get-Content -LiteralPath $samplesFile -Tail 60
    exit 1
}
Write-Output "Pass: $count of $count rounds in $seconds s, no hang and no failure."
exit 0
