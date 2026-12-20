# Polls for ~secs seconds and reports every visible Monet window that has a title bar (WS_CAPTION), with its title and rect.
param([int]$secs = 6)
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class CW {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out int[] r);
  [StructLayout(LayoutKind.Sequential)] struct R { public int l,t,r,b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  public static HashSet<string> seen = new HashSet<string>();
  public static void Poll(HashSet<uint> pids) {
    EnumWindows((h, l) => {
      uint pid; GetWindowThreadProcessId(h, out pid);
      if (!pids.Contains(pid) || !IsWindowVisible(h)) return true;
      int st = GetWindowLong(h, -16);
      
      var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      R r; GetWindowRect(h, out r);
      string k = sb + " [" + r.l + "," + r.t + " " + (r.r-r.l) + "x" + (r.b-r.t) + "] style=0x" + st.ToString("X");
      if (seen.Add(k)) Console.WriteLine(DateTime.Now.ToString("HH:mm:ss.fff") + " " + k);
      return true;
    }, IntPtr.Zero);
  }
}
'@
$pids = New-Object 'System.Collections.Generic.HashSet[uint32]'
Get-Process monet -ErrorAction SilentlyContinue | ForEach-Object { [void]$pids.Add([uint32]$_.Id) }
$sw = [Diagnostics.Stopwatch]::StartNew()
while ($sw.Elapsed.TotalSeconds -lt $secs) { [CW]::Poll($pids); Start-Sleep -Milliseconds 2 }
Write-Output "done"
