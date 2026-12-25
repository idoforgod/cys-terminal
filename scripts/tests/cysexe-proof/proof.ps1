# 0157-CYSEXE: see .github/workflows/cysexe-proof.yml. Needs a Windows machine of its own: it installs and ends cys.
# A step that could not be measured ends red as NOT MEASURED, never green.
# -Rehearsal: the published 0.15.6 stands in the place of the new setup. It shows whether THIS SCRIPT works, nothing else: what 0.15.6
# does with cys.exe is told and not counted; red is only a script error, or a step that would stop the counted run in the same way.
param([Parameter(Mandatory)][ValidateSet('lost', 'control', 'back', 'late')][string]$Case, [Parameter(Mandatory)][string]$NewDir, [switch]$Rehearsal)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$name = if ($Rehearsal) { "REHEARSAL-$Case" } else { "proof-$Case" }; $log = "$name.txt"
function Say($t) { $l = "$(Get-Date -Format HH:mm:ss) $t"; Write-Host $l; Add-Content -Path $log -Value $l -Encoding utf8 }
function Lost($why) { Say "NOT MEASURED: $why"; Write-Host "::error title=$name NOT MEASURED::$why"; exit 1 }
function Bad($why) {
  if ($Rehearsal) { Say "rehearsal with 0.15.6, not counted: $why"; return }
  Say "FAIL: $why"; Write-Host "::error title=$name FAIL::$why"; exit 1
}
trap { Lost "line $($_.InvocationInfo.ScriptLineNumber): $_" }

$old = '0.15.6'
$oldUrl = "https://github.com/idoforgod/cys-terminal/releases/download/v$old/cys_${old}_x64-setup.exe"
$oldSha = 'C8443EB75E41A0B5B68362B2D127DC4CA22FCF3813DE2BC8036A7C131CC95DE2'
$dir = Join-Path $env:LOCALAPPDATA 'cys'; $state = Join-Path $env:USERPROFILE '.cys'
$cys = Join-Path $dir 'cys.exe'; $app = Join-Path $dir 'cys-app.exe'
$keep = Join-Path $env:LOCALAPPDATA 'cys-kept.exe'   # the same drive: a program file in use can be renamed, not deleted
$packV = Join-Path $state 'pack\.pack-version'; $stamp = Join-Path $state '.last-app-version'

function Word($p) { if (Test-Path $p) { "$(Get-Content $p -Raw)".Trim() } else { 'not there' } }
function Version {   # what cys.exe says of itself, or why it does not
  if (-not (Test-Path $cys)) { return 'not there' }
  try { return ((& $cys --version 2>&1) | Select-Object -First 1 | Out-String).Trim() } catch { return "does not run: $_" }
}
function Look($when) {
  Say "== $when"
  Say "cys.exe: $(Version) | bytes: $(if (Test-Path $cys) { (Get-Item $cys).Length } else { 0 })"
  Say "pack: $(Word $packV) | stamp: $(Word $stamp) | marker: $(Word (Join-Path $dir 'cys-installed-version.txt'))"
  foreach ($f in 'cys-path-repair-hook.txt', 'cys-install-failure.txt') { Say "${f}: $(Word (Join-Path $dir $f))" }
  Say "beside it: $((Get-ChildItem $dir -File -Filter 'cys*.exe' | ForEach-Object { "$($_.Name) $($_.Length)" }) -join ', ')"
}
function Until($seconds, $what, [scriptblock]$ok) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) { if (& $ok) { Say "seen: $what"; return $true }; Start-Sleep -Seconds 2 }
  Say "not seen in $seconds s: $what"; return $false
}
function Apps { @(Get-Process -Name cys-app -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }) }
function End-App { foreach ($p in Apps) { $p.Kill(); $null = $p.WaitForExit(10000) }; if ((Apps).Count) { Lost 'the app does not end' } }

