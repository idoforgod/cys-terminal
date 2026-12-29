# The one case of this look on Windows, as the runner's own user: installs the first setup, then calls pinupd.py.
param([string]$Case, [string]$Setup, [string]$Python, [string]$Out, [string]$Next)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$dir = "$env:LOCALAPPDATA\cys"
$opt = '/S'
"user $([Environment]::UserName), profile $env:USERPROFILE, HOME=[$env:HOME], program folder $dir"
$p = Start-Process -FilePath $Setup -ArgumentList $opt -PassThru -Wait
"setup rc $($p.ExitCode), marker $((Get-Content "$dir\cys-installed-version.txt" -Raw).Trim())"
$env:LOOK_APP = $dir
$env:LOOK_SETUP_SHA256 = (Get-FileHash $Setup -Algorithm SHA256).Hash.ToLower()  # goes into a row of the table
& $Python -X utf8 -I -B "$PSScriptRoot\pinupd.py" $Case $Out $Next  # $Next = the setup of the update
exit $LASTEXITCODE
