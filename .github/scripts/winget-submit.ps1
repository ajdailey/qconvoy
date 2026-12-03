# Opens the microsoft/winget-pkgs pull request for the manifests in $Manifest with
# `wingetcreate submit`, which forks winget-pkgs to the token user's account when needed.
# $env:WINGET_PAT is a classic personal access token with public_repo; $env:TAG the release tag.
# Ends with a notice, submitting nothing, when the token is missing, the tag is not final
# (v<digits and dots>), winget-pkgs holds the version, or an open pull request's title names
# the package and version. With $env:WINGET_DRY_RUN 'true' every check runs and reports, and
# the submit is printed instead of run. Reads winget-pkgs with $env:GH_TOKEN.
param([Parameter(Mandatory)] [string] $Manifest)
$ErrorActionPreference = 'Stop'

$upstream = 'microsoft/winget-pkgs'
$dryRun = $env:WINGET_DRY_RUN -eq 'true'

# Prints $Message as a notice and, unless this is a dry run, ends the script.
function Stop-Submit([string] $Message) {
  Write-Output "::notice::$Message"
  if (-not $dryRun) { exit 0 }
}

# The value of $Key in the version manifest.
function Get-Field([string] $Key) {
  $file = Get-ChildItem $Manifest -Filter '*.yaml' |
    Where-Object { $_.Name -notlike '*.installer.yaml' -and $_.Name -notlike '*.locale.*' } |
    Select-Object -First 1
  ((Get-Content $file.FullName) -match "^${Key}: ") -replace "^${Key}: ", ''
}

# True when $Path exists in winget-pkgs.
function Test-Upstream([string] $Path) {
  & gh api "repos/$upstream/contents/$Path" --silent 2>$null
  $LASTEXITCODE -eq 0
}

$id = Get-Field 'PackageIdentifier'
$version = Get-Field 'PackageVersion'
if ($env:TAG -clike 'v*' -and $env:TAG -cne "v$version") { throw "the manifests are version $version, not $env:TAG" }
if (-not $env:WINGET_PAT) { Stop-Submit "No WINGET_PAT secret; $env:TAG not submitted to $upstream" }
if ($env:TAG -notmatch '^v[0-9]+(\.[0-9]+)*$') { Stop-Submit "$env:TAG is not a final tag; not submitted to $upstream" }

$publisher = $id.Split('.')[0]
$packageDir = "manifests/$($publisher.Substring(0, 1).ToLowerInvariant())/$($id.Replace('.', '/'))"
if (Test-Upstream "$packageDir/$version") { Stop-Submit "$upstream already holds $packageDir/$version" }
$query = "repo:$upstream is:pr is:open in:title `"$id`" `"$version`""
$open = & gh api -X GET search/issues -f "q=$query" --jq '.items[0].html_url // empty'
if ($LASTEXITCODE -ne 0) { throw "the pull request search exited $LASTEXITCODE" }
if ($open) { Stop-Submit "$open is already open for $id $version" }

$title = if (Test-Upstream $packageDir) { "New version: $id version $version" } else { "New package: $id version $version" }
if ($dryRun) {
  Write-Output "Dry run: would run wingetcreate submit --prtitle `"$title`" --no-open --token <WINGET_PAT> $Manifest"
  exit 0
}
& wingetcreate.exe submit --prtitle $title --no-open --token $env:WINGET_PAT $Manifest
if ($LASTEXITCODE -ne 0) { throw "wingetcreate submit exited $LASTEXITCODE" }
