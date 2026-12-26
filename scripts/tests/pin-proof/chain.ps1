$p = $PID; $born = $null
for ($n = 0; $n -lt 12; $n++) {
  $x = Get-CimInstance Win32_Process -Filter "ProcessId=$p"
  if (-not $x) { "THE CHAIN ENDS: process $p does not exist any more"; exit 0 }
  if ($born -and $x.CreationDate -gt $born) { "THE CHAIN ENDS: number $p was given to a younger process ($($x.Name))"; exit 0 }
  $c = "$($x.CommandLine)"; "$p parent $($x.ParentProcessId) $($x.Name) | $($c.Substring(0, [Math]::Min(150, $c.Length)))"
  if ($x.Name -eq 'cysd.exe') { "the chain is whole up to the service"; exit 0 }
  $born = $x.CreationDate; $p = $x.ParentProcessId
}
