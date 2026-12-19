# Captures n frames of a screen region as fast as possible: burst.ps1 x y w h n outdir
param([int]$x, [int]$y, [int]$w, [int]$h, [int]$n, [string]$dir)
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace M -Name D -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.D]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $dir | Out-Null
$frames = @()
$sw = [Diagnostics.Stopwatch]::StartNew()
for ($i = 0; $i -lt $n; $i++) {
  $b = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($b)
  $g.CopyFromScreen($x, $y, 0, 0, $b.Size); $g.Dispose()
  $frames += ,@($b, $sw.ElapsedMilliseconds)
}
for ($i = 0; $i -lt $n; $i++) { $frames[$i][0].Save(("{0}\f{1:D3}_{2}ms.png" -f $dir, $i, $frames[$i][1])) }
