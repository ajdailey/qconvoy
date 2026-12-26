# Runs scripts/container.bat (Windows, through cmd.exe) or scripts/container.sh (Linux) with
# QCONVOY_CONTAINER_DRYRUN=1, and fails unless each subcommand prints the expected output
# directory, image-input hash, cache chmod line (container.sh as a non-root user) and docker
# compose run line, QCONVOY_OUT with a space resolves, a run from a linked worktree mounts the
# repository's git directory, and an unknown argument exits non-zero. On Windows it then checks that container.bat pauses before exit only
# when double-clicked, not when run from PowerShell with output redirected or from cmd /c.
$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$work = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath().TrimEnd('\', '/') }
$out = Join-Path $work 'out dir'
$dist = Join-Path $repo 'dist'
$failures = 0

$windows = $IsWindows -or $env:OS -eq 'Windows_NT'
$script = if ($windows) { Join-Path $repo 'scripts\container.bat' } else { Join-Path $repo 'scripts/container.sh' }
# container.bat passes -T to every command but shell; container.sh does the same when it has no
# terminal, as here.
$run = 'docker compose run --rm -T build'
$shell = 'docker compose run --rm build bash'

# The SHA-256 of docker/Dockerfile followed by each file its .dockerignore admits, in order.
$inputs = @('docker/Dockerfile') + @(Get-Content -LiteralPath (Join-Path $repo 'docker/Dockerfile.dockerignore') |
    Where-Object { $_.StartsWith('!') } | ForEach-Object { $_.Substring(1) })
$joined = New-Object System.IO.MemoryStream
foreach ($file in $inputs) {
  $bytes = [IO.File]::ReadAllBytes((Join-Path $repo $file))
  $joined.Write($bytes, 0, $bytes.Length)
}
$hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($joined.ToArray())).ToLowerInvariant()
$head = @("QCONVOY_DOCKERFILE_SHA256=$hash")
if (-not $windows -and (& id -u) -ne '0') {
  $head += 'docker compose run --rm -T --no-deps --user 0:0 --entrypoint chmod build -R a+rwX ' +
    '/opt/qconvoy/.cargo/registry /opt/qconvoy/.cargo/git /opt/qconvoy/target'
}