$d = try { Get-MpComputerStatus | Select-Object AMRunningMode, RealTimeProtectionEnabled | Out-String } catch { "not readable: $_" }
Say "Defender on this machine: $($d -replace '\s+', ' ')"

Invoke-WebRequest $oldUrl -OutFile old-setup.exe
if ((Get-FileHash old-setup.exe -Algorithm SHA256).Hash -ne $oldSha) { Lost 'the published 0.15.6 setup has another sum' }
if ($Rehearsal) { $null = New-Item -ItemType Directory -Force $NewDir; Copy-Item old-setup.exe (Join-Path $NewDir "cys_${old}_x64-setup.exe") }
$before = if ($Rehearsal) { '0.15.5' } else { $old }   # what the stamp says before the update: the pack work must be due

$setup = @(Get-ChildItem $NewDir -Recurse -File -Filter '*-setup.exe')
if ($setup.Count -ne 1) { Lost "$($setup.Count) new setup files" }
$setup = $setup[0].FullName
if ($setup -notmatch '_(\d+\.\d+\.\d+)_x64-setup\.exe$') { Lost "no version in the name $setup" }
$new = $Matches[1]; Say "new build: $new"
if ($new -eq $old -and -not $Rehearsal) { Lost "the new build is $old too: nothing would be updated (set the version first)" }

# 1. 0.15.6 as published, and its app started once: pack and stamp are those of 0.15.6
$p = Start-Process -FilePath (Resolve-Path old-setup.exe) -ArgumentList '/S' -PassThru -Wait
if ($p.ExitCode -ne 0 -or (Version) -ne "cys $old") { Lost "0.15.6 was not installed: exit $($p.ExitCode), $(Version)" }
$null = Start-Process -FilePath $app -PassThru
if (-not (Until 300 "pack and stamp $old" { (Word $packV) -eq $old -and (Word $stamp) -eq $old })) { Look 'after the first start'; Lost 'the app of 0.15.6 did not get ready' }
Look "0.15.6 is in use"
End-App   # the app ends itself when it has started the setup; cysd lives on, as on a user's machine
if ($Rehearsal) { Set-Content $stamp $before -NoNewline }

if ($Case -eq 'late') {
  # the setup has seen cys.exe, writes its version marker, and has its last steps still to do: in this moment the file goes.
  # /S and not /P: the window that says so would wait for a click. Only the time of the marker is read, so nothing is held.
  $mark = Join-Path $dir 'cys-installed-version.txt'; $was = [IO.File]::GetLastWriteTimeUtc($mark); $end = (Get-Date).AddMinutes(10)
  Say 'the way: the real setup runs with /S /R /UPDATE /ARGS; as soon as it has written cys-installed-version.txt (its checks of cys.exe, CYS_LASTDITCH too, are over then) this script moves cys.exe out of the folder; path-repair and the shortcut come after that, then the last look'
  $p = Start-Process -FilePath $setup -ArgumentList '/S /R /UPDATE /ARGS' -PassThru; $null = $p.Handle
  while ([IO.File]::GetLastWriteTimeUtc($mark) -eq $was) { if ($p.HasExited -or (Get-Date) -gt $end) { Look 'no marker'; Lost 'the setup wrote no marker' }; Start-Sleep -Milliseconds 1 }
  while (Test-Path $cys) { if ($p.HasExited) { break }; try { [IO.File]::Move($cys, $keep) } catch { Start-Sleep -Milliseconds 1 } }
  if ($p.HasExited) { Lost 'the setup was over before the file could be taken' }
  $clock = [Diagnostics.Stopwatch]::StartNew()
  if (-not $p.WaitForExit(600000)) { Bad 'the setup did not end in 10 minutes'; Lost 'the setup hangs' }
  Say "taken $($clock.ElapsedMilliseconds) ms before the setup ended with $($p.ExitCode)"; Look 'after the setup'
  if ($p.ExitCode -ne 3) { Bad "exit $($p.ExitCode), not 3 (if the file was taken only a moment before the end, the last look may have been over)" }
  if ((Word (Join-Path $dir 'cys-install-failure.txt')) -notmatch 'gone after the last step') { Bad 'the failure file does not say it' }
  $null = Until 60 'the app was started again by the setup' { (Apps).Count -gt 0 }   # told only, /R needs the shell of a desktop
  End-App; Say $(if ($Rehearsal) { 'REHEARSAL late: every step ran, nothing here counts' } else { 'PASS late' }); exit 0
}

