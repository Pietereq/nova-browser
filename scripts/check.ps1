# Full local quality gate. Run from anywhere: powershell -File scripts/check.ps1
# Stops at the first failing step and exits non-zero. Pass -SelfTest to also run the app self-test.
param([switch]$SelfTest)

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$failed = @()

function Invoke-Step([string]$Name, [scriptblock]$Body) {
    Write-Host "`n=== $Name ===" -ForegroundColor Cyan
    $sw = [Diagnostics.Stopwatch]::StartNew()
    & $Body
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $Name (exit $LASTEXITCODE)" -ForegroundColor Red
        exit 1
    }
    Write-Host ("ok ({0:n1}s)" -f $sw.Elapsed.TotalSeconds) -ForegroundColor Green
}

Invoke-Step 'cargo fmt --check' { cargo fmt --all -- --check }
Invoke-Step 'cargo clippy (deny warnings)' { cargo clippy --workspace --all-targets -- -D warnings }
Invoke-Step 'cargo test (also exports TS bindings)' { cargo test --workspace }
Invoke-Step 'TS bindings committed and current' { git diff --exit-code -- src/lib/bindings }
Invoke-Step 'svelte-check' { pnpm check }
Invoke-Step 'vitest' { pnpm test }
Invoke-Step 'vite build' { pnpm build }
Invoke-Step 'app build (embedded UI)' { cargo build -p nova-browser --features custom-protocol }

if (Get-Command cargo-audit -ErrorAction SilentlyContinue) {
    Invoke-Step 'cargo audit' { cargo audit }
} else {
    Write-Host "`nSKIPPED: cargo audit (cargo-audit not installed)" -ForegroundColor Yellow
}

if ($SelfTest) {
    Invoke-Step 'app self-test' { & .\target\debug\nova-browser.exe --selftest }
    Invoke-Step 'crash-recovery test (kill + restore)' { & powershell -NoProfile -File .\scripts\crash-test.ps1 }
}
Write-Host "`nAll checks passed." -ForegroundColor Green
