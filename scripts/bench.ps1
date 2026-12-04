# Stage 12 benchmarks (D-025). Builds a release binary with the `bench` feature, then:
#   - startup: 5 cold runs (fresh data folder) and 5 warm runs (same folder), time to UI ready / first page;
#   - tabs: $Runs runs of 5/10/20/30 tabs (bench/urls.txt), medians of every metric;
#   - optional: the same tab scenarios in Chrome with a throwaway profile (-Chrome), for comparison.
# Results: test-results/stage12-bench/<Label>/ (raw JSON per run + summary.json + summary.md).
# Nothing here touches real browser profiles: NOVA and Chrome run on temporary folders that are deleted afterwards.
param(
    [string]$Label = "baseline",
    [int]$Runs = 5,
    [string]$Sizes = "5,10,20,30",
    [int]$Live = 0,
    [int]$Sleep = -1,
    [switch]$Chrome,
    [switch]$NoBuild,
    [switch]$SkipStartup,
    # Recompute the summary from the JSON files already in the output folder (no NOVA runs).
    [switch]$Reuse
)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$out = Join-Path (Get-Location) "test-results\stage12-bench\$Label"
New-Item -ItemType Directory -Force $out | Out-Null

if (-not $NoBuild) {
    pnpm build | Out-Null
    cargo build --release -p nova-browser --features custom-protocol,bench
    if ($LASTEXITCODE -ne 0) { throw "release build failed" }
}
$exe = Join-Path (Get-Location) "target\release\nova-browser.exe"

function Median([double[]]$v) {
    $v = @($v | Where-Object { $_ -ne $null } | Sort-Object)
    if ($v.Count -eq 0) { return $null }
    $m = [math]::Floor($v.Count / 2)
    if ($v.Count % 2 -eq 0) { return [math]::Round(($v[$m - 1] + $v[$m]) / 2, 1) }
    return [math]::Round($v[$m], 1)
}

function Run-Nova([string[]]$argv) {
    if ($Reuse) { return }
    $p = Start-Process -FilePath $exe -ArgumentList $argv -PassThru -WindowStyle Normal
    if (-not $p.WaitForExit(1800000)) { $p.Kill(); throw "NOVA bench run timed out" }
}

$summary = [ordered]@{ label = $Label; machine = (Get-CimInstance Win32_Processor).Name.Trim(); ram_gb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1); runs = $Runs; live_override = $Live; sleep_override_s = $Sleep }

# ---- startup ----
if (-not $SkipStartup) {
    $cold = @(); $warm = @()
    $warmDir = Join-Path $env:TEMP "nova-bench-warm"
    Remove-Item -Recurse -Force $warmDir -ErrorAction SilentlyContinue
    Run-Nova @("--bench=startup", "--bench-dir=$warmDir", "--bench-out=$out\startup-prime.json") # creates the folder
    for ($i = 1; $i -le 5; $i++) {
        $d = Join-Path $env:TEMP "nova-bench-cold-$i"
        Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
        Run-Nova @("--bench=startup", "--bench-dir=$d", "--bench-out=$out\startup-cold-$i.json")
        $cold += Get-Content "$out\startup-cold-$i.json" -Raw | ConvertFrom-Json
        Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
        Run-Nova @("--bench=startup", "--bench-dir=$warmDir", "--bench-out=$out\startup-warm-$i.json")
        $warm += Get-Content "$out\startup-warm-$i.json" -Raw | ConvertFrom-Json
    }
    Remove-Item -Recurse -Force $warmDir -ErrorAction SilentlyContinue
    $summary.startup = [ordered]@{
        cold_ui_ready_ms = Median ($cold | ForEach-Object { $_.ui_ready_ms })
        cold_first_page_ms = Median ($cold | ForEach-Object { $_.first_page_ms })
        warm_ui_ready_ms = Median ($warm | ForEach-Object { $_.ui_ready_ms })
        warm_first_page_ms = Median ($warm | ForEach-Object { $_.first_page_ms })
        warm_total_private_mb = Median ($warm | ForEach-Object { $_.memory.total_private_mb })
        cold_ui_ready_range = "{0}-{1}" -f ($cold.ui_ready_ms | Measure-Object -Minimum).Minimum, ($cold.ui_ready_ms | Measure-Object -Maximum).Maximum
        warm_ui_ready_range = "{0}-{1}" -f ($warm.ui_ready_ms | Measure-Object -Minimum).Minimum, ($warm.ui_ready_ms | Measure-Object -Maximum).Maximum
    }
}

