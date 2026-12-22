# Shows what the real (non-virtualised) user profile knows about Monet.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
"Run key:    " + (Get-ItemProperty $run -Name Monet -ErrorAction SilentlyContinue).Monet
"Uninstall:  " + (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1B2C84-5D0E-4B7A-9C3D-4D0A7E1F9A21}_is1' -ErrorAction SilentlyContinue).DisplayVersion
"Exe:        " + (Test-Path "$env:LOCALAPPDATA\Programs\Monet\monet.exe")
"Config dir: " + (Test-Path "$env:APPDATA\Monet")
"Start menu: " + (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Monet.lnk")
"Desktop:    " + (Test-Path ([Environment]::GetFolderPath('Desktop') + '\Monet.lnk'))
"Helper:     " + (Test-Path "$env:APPDATA\Monet\yt-dlp.exe")
"Files:      " + ((Get-ChildItem "$env:APPDATA\Monet" -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', ')
"Running:    " + ((Get-Process monet -ErrorAction SilentlyContinue | ForEach-Object Path) -join ', ')
