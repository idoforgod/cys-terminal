# One case of pin-proof on Windows. final, red, codes: the runner's own user. user, user-direct: a REAL Windows user whose name has Hangul and a blank, with his own
# profile; hangul, hangul-direct: the runner's user, but program, pack, account folder and working folder lie in a folder with such a name.
param([string]$Case, [string]$Setup, [string]$Python, [string]$Out, [string]$Next, [switch]$AsUser)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$name = -join [char[]](0xD64D, 0x20, 0xAE38, 0xB3D9)
if ($Case -like 'user*' -and -not $AsUser) {
  $word = 'aA1!' + [guid]::NewGuid().ToString('N').Substring(0, 10)  # 14 characters: net user asks a question above that; the machine is thrown away after the job
  net user $name $word /add | Out-Null
  if ($LASTEXITCODE -ne 0) { "::error title=${Case}::NOT MEASURED: the user was not made"; exit 1 }
  $secret = ConvertTo-SecureString $word -AsPlainText -Force
  $null = New-Item -ItemType Directory -Force $Out
  icacls $Out /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
  Copy-Item $PSScriptRoot "$Out\test" -Recurse
  Copy-Item $Setup "$Out\setup.exe"
  $who = [pscredential]::new("$env:COMPUTERNAME\$name", $secret)
  $line = "-NoProfile -ExecutionPolicy Bypass -File $Out\test\measure.ps1 -Case $Case -Setup $Out\setup.exe -Python `"$Python`" -Out $Out -AsUser"
  $p = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList $line -Credential $who -LoadUserProfile -WorkingDirectory $Out -RedirectStandardOutput "$Out\user.log" -RedirectStandardError "$Out\user.err" -PassThru
  $null = $p.Handle
  if (-not $p.WaitForExit(1500000)) { "::error title=${Case}::NOT MEASURED: 25 minutes over" }
  Get-Content "$Out\user.log", "$Out\user.err" -Encoding utf8
  exit $p.ExitCode
}
$dir = "$env:LOCALAPPDATA\cys"
$opt = '/S'
if ($AsUser) {
  $env:USERPROFILE = [Environment]::GetFolderPath('UserProfile')
  $env:LOCALAPPDATA = "$env:USERPROFILE\AppData\Local"  # run 3: GetFolderPath still gave the folder of the runner's user here
  $env:APPDATA = "$env:USERPROFILE\AppData\Roaming"
  $env:TEMP = "$env:LOCALAPPDATA\Temp"
  $null = New-Item -ItemType Directory -Force $env:TEMP
  $env:TMP = $env:TEMP
  $env:HOMEDRIVE = 'C:'
  $env:HOMEPATH = $env:USERPROFILE.Substring(2)
  $env:USERNAME = [Environment]::UserName
  $dir = "$env:LOCALAPPDATA\cys"
}
if ($Case -like 'hangul*') {
  $env:A9421_HOME = "C:\Users\$name"
  $dir = "$env:A9421_HOME\AppData\Local\cys"
  $null = New-Item -ItemType Directory -Force "$env:A9421_HOME\AppData\Local"
  $opt = "/S /D=$dir"
}
"user $([Environment]::UserName), profile $env:USERPROFILE, HOME=[$env:HOME], program folder $dir"
$p = Start-Process -FilePath $Setup -ArgumentList $opt -PassThru -Wait
"setup rc $($p.ExitCode), marker $((Get-Content "$dir\cys-installed-version.txt" -Raw).Trim())"
$env:A9421_APP = $dir
$env:A9421_SETUP_SHA256 = (Get-FileHash $Setup -Algorithm SHA256).Hash.ToLower()  # goes into a row of the table
if ($Case -like 'update*') { & $Python -X utf8 -I -B "$PSScriptRoot\pinupd.py" $Case $Out $Next }  # step 6: $Next = the setup of the draft
elseif ($Case -like 'role-*') { & $Python -X utf8 -I -B "$PSScriptRoot\pinrole.py" $Case.Substring(5) $Out }  # step 9
else { & $Python -X utf8 -I -B "$PSScriptRoot\pinwin.py" $Case $Out }
exit $LASTEXITCODE
