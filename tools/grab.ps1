# Grabs a region of the real screen (what the user sees): grab.ps1 x y w h out.png
param([int]$x, [int]$y, [int]$w, [int]$h, [string]$out)
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace M -Name D -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.D]::SetProcessDPIAware() | Out-Null
$b = New-Object System.Drawing.Bitmap $w, $h
$g = [System.Drawing.Graphics]::FromImage($b)
$g.CopyFromScreen($x, $y, 0, 0, $b.Size)
$b.Save($out)
