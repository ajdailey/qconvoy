# Serves the files in $Setups over HTTP on a free port of the runner's default-route address from a
# second pwsh process and writes a copy of the manifests in $Manifest to $Out with each
# InstallerUrl pointing there, so winget installs the same bytes before the release's own URLs
# are public. Measured on windows-2025: winget downloads from that address with a
# CheckNetIsolation loopback exemption and the WinINet downloader set, fails with the default
# downloader, and fails from 127.0.0.1 or localhost (0x80072EFD). The server runs until the
# job ends. -Serve <port> is that server: an HttpListener on
# every address, which needs an elevated caller, answering GET with the named file.
param(
  [Parameter(Mandatory)] [string] $Setups,
  [string] $Manifest,
  [string] $Out,
  [int] $Serve
)
$ErrorActionPreference = 'Stop'

if ($Serve) {
  $http = [Net.HttpListener]::new()
  $http.Prefixes.Add("http://+:$Serve/")
  $http.Start()
  while ($true) {
    $context = $http.GetContext()
    $name = [Uri]::UnescapeDataString($context.Request.Url.AbsolutePath.TrimStart('/'))
    $path = Join-Path $Setups $name
    $response = $context.Response
    if ($name -and $name -notmatch '[\\/]|\.\.' -and (Test-Path -LiteralPath $path -PathType Leaf)) {
      $stream = [IO.File]::OpenRead($path)
      try {
        $response.ContentLength64 = $stream.Length
        $stream.CopyTo($response.OutputStream)
      } finally {
        $stream.Dispose()
      }
    } elseif (-not $name) {
      $response.StatusCode = 204
    } else {
      $response.StatusCode = 404
    }
    $response.Close()
  }
}

# The default route's interface; the first IPv4 address listed can be a Hyper-V vEthernet adapter's.
$route = Get-NetRoute -AddressFamily IPv4 -DestinationPrefix '0.0.0.0/0' | Sort-Object RouteMetric | Select-Object -First 1
if (-not $route) { throw 'the runner has no IPv4 default route' }
$address = (Get-NetIPAddress -AddressFamily IPv4 -InterfaceIndex $route.InterfaceIndex | Select-Object -First 1).IPAddress
Write-Output "Serving on $address, interface $($route.InterfaceAlias)"
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Any, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$listener.Stop()
$logs = Join-Path $env:RUNNER_TEMP 'winget-http'
New-Item -ItemType Directory -Force -Path $logs | Out-Null
$setupsPath = (Resolve-Path $Setups).Path
$server = Start-Process -FilePath (Get-Process -Id $PID).Path -PassThru -NoNewWindow `
  -ArgumentList @('-NoProfile', '-File', "`"$PSCommandPath`"", '-Setups', "`"$setupsPath`"", '-Serve', "$port") `
  -RedirectStandardOutput (Join-Path $logs 'out.txt') -RedirectStandardError (Join-Path $logs 'err.txt')
$base = "http://${address}:$port"
$deadline = (Get-Date).AddSeconds(30)
$up = $false
$failure = ''
while (-not $up -and -not $server.HasExited -and (Get-Date) -lt $deadline) {
  try { Invoke-WebRequest -Uri "$base/" -UseBasicParsing -NoProxy | Out-Null; $up = $true } catch { $failure = "$_"; Start-Sleep -Milliseconds 500 }
}
if (-not $up) {
  Get-Content (Join-Path $logs 'out.txt'), (Join-Path $logs 'err.txt') -ErrorAction SilentlyContinue
  throw "no HTTP server on $base within 30 s (server exited: $($server.HasExited); last error: $failure)"
}

# winget is a packaged app, which Windows keeps from the machine's own addresses unless exempted.
& CheckNetIsolation.exe LoopbackExempt -a '-n=Microsoft.DesktopAppInstaller_8wekyb3d8bbwe'
if ($LASTEXITCODE -ne 0) { throw "CheckNetIsolation LoopbackExempt exited $LASTEXITCODE" }
# The user settings file of this account's winget; it holds nothing else on a runner.
$settings = Join-Path $env:LOCALAPPDATA 'Packages\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\LocalState\settings.json'
Set-Content -Path $settings -Value '{ "network": { "downloader": "wininet" } }'

New-Item -ItemType Directory -Force -Path $Out | Out-Null
foreach ($file in Get-ChildItem $Manifest -Filter '*.yaml') {
  $lines = Get-Content $file.FullName | ForEach-Object { $_ -replace '^(\s*InstallerUrl: ).*/([^/]+)$', "`$1$base/`$2" }
  Set-Content -Path (Join-Path $Out $file.Name) -Value $lines
}
Get-Content (Join-Path $Out '*.installer.yaml') | Select-String 'InstallerUrl'
