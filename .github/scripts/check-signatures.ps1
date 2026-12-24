# Checks the Authenticode signature of every .exe the $env:TARGET packages in dist\ deliver: the
# setup, each .exe in the portable zip, and each .exe in a per-user install into a temporary
# folder, uninstall.exe and uninstall-worker.exe included. With $env:EXPECT_SIGNED true each must be Valid, signed by
# CN=Adam Dailey and carry an RFC 3161 timestamp; otherwise each must be NotSigned. Prints only
# the signer's CN. The setup's FileDescription must be "QConvoy <version> Setup", and that of
# uninstall.exe and uninstall-worker.exe "QConvoy <version> Uninstall". Run with pwsh from the
# repository root with no per-user QConvoy installed.
$ErrorActionPreference = 'Stop'

$signed = $env:EXPECT_SIGNED -eq 'true'
$work = Join-Path $env:RUNNER_TEMP 'signatures'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null

# The PKCS #7 blob of the first WIN_CERTIFICATE in the PE file $Path; $null without one.
function Get-Pkcs7([string] $Path) {
  $bytes = [IO.File]::ReadAllBytes($Path)
  $pe = [BitConverter]::ToInt32($bytes, 0x3C)
  $optional = $pe + 24
  # The security directory, entry 4: PE32 directories start 96 bytes into the optional
  # header, PE32+ 112.
  $directories = if ([BitConverter]::ToUInt16($bytes, $optional) -eq 0x20B) { $optional + 112 } else { $optional + 96 }
  $offset = [BitConverter]::ToInt32($bytes, $directories + 32)
  $size = [BitConverter]::ToInt32($bytes, $directories + 36)
  if ($offset -le 0 -or $size -le 8 -or $offset + $size -gt $bytes.Length) { return $null }
  # WIN_CERTIFICATE: dwLength, wRevision, wCertificateType, then the blob.
  $length = [BitConverter]::ToInt32($bytes, $offset)
  if ($length -le 8 -or $length -gt $size) { return $null }
  , $bytes[($offset + 8)..($offset + $length - 1)]
}

# True when the signature of $Path carries an RFC 3161 timestamp: the signer's unsigned
# attribute szOID_RFC3161_counterSign (1.3.6.1.4.1.311.3.3.1).
function Test-Rfc3161([string] $Path) {
  $blob = Get-Pkcs7 $Path
  if ($null -eq $blob) { return $false }
  $cms = New-Object Security.Cryptography.Pkcs.SignedCms
  $cms.Decode([byte[]] $blob)
  foreach ($attribute in $cms.SignerInfos[0].UnsignedAttributes) {
    if ($attribute.Oid.Value -eq '1.3.6.1.4.1.311.3.3.1') { return $true }
  }
  $false
}

function Assert-Signature([string] $Path, [string] $What) {
  $s = Get-AuthenticodeSignature -LiteralPath $Path
  if ($signed) {
    if ($s.Status -ne 'Valid') { throw "$What signature is $($s.Status): $($s.StatusMessage)" }
    $cn = $s.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
    if ($cn -ne 'Adam Dailey') { throw "$What signer is CN=$cn" }
    if ($null -eq $s.TimeStamperCertificate) { throw "$What signature has no timestamp" }
    if (-not (Test-Rfc3161 $Path)) { throw "$What timestamp is not RFC 3161" }
    Write-Output "PASS: $What Valid, CN=$cn, RFC 3161 timestamp"
  } else {
    if ($s.Status -ne 'NotSigned') { throw "$What signature is $($s.Status), expected NotSigned" }
    Write-Output "PASS: $What NotSigned"
  }
}

# Every .exe under $Dir, each by its path relative to $Dir; throws unless $Expected are among them.
function Assert-Folder([string] $Dir, [string] $What, [string[]] $Expected) {
  $exes = @(Get-ChildItem -LiteralPath $Dir -Recurse -File -Filter '*.exe' | Sort-Object FullName)
  $names = @($exes | ForEach-Object { $_.FullName.Substring($Dir.Length + 1) })
  foreach ($name in $Expected) {
    if ($names -notcontains $name) { throw "$What holds no $name" }
  }
  foreach ($exe in $exes) { Assert-Signature $exe.FullName "$What $($exe.FullName.Substring($Dir.Length + 1))" }
}

$programs = @('qconvoy.exe', 'qconvoy-send.exe', 'qconvoy-receive.exe')
$setup = (Get-Item "dist\qconvoy-*-$env:TARGET-setup.exe").FullName
$version = (Split-Path -Leaf $setup) -replace '^qconvoy-', '' -replace "-$env:TARGET-setup\.exe$", ''
Assert-Signature $setup 'setup'

# Throws unless the FileDescription of $Path is "QConvoy $version $Role".
function Assert-Description([string] $Path, [string] $Role) {
  $expected = "QConvoy $version $Role"
  $actual = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path).FileDescription
  if ($actual -ne $expected) { throw "$(Split-Path -Leaf $Path) FileDescription is '$actual', expected '$expected'" }
  Write-Output "PASS: $(Split-Path -Leaf $Path) FileDescription $actual"
}
Assert-Description $setup 'Setup'

$portable = Join-Path $work 'portable'
Expand-Archive -LiteralPath (Get-Item "dist\qconvoy-*-$env:TARGET-portable.zip").FullName -DestinationPath $portable
Assert-Folder (Join-Path $portable 'qconvoy') 'portable zip' $programs

$installed = Join-Path $work 'installed'
# /D= is the last argument and takes the rest of the line unquoted.
$process = Start-Process -FilePath $setup -ArgumentList '/S', '/USER', "/D=$installed" -PassThru
if (-not $process.WaitForExit(300000)) { throw 'setup /S /USER did not exit within 300 s' }
if ($process.ExitCode -ne 0) { throw "setup /S /USER exited $($process.ExitCode)" }
try {
  Assert-Folder $installed 'installed' ($programs + 'uninstall.exe' + 'uninstall-worker.exe')
  Assert-Description (Join-Path $installed 'uninstall.exe') 'Uninstall'
  Assert-Description (Join-Path $installed 'uninstall-worker.exe') 'Uninstall'
} finally {
  # Run in place, the uninstaller returns its exit code and leaves uninstall.exe to its caller.
  $err = Join-Path $work 'uninstall.err'
  $process = Start-Process -FilePath (Join-Path $installed 'uninstall.exe') -ArgumentList '/S', "_?=$installed" -RedirectStandardError $err -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw 'uninstall /S did not exit within 300 s' }
  if ($process.ExitCode -ne 0) { throw "uninstall /S exited $($process.ExitCode): $(Get-Content -LiteralPath $err -Raw)" }
  # uninstall.exe stays locked for a moment after its process exits (measured on
  # windows-11-arm): retry the delete for up to 30 s.
  $deadline = (Get-Date).AddSeconds(30)
  while ($true) {
    try {
      Remove-Item -Recurse -Force -LiteralPath $installed -ErrorAction Stop
      break
    } catch {
      if ((Get-Date) -gt $deadline) { throw }
      Start-Sleep -Milliseconds 500
    }
  }
}
