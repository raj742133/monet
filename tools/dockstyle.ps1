# Lists Monet's top-level windows with their extended styles (0x20 = click-through).
Add-Type -Namespace W -Name E2 -MemberDefinition @'
public delegate bool CB(System.IntPtr h, System.IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumWindows(CB cb, System.IntPtr l);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint p);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[DllImport("user32.dll")] public static extern int GetWindowLong(System.IntPtr h, int i);
'@
$ids = (Get-Process monet).Id
$out = New-Object System.Collections.ArrayList
[W.E2]::EnumWindows({ param($h,$l) $p=0; [W.E2]::GetWindowThreadProcessId($h,[ref]$p) | Out-Null; if ($ids -contains $p -and [W.E2]::IsWindowVisible($h)) { $s = New-Object Text.StringBuilder 100; [W.E2]::GetWindowText($h,$s,100) | Out-Null; [void]$out.Add(("{0,-22} ex={1:X}" -f $s, [W.E2]::GetWindowLong($h,-20))) }; $true }, [IntPtr]::Zero) | Out-Null
$out