# ---- tabs ----
$runsData = @()
for ($i = 1; $i -le $Runs; $i++) {
    $d = Join-Path $env:TEMP "nova-bench-tabs-$i"
    Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
    $a = @("--bench=tabs", "--bench-dir=$d", "--bench-out=$out\tabs-$i.json", "--bench-sizes=$Sizes")
    if ($Live -gt 0) { $a += "--bench-live=$Live" }
    if ($Sleep -ge 0) { $a += "--bench-sleep=$Sleep" }
    Run-Nova $a
    $runsData += Get-Content "$out\tabs-$i.json" -Raw | ConvertFrom-Json
    Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
}
$tabRows = @()
foreach ($n in ($Sizes -split ',' | ForEach-Object { [int]$_ })) {
    $s = $runsData | ForEach-Object { $_.scenarios | Where-Object { $_.tabs -eq $n } }
    $tabRows += [ordered]@{
        tabs = $n
        live_views = Median ($s | ForEach-Object { $_.live_views })
        asleep_views = Median ($s | ForEach-Object { $_.asleep_views })
        total_private_mb = Median ($s | ForEach-Object { $_.memory.total_private_mb })
        total_private_mb_min = ($s.memory.total_private_mb | Measure-Object -Minimum).Minimum
        total_private_mb_max = ($s.memory.total_private_mb | Measure-Object -Maximum).Maximum
        app_private_mb = Median ($s | ForEach-Object { $_.memory.app_private_mb })
        engine_private_mb = Median ($s | ForEach-Object { $_.memory.engine_private_mb })
        engine_processes = Median ($s | ForEach-Object { $_.memory.engine_processes })
        idle_cpu_app = Median ($s | ForEach-Object { $_.idle_cpu_percent_app })
        idle_cpu_engine = Median ($s | ForEach-Object { $_.idle_cpu_percent_engine })
        load_ms = Median ($s | ForEach-Object { $_.load_ms_median })
        load_timeouts = ($s | Measure-Object -Property load_timeouts -Sum).Sum
        switch_live_ms = Median ($s | ForEach-Object { $_.switch_live_ms })
        switch_discarded_ms = Median ($s | ForEach-Object { $_.switch_discarded_ms })
        new_tab_ms = Median ($s | ForEach-Object { $_.new_tab_ms })
    }
}
$summary.tabs = $tabRows

