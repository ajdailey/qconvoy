# Checks the version information Windows reads from the $env:TARGET setup in dist\, from the
# uninstall.exe and uninstall-worker.exe in it and from each program in the portable zip:
# CompanyName and ProductName QConvoy, the FileDescription and OriginalFilename, the copyright, and
# FileVersion, ProductVersion and the fixed file version from the version in the setup's name. Run
# with pwsh from the repository root. Needs 7-Zip.
$ErrorActionPreference = 'Stop'

$setup = Get-Item "dist\qconvoy-*-$env:TARGET-setup.exe"
if ($setup.Name -notmatch '^qconvoy-((\d+\.\d+\.\d+)\S*)-windows-') { throw "$($setup.Name) names no version" }
$version = $Matches[1]
$numbers = "$($Matches[2]).0"

$work = Join-Path $env:RUNNER_TEMP 'version-info'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
Expand-Archive -LiteralPath (Get-Item "dist\qconvoy-*-$env:TARGET-portable.zip").FullName -DestinationPath $work
$sevenZip = (Get-Command 7z.exe -ErrorAction SilentlyContinue).Source
if (-not $sevenZip) { $sevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe' }
& $sevenZip e -y "-o$work" $setup.FullName 'uninstall.exe' 'uninstall-worker.exe' -r | Out-Null
if ($LASTEXITCODE -ne 0) { throw "7-Zip exited $LASTEXITCODE extracting the uninstaller from $setup" }

$failed = @()
foreach ($file in @(
    @{ Path = "$work\qconvoy\qconvoy.exe"; Name = 'qconvoy.exe'; Description = 'QConvoy' },
    @{ Path = "$work\qconvoy\qconvoy-send.exe"; Name = 'qconvoy-send.exe'; Description = 'QConvoy Send' },
    @{ Path = "$work\qconvoy\qconvoy-receive.exe"; Name = 'qconvoy-receive.exe'; Description = 'QConvoy Receive' },
    @{ Path = $setup.FullName; Name = 'qconvoy-setup.exe'; Description = "QConvoy $version Setup" },
    @{ Path = "$work\uninstall.exe"; Name = 'uninstall.exe'; Description = "QConvoy $version Uninstall" },
    @{ Path = "$work\uninstall-worker.exe"; Name = 'uninstall-worker.exe'; Description = "QConvoy $version Uninstall" })) {
  $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($file.Path)
  $expected = [ordered]@{
    CompanyName = 'QConvoy'
    ProductName = 'QConvoy'
    FileDescription = $file.Description
    OriginalFilename = $file.Name
    LegalCopyright = 'Copyright 2026 Adam Dailey'
    FileVersion = $version
    ProductVersion = $version
    FixedFileVersion = $numbers
  }
  $fixed = "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart).$($info.FilePrivatePart)"
  $wrong = foreach ($field in $expected.Keys) {
    $actual = if ($field -eq 'FixedFileVersion') { $fixed } else { $info.$field }
    if ($actual -cne $expected[$field]) { "$($file.Name) $field is '$actual', expected '$($expected[$field])'" }
  }
  if ($wrong) { $failed += $wrong } else { Write-Output "PASS: $($file.Name) $($info.FileDescription) $($info.FileVersion)" }
}
Remove-Item -Recurse -Force $work
if ($failed) { throw ($failed -join "`n") }
