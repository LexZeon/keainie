// SPDX-License-Identifier: LGPL-2.1-or-later
// 参数怎么传（docs/research/pinvoke.md）：各种声明各调一次 eye.dll，印出对面看到的字节和回来以后的样子。真 .NET Framework 的答案在 marshal-x64.txt、marshal-x86.txt
using System; using System.Runtime.InteropServices; using System.Text; using System.Reflection; using System.IO;
public static class P {
  const string D="eye.dll"; const CharSet W=CharSet.Unicode, A=CharSet.Ansi;
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=W,EntryPoint="bytes")] static extern string bStrW(string a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A,EntryPoint="bytes")] static extern string bStrA(string a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bUtf8([MarshalAs((UnmanagedType)48)] string a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bBstr([MarshalAs(UnmanagedType.BStr)] string a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bTstr([MarshalAs(UnmanagedType.LPTStr)] string a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=W,EntryPoint="bytes")] static extern string bSbW(StringBuilder a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A,EntryPoint="bytes")] static extern string bSbA(StringBuilder a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=W,EntryPoint="bytes")] static extern string bCharsW(char[] a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A,EntryPoint="bytes")] static extern string bCharsA(char[] a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=W,EntryPoint="bytes")] static extern string bRefCharW(ref char a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A,EntryPoint="bytes")] static extern string bRefCharA(ref char a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bBools(bool[] a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bBools1([MarshalAs(UnmanagedType.LPArray,ArraySubType=UnmanagedType.I1)] bool[] a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bRefBool(ref bool a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bRefVBool([MarshalAs(UnmanagedType.VariantBool)] ref bool a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bGuid(ref Guid a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bGuidL([MarshalAs(UnmanagedType.LPStruct)] Guid a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bDec(ref decimal a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bDecL([MarshalAs(UnmanagedType.LPStruct)] decimal a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bCy([MarshalAs(UnmanagedType.Currency)] ref decimal a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bDate(ref DateTime a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=W,EntryPoint="bytes")] static extern string bAnyW([MarshalAs(UnmanagedType.AsAny)] object a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A,EntryPoint="bytes")] static extern string bAnyA([MarshalAs(UnmanagedType.AsAny)] object a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=W,EntryPoint="list")] static extern string lW(string[] a,int c,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A,EntryPoint="list")] static extern string lA(string[] a,int c,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="list")] static extern string lB([MarshalAs(UnmanagedType.LPArray,ArraySubType=UnmanagedType.BStr)] string[] a,int c,int n);
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] public struct Mix { public int a; public string b; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=5)] public string c; public bool d; [MarshalAs(UnmanagedType.I1)] public bool e; [MarshalAs(UnmanagedType.ByValArray,SizeConst=3)] public short[] f; public char g; }
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Ansi)] public struct MixA { public byte a; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=5)] public string c; public char g; [MarshalAs(UnmanagedType.VariantBool)] public bool d; public DateTime t; [MarshalAs(UnmanagedType.Currency)] public decimal m; }
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] public class Cls { public int a=3; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=4)] public string s="hello"; }
  [StructLayout(LayoutKind.Explicit)] public struct Uni { [FieldOffset(0)] public int a; [FieldOffset(0)] public byte b; [FieldOffset(8)] public long c; }
  [StructLayout(LayoutKind.Sequential,Pack=1)] public struct Pk { public byte a; public int b; public short c; }
  public enum En : short { x=5 }
  public unsafe struct Fx { public int n; public fixed char t[3]; }
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bMix(ref Mix a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bMixA(ref MixA a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bCls(Cls a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bPks(Pk[] a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bMixes([In] Mix[] a,int n);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bEns(En[] a,int n);
  [DllImport(D,CharSet=W,EntryPoint="fill")] static extern void fSbW(StringBuilder a,int n,int v);
  [DllImport(D,CharSet=A,EntryPoint="fill")] static extern void fSbA(StringBuilder a,int n,int v);
  [DllImport(D,CharSet=W,EntryPoint="fill")] static extern void fCharsW(char[] a,int n,int v);
  [DllImport(D,CharSet=W,EntryPoint="fill")] static extern void fCharsOutW([Out] char[] a,int n,int v);
  [DllImport(D,CharSet=A,EntryPoint="fill")] static extern void fCharsOutA([In,Out] char[] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fInts(int[] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fInts2(int[,] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fMix(ref Mix a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fMixO(out MixA a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fCls(Cls a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fClsO([In,Out] Cls a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fPks(Pk[] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fMixes(MixA[] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fMixesO([In,Out] MixA[] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fBools([In,Out] bool[] a,int n,int v);
  [DllImport(D,EntryPoint="fill")] static extern void fObj([MarshalAs(UnmanagedType.AsAny),In,Out] object a,int n,int v);
  [DllImport(D,CharSet=W,EntryPoint="setptr")] static extern void oW(out string a,int k);
  [DllImport(D,CharSet=A,EntryPoint="setptr")] static extern void oA(out string a,int k);
  [DllImport(D,EntryPoint="setptr")] static extern void oB([MarshalAs(UnmanagedType.BStr)] out string a,int k);
  [DllImport(D,CharSet=W,EntryPoint="retptr")] static extern string rW(int k);
  [DllImport(D,CharSet=A,EntryPoint="retptr")] static extern string rA(int k);
  [DllImport(D,EntryPoint="retptr")] [return:MarshalAs(UnmanagedType.BStr)] static extern string rB(int k);
  [DllImport(D)] static extern int ints(int a,short b,sbyte c,byte d,ushort e);
  [DllImport(D)] static extern bool retbool(int v);
  [DllImport(D,EntryPoint="retbool")] [return:MarshalAs(UnmanagedType.I1)] static extern bool retbool1(int v);
  [DllImport(D,EntryPoint="retbool")] [return:MarshalAs(UnmanagedType.VariantBool)] static extern bool retboolV(int v);
  [DllImport(D)] static extern byte retbyte(int v);
  [DllImport(D,EntryPoint="retint")] static extern short retshort(int v);
  [DllImport(D,EntryPoint="retint")] static extern char retchar(int v);
  [DllImport(D,EntryPoint="retint",CharSet=W)] static extern char retcharW(int v);
  [DllImport(D,EntryPoint="retint")] static extern En reten(int v);
  [DllImport(D,EntryPoint="putint")] static extern void pBool(out bool a,int v);
  [DllImport(D,EntryPoint="putbyte")] static extern void pBool1([MarshalAs(UnmanagedType.I1)] out bool a,int v);
  [DllImport(D,EntryPoint="putshort")] static extern void pBoolV([MarshalAs(UnmanagedType.VariantBool)] out bool a,int v);
  [DllImport(D,EntryPoint="putshort",CharSet=W)] static extern void pCharW(out char a,int v);
  [DllImport(D,EntryPoint="putbyte",CharSet=A)] static extern void pCharA(out char a,int v);
  [DllImport(D,EntryPoint="retint",PreserveSig=false)] static extern void hr(int v);
  [DllImport(D,SetLastError=true)] static extern int seterr(int e);
  [DllImport(D,EntryPoint="no_such_export")] static extern int none();
  [DllImport("no such library.dll")] static extern int nolib();
  delegate int CbW([MarshalAs(UnmanagedType.LPWStr)] string s,int n); delegate int CbA(string s,int n); delegate int CbB([MarshalAs(UnmanagedType.BStr)] string s,int n); delegate int CbP(IntPtr s,int n);
  [UnmanagedFunctionPointer(CallingConvention.StdCall,CharSet=CharSet.Unicode)] delegate int CbU(string s,int n);
  [DllImport(D)] static extern int call(CbW f,int k,int n); [DllImport(D)] static extern int call(CbA f,int k,int n); [DllImport(D)] static extern int call(CbB f,int k,int n); [DllImport(D)] static extern int call(CbU f,int k,int n); [DllImport(D)] static extern int call(CbP f,int k,int n);
  [return:MarshalAs(UnmanagedType.LPWStr)] delegate string RsW(int n); delegate string RsA(int n); [return:MarshalAs(UnmanagedType.BStr)] delegate string RsB(int n);
  [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string callstr(RsW f,int n,int t); [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string callstr(RsA f,int n,int t); [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string callstr(RsB f,int n,int t);
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct Sm { public int a; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=8)] public string b; }
  delegate int CbS(ref Sm s); [DllImport(D)] static extern int callstruct(CbS f);
  [DllImport(D)] static extern void array(int[] a,int n); [DllImport(D,EntryPoint="array")] static extern void arrayO([Out] int[] a,int n);
  [DllImport(D)] static extern void makearray([MarshalAs(UnmanagedType.LPArray,SizeParamIndex=1)] out int[] a,out int n);
  [DllImport(D)] static extern double floats(float a,double b);
  [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string eightbytes(DateTime d,float f);
  [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string variant(object v);
  [DllImport(D)] static extern void putvariant(out object v,int k);
  static string S(object o) { if (o==null) return "null"; if (!(o is string)&&!(o is char)&&!(o is char[])) { if (o is Array) { string r="{"; foreach (object x in (Array)o) r+=S(x)+" "; return r+"}"; } return Convert.ToString(o,System.Globalization.CultureInfo.InvariantCulture); } string s=o is char[]?new string((char[])o):o.ToString(); StringBuilder b=new StringBuilder("["); foreach (char c in s) if (c<32||c>126) b.Append("\\"+((int)c).ToString("x")); else b.Append(c); return b+"]"+s.Length; }
  static void T(string n,Func<object> f) { try { object r=f(); Console.WriteLine(n+" "+(r is string?(string)r:S(r))); } catch (TargetInvocationException e) { Console.WriteLine(n+" throws "+e.InnerException.GetType().Name); } catch (Exception e) { Console.WriteLine(n+" throws "+e.GetType().Name+" "+Marshal.GetHRForException(e).ToString("x8")); } Console.Out.Flush(); }
  static string F(MixA a) { return a.a+S(a.c)+S(a.g)+a.d; }
  static void Strings() {
    string u="a\u00e9\u4e2d", z="a\0b";
    T("string W",()=>bStrW(u,8)); T("string A",()=>bStrA(u,4)); T("string utf8",()=>bUtf8(u,7)); T("string bstr",()=>bBstr(u,8)); T("string T",()=>bTstr(u,8));
    T("null W",()=>bStrW(null,0)); T("null A",()=>bStrA(null,0)); T("null bstr",()=>bBstr(null,0)); T("empty W",()=>bStrW("",2)); T("empty A",()=>bStrA("",1));
    T("zero W",()=>bStrW(z,8)); T("zero A",()=>bStrA(z,4)); T("zero bstr",()=>bBstr(z,8));
    T("builder W",()=>bSbW(new StringBuilder("hi",20),6)); T("builder A",()=>bSbA(new StringBuilder("h\u00e9",20),3)); T("builder null",()=>bSbW(null,0));
    T("builder filled W",()=>{ var b=new StringBuilder(10); fSbW(b,10,0x41); return S(b.ToString()); });
    T("builder filled A",()=>{ var b=new StringBuilder(10); fSbA(b,5,0x41); return S(b.ToString()); });
    T("builder full W",()=>{ var b=new StringBuilder("zz",4); fSbW(b,8,0x41); return S(b.ToString())+b.Capacity; });
    T("builder full A",()=>{ var b=new StringBuilder("zz",4); fSbA(b,4,0x41); return S(b.ToString())+b.Capacity; });
    T("builder emptied",()=>{ var b=new StringBuilder("zz",4); fSbW(b,8,0); return S(b.ToString())+b.Capacity; });
    T("chars W",()=>bCharsW("ab\u4e2d".ToCharArray(),6)); T("chars A",()=>bCharsA("ab\u4e2d".ToCharArray(),3)); T("chars null",()=>bCharsW(null,0));
    T("chars filled W",()=>{ var c="abcd".ToCharArray(); fCharsW(c,4,0x42); return S(c); }); T("chars out W",()=>{ var c="abcd".ToCharArray(); fCharsOutW(c,4,0x42); return S(c); }); T("chars out A",()=>{ var c="abcd".ToCharArray(); fCharsOutA(c,2,0x42); return S(c); });
    T("ref char W",()=>{ char c='\u4e2d'; return bRefCharW(ref c,2); }); T("ref char A",()=>{ char c='\u00e9'; return bRefCharA(ref c,1); });
    T("out W",()=>{ string s; oW(out s,1); return S(s); }); T("out A",()=>{ string s; oA(out s,2); return S(s); }); T("out B",()=>{ string s; oB(out s,3); return S(s); });
    T("out W null",()=>{ string s="q"; oW(out s,0); return S(s); }); T("out A null",()=>{ string s="q"; oA(out s,0); return S(s); }); T("out B null",()=>{ string s="q"; oB(out s,0); return S(s); });
    T("ret W",()=>S(rW(1))); T("ret A",()=>S(rA(2))); T("ret B",()=>S(rB(3))); T("ret null",()=>S(rW(0))+S(rA(0))+S(rB(0)));
    T("list W",()=>lW(new string[]{"a",null,"\u4e2d"},3,2)); T("list A",()=>lA(new string[]{"a",null,"\u00e9"},3,2)); T("list B",()=>lB(new string[]{"a",null,"b"},3,2)); T("list null",()=>lW(null,0,0)); T("list empty",()=>lW(new string[0],0,0));
  }
  static void Values() {
    T("ints",()=>ints(-1,-2,-3,250,60000)); T("floats",()=>floats(1.5f,2.25)); T("date by value",()=>eightbytes(new DateTime(2027,1,2,12,0,0),1.5f));
    foreach (int v in new int[]{0,1,2,256,-1,65536,0x10001}) { int k=v; T("bool "+k,()=>retbool(k)+" "+retbool1(k)+" "+retboolV(k)); T("out bool "+k,()=>{ bool a,b,c; pBool(out a,k); pBool1(out b,k); pBoolV(out c,k); return a+" "+b+" "+c; }); }
    T("byte",()=>retbyte(300)); T("short",()=>retshort(70000)); T("char",()=>S(retchar(0x1e9))+S(retcharW(0x14e2d))); T("enum",()=>reten(5)+" "+(int)reten(0x10006));
    T("out char",()=>{ char a,b; pCharW(out a,0x4e2d); pCharA(out b,0xe9); return S(a)+S(b); });
    T("bools",()=>bBools(new bool[]{true,false,true},12)); T("bools 1",()=>bBools1(new bool[]{true,false,true},3)); T("bools filled",()=>{ var b=new bool[]{true,false}; fBools(b,8,0); return S(b); }); T("bools filled 2",()=>{ var b=new bool[]{true,false}; fBools(b,8,2); return S(b); });
    T("ref bool",()=>{ bool b=true; return bRefBool(ref b,4); }); T("ref vbool",()=>{ bool b=true; return bRefVBool(ref b,2); });
    Guid g=new Guid("00112233-4455-6677-8899-aabbccddeeff"); T("guid",()=>bGuid(ref g,16)); T("guid lpstruct",()=>bGuidL(g,16));
    T("decimal",()=>{ decimal d=-1.25m; return bDec(ref d,16); }); T("decimal lpstruct",()=>bDecL(3.5m,16)); T("currency",()=>{ decimal d=-1.25m; return bCy(ref d,8); });
    T("date ref",()=>{ DateTime d=new DateTime(2000,1,1,6,0,0); return bDate(ref d,8); }); T("date zero",()=>{ DateTime d=new DateTime(0); return bDate(ref d,8); });
    T("array",()=>{ var a=new int[]{1,2,3}; array(a,3); return S(a); }); T("array out",()=>{ var a=new int[]{1,2,3}; arrayO(a,2); return S(a); }); T("array null",()=>{ array(null,0); return "ok"; }); T("array empty",()=>{ array(new int[0],0); return "ok"; });
    T("array made",()=>{ int[] a; int n; makearray(out a,out n); return n+S(a); }); T("array 2",()=>{ var a=new int[2,2]; fInts2(a,16,1); return S(a); });
    T("enums",()=>bEns(new En[]{En.x,(En)7},4));
    T("any string W",()=>bAnyW("hi",6)); T("any string A",()=>bAnyA("hi",3)); T("any ints",()=>bAnyW(new int[]{1,2},8)); T("any bytes",()=>bAnyW(new byte[]{1,2},2)); T("any chars",()=>bAnyA("ab".ToCharArray(),2)); T("any class",()=>bAnyW(new Cls(),12)); T("any null",()=>bAnyW(null,0)); T("any int",()=>bAnyW(5,4)); T("any builder",()=>bAnyW(new StringBuilder("q"),4)); T("any bools",()=>bAnyW(new bool[]{true},1));
    T("any class filled",()=>{ var c=new Cls(); fObj(c,6,0); return c.a+S(c.s); }); T("any builder filled",()=>{ var b=new StringBuilder("qq",8); fObj(b,2,0x41); return S(b.ToString()); });
  }
  static void Structs() {
    Mix m=new Mix(); m.a=1; m.b=null; m.c="toolong"; m.d=true; m.e=true; m.f=new short[]{1,2,3}; m.g='\u4e2d'; int off=IntPtr.Size==8?16:8;
    T("sizes",()=>Marshal.SizeOf(typeof(Mix))-off+" "+Marshal.SizeOf(typeof(MixA))+" "+Marshal.SizeOf(typeof(Cls))+" "+Marshal.SizeOf(typeof(Uni))+" "+Marshal.SizeOf(typeof(Pk))+" "+Marshal.SizeOf(typeof(Fx))+" "+Marshal.SizeOf(typeof(En).GetEnumUnderlyingType()));
    foreach (Type t in new Type[]{typeof(char),typeof(bool),typeof(decimal),typeof(Guid),typeof(IntPtr),typeof(DateTime),typeof(string),typeof(object),typeof(int[]),typeof(En),typeof(TimeSpan)}) { Type k=t; T("size "+k.Name,()=>{ int n=Marshal.SizeOf(k); return k==typeof(IntPtr)?(n==IntPtr.Size).ToString():n.ToString(); }); }
    T("offsets",()=>{ string r=""; foreach (string n in new string[]{"c","d","e","f","g"}) r+=((int)Marshal.OffsetOf(typeof(Mix),n)-off)+" "; return r; });
    T("mix",()=>bMix(ref m,Marshal.SizeOf(m))); T("mix short",()=>{ Mix q=m; q.c="ab"; q.f=null; return bMix(ref q,Marshal.SizeOf(q)); }); T("mix few",()=>{ Mix q=m; q.c=null; q.f=new short[2]; return bMix(ref q,Marshal.SizeOf(q)); }); T("mix many",()=>{ Mix q=m; q.c="ab"; q.f=new short[]{1,2,3,4}; return bMix(ref q,Marshal.SizeOf(q)); });
    T("mix a",()=>{ MixA q=new MixA(); q.a=9; q.c="\u00e9bcdef"; q.g='\u00e9'; q.d=true; q.t=new DateTime(2000,1,1); q.m=2.5m; return bMixA(ref q,Marshal.SizeOf(q)); });
    T("mix filled",()=>{ Mix q=m; q.b="keep"; fMix(ref q,Marshal.SizeOf(q),0); return q.a+S(q.b)+S(q.c)+q.d+q.e+S(q.f)+S(q.g); });
    T("mix a filled",()=>{ MixA q; fMixO(out q,10,0x42); return F(q); });
    T("class",()=>bCls(new Cls(),12)); T("class null",()=>bCls(null,0)); T("class filled",()=>{ var c=new Cls(); fCls(c,6,0x41); return c.a+S(c.s); }); T("class in out",()=>{ var c=new Cls(); fClsO(c,6,0x41); return c.a+S(c.s); });
    T("packed",()=>{ var p=new Pk[2]; p[0].a=1; p[0].b=2; p[1].c=3; return bPks(p,14); }); T("packed filled",()=>{ var p=new Pk[2]; fPks(p,14,1); return p[0].a+" "+p[1].b+" "+p[1].c; });
    T("mixes",()=>bMixes(new Mix[]{m,m},Marshal.SizeOf(m)*2)); T("mixes filled",()=>{ var p=new MixA[2]; fMixes(p,20,0x43); return F(p[0])+F(p[1]); }); T("mixes in out",()=>{ var p=new MixA[2]; fMixesO(p,10,0x43); return F(p[0])+F(p[1]); });
  }
  static void Calls() {
    T("call W",()=>{ string g=null; int r=call((CbW)delegate(string s,int n){ g=S(s)+n; return 11; },1,4); return r+g; }); T("call A",()=>{ string g=null; int r=call((CbA)delegate(string s,int n){ g=S(s)+n; return 12; },2,4); return r+g; }); T("call B",()=>{ string g=null; int r=call((CbB)delegate(string s,int n){ g=S(s)+n; return 13; },3,4); return r+g; }); T("call U",()=>{ string g=null; int r=call((CbU)delegate(string s,int n){ g=S(s)+n; return 14; },1,4); return r+g; });
    T("call null string",()=>{ string g=null; int r=call((CbW)delegate(string s,int n){ g=S(s)+n; return 11; },0,4); return r+g; }); T("call none",()=>call((CbP)null,0,1)); T("call throws",()=>call((CbP)delegate(IntPtr s,int n){ throw new InvalidOperationException(); },0,1));
    T("give W",()=>callstr((RsW)delegate(int n){ return n==0?null:"x\u4e2d"; },1,6)); T("give A",()=>callstr((RsA)delegate(int n){ return "xy"; },1,3)); T("give B",()=>callstr((RsB)delegate(int n){ return "xy"; },1,6)); T("give null",()=>callstr((RsW)delegate(int n){ return null; },0,0));
    T("call struct",()=>{ string g=null; int r=callstruct(delegate(ref Sm s){ g=s.a+S(s.b); s.a=6; s.b="Q"; return 2; }); return r+g; });
    T("last error",()=>{ seterr(1234); return Marshal.GetLastWin32Error(); }); T("hr last",()=>{ seterr(5); return Marshal.GetHRForLastWin32Error().ToString("x8"); }); T("win32",()=>{ seterr(2); return new System.ComponentModel.Win32Exception().NativeErrorCode; });
    T("no export",()=>none()); T("no library",()=>nolib());
  }
  static void Variants() {
    object[] all={null,DBNull.Value,1,(short)2,(byte)3,(sbyte)-4,5L,6u,1.5,2.5f,true,false,'c',"s",new DateTime(2000,1,1),3.25m,new int[]{1},new string[]{"a"},new object[]{1},En.x,Missing.Value,new CurrencyWrapper(1.5m),new ErrorWrapper(5),new BStrWrapper("w"),(ushort)7,8UL,new object(),new UnknownWrapper(null),new DispatchWrapper(null),new byte[]{1,2}};
    foreach (object o in all) { object k=o; T("variant "+(k==null?"null":k.GetType().Name+(k is bool?k.ToString():"")),()=>variant(k)); }
    for (int i=0;i<=10;i++) { int k=i; T("variant out "+k,()=>{ object o; putvariant(out o,k); return o==null?"null":o.GetType().Name+" "+S(o); }); }
  }
  static void Helpers() {
    T("ansi null",()=>Marshal.StringToHGlobalAnsi(null)==IntPtr.Zero); T("ptr ansi",()=>{ IntPtr p=Marshal.StringToHGlobalAnsi("h\u00e9\u4e2d"); return S(Marshal.PtrToStringAnsi(p))+S(Marshal.PtrToStringAnsi(p,2))+Marshal.ReadByte(p,1)+" "+Marshal.ReadByte(p,2); }); T("ptr auto",()=>{ IntPtr p=Marshal.StringToHGlobalAuto("h\u4e2d"); return S(Marshal.PtrToStringAuto(p))+S(Marshal.PtrToStringAuto(p,1))+Marshal.ReadInt16(p,2); }); T("ptr uni",()=>{ IntPtr p=Marshal.StringToHGlobalUni("a\0b"); return S(Marshal.PtrToStringUni(p))+S(Marshal.PtrToStringUni(p,3)); });
    T("ptr null",()=>S(Marshal.PtrToStringAnsi(IntPtr.Zero))+S(Marshal.PtrToStringUni(IntPtr.Zero))+S(Marshal.PtrToStringAuto(IntPtr.Zero))); T("ptr null len",()=>S(Marshal.PtrToStringUni(IntPtr.Zero,2))); T("bstr",()=>{ IntPtr p=Marshal.StringToBSTR("a\0b"); string s=S(Marshal.PtrToStringBSTR(p)); Marshal.FreeBSTR(p); return s; }); T("bstr null",()=>S(Marshal.PtrToStringBSTR(IntPtr.Zero)));
    T("max",()=>Marshal.SystemMaxDBCSCharSize+" "+Marshal.SystemDefaultCharSize);
    T("structure",()=>{ IntPtr p=Marshal.AllocHGlobal(64); Cls c=new Cls(); Marshal.StructureToPtr(c,p,false); Cls d=(Cls)Marshal.PtrToStructure(p,typeof(Cls)); Cls e=new Cls(); e.a=0; Marshal.PtrToStructure(p,e); return d.a+S(d.s)+e.a+S(e.s); }); T("structure null",()=>S(Marshal.PtrToStructure(IntPtr.Zero,typeof(Cls)))); T("structure value",()=>{ object o=new Pk(); Marshal.PtrToStructure(Marshal.AllocHGlobal(16),o); return "ok"; });
    T("copy",()=>{ IntPtr p=Marshal.AllocHGlobal(16); Marshal.Copy(new int[]{1,2,3},1,p,2); var a=new int[3]; Marshal.Copy(p,a,0,2); return S(a); }); T("copy null",()=>{ Marshal.Copy((int[])null,0,IntPtr.Zero,0); return "ok"; }); T("copy far",()=>{ Marshal.Copy(new int[2],1,Marshal.AllocHGlobal(16),2); return "ok"; });
    T("element",()=>{ var a=new int[]{1,2,3}; GCHandle h=GCHandle.Alloc(a,GCHandleType.Pinned); long d=(long)Marshal.UnsafeAddrOfPinnedArrayElement(a,2)-(long)h.AddrOfPinnedObject(); h.Free(); return d; }); T("pin string",()=>{ GCHandle h=GCHandle.Alloc("ab",GCHandleType.Pinned); int v=Marshal.ReadInt16(h.AddrOfPinnedObject(),2); h.Free(); return v; }); T("pin bad",()=>{ GCHandle.Alloc(new object[1],GCHandleType.Pinned); return "ok"; }); T("pin chars",()=>{ GCHandle.Alloc(new char[1],GCHandleType.Pinned).Free(); return "ok"; }); T("pin bools",()=>{ GCHandle.Alloc(new bool[1],GCHandleType.Pinned).Free(); return "ok"; });
    T("delegate",()=>{ CbP f=delegate(IntPtr s,int n){ return n*2; }; IntPtr p=Marshal.GetFunctionPointerForDelegate(f); CbP g=(CbP)Marshal.GetDelegateForFunctionPointer(p,typeof(CbP)); return g(IntPtr.Zero,21)+" "+ReferenceEquals(f,g); }); T("delegate null",()=>{ Marshal.GetFunctionPointerForDelegate(null); return "ok"; }); T("pointer null",()=>{ Marshal.GetDelegateForFunctionPointer(IntPtr.Zero,typeof(CbP)); return "ok"; });
    T("read null",()=>Marshal.ReadInt32(IntPtr.Zero)); T("is com",()=>Marshal.IsComObject("x")); T("release",()=>Marshal.ReleaseComObject("x")); T("active",()=>Marshal.GetActiveObject("No.Such.Thing")); T("type",()=>S(Type.GetTypeFromProgID("No.Such.Thing"))); T("clsid",()=>Marshal.GenerateGuidForType(typeof(P))!=Guid.Empty); T("prelink",()=>{ Marshal.PrelinkAll(typeof(Uni)); return "ok"; });
  }
  // 非英文的字在窄字符的各条路上
  [DllImport(D,CharSet=A,EntryPoint="putodd")] static extern void oddSb(StringBuilder b); [DllImport(D,CharSet=A,EntryPoint="setodd")] static extern void oddOut(out string s); [DllImport(D,CharSet=A,EntryPoint="setodd")] static extern void oddRef(ref string s); [DllImport(D,CharSet=A,EntryPoint="retodd")] static extern string oddRet();
  [DllImport(D,CharSet=A,EntryPoint="putodd")] static extern void oddChars([In,Out] char[] b); [DllImport(D,CharSet=A,EntryPoint="putodd")] static extern void oddChars2([In,Out] char[] b);
  delegate int Co(string s); delegate int CoB(StringBuilder s); [DllImport(D)] static extern int callodd(Co f); [DllImport(D)] static extern int callodd(CoB f);
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Ansi)] public struct Odd { public int a; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=5)] public string b; public string c; }
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Ansi)] public struct OddC { public int a; [MarshalAs(UnmanagedType.ByValArray,SizeConst=5)] public char[] b; public char c; }
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Ansi)] public struct Chr { public char c; public byte d; }
  [DllImport(D)] static extern void putoddst(out Odd o); delegate int Cos(ref Odd o); [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string calloddst(Cos f);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bOdd(ref Odd a,int n); [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bOddC(ref OddC a,int n); [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string bChr(ref Chr a,int n); [DllImport(D,EntryPoint="putodd")] static extern void pChr(out Chr a);
  [DllImport(D)] static extern void listodd([In,Out] string[] a,int n); [DllImport(D,CharSet=A,EntryPoint="retint")] static extern char oddChar(int v); [DllImport(D,CharSet=A,EntryPoint="putodd")] static extern void oddCharOut(out char c);
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,CharSet=A)] static extern string twice(char a,int n,string b,int m);
  [DllImport(D,CharSet=W,EntryPoint="fill")] static extern void aW([MarshalAs(UnmanagedType.AsAny)] object a,int n,int v); [DllImport(D,CharSet=A,EntryPoint="putodd")] static extern void aOdd([MarshalAs(UnmanagedType.AsAny)] object a); [DllImport(D,CharSet=A,EntryPoint="putodd")] static extern void aOddO([In,Out,MarshalAs(UnmanagedType.AsAny)] object a); [DllImport(D,CharSet=W,EntryPoint="fill")] static extern void aWO([In,Out,MarshalAs(UnmanagedType.AsAny)] object a,int n,int v);
  [DllImport(D,CharSet=A,EntryPoint="retint")] static extern int chA(char c); [DllImport(D,CharSet=W,EntryPoint="retint")] static extern int chW(char c); [DllImport(D,CharSet=A,EntryPoint="retint")] static extern int chA2([MarshalAs(UnmanagedType.U2)] char c); [DllImport(D,CharSet=W,EntryPoint="retint")] static extern int chW1([MarshalAs(UnmanagedType.U1)] char c);
  static void Any() {
    T("chars W",()=>bAnyW("a\u4e2d".ToCharArray(),4)); T("chars A",()=>bAnyA("a\u4e2d".ToCharArray(),2)); T("string W",()=>bAnyW("a\u4e2d",6)); T("string A",()=>bAnyA("a\u4e2d",3)); T("builder W",()=>bAnyW(new StringBuilder("a\u4e2d"),6)); T("builder A",()=>bAnyA(new StringBuilder("a\u20ac"),3)); T("bools",()=>bAnyW(new bool[]{true,false,true},3)); T("struct",()=>bAnyW(new Pk(),7)); T("guid",()=>bAnyW(new Guid(1,2,3,4,5,6,7,8,9,10,11),16)); T("strings",()=>bAnyW(new string[]{"a"},4)); T("structs",()=>bAnyW(new Pk[1],7)); T("date",()=>bAnyW(new DateTime(2000,1,1),8)); T("decimal",()=>bAnyW(1m,16)); T("byte",()=>bAnyW((byte)3,1)); T("double",()=>bAnyW(1.5,8)); T("enum",()=>bAnyW(En.x,2)); T("char",()=>bAnyW('q',2)); T("bool",()=>bAnyW(true,1)); T("empty",()=>bAnyW(new int[0],0)); T("doubles",()=>bAnyW(new double[]{1.5},8)); T("ints 2",()=>bAnyW(new int[1,1],4)); T("ptr",()=>bAnyW(new IntPtr(5),4));
    T("fill builder W",()=>{ var b=new StringBuilder("qq",8); aW(b,2,0x41); return S(b.ToString()); }); T("fill builder WO",()=>{ var b=new StringBuilder("qq",8); aWO(b,2,0x41); return S(b.ToString()); }); T("fill builder A",()=>{ var b=new StringBuilder(8); aOdd(b); return S(b.ToString()); }); T("fill builder AO",()=>{ var b=new StringBuilder(8); aOddO(b); return S(b.ToString()); });
    T("fill chars W",()=>{ var b="abcd".ToCharArray(); aW(b,4,0x41); return S(b); }); T("fill chars WO",()=>{ var b="abcd".ToCharArray(); aWO(b,4,0x41); return S(b); }); T("fill chars A",()=>{ var b="abcd".ToCharArray(); aOdd(b); return S(b); }); T("fill chars AO",()=>{ var b="abcd".ToCharArray(); aOddO(b); return S(b); });
    T("fill ints",()=>{ var b=new int[2]; aW(b,8,1); return S(b); }); T("fill class",()=>{ var b=new Cls(); aW(b,4,1); return b.a; }); T("fill class O",()=>{ var b=new Cls(); aWO(b,4,1); return b.a; }); T("fill bools O",()=>{ var b=new bool[2]; aWO(b,2,1); return S(b); }); T("fill struct O",()=>{ object b=new Pk(); aWO(b,7,1); return ((Pk)b).b; });
    T("char A",()=>(chA('a')&0xff)); T("char A odd",()=>(chA('\u20ac')&0xff)); T("char A none",()=>(chA('\u4e2d')&0xff)); T("char W",()=>(chW('\u4e2d')&0xffff).ToString("x")); T("char U2",()=>(chA2('\u4e2d')&0xffff).ToString("x")); T("char U1",()=>(chW1('\u20ac')&0xff).ToString("x"));
  }
  static string Hx(IntPtr p,int n) { string r=""; for (int i=0;i<n;i++) r+=Marshal.ReadByte(p,i).ToString("x2"); return r; }
  static void Ansi() {
    string u="\u00e9\u20ac\u4e2d\u2013"; int off=IntPtr.Size==8?16:12;
    T("in",()=>bStrA(u,5)); T("in builder",()=>bSbA(new StringBuilder(u,8),5)); T("in chars",()=>bCharsA(u.ToCharArray(),4)); T("in list",()=>lA(new string[]{u},1,5)); T("in any",()=>bAnyA(u,5)); T("in any chars",()=>bAnyA(u.ToCharArray(),4));
    T("in struct",()=>{ Odd o=new Odd(); o.a=1; o.b=u; return bOdd(ref o,9); }); T("in struct long",()=>{ Odd o=new Odd(); o.b=u+u; return bOdd(ref o,9); }); T("in struct chars",()=>{ OddC o=new OddC(); o.b=(u+"x").ToCharArray(); o.c='\u20ac'; return bOddC(ref o,10); }); T("in char",()=>{ Chr o=new Chr(); o.c='\u20ac'; o.d=1; return bChr(ref o,2); }); T("in ref char",()=>{ char c='\u20ac'; return bRefCharA(ref c,1); });
    T("out builder",()=>{ var b=new StringBuilder(8); oddSb(b); return S(b.ToString()); }); T("out string",()=>{ string s; oddOut(out s); return S(s); }); T("ref string",()=>{ string s=u; oddRef(ref s); return S(s); }); T("ret string",()=>S(oddRet())); T("out chars",()=>{ var c=new char[4]; oddChars(c); return S(c); });
    T("out struct",()=>{ Odd o; putoddst(out o); return o.a+S(o.b)+S(o.c); }); T("out char field",()=>{ Chr o; pChr(out o); return S(o.c)+o.d; }); T("ret char",()=>S(oddChar(0x80))+S(oddChar(0x180))); T("out char",()=>{ char c; oddCharOut(out c); return S(c); });
    T("call",()=>{ string g=null; int r=callodd((Co)delegate(string s){ g=S(s); return 3; }); return r+g; }); T("call struct",()=>{ string g=null; string r=calloddst(delegate(ref Odd o){ g=o.a+S(o.b)+S(o.c); o.a=2; o.b="\u20acx"; o.c="\u00e9"; return 1; }); return g+" "+r; });
    T("helper",()=>{ IntPtr p=Marshal.StringToHGlobalAnsi(u); return Hx(p,5)+S(Marshal.PtrToStringAnsi(p))+S(Marshal.PtrToStringAnsi(p,2)); }); T("helper com",()=>{ IntPtr p=Marshal.StringToCoTaskMemAnsi(u); return Hx(p,5); });
    T("helper struct",()=>{ IntPtr p=Marshal.AllocHGlobal(64); Odd o=new Odd(); o.b=u; o.c=u; Marshal.StructureToPtr(o,p,false); Odd q=(Odd)Marshal.PtrToStructure(p,typeof(Odd)); return Hx(p,9)+S(q.b)+S(q.c)+Hx(Marshal.ReadIntPtr(p,off-(IntPtr.Size==8?0:0)),5); });
  }
  [StructLayout(LayoutKind.Sequential)] public struct Da { public int a; public DateTime d; } [StructLayout(LayoutKind.Sequential)] public struct Do { public DateTime d; } [StructLayout(LayoutKind.Sequential)] public class Dc { public int a=1; public DateTime d=new DateTime(2000,1,1,6,0,0); }
  [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string dSt(ref Da a,int n); [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string dOnly(ref Do a,int n); [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string dCls(Dc a,int n); [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string dArr(DateTime[] a,int n); [return:MarshalAs(UnmanagedType.BStr)] [DllImport(D,EntryPoint="bytes")] static extern string dIn([In] ref DateTime a,int n);
  [DllImport(D,EntryPoint="retdate")] static extern DateTime dRet(); [DllImport(D,EntryPoint="putdates")] static extern void dOut(out DateTime d,int n); [DllImport(D,EntryPoint="putdates")] static extern void dRef(ref DateTime d,int n); [DllImport(D,EntryPoint="putdates")] static extern void dArrO([In,Out] DateTime[] d,int n); [DllImport(D,EntryPoint="putdates")] static extern void dOnlyO(out Do d,int n); [DllImport(D,EntryPoint="putdates")] static extern void dInO([In] ref DateTime d,int n);
  delegate int Cd(DateTime d,ref DateTime e); [DllImport(D)] [return:MarshalAs(UnmanagedType.BStr)] static extern string calldate(Cd f);
  static void Dates() { DateTime n=new DateTime(2000,1,1,6,0,0);
    T("value",()=>eightbytes(n,0)); T("ref",()=>{ DateTime d=n; return bDate(ref d,8); }); T("in ref",()=>{ DateTime d=n; return dIn(ref d,8); }); T("struct",()=>{ Da a=new Da(); a.a=1; a.d=n; return dSt(ref a,16); }); T("struct zero",()=>{ Da a=new Da(); return dSt(ref a,16); }); T("only",()=>{ Do a=new Do(); a.d=n; return dOnly(ref a,8); }); T("class",()=>dCls(new Dc(),16)); T("array",()=>dArr(new DateTime[]{n,n},16)); T("array null",()=>dArr(null,0));
    T("ret",()=>S(dRet())); T("out",()=>{ DateTime d; dOut(out d,1); return S(d); }); T("ref out",()=>{ DateTime d=n; dRef(ref d,1); return S(d); }); T("in out",()=>{ DateTime d=new DateTime(2001,1,1); dInO(ref d,1); return S(d); }); T("array out",()=>{ var a=new DateTime[2]; dArrO(a,2); return S(a); }); T("only out",()=>{ Do d; dOnlyO(out d,1); return S(d.d); });
    T("sizes",()=>Marshal.SizeOf(typeof(Da))+" "+Marshal.SizeOf(typeof(Do))+" "+Marshal.SizeOf(typeof(Dc))); T("call",()=>{ string g=null; string r=calldate(delegate(DateTime d,ref DateTime e){ g=S(d)+S(e); e=new DateTime(2000,1,2); return 4; }); return g+" "+r; }); T("helper",()=>{ IntPtr p=Marshal.AllocHGlobal(16); Marshal.Copy(new byte[16],0,p,16); Da a=new Da(); a.d=n; Marshal.StructureToPtr(a,p,false); Da b=(Da)Marshal.PtrToStructure(p,typeof(Da)); return Hx(p,16)+S(b.d); });
  }
  [DllImport(D)] static extern void clearinfo();
  static void Errors() {
    foreach (uint h in new uint[]{0,1,0xffffffff,0x80004005,0x80004001,0x80004002,0x80004003,0x80070057,0x8007000e,0x80070005,0x80070002,0x80070003,0x8002000a,0x80020006,0x8002000e,0x80131509,0x80131515,0x80020012,0x800401f3,0x80040154,0x8007007e,0x800700c1,0x80070020,0x8000ffff,0x80004004,0x80131600,0x80070006,0x80028019,0x8001010e,0x80020005,0x80020003,0x8002000b,0x800703e9,0x80070026,0x800700ce,0x80070216,0x80131501,0x80131502,0x80131508,0x80131513,0x80131522,0x80131524,0x80131620,0xc0000005,0x80004004}) { int k=unchecked((int)h); clearinfo(); T("hr "+k.ToString("x8"),()=>{ hr(k); return "ok"; }); }
  }
  [ComImport,Guid("6f1bb5a3-4b61-4c0e-9a1b-2c3d4e5f6071"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] public interface IEye { [PreserveSig] int id(); }
  [ComVisible(true),ClassInterface(ClassInterfaceType.None)] public class Mine : IEye { public int n; public int id() { return n; } }
  [StructLayout(LayoutKind.Sequential)] public class Two { public int a=1, b=2; }
  [StructLayout(LayoutKind.Sequential)] public struct Box { public int n; public IEye e; }
  public class Hand : SafeHandle { public Hand():base(IntPtr.Zero,false){} public Hand(int n):base(new IntPtr(n),false){} public override bool IsInvalid { get { return false; } } protected override bool ReleaseHandle() { return true; } }
  delegate int Ce(ref IEye p,int how); delegate int CeO(out IEye p,int how); delegate int CeI([In] ref IEye p,int how);
  const UnmanagedType UB=UnmanagedType.BStr, UU=UnmanagedType.IUnknown;
  [DllImport(D)] static extern IEye made(int id); [DllImport(D)] static extern int alive(int id);
  [return:MarshalAs(UU)] [DllImport(D,EntryPoint="made")] static extern object madeU(int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="swap")] static extern string swR(ref IEye p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="swap")] static extern string swI([In] ref IEye p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="swap")] static extern string swIO([In,Out] ref IEye p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="putout")] static extern string swO(out IEye p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="swap")] static extern string swU([MarshalAs(UU)] ref object p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="putout")] static extern string swUO([MarshalAs(UU)] out object p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string vswap(ref object p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="vswap")] static extern string vswI([In] ref object p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="callswap")] static extern string csR(Ce f,int first,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="callswap")] static extern string csO(CeO f,int first,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="callswap")] static extern string csI(CeI f,int first,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string twoswap(ref Two p,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="twoswap")] static extern string twoI([In] ref Two p,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="twoswap")] static extern string twoA(ref int[] p,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string handswap(ref Hand p,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="handswap")] static extern string handP(ref IntPtr p,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string boxswap(ref Box p,int how,int id);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string eyelist(IEye[] p,int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="eyelist")] static extern string eyelistO([In,Out] IEye[] p,int n,int how);
  static string Who(object o) { if (o==null) return "null"; IEye e=o as IEye; if (e==null) return S(o); return (o is Mine?"mine ":"")+e.id(); }
  // 都放手以后还有没有人拿着：0 才对
  static string Left(object o,params int[] ids) { if (o!=null&&Marshal.IsComObject(o)) Marshal.FinalReleaseComObject(o); string r=" left"; foreach (int i in ids) r+=" "+alive(i); return r; }
  static int next=1;
  static string Sw(string kind,int first,int how) {
    int a=next++, b=next++; IEye x=first==0?null:first==1?made(a):new Mine{n=50}; IEye was=x; string r;
    switch (kind) { case "ref": r=swR(ref x,how,b); break; case "in ref": r=swI(ref x,how,b); break; case "in out ref": r=swIO(ref x,how,b); break; case "out": r=swO(out x,how,b); break;
      case "object": { object o=x; r=swU(ref o,how,b); string t=r+" got "+Who(o)+(o!=null&&ReferenceEquals(o,was)?" same":""); string l=Left(o); return (t+Left(was,a,b)).Replace(" "+a+(" got"),"  first got").Replace("got "+a,"got first").Replace("got "+b,"got second"); }
      case "object out": { object o; r=swUO(out o,how,b); string t=r+" got "+Who(o); return (t+Left(o,b)).Replace("got "+b,"got second"); }
      case "variant": { object o=x; r=vswap(ref o,how,b); string t=r+" got "+Who(o)+(o!=null&&ReferenceEquals(o,was)?" same":""); string l=Left(o); return (t+Left(was,a,b)).Replace(" "+a+" got"," first got").Replace("got "+a,"got first").Replace("got "+b,"got second"); }
      default: throw new Exception(kind); }
    string q=r+" got "+Who(x)+(x!=null&&ReferenceEquals(x,was)?" same":""); Left(x); return (q+Left(was,a,b)).Replace("saw "+a+" ","saw first ").Replace("got "+a,"got first").Replace("got "+b,"got second"); }
  static void Com() {
    string[] first={"null","native","mine"}, hows={"leave","change","clear"};
    foreach (string k in new string[]{"ref","in out ref","out","object","object out","variant"}) for (int f=0;f<3;f++) for (int h=0;h<3;h++) { int ff=f,hh=h; string kk=k; T(k+" "+first[f]+" "+hows[h],()=>Sw(kk,ff,hh)); }
    for (int f=0;f<3;f++) { int ff=f; T("in ref "+first[f],()=>Sw("in ref",ff,3)); }
    T("return",()=>{ int i=next++; IEye e=made(i); string r=(e.id()==i)+""; return r+Left(e,i); }); T("return object",()=>{ int i=next++; object e=madeU(i); string r=(((IEye)e).id()==i)+""; return r+Left(e,i); });
    for (int f=0;f<2;f++) for (int h=0;h<4;h++) { int ff=f,hh=h; int a=f==0?0:860+h, b=870+h+f*4;
      T("called ref "+first[f]+" "+h,()=>{ string saw=""; IEye keep=null; Ce c=(ref IEye p,int how)=>{ saw=Who(p); keep=p; if (how==1) p=made(b); if (how==2) p=null; if (how==3) p=new Mine{n=51}; return 1; }; string r=csR(c,a,hh); GC.KeepAlive(c); Left(keep); return ("in "+saw+" "+r).Replace("now "+b,"now second"); });
      if (f==0) T("called out "+h,()=>{ IEye keep=null; CeO c=(out IEye p,int how)=>{ p=how==1?made(b+10):how==3?new Mine{n=51}:null; keep=p; return 1; }; string r=csO(c,a,hh); GC.KeepAlive(c); return r.Replace("now "+(b+10),"now second"); });
      T("called in ref "+first[f]+" "+h,()=>{ string saw=""; CeI c=(ref IEye p,int how)=>{ saw=Who(p); if (how==2) p=null; return 1; }; if (hh!=0&&hh!=2) return "-"; string r=csI(c,a==0?0:a+40,hh); GC.KeepAlive(c); return "in "+saw+" "+r; }); }
  }
  static void Byref() {
    string[] hows={"leave","edit","change","clear"};
    for (int h=0;h<4;h++) { int hh=h; T("class "+hows[h],()=>{ Two t=new Two(), was=t; string r=twoswap(ref t,hh); return r+" got "+(t==null?"null":t.a+" "+t.b)+(ReferenceEquals(t,was)?" same":"")+" first "+was.a; }); T("class null "+hows[h],()=>{ Two t=null; string r=twoswap(ref t,hh); return r+" got "+(t==null?"null":t.a+" "+t.b); }); }
    T("class in",()=>{ Two t=new Two(), was=t; string r=twoI(ref t,1); return r+" got "+t.a+(ReferenceEquals(t,was)?" same":""); });
    for (int h=0;h<4;h++) { int hh=h; T("numbers "+hows[h],()=>{ int[] t={3,4}, was=t; string r=twoA(ref t,hh); return r+" got "+S(t)+(ReferenceEquals(t,was)?" same":"")+" first "+was[0]; }); }
    for (int h=0;h<2;h++) { int hh=h; T("handle "+hows[h],()=>{ Hand t=new Hand(0x55), was=t; string r=handswap(ref t,hh); return r+" got "+t.DangerousGetHandle().ToString("x")+(ReferenceEquals(t,was)?" same":""); }); T("pointer "+hows[h],()=>{ IntPtr t=new IntPtr(0x55); string r=handP(ref t,hh); return r+" got "+t.ToString("x"); }); }
    T("handle null",()=>{ Hand t=null; return handswap(ref t,0); });
    for (int h=0;h<3;h++) for (int f=0;f<3;f++) { int hh=h,ff=f; T("in a structure "+f+" "+h,()=>{ int a=next++, b=next++; Box x=new Box{n=1,e=ff==0?null:ff==1?made(a):new Mine{n=52}}; IEye was=x.e; string r=boxswap(ref x,hh,b); string q=r+" got "+(x.n==b)+" "+Who(x.e)+(x.e!=null&&ReferenceEquals(x.e,was)?" same":""); Left(x.e); return (q+Left(was,a,b)).Replace("saw "+a+" ","saw first ").Replace(" "+a+" same"," first same").Replace(" "+b+" left"," second left"); }); }
    for (int o=0;o<2;o++) for (int h=0;h<2;h++) { int oo=o,hh=h; T("list "+o+" "+h,()=>{ int a=next++, b=next++; IEye[] l={made(a),null,new Mine{n=53}}; IEye was=l[0]; int n=hh==0?0:b; string r=oo==0?eyelist(l,3,n):eyelistO(l,3,n); string q=Who(l[0])+" "+Who(l[2]); Left(l[0]); return ("saw "+r+"got "+q+Left(was,a,b)).Replace("saw "+a+" ","saw first ").Replace("got "+a+" ","got first ").Replace("got "+b+" ","got second "); }); }
    T("any object by ref number",()=>{ object o=5; string r=vswap(ref o,3,77); return r+" got "+o; }); T("any object by ref text",()=>{ object o="x"; string r=vswap(ref o,4,0); return r+" got "+S(o); }); T("any object in ref",()=>{ object o=5; string r=vswI(ref o,0,0); return r+" got "+o; }); T("any object null",()=>{ object o=null; string r=vswap(ref o,3,78); return r+" got "+o; });
  }
  const UnmanagedType LA=UnmanagedType.LPArray;
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nR(ref int[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nS([MarshalAs(LA,SizeParamIndex=1)] ref int[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nC([MarshalAs(LA,SizeConst=2)] ref int[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nI([In] ref int[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nO(out int[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nT(ref Pair[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint="numswap")] static extern string nB(ref bool[] p,ref int n,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string textswap([MarshalAs(LA,ArraySubType=UnmanagedType.LPWStr)] ref string[] p,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string boxval(Box b,int how); [DllImport(D)] static extern void putbox(out Box b,int id); [DllImport(D)] static extern Box retbox(int id);
  [StructLayout(LayoutKind.Sequential)] public struct Pair { public int a; }
  delegate int Cb(ref Box b,int how); delegate int C2(ref Two p,int how); delegate int C2O(out Two p,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string callbox(Cb f,int first,int how);
  [return:MarshalAs(UB)] [DllImport(D)] static extern string calltwo(C2 f,int none,int how); [return:MarshalAs(UB)] [DllImport(D,EntryPoint="calltwo")] static extern string calltwoO(C2O f,int none,int how);
  const string WS="wordswap"; const UnmanagedType LW=UnmanagedType.LPWStr, LN=UnmanagedType.LPStr;
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w0([MarshalAs(LA,ArraySubType=LW)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w0b([In,Out,MarshalAs(LA,ArraySubType=LW)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w0o([Out,MarshalAs(LA,ArraySubType=LW)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w1b([In,Out,MarshalAs(LA,ArraySubType=LN)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w1o([Out,MarshalAs(LA,ArraySubType=LN)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w2b([In,Out,MarshalAs(LA,ArraySubType=UB)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string w2([MarshalAs(LA,ArraySubType=UB)] string[] p,int n,int kind,int how);
  [return:MarshalAs(UB)] [DllImport(D,EntryPoint=WS)] static extern string wRef([MarshalAs(LA,ArraySubType=LW,SizeParamIndex=1)] ref string[] p,ref int n,int how);
  delegate string Words(string[] p,int n,int kind,int how);
  static void Lists() {
    Words[] f={w0b,w0o,w1b,w1o,w2b}; int[] kind={0,0,1,1,2}; string[] name={"wide in out","wide out","narrow in out","narrow out","bstr in out"};
    for (int i=0;i<f.Length;i++) for (int h=0;h<2;h++) { int ii=i,hh=h; T(name[i]+" "+h,()=>{ string[] l={"ab",null,"cd"}; string r=f[ii](l,3,kind[ii],hh); return "saw "+r+"got "+S(l); }); }
    T("wide",()=>{ string[] l={"ab",null,"cd"}; string r=w0(l,3,0,0); return "saw "+r+"got "+S(l); }); T("bstr",()=>{ string[] l={"ab",null,"cd"}; string r=w2(l,3,2,1); return "saw "+r+"got "+S(l); });
    T("wide in out none",()=>w0b(null,0,0,0)); T("same strings",()=>{ string a="ab"+next, b="cd"+next; string[] l={a,b}; w0b(l,2,0,0); return ReferenceEquals(l[0],a)+" "+(l[0]==a)+" "+(l[1]==b); });
  }
  static void More() {
    string[] hows={"leave","edit","change","clear"};
    for (int h=0;h<4;h++) { int hh=h;
      T("plain "+hows[h],()=>{ int[] t={3,4}; int n=2; string r=nR(ref t,ref n,hh); return r+" got "+S(t); });
      T("size in "+hows[h],()=>{ int[] t={3,4}; int n=2; string r=nS(ref t,ref n,hh); return r+" got "+S(t); });
      T("size fixed "+hows[h],()=>{ int[] t={3,4}; int n=2; string r=nC(ref t,ref n,hh); return r+" got "+S(t); });
      T("in "+hows[h],()=>{ int[] t={3,4}; int n=2; string r=nI(ref t,ref n,hh); return r+" got "+S(t); });
      T("out "+hows[h],()=>{ int[] t; int n=2; string r=nO(out t,ref n,hh); return r+" got "+S(t); });
      T("pairs "+hows[h],()=>{ Pair[] t={new Pair{a=3},new Pair{a=4}}; int n=2; string r=nT(ref t,ref n,hh); return r+" got "+(t==null?"null":t.Length+" "+t[0].a); });
      T("yes or no "+hows[h],()=>{ bool[] t={true,false}; int n=2; string r=nB(ref t,ref n,hh); return r+" got "+S(t); });
      if (h!=2) T("texts "+hows[h],()=>{ string[] t={"ab","cd"}; string r=textswap(ref t,hh); return r+" got "+S(t); });
      T("none "+hows[h],()=>{ int[] t=null; int n=0; string r=nR(ref t,ref n,hh); return r+" got "+S(t); });
      T("called class "+hows[h],()=>{ string saw=""; C2 c=(ref Two p,int how)=>{ saw=p.a+" "+p.b; if (how==1) p.a=9; if (how==2) p=new Two{a=5,b=6}; if (how==3) p=null; return 1; }; string r=calltwo(c,0,hh); GC.KeepAlive(c); return "in "+saw+" "+r; });
      T("called class none "+hows[h],()=>{ string saw=""; C2 c=(ref Two p,int how)=>{ saw=p==null?"null":"some"; if (how==2) p=new Two{a=5,b=6}; return 1; }; string r=calltwo(c,1,hh); GC.KeepAlive(c); return "in "+saw+" "+r; });
      T("called class out "+hows[h],()=>{ C2O c=(out Two p,int how)=>{ p=how==2?new Two{a=5,b=6}:null; return 1; }; string r=calltwoO(c,0,hh); GC.KeepAlive(c); return r; });
      if (h!=1) for (int f=0;f<2;f++) { int ff=f; T("called box "+f+" "+hows[h],()=>{ int a=next++, b=next++; IEye keep=null; string saw=""; Cb c=(ref Box p,int how)=>{ saw=Who(p.e); keep=p.e; if (how==2) { p.e=made(b); p.n=8; } if (how==3) p.e=null; return 1; }; string r=callbox(c,ff==0?0:a,hh); GC.KeepAlive(c); return ("in "+saw+" "+r+Left(keep,a)).Replace("in "+a+" ","in first ").Replace(" "+a+" left"," first left").Replace(" "+b+" left"," second left"); }); }
    }
    T("box by value",()=>{ int a=next++; Box x=new Box{n=1,e=made(a)}; string r=boxval(x,0); return (r+Left(x.e,a)).Replace("saw "+a+" ","saw first "); });
    T("box by value mine",()=>{ Box x=new Box{n=1,e=new Mine{n=54}}; return boxval(x,0); });
    T("box out",()=>{ int a=next++; Box x; putbox(out x,a); string r=(x.n==a)+" "+(x.e.id()==a); return r+Left(x.e,a); });
    T("box returned",()=>{ int a=next++; Box x=retbox(a); string r=(x.n==a)+" "+(x.e.id()==a); return r+Left(x.e,a); });
    T("structure to pointer",()=>{ int a=next++; IEye e=made(a); Box x=new Box{n=1,e=e}; IntPtr p=Marshal.AllocCoTaskMem(64); int c0=alive(a); Marshal.StructureToPtr(x,p,false); int c1=alive(a)-c0; Marshal.DestroyStructure(p,typeof(Box)); int c2=alive(a)-c0; Marshal.StructureToPtr(x,p,false); Box y=(Box)Marshal.PtrToStructure(p,typeof(Box)); int c3=alive(a)-c0; bool same=ReferenceEquals(y.e,e); Marshal.DestroyStructure(p,typeof(Box)); int c4=alive(a)-c0; return c1+" "+c2+" "+c3+" "+same+" "+c4+Left(e,a); });
    T("let go twice",()=>{ int a=next++; IEye e=made(a); int x=Marshal.ReleaseComObject(e), y=Marshal.ReleaseComObject(e); return x+" "+y+" "+Marshal.FinalReleaseComObject(e)+" "+alive(a); });
    T("use after letting go",()=>{ int a=next++; IEye e=made(a); Marshal.ReleaseComObject(e); return e.id()+""; });
    T("same one twice",()=>{ int a=next++; IEye e=made(a), f=made(a); string r=ReferenceEquals(e,f)+" "+Marshal.ReleaseComObject(e); r+=" "+(f.id()==a)+" "+Marshal.ReleaseComObject(f); return r+" "+alive(a); });
    T("again after letting go",()=>{ int a=next++; IEye e=made(a); Marshal.ReleaseComObject(e); IEye f=made(a); string r=ReferenceEquals(e,f)+" "+(f.id()==a)+" "+Marshal.ReleaseComObject(f); return r+" "+alive(a); });
  }
  public static void Run(string part) { switch (part) { case "strings": Strings(); break; case "values": Values(); break; case "structs": Structs(); break; case "calls": Calls(); break; case "variants": Variants(); break; case "helpers": Helpers(); break; case "ansi": Ansi(); break; case "dates": Dates(); break; case "errors": Errors(); break; case "any": Any(); break; case "com": Com(); break; case "byref": Byref(); break; case "more": More(); break; case "lists": Lists(); break; } }
  public static void Main(string[] a) { Run(a[0]); }
}
