# Says whether the default speakers are muted, and at what level.
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
[Guid("5CDF2C82-841E-4546-9722-0CF74078229A"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IVol { int a();int b();int c();int d(float f,ref Guid g);int e(float f,ref Guid g);int f(out float v);int GetScalar(out float v);int g1(uint c,float f,ref Guid g);int g2(uint c,float f,ref Guid g);int g3(uint c,out float f);int g4(uint c,out float f);int SetMute(int m,ref Guid g);int GetMute(out int m); }
[Guid("D666063F-1587-4E43-81F1-B948E807363F"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDev { int Activate(ref Guid id,int ctx,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)] out object o); }
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IEnum { int x(int a,int b,out IntPtr c); int GetDef(int flow,int role,out IDev d); }
[ComImport,Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class En {}
public static class V { public static string Get(){ IDev d; ((IEnum)new En()).GetDef(0,0,out d); var g=typeof(IVol).GUID; object o; d.Activate(ref g,23,IntPtr.Zero,out o); var v=(IVol)o; int m; float f; v.GetMute(out m); v.GetScalar(out f); return "muted="+m+" level="+(int)(f*100+.5f);} }
'@
[V]::Get()