# ---- Chrome (throwaway profile) ----
function Tree-Private([int]$root) {
    # A child is created after its parent: this skips processes whose dead parent had a reused id.
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CreationDate
    $born = @{}; $all | ForEach-Object { $born[[int]$_.ProcessId] = $_.CreationDate }
    $ids = New-Object System.Collections.Generic.List[int]; $ids.Add($root)
    for ($k = 0; $k -lt $ids.Count; $k++) { $par = $ids[$k]; $all | Where-Object { $_.ParentProcessId -eq $par -and $_.CreationDate -ge $born[$par] } | ForEach-Object { if (-not $ids.Contains([int]$_.ProcessId)) { $ids.Add([int]$_.ProcessId) } } }
    $procs = $ids | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue }
    return @{ mb = [math]::Round((($procs | Measure-Object -Property PrivateMemorySize64 -Sum).Sum) / 1MB, 1); count = $procs.Count; ids = $ids; cpu_ms = (($procs | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds }) | Measure-Object -Sum).Sum }
}
if ($Chrome) {
    $chromeExe = "C:\Program Files\Google\Chrome\Application\chrome.exe"
    $urls = Get-Content bench\urls.txt | Where-Object { $_ -like "https://*" }
    $chromeRows = @()
    foreach ($n in ($Sizes -split ',' | ForEach-Object { [int]$_ })) {
        $vals = @(); $cpus = @(); $counts = @()
        for ($i = 1; $i -le $Runs; $i++) {
            $d = Join-Path $env:TEMP "nova-bench-chrome-$i"
            Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
            $list = for ($k = 0; $k -lt $n; $k++) { $u = $urls[$k % $urls.Count]; if ($k -lt $urls.Count) { $u } else { if ($u.Contains('?')) { "$u&nova_bench=$k" } else { "$u`?nova_bench=$k" } } }
            $p = Start-Process -FilePath $chromeExe -ArgumentList (@("--user-data-dir=$d", "--no-first-run", "--no-default-browser-check", "--disable-sync", "--new-window") + $list) -PassThru
            try {
                Start-Sleep -Seconds ([math]::Max(20, 3 * $n + 8))
                $t1 = Tree-Private $p.Id
                Start-Sleep -Seconds 10
                $t2 = Tree-Private $p.Id
                $vals += $t1.mb; $counts += $t1.count; $cpus += [math]::Round(($t2.cpu_ms - $t1.cpu_ms) / 10000 * 100, 1)
            } finally {
                # Only the throwaway instance: every process started with this temporary profile folder.
                Get-CimInstance Win32_Process -Filter "Name='chrome.exe'" | Where-Object { $_.CommandLine -like "*$d*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
            }
            Start-Sleep -Seconds 3
            Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
        }
        $chromeRows += [ordered]@{ tabs = $n; total_private_mb = Median $vals; min = ($vals | Measure-Object -Minimum).Minimum; max = ($vals | Measure-Object -Maximum).Maximum; processes = Median $counts; idle_cpu = Median $cpus }
    }
    $summary.chrome = [ordered]@{ version = (Get-Item $chromeExe).VersionInfo.ProductVersion; tabs = $chromeRows }
}

$summary | ConvertTo-Json -Depth 6 | Set-Content "$out\summary.json" -Encoding utf8
# Markdown table
$md = @("# NOVA benchmark: $Label", "", "Machine: $($summary.machine), $($summary.ram_gb) GB RAM. Medians of $Runs runs (release build).", "")
if ($summary.startup) {
    $st = $summary.startup
    $md += "Startup: cold UI ready $($st.cold_ui_ready_ms) ms (first page $($st.cold_first_page_ms) ms); warm UI ready $($st.warm_ui_ready_ms) ms (first page $($st.warm_first_page_ms) ms)."
    $md += ""
}
$md += "| Tabs | Live (asleep) | Total private MB (min-max) | App MB | Engine MB | Engine procs | Idle CPU app/engine % | Load ms | Switch live / discarded ms | New tab ms |"
$md += "|---|---|---|---|---|---|---|---|---|---|"
foreach ($r in $tabRows) { $md += "| $($r.tabs) | $($r.live_views) ($($r.asleep_views)) | $($r.total_private_mb) ($($r.total_private_mb_min)-$($r.total_private_mb_max)) | $($r.app_private_mb) | $($r.engine_private_mb) | $($r.engine_processes) | $($r.idle_cpu_app) / $($r.idle_cpu_engine) | $($r.load_ms) | $($r.switch_live_ms) / $($r.switch_discarded_ms) | $($r.new_tab_ms) |" }
if ($summary.chrome) {
    $md += ""; $md += "Chrome $($summary.chrome.version), throwaway profile, all tabs opened at once:"; $md += ""
    $md += "| Tabs | Total private MB (min-max) | Processes | Idle CPU % |"; $md += "|---|---|---|---|"
    foreach ($r in $summary.chrome.tabs) { $md += "| $($r.tabs) | $($r.total_private_mb) ($($r.min)-$($r.max)) | $($r.processes) | $($r.idle_cpu) |" }
}
$md -join "`n" | Set-Content "$out\summary.md" -Encoding utf8
Write-Host ($md -join "`n")
