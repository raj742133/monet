# A throwaway window for window-management tests; closes itself.
param([int]$Seconds = 25)
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form
$f.Text = "Monet snap test"; $f.Width = 640; $f.Height = 420; $f.StartPosition = "CenterScreen"; $f.BackColor = [Drawing.Color]::FromArgb(40, 120, 200)
$t = New-Object Windows.Forms.Timer; $t.Interval = $Seconds * 1000; $t.Add_Tick({ $f.Close() }); $t.Start()
$f.Add_Shown({ $f.Activate() })
[void]$f.ShowDialog()
