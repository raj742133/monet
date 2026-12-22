# Lists the visible top-level windows top to bottom down to the desktop.
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public class Z { delegate bool P(IntPtr h, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] static extern int GetClassName(IntPtr h, StringBuilder b, int n);
[DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder b, int n);
public static List<string> Go(){ var r=new List<string>(); EnumWindows((h,l)=>{ if(IsWindowVisible(h)){ var a=new StringBuilder(80); var c=new StringBuilder(80); GetWindowText(h,a,80); GetClassName(h,c,80); string t=a.ToString(); if(!t.StartsWith("Monet")&&t!="Program Manager") t="(app)"; r.Add(t+" | "+c+(IsIconic(h)?" | min":"")); } return true; }, IntPtr.Zero); return r; } }
'@
[Z]::Go()
