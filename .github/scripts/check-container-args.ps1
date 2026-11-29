# Runs scripts/container.bat (Windows, through cmd.exe) or scripts/container.sh (Linux) with
# QCONVOY_CONTAINER_DRYRUN=1, and fails unless each subcommand prints the expected output
# directory and docker compose run line, QCONVOY_OUT with a space resolves, and an unknown
# argument exits non-zero.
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

# Each case: the arguments, QCONVOY_OUT (or $null), the expected exit code and lines.
$cases = @(
  @('', $null, 0, @("QCONVOY_OUT=$dist", $run)),
  @('build', $null, 0, @("QCONVOY_OUT=$dist", $run)),
  @('gate', $null, 0, @("QCONVOY_OUT=$dist", "$run bash scripts/check.sh")),
  @('slow', $null, 0, @("QCONVOY_OUT=$dist", "$run bash scripts/slow-tests.sh")),
  @('fuzz', $null, 0, @("QCONVOY_OUT=$dist", "$run bash scripts/fuzz.sh")),
  @('clean', $null, 0, @("QCONVOY_OUT=$dist", "$run find dist -mindepth 1 -delete")),
  @('--rebuild shell', $null, 0, @("QCONVOY_OUT=$dist", $shell)),
  @('build', $out, 0, @("QCONVOY_OUT=$out", $run)),
  @('bogus', $null, -1, @()),
  @('gate build', $null, -1, @())
)

foreach ($case in $cases) {
  $argText, $outDir, $wantCode, $want = $case
  if ($windows) {
    $info = New-Object System.Diagnostics.ProcessStartInfo $env:ComSpec
    $info.Arguments = "/d /s /c `"`"$script`" $argText`""
  } else {
    $info = New-Object System.Diagnostics.ProcessStartInfo 'bash'
    $info.Arguments = "`"$script`" $argText"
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
  $name = "$(Split-Path -Leaf $script) $argText".TrimEnd()
  if ($wantCode -lt 0) {
    if ($process.ExitCode -eq 0) { Write-Output "FAIL: $name exited 0"; $failures++ } else { Write-Output "PASS: $name" }
    continue
  }
  if ($process.ExitCode -ne $wantCode) { Write-Output "FAIL: $name exited $($process.ExitCode)"; $failures++; continue }
  $lines = @($stdout -split "`r?`n" | ForEach-Object { $_.TrimEnd() } | Where-Object { $_ -ne '' })
  if (($lines -join "`n") -cne ($want -join "`n")) {
    Write-Output "FAIL: $name printed`n$($lines -join "`n")`nexpected`n$($want -join "`n")"
    $failures++
  } else {
    Write-Output "PASS: $name"
  }
}

if ($failures -gt 0) { throw "$failures container argument case(s) failed" }
