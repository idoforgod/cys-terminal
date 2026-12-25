# 0157-CYSEXE: cys.exe is held while the installer's last check looks at it. Without sharing, and with sharing for deletion only
# (nobody else can read it, but a delete goes through). 3 s: the check waits and goes on. 15 s: it ends with 3. The file stays.
# The old hook is the control: it must lose the file, or this run shows nothing.
param([Parameter(Mandatory)][string]$Exes)
$ErrorActionPreference = 'Stop'
$log = 'proof-held.txt'; $bad = @(); $lost = 0
function Say($t) { $l = "$(Get-Date -Format HH:mm:ss) $t"; Write-Host $l; Add-Content -Path $log -Value $l -Encoding utf8 }
trap { Say "NOT MEASURED: line $($_.InvocationInfo.ScriptLineNumber): $_"; Write-Host "::error title=held NOT MEASURED::$_"; exit 1 }
$n = 0
foreach ($side in 'old', 'new') {
  $exe = (Resolve-Path (Join-Path $Exes "held-$side.exe")).Path
  foreach ($share in 'None', 'Delete') {
    foreach ($seconds in 0, 3, 15) {
      $n++; $dir = Join-Path $env:RUNNER_TEMP "held$n"; $null = New-Item -ItemType Directory $dir
      $file = Join-Path $dir 'cys.exe'; [IO.File]::WriteAllBytes($file, [byte[]]::new(200000))
      $hold = if ($seconds) { [IO.File]::Open($file, 'Open', 'Read', $share) } else { $null }
      $clock = [Diagnostics.Stopwatch]::StartNew()
      $p = Start-Process -FilePath $exe -ArgumentList "/S /D=$dir" -PassThru; $null = $p.Handle
      if ($hold) { Start-Sleep -Seconds $seconds; $early = $p.HasExited; $hold.Dispose() } else { $early = $false }
      if (-not $p.WaitForExit(60000)) { throw "$side $share $seconds s: the check does not end" }
      Start-Sleep -Milliseconds 500
      $there = (Test-Path $file) -and (Get-Item $file).Length -eq 200000
      Say "hook $side | share $share | held $seconds s | exit $($p.ExitCode) after $([int]$clock.Elapsed.TotalSeconds) s$(if ($early) { ' (while held)' }) | cys.exe there: $there"
      $want = if ($seconds -eq 15) { 3 } else { 0 }
      if ($side -eq 'new' -and (-not $there -or $p.ExitCode -ne $want)) { $bad += "$share $seconds s: exit $($p.ExitCode) (want $want), there $there" }
      if ($side -eq 'old' -and $seconds -eq 0 -and (-not $there -or $p.ExitCode -ne 0)) { throw 'the old hook fails on a file that nobody holds' }
      if ($side -eq 'old' -and -not $there) { $lost++ }
    }
  }
}
if ($lost -eq 0) { throw 'the control lost nothing: this run does not show the fault' }
if ($bad.Count) { Say "FAIL: $($bad -join ' / ')"; Write-Host "::error title=held FAIL::$($bad -join ' / ')"; exit 1 }
Say "PASS held: the new hook kept the file 6 of 6 times, the old one lost it $lost of 6"
exit 0
