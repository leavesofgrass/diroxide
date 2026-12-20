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
  HUNT_STACKS_AFTER  seconds, a whole number from 20 to 600; empty means
                45. A test program at least this old is a candidate for
                stacks (see below).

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

  Stacks. On GitHub's runner only (GITHUB_ACTIONS is true), and only when
  the debugger cdb.exe of this machine's architecture is already there
  (x64 under Windows Kits\10\Debuggers in the 32-bit program files
  folder), the sampler also writes the stacks of every thread of a stuck
  test program to stacks-PID.txt in the hunt folder. It takes them of a
  program at least HUNT_STACKS_AFTER seconds old whose processor seconds
  did not change since the sampler's last look at it, or of any program
  at least twice that old, at most once a program and at most 3 in a
  hunt. The debugger attaches without taking the program over (-pv),
  reads symbols only from the test program's own folder (-y), so no
  symbol server is asked and nothing is downloaded, writes up to 40
  frames of every thread, and detaches. It shows no window, its input is
  closed so it cannot wait for typing, and it is stopped after 60
  seconds. While it is attached it holds the test program's threads
  still, and while it runs (up to 60 seconds) the sampler writes no
  samples. If the debugger cannot start or writes nothing, the stacks
  file says so in one line. At the end, on a pass and on a stop alike,
  each stacks file is printed, up to 1500 lines of it; the whole file is
  in the uploaded hunt folder.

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

$rawStacksAfter = "$env:HUNT_STACKS_AFTER".Trim()
$stacksAfter = 45
if ($rawStacksAfter -ne '') {
    if ($rawStacksAfter -notmatch '^[0-9]{1,3}$' -or [int] $rawStacksAfter -lt 20 -or [int] $rawStacksAfter -gt 600) {
        Write-Output "Refused: the stacks limit must be empty or a whole number from 20 to 600, not '$rawStacksAfter'."
        exit 2
    }
    $stacksAfter = [int] $rawStacksAfter
}

# The debugger for this machine, only if it is already there. Nothing is
# installed or downloaded for it.
$debugger = ''
if ("$env:GITHUB_ACTIONS" -ne 'true') {
    $debuggerWords = 'Not on GitHub Actions, so no stacks will be taken.'
}
else {
    $arch = "$env:PROCESSOR_ARCHITECTURE"
    $archFolder = if ($arch -eq 'AMD64') { 'x64' } else { $arch.ToLowerInvariant() }
    $programFiles32 = "${env:ProgramFiles(x86)}"
    if ($archFolder -ne '' -and $programFiles32 -ne '') {
        $candidate = [System.IO.Path]::Combine($programFiles32, 'Windows Kits', '10', 'Debuggers', $archFolder, 'cdb.exe')
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            $debugger = $candidate
        }
    }
    if ($debugger -eq '') {
        $debuggerWords = 'No debugger for this machine was found; no stacks will be taken.'
    }
    else {
        $debuggerWords = "Debugger for the stacks: $debugger"
    }
}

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
Write-Output "Stacks are taken of a test older than $stacksAfter s."
Write-Output $debuggerWords

