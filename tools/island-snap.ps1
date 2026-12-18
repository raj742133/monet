# Starts Monet with the island expanded on each page and grabs the real screen.
param([string[]]$Tabs = @("media","calendar","weather","timer","system","tray"))
Set-Location "$PSScriptRoot\.."
foreach ($t in $Tabs) {
  Get-Process monet -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Milliseconds 500
  $env:MONET_ISLAND = "1"; $env:MONET_TAB = $t
  Start-Process .\target\release\monet.exe
  Start-Sleep -Seconds 6
  powershell -File tools\grab.ps1 650 0 620 310 "$PWD\snaps\island_$t.png"
}
Remove-Item Env:MONET_ISLAND, Env:MONET_TAB
