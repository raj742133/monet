# Which threads of Monet use the processor, in percent of one core.
param([int]$s=6)
$p=@(Get-Process monet); $t0=@{}; foreach($x in $p){foreach($t in $x.Threads){$t0["$($t.Id)"]=$t.TotalProcessorTime.TotalMilliseconds}}
Start-Sleep $s
foreach($x in $p){$x.Refresh(); foreach($t in $x.Threads){$d=$t.TotalProcessorTime.TotalMilliseconds-$t0["$($t.Id)"]; if($d -gt 20){"{0} {1} {2:N1}% start {3}" -f $x.Id,$t.Id,($d/($s*10)),$t.StartTime.ToString("HH:mm:ss.fff")}}}
