# Snapshot of part of the screen: shot.ps1 name x y w h (physical pixels)
param([string]$name, [int]$x, [int]$y, [int]$w, [int]$h)
Add-Type -Namespace M -Name D -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.D]::SetProcessDPIAware() | Out-Null
Add-Type -AssemblyName System.Drawing
$b = New-Object Drawing.Bitmap $w, $h
[Drawing.Graphics]::FromImage($b).CopyFromScreen($x, $y, 0, 0, $b.Size)
$b.Save("$PSScriptRoot\..\snaps\$name.png")
