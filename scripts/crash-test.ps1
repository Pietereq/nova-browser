# Crash-recovery test (D-017) of the debug build: start NOVA with a throwaway data folder, open tabs, kill the
# process (TerminateProcess, like a crash), start again and check that the tabs come back lazily with the notice,
# then check that the following clean exit is not reported as a crash.
# Run from anywhere after a debug build: powershell -File scripts/crash-test.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$exe = Resolve-Path .\target\debug\nova-browser.exe
$dir = Join-Path $env:TEMP ("nova-crashtest-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $dir | Out-Null
$results = Join-Path (Get-Location) 'test-results'
$failed = $false

try {
    # Phase 1: set up, then kill once the session is saved.
    $out = Join-Path $dir 'setup.out'
    $p = Start-Process -FilePath $exe -ArgumentList "--selftest-phase=crash-setup", "--selftest-dir=$dir" `
        -RedirectStandardOutput $out -PassThru -WindowStyle Normal
    $deadline = (Get-Date).AddSeconds(90)
    while ((Get-Date) -lt $deadline -and -not ((Test-Path $out) -and (Select-String -Path $out -Pattern 'CRASH SETUP READY' -Quiet))) {
        Start-Sleep -Milliseconds 300
    }
    $ready = (Test-Path $out) -and (Select-String -Path $out -Pattern 'CRASH SETUP READY: ok' -Quiet)
    Stop-Process -Id $p.Id -Force
    $p.WaitForExit(10000) | Out-Null
    Write-Host ("crash-setup: " + $(if ($ready) { 'ok, process killed' } else { 'FAILED (see test-results/stage5a-crash-setup.json)' }))
    if (-not $ready) { $failed = $true; throw 'setup failed' }
    Start-Sleep -Seconds 2  # let WebView2 child processes go away with their parent

    # Phase 2 and 3: each exits with 0 when all its checks pass.
    foreach ($phase in 'crash-restore', 'clean-check') {
        $p = Start-Process -FilePath $exe -ArgumentList "--selftest-phase=$phase", "--selftest-dir=$dir" -PassThru -Wait
        Write-Host ("{0}: exit {1}" -f $phase, $p.ExitCode)
        if ($p.ExitCode -ne 0) { $failed = $true }
        Start-Sleep -Seconds 2
    }
} finally {
    Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}

foreach ($f in 'stage5a-crash-setup.json', 'stage5a-crash-restore.json', 'stage5a-clean-check.json') {
    $path = Join-Path $results $f
    if (Test-Path $path) {
        (Get-Content $path -Raw | ConvertFrom-Json).steps | ForEach-Object { Write-Host ("  [{0}] {1}" -f $_.result, $_.name) }
    }
}
if ($failed) { Write-Host 'Crash-recovery test FAILED' -ForegroundColor Red; exit 1 }
Write-Host 'Crash-recovery test passed' -ForegroundColor Green
