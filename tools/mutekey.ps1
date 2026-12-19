# Presses the keyboard mute key (toggles system mute).
Add-Type -Namespace M -Name V -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, int f, IntPtr e);'
[M.V]::keybd_event(0xAD,0,0,[IntPtr]::Zero); [M.V]::keybd_event(0xAD,0,2,[IntPtr]::Zero)
