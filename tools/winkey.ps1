# Taps the Windows key with Monet's test marker (injected keys are otherwise ignored by the hook).
Add-Type @"
using System; using System.Runtime.InteropServices;
public class KT { [DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, int f, IntPtr e); }
"@
[KT]::keybd_event(0x5B,0,0,[IntPtr]0x4D4F4E54); [KT]::keybd_event(0x5B,0,2,[IntPtr]0x4D4F4E54)
