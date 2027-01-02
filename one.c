/* SPDX-License-Identifier: MIT
 * how the .NET Framework passes a VB string (UnmanagedType.VBByRefStr, every String of a VB "Declare"): asked through Windows PowerShell */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
static const char source[] =
"using System; using System.Runtime.InteropServices; using System.Text;\n"
"public static class P {\n"
"  const UnmanagedType V = UnmanagedType.VBByRefStr;\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"IsBadReadPtr\")] static extern int noneW([MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Ansi, EntryPoint=\"IsBadReadPtr\")] static extern int noneA([MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", EntryPoint=\"IsBadReadPtr\")] static extern int none0([MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Auto, EntryPoint=\"IsBadReadPtr\")] static extern int noneT([MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"RtlMoveMemory\")] static extern void seeW(byte[] to, [MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Ansi, EntryPoint=\"RtlMoveMemory\")] static extern void seeA(byte[] to, [MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", EntryPoint=\"RtlMoveMemory\")] static extern void see0(byte[] to, [MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Auto, EntryPoint=\"RtlMoveMemory\")] static extern void seeT(byte[] to, [MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"RtlMoveMemory\")] static extern void seeIn(byte[] to, [In, MarshalAs(V)] ref string a, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"RtlMoveMemory\")] static extern void putW([MarshalAs(V)] ref string a, byte[] from, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Ansi, EntryPoint=\"RtlMoveMemory\")] static extern void putA([MarshalAs(V)] ref string a, byte[] from, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"RtlMoveMemory\")] static extern void putIn([In, MarshalAs(V)] ref string a, byte[] from, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"RtlMoveMemory\")] static extern void putOut([In, Out, MarshalAs(V)] ref string a, byte[] from, IntPtr n);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Auto, SetLastError=true)] static extern int GetSystemDirectory([MarshalAs(V)] ref string a, int n);\n"
"  [DllImport(\"user32.dll\", CharSet=CharSet.Ansi, EntryPoint=\"FindWindowA\", ExactSpelling=true, SetLastError=true)] static extern IntPtr find([MarshalAs(V)] ref string a, [MarshalAs(V)] ref string b);\n"
"  [DllImport(\"user32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"FindWindowW\", ExactSpelling=true)] static extern IntPtr findW([MarshalAs(V)] ref string a, [MarshalAs(V)] ref string b);\n"
"  [DllImport(\"uxtheme.dll\", CharSet=CharSet.Unicode)] static extern int SetWindowTheme(IntPtr h, [MarshalAs(V)] ref string a, [MarshalAs(V)] ref string b);\n"
"  [DllImport(\"kernel32.dll\", CharSet=CharSet.Unicode, EntryPoint=\"lstrlenW\")] static extern int badVal([MarshalAs(V)] string a);\n"
"  delegate int Two(byte[] to, string a, IntPtr n);\n"
"  static string S(string s) { if (s==null) return \"null\"; StringBuilder b=new StringBuilder(\"[\"); foreach (char c in s) if (c<32||c>126) b.Append(\"\\\\\"+((int)c).ToString(\"x\")); else b.Append(c); return b+\"]\"+s.Length; }\n"
"  static string H(byte[] b) { return BitConverter.ToString(b).Replace(\"-\",\"\"); }\n"
"  static void T(string n, Func<string> f) { try { Console.WriteLine(n+\" \"+f()); } catch (Exception e) { Console.WriteLine(n+\" throws \"+e.GetType().Name); } Console.Out.Flush(); }\n"
"  static byte[] Z(int chars, int stop, bool wide) { byte[] b=new byte[(chars+1)*(wide?2:1)]; for (int i=0;i<chars;i++) b[wide?i*2:i]=(byte)(i==stop?0:'Z'); return b; }\n"
"  public static void Run() {\n"
"    Console.WriteLine(\"page \"+Encoding.Default.CodePage);\n"
"    foreach (string s in new string[]{null,\"\",\"x\",\"explorer\",\"a\\0b\",\"\\u00e9!\",\"\\u4e2d\",\"a\\u0100\\ud83d\\ude00b\"}) {\n"
"      string n=S(s);\n"
"      T(\"none \"+n, delegate{ string a=s,b=s,c=s,d=s; return \"\"+noneW(ref a,(IntPtr)1)+noneA(ref b,(IntPtr)1)+none0(ref c,(IntPtr)1)+noneT(ref d,(IntPtr)1)+\" \"+S(a)+S(b)+S(c)+S(d)+\" same \"+ReferenceEquals(a,s)+ReferenceEquals(b,s); });\n"
"      if (s==null) continue;\n"
"      byte[] w=new byte[(s.Length+1)*2], m=new byte[s.Length+1];\n"
"      T(\"W \"+n, delegate{ string a=s; seeW(w,ref a,(IntPtr)w.Length); return H(w)+\" \"+S(a); });\n"
"      T(\"auto \"+n, delegate{ string a=s; seeT(w,ref a,(IntPtr)w.Length); return H(w)+\" \"+S(a); });\n"
"      T(\"in \"+n, delegate{ string a=s; seeIn(w,ref a,(IntPtr)w.Length); return H(w)+\" \"+S(a); });\n"
"      T(\"A \"+n, delegate{ string a=s; seeA(m,ref a,(IntPtr)m.Length); return H(m)+\" \"+S(a); });\n"
"      T(\"none given \"+n, delegate{ string a=s; see0(m,ref a,(IntPtr)m.Length); return H(m)+\" \"+S(a); });\n"
"    }\n"
"    foreach (string s in new string[]{\"ab\",\"abcdefgh\",\"\\u00e9\\u00e9\\u00e9\"}) for (int stop=-1; stop<=s.Length; stop++) {\n"
"      int k=stop<0?-1:stop;\n"
"      T(\"put W \"+S(s)+\" \"+k, delegate{ string a=s; byte[] b=Z(s.Length,k,true); putW(ref a,b,(IntPtr)b.Length); return S(a); });\n"
"      T(\"put A \"+S(s)+\" \"+k, delegate{ string a=s; byte[] b=Z(s.Length,k,false); putA(ref a,b,(IntPtr)b.Length); return S(a); });\n"
"    }\n"
"    T(\"put in\", delegate{ string a=\"abcd\"; byte[] b=Z(4,2,true); putIn(ref a,b,(IntPtr)b.Length); return S(a); });\n"
"    T(\"put out\", delegate{ string a=\"abcd\"; byte[] b=Z(4,2,true); putOut(ref a,b,(IntPtr)b.Length); return S(a); });\n"
"    T(\"put high A\", delegate{ string a=\"abcd\"; putA(ref a,new byte[]{0xe9,0x80,0x41,0,0},(IntPtr)5); return S(a); });\n"
"    T(\"put part W\", delegate{ string a=\"abcd\"; putW(ref a,new byte[]{0x5a,0},(IntPtr)2); return S(a); });\n"
"    T(\"put part A\", delegate{ string a=\"abcd\"; putA(ref a,new byte[]{0x5a},(IntPtr)1); return S(a); });\n"
"    T(\"literal kept\", delegate{ string a=\"keep me\"; byte[] b=Z(7,7,true); putW(ref a,b,(IntPtr)b.Length); return S(a)+\" \"+(\"kee\"+\"p me\"); });\n"
"    T(\"directory\", delegate{ string a=new string(' ',40); int r=GetSystemDirectory(ref a,40); return r+\" \"+a.Substring(0,r).ToLowerInvariant()+\" then \"+(int)a[r]+\" length \"+a.Length; });\n"
"    T(\"find\", delegate{ string a=null,b=\"no such window\"; IntPtr r=find(ref a,ref b); return r+\" \"+Marshal.GetLastWin32Error()+S(a)+S(b); });\n"
"    T(\"find W\", delegate{ string a=null,b=null; IntPtr r=findW(ref a,ref b); return (r!=IntPtr.Zero)+S(a)+S(b); });\n"
"    T(\"find class\", delegate{ string a=\"No Such Class\",b=null; IntPtr r=find(ref a,ref b); return r+\" \"+Marshal.GetLastWin32Error()+S(a)+S(b); });\n"
"    T(\"theme\", delegate{ string a=\"explorer\",b=null; int r=SetWindowTheme((IntPtr)0,ref a,ref b); return r.ToString(\"x8\")+\" \"+S(a)+S(b); });\n"
"    T(\"by value\", delegate{ return badVal(\"abc\").ToString(); });\n"
"  }\n"
"  public static void Main() { Run(); }\n"
"}\n";
int main(void)
{
    char cs[MAX_PATH], ps[MAX_PATH], line[700]; FILE *f;
    GetTempPathA(MAX_PATH, cs); strcpy(ps, cs); strcat(cs, "vbask.cs"); strcat(ps, "vbask.ps1");
    f = fopen(cs, "wb"); fputs(source, f); fclose(f);
    f = fopen(ps, "wb"); fprintf(f, "Add-Type -TypeDefinition ([IO.File]::ReadAllText('%s'))\n[P]::Run()\n", cs); fclose(f);
    fflush(stdout); sprintf(line, "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%s\"", ps); system(line); remove(ps); remove(cs); return 0;
}
