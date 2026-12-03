# Reference measurement: same 5 URLs as the PoC selftest in a full Chromium browser (Chrome or
# Edge) with a fresh, throwaway profile. Sums private bytes (commit) of all its processes.
param([int]$SettleSeconds = 25, [ValidateSet('chrome', 'edge')][string]$Browser = 'chrome')

$urls = @(
  'https://example.com/',
  'https://en.wikipedia.org/wiki/Web_browser',
  'https://github.com/tauri-apps/tauri',
  'https://developer.mozilla.org/en-US/docs/Web/JavaScript',
  'https://news.ycombinator.com/'
)
$dir = Join-Path $env:TEMP ("nova-ref-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$candidates = @{
  chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe", "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe")
  edge   = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe")
}
$exe = $candidates[$Browser] | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $exe) { throw "$Browser executable not found" }
$exeName = Split-Path $exe -Leaf

$launchArgs = @("--user-data-dir=$dir", '--no-first-run', '--no-default-browser-check', '--new-window') + $urls
Start-Process $exe -ArgumentList $launchArgs | Out-Null
Start-Sleep -Seconds $SettleSeconds

$procs = Get-CimInstance Win32_Process -Filter "Name='$exeName'" | Where-Object { $_.CommandLine -like "*$dir*" }
$private = ($procs | Measure-Object -Property PrivatePageCount -Sum).Sum / 1MB
$ws = ($procs | Measure-Object -Property WorkingSetSize -Sum).Sum / 1MB
[pscustomobject]@{
  browser            = $Browser
  version            = (Get-Item $exe).VersionInfo.ProductVersion
  tabs               = $urls.Count
  processes          = $procs.Count
  private_mb         = [math]::Round($private, 1)
  working_set_mb     = [math]::Round($ws, 1)
  settle_seconds     = $SettleSeconds
} | ConvertTo-Json | Tee-Object -FilePath (Join-Path $PSScriptRoot "..\results\$Browser-reference.json")

$procs | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
Start-Sleep -Seconds 2
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