# Each case: the arguments, QCONVOY_OUT (or $null), the expected exit code and lines.
$cases = @(
  @('', $null, 0, @("QCONVOY_OUT=$dist"; $head; $run)),
  @('build', $null, 0, @("QCONVOY_OUT=$dist"; $head; $run)),
  @('gate', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/check.sh")),
  @('slow', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/slow-tests.sh")),
  @('repeat', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/repeat-test.sh")),
  @('gui', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/repeat-gui.sh")),
  @('fuzz', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/fuzz.sh")),
  @('coverage', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/coverage.sh dist/lcov.info")),
  @('shots', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run bash scripts/screenshots.sh")),
  @('clean', $null, 0, @("QCONVOY_OUT=$dist"; $head; "$run find dist -mindepth 1 -delete")),
  @('--rebuild shell', $null, 0, @("QCONVOY_OUT=$dist"; $head; $shell)),
  @('build', $out, 0, @("QCONVOY_OUT=$out"; $head; $run)),
  @('bogus', $null, -1, @()),
  @('gate build', $null, -1, @())
)

# Runs $path with $argText as a dry run; returns the exit code and the non-empty lines.
function Invoke-DryRun($path, $argText, $outDir) {
  if ($windows) {
    $info = New-Object System.Diagnostics.ProcessStartInfo $env:ComSpec
    $info.Arguments = "/d /s /c `"`"$path`" $argText`""
  } else {
    $info = New-Object System.Diagnostics.ProcessStartInfo 'bash'
    $info.Arguments = "`"$path`" $argText"
    $info.Environment['QCONVOY_CONTAINER_ENGINE'] = 'docker'
  }
  $info.UseShellExecute = $false
  $info.RedirectStandardInput = $true
  $info.RedirectStandardOutput = $true
  $info.RedirectStandardError = $true
  $info.Environment['QCONVOY_CONTAINER_DRYRUN'] = '1'
  if ($outDir) { $info.Environment['QCONVOY_OUT'] = $outDir } else { $info.Environment.Remove('QCONVOY_OUT') | Out-Null }
  $process = [System.Diagnostics.Process]::Start($info)
  $process.StandardInput.Close()
  $stdout = $process.StandardOutput.ReadToEnd()
  $null = $process.StandardError.ReadToEnd()
  if (-not $process.WaitForExit(60000)) { throw "'$argText' did not exit within 60 s" }
  $lines = @($stdout -split "`r?`n" | ForEach-Object { $_.TrimEnd() } | Where-Object { $_ -ne '' })
  return $process.ExitCode, $lines
}

# Prints PASS or FAIL for $name; returns 1 on a failure.
function Test-Lines($name, $lines, $want) {
  if (($lines -join "`n") -cne ($want -join "`n")) {
    Write-Host "FAIL: $name printed`n$($lines -join "`n")`nexpected`n$($want -join "`n")"
    return 1
  }
  Write-Host "PASS: $name"
  return 0
}

foreach ($case in $cases) {
  $argText, $outDir, $wantCode, $want = $case
  $code, $lines = Invoke-DryRun $script $argText $outDir
  $name = "$(Split-Path -Leaf $script) $argText".TrimEnd()
  if ($wantCode -lt 0) {
    if ($code -eq 0) { Write-Output "FAIL: $name exited 0"; $failures++ } else { Write-Output "PASS: $name" }
    continue
  }
  if ($code -ne $wantCode) { Write-Output "FAIL: $name exited $code"; $failures++; continue }
  $failures += Test-Lines $name $lines $want
}

# A linked worktree's .git file names a directory outside the mount: the run line mounts the
# repository's git directory read-only and points git at the worktree's entry in it.
$tree = Join-Path $work 'qconvoy-worktree'
git -C $repo worktree add --quiet --detach $tree HEAD
if ($LASTEXITCODE -ne 0) { throw 'git worktree add failed' }
try {
  $common = (git -C $repo rev-parse --path-format=absolute --git-common-dir).Trim()
  $entry = Split-Path -Leaf (git -C $tree rev-parse --absolute-git-dir).Trim()
  $treeScript = Join-Path (Join-Path $tree 'scripts') (Split-Path -Leaf $script)
  $git = if ($windows) { "-v `"${common}:/git:ro`" -e `"GIT_DIR=/git/worktrees/$entry`"" } else { "-v ${common}:/git:ro -e GIT_DIR=/git/worktrees/$entry" }
  $gitRun = "docker compose run --rm -T $git -e GIT_WORK_TREE=/work build"
  $code, $lines = Invoke-DryRun $treeScript 'gate' $null
  $name = "$(Split-Path -Leaf $script) gate from a worktree"
  if ($code -ne 0) {
    Write-Output "FAIL: $name exited $code"
    $failures++
  } else {
    $failures += Test-Lines $name $lines @("QCONVOY_OUT=$(Join-Path $tree 'dist')"; $head; "$gitRun bash scripts/check.sh")
  }
} finally {
  git -C $repo worktree remove --force $tree
}

if ($windows) {
  # Pause cases run without the dry run, with PATH a folder holding only where.exe, so each fails
  # before docker; windows-2025 finds docker with PATH System32 alone. stdin is closed: a pause
  # prints its prompt and returns instead of waiting.
  Write-Output "docker on this runner: $((Get-Command docker -ErrorAction SilentlyContinue).Source)"
  $noDocker = Join-Path $work 'path-without-docker'
  New-Item -ItemType Directory -Force -Path $noDocker | Out-Null
  Copy-Item -Force (Join-Path $env:SystemRoot 'System32\where.exe') $noDocker
  $pwsh = (Get-Process -Id $PID).Path
  $log = Join-Path $work 'container-pause.log'
  $batQ = $script -replace "'", "''"
  $logQ = $log -replace "'", "''"
  # Each case: name, program, arguments, expected message, expected exit code, whether it must
  # pause. PowerShell runs a .bat as cmd /c "<path> args", so cmdcmdline names the script; the
  # last case is Explorer's double-click line.
  $pauseCases = @(
    @('PowerShell, redirected: container.bat bogus', $pwsh,
      "-NoProfile -NonInteractive -Command `"& '$batQ' bogus > '$logQ' 2>&1; exit `$LASTEXITCODE`"",
      'unknown or extra argument', 2, $false),
    @('PowerShell, redirected: container.bat gate', $pwsh,
      "-NoProfile -NonInteractive -Command `"& '$batQ' gate > '$logQ' 2>&1; exit `$LASTEXITCODE`"",
      'Docker is required', 1, $false),
    @('PowerShell, redirected: container.bat', $pwsh,
      "-NoProfile -NonInteractive -Command `"& '$batQ' > '$logQ' 2>&1; exit `$LASTEXITCODE`"",
      'Docker is required', 1, $false),
    @('cmd /c: container.bat', $env:ComSpec, "/d /c `"`"$script`"`"", 'Docker is required', 1, $false),
    @('double-click: container.bat', $env:ComSpec, "/d /c `"`"$script`" `"", 'Docker is required', 1, $true)
  )
  foreach ($case in $pauseCases) {
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $info = New-Object System.Diagnostics.ProcessStartInfo $case[1]
    $info.Arguments = $case[2]
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.Environment['PATH'] = $noDocker
    $info.Environment.Remove('QCONVOY_CONTAINER_DRYRUN') | Out-Null
    $info.Environment.Remove('QCONVOY_OUT') | Out-Null
    $process = [System.Diagnostics.Process]::Start($info)
    $process.StandardInput.Close()
    $read = $process.StandardOutput.ReadToEndAsync()
    if (-not $process.WaitForExit(60000)) {
      $process.Kill($true)
      Write-Output "FAIL: $($case[0]) did not exit within 60 s"; $failures++; continue
    }
    $got = $read.Result
    if (Test-Path -LiteralPath $log) { $got += Get-Content -Raw -LiteralPath $log }
    $paused = $got.Contains('Press any key')
    if ($process.ExitCode -ne $case[4] -or -not $got.Contains($case[3]) -or $paused -ne $case[5]) {
      Write-Output "FAIL: $($case[0]) exited $($process.ExitCode), paused $paused, printed`n$got"
      $failures++
    } else {
      Write-Output "PASS: $($case[0])"
    }
  }
}

if ($failures -gt 0) { throw "$failures container argument case(s) failed" }
