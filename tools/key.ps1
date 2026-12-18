# Taps a virtual key: powershell -File tools\key.ps1 0x14
param([string]$vk)
Add-Type -Namespace M -Name K -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, int f, IntPtr e);'
$v = [byte][Convert]::ToInt32($vk, 16)
[M.K]::keybd_event($v,0,0,[IntPtr]::Zero); [M.K]::keybd_event($v,0,2,[IntPtr]::Zero)