# 2. the loss
if ($Case -eq 'lost') { Move-Item $cys $keep -Force; if (Test-Path $cys) { Lost 'cys.exe could not be taken away' }; Look 'cys.exe taken away' }

# 3. the update as the app starts it: ShellExecute "open", these words (src/update_launch.rs, nsis_update_params)
$p = Start-Process -FilePath $setup -ArgumentList '/P /R /UPDATE /ARGS' -PassThru; $null = $p.Handle
if (-not $p.WaitForExit(600000)) { Look 'the setup hangs'; Bad 'the setup did not end in 10 minutes (a window of it may be open)'; Lost 'the setup hangs' }
Say "setup ended with $($p.ExitCode)"; Look 'after the setup'
if ($p.ExitCode -ne 0) { Bad "the setup ended with $($p.ExitCode)" }
if ((Version) -ne "cys $new") { Bad "cys.exe says '$(Version)', not 'cys $new'" }
$again = Until 60 'the app was started again by the setup' { (Apps).Count -gt 0 }
if (-not $again) { Say 'NOT MEASURED: the start of the app by the setup (/R needs the shell of a desktop); started here by hand'; $null = Start-Process -FilePath $app -PassThru }
if (-not (Until 300 "pack and stamp $new" { (Word $packV) -eq $new -and (Word $stamp) -eq $new })) { Look 'too late'; Bad "the pack did not become $new by itself" }
Look 'after the first start of the new app'

if ($Case -eq 'back') {
  # 4. the file goes under the new app; the stamp of the old version makes the pack work due again
  End-App
  Move-Item $cys $keep -Force
  Get-ChildItem $dir -File | Where-Object { $_.Name -match '^cys\.(new\.exe|prev\d*\.exe|exe\.prev\d+)$' } | ForEach-Object {   # nothing left to put back from
    Say "a copy beside it goes aside too: $($_.Name)"; Move-Item $_.FullName (Join-Path $env:LOCALAPPDATA "aside-$($_.Name)") -Force }
  Set-Content $stamp $before -NoNewline
  $run = Start-Process -FilePath $app -PassThru; $null = $run.Handle; Start-Sleep -Seconds 60
  Look 'the new app has run 60 s without cys.exe'
  try {   # what the user sees; a picture that fails changes no result
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp = [System.Drawing.Bitmap]::new($b.Width, $b.Height)
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen(0, 0, 0, 0, $bmp.Size); $bmp.Save("$PWD\$name.png"); Say "picture: $($b.Width) x $($b.Height)"
  } catch { Say "no picture: $_" }
  if ($run.HasExited) { Bad "the app ended without cys.exe: $($run.ExitCode)" }
  if (Test-Path $cys) { Lost 'cys.exe is there again before it was put back' }
  if ((Word $stamp) -ne $before) { Bad 'the update counts as done although cys.exe is missing' }
  Copy-Item $keep $cys
  if (-not (Until $(if ($Rehearsal) { 20 } else { 120 }) "stamp $new, nobody pressed anything" { (Word $stamp) -eq $new })) { Look 'too late'; Bad 'the pack did not follow after cys.exe was back' }
  Look 'cys.exe is back'
  if ($run.HasExited) { Bad 'the app ended meanwhile' }
}
End-App
if ($Rehearsal) { Say "REHEARSAL ${Case}: every step ran, nothing here counts"; exit 0 }
Say "PASS $Case$(if (-not $again) { ', but the start of the app by the setup was not measured' })"
exit 0