$sampler = Start-Job -ArgumentList $samplesFile, $huntDir, $debugger, $stacksAfter -ScriptBlock {
    param($out, $dir, $debugger, $limit)
    # A job does not inherit the script's error preference or strict mode,
    # so what must be caught says -ErrorAction Stop itself.
    $lastCpu = @{}
    $done = New-Object 'System.Collections.Generic.List[int]'
    $written = 0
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

            # Stacks: of a program old enough whose processor seconds stood
            # still since the last look, or of one twice as old whatever
            # they do; once a program, 3 in a hunt.
            $procId = [int] $p.ProcessId
            $previous = $null
            if ($lastCpu.ContainsKey($procId)) {
                $previous = $lastCpu[$procId]
            }
            $lastCpu[$procId] = $cpu
            if ([string]::IsNullOrEmpty($debugger) -or $written -ge 3 -or $done.Contains($procId) -or $age -lt $limit) {
                continue
            }
            $still = ($null -ne $previous) -and ($previous -eq $cpu)
            if (-not $still -and $age -lt 2 * $limit) {
                continue
            }
            $done.Add($procId)
            $written++
            $lines = New-Object 'System.Collections.Generic.List[string]'
            $symbols = ''
            $exe = "$($p.ExecutablePath)"
            if ($exe -ne '') {
                $symbols = [System.IO.Path]::GetDirectoryName($exe)
            }
            if ([string]::IsNullOrEmpty($symbols)) {
                $symbols = ''
                $lines.Add("Stacks of $line; the program's path was not known, so no symbol folder was given.")
            }
            else {
                $lines.Add("Stacks of $line")
            }
            $stacksFile = ''
            try {
                $stacksFile = Join-Path $dir ('stacks-{0}.txt' -f $procId) -ErrorAction Stop
                $info = New-Object System.Diagnostics.ProcessStartInfo
                $info.FileName = $debugger
                $info.ArgumentList.Add('-pv')
                $info.ArgumentList.Add('-p')
                $info.ArgumentList.Add("$procId")
                if ($symbols -ne '') {
                    $info.ArgumentList.Add('-y')
                    $info.ArgumentList.Add($symbols)
                }
                $info.ArgumentList.Add('-c')
                # 0n40 is decimal 40: the debugger reads a bare number as hex.
                $info.ArgumentList.Add('~*k 0n40; qd')
                $info.UseShellExecute = $false
                $info.CreateNoWindow = $true
                $info.RedirectStandardOutput = $true
                $info.RedirectStandardError = $true
                $info.RedirectStandardInput = $true
                $run = [System.Diagnostics.Process]::Start($info)
                $outRead = $run.StandardOutput.ReadToEndAsync()
                $errRead = $run.StandardError.ReadToEndAsync()
                # End of file at once, so the debugger cannot wait for typing.
                $run.StandardInput.Close()
                $stopped = $false
                if (-not $run.WaitForExit(60000)) {
                    $stopped = $true
                    try {
                        $run.Kill($true)
                    }
                    catch {
                        $lines.Add('The debugger could not be stopped: ' + $_.Exception.Message)
                    }
                    $null = $run.WaitForExit(5000)
                }
                $text = ''
                if ($outRead.Wait(5000)) {
                    $text += $outRead.Result
                }
                if ($errRead.Wait(5000)) {
                    $text += $errRead.Result
                }
                if ($text.Trim() -eq '') {
                    $lines.Add('The debugger wrote nothing.')
                }
                else {
                    $lines.Add($text.TrimEnd())
                }
                if ($stopped) {
                    $lines.Add('The debugger did not end within 60 s and was stopped.')
                }
            }
            catch {
                $lines.Add('The debugger could not be run: ' + $_.Exception.Message)
            }
            try {
                if ($stacksFile -eq '') {
                    $stacksFile = [System.IO.Path]::Combine($dir, ('stacks-{0}.txt' -f $procId))
                }
                Set-Content -LiteralPath $stacksFile -Value $lines -Encoding utf8 -ErrorAction Stop
            }
            catch {
                Add-Content -LiteralPath $out -Value ('Stacks file not written: ' + $_.Exception.Message) -Encoding utf8 -ErrorAction SilentlyContinue
            }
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

# Prints each stacks file the sampler wrote, up to 1500 lines of it.
function Write-Stacks {
    $files = @(Get-ChildItem -LiteralPath $huntDir -Filter 'stacks-*.txt' -File | Sort-Object -Property Name)
    foreach ($file in $files) {
        Write-Output "Stacks of a test program, from $($file.Name). The whole file is also in the hang-hunt artifact."
        Get-Content -LiteralPath $file.FullName -TotalCount 1500
    }
}

$seconds = [int] $clock.Elapsed.TotalSeconds
if ($failed -gt 0) {
    Write-Output "Stopped at round $failed of ${count}: a test failed or hung."
    Write-Output "Time so far: $seconds s. The round's output, from nextest:"
    Get-Content -LiteralPath $roundLog
    Write-Output 'The sampler, last 60 lines:'
    Get-Content -LiteralPath $samplesFile -Tail 60
    Write-Stacks
    exit 1
}
Write-Stacks
Write-Output "Pass: $count of $count rounds in $seconds s, no hang and no failure."
exit 0
