# Shows a neutral wallpaper full screen (below Monet's topmost windows) for screenshots. Close with Stop-Process.
param([string]$img = "$PSScriptRoot\..\target\wall.png")
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$f = New-Object System.Windows.Forms.Form
$f.FormBorderStyle = 'None'; $f.StartPosition = 'Manual'
$f.Bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$f.BackgroundImage = [System.Drawing.Image]::FromFile((Resolve-Path $img)); $f.BackgroundImageLayout = 'Stretch'
$f.ShowInTaskbar = $false; $f.Text = "monet-backdrop"
[System.Windows.Forms.Application]::Run($f)
