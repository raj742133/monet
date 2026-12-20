# Builds the release exe and the installer: dist\Monet-Setup-<version>.exe
Set-Location "$PSScriptRoot\.."
cargo build --release
if ($LASTEXITCODE -ne 0) { exit 1 }
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { Write-Error "Inno Setup 6 not found"; exit 1 }
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
& $iscc "/DAppVersion=$version" installer\monet.iss
