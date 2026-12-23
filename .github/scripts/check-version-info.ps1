# Checks the version information Windows reads from each program in the $env:TARGET portable zip
# in dist\: CompanyName and ProductName QConvoy, the program's FileDescription and
# OriginalFilename, the copyright, and FileVersion, ProductVersion and the fixed file version
# from the workspace version in Cargo.toml. Run with pwsh from the repository root.
$ErrorActionPreference = 'Stop'

$line = Select-String -LiteralPath 'Cargo.toml' -Pattern '^version = "(\d+)\.(\d+)\.(\d+)"' | Select-Object -First 1
if ($null -eq $line) { throw 'Cargo.toml has no workspace version' }
$g = $line.Matches[0].Groups
$version = "$($g[1].Value).$($g[2].Value).$($g[3].Value)"

$work = Join-Path $env:RUNNER_TEMP 'version-info'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
Expand-Archive -LiteralPath (Get-Item "dist\qconvoy-*-$env:TARGET-portable.zip").FullName -DestinationPath $work

$programs = [ordered]@{
  'qconvoy.exe' = 'QConvoy'
  'qconvoy-send.exe' = 'QConvoy Send'
  'qconvoy-receive.exe' = 'QConvoy Receive'
}
foreach ($name in $programs.Keys) {
  $info = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $work "qconvoy\$name"))
  $expected = [ordered]@{
    CompanyName = 'QConvoy'
    ProductName = 'QConvoy'
    FileDescription = $programs[$name]
    OriginalFilename = $name
    LegalCopyright = 'Copyright 2026 Adam Dailey'
    FileVersion = $version
    ProductVersion = $version
    FixedFileVersion = "$version.0"
  }
  $fixed = "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart).$($info.FilePrivatePart)"
  foreach ($field in $expected.Keys) {
    $actual = if ($field -eq 'FixedFileVersion') { $fixed } else { $info.$field }
    if ($actual -ne $expected[$field]) { throw "$name ${field} is '$actual', expected '$($expected[$field])'" }
  }
  Write-Output "PASS: $name $($info.FileDescription) $($info.FileVersion)"
}
Remove-Item -Recurse -Force $work
