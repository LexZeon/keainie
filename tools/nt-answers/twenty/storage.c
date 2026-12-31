/* 问 Windows.Storage 的 StorageFile、StorageFolder、FileIO、PathIO、随机读写流（公开文档同名的类）：什么路径认、找不到答什么、
 * 重名怎么办、名字和属性怎么报、流怎么读写、文字按什么编码读写、异步动作的先后。参数挑一段：path item make open move text async power bin。
 * 接口的摆法用公开的元数据接口从系统自带的 winmd 里读出来。
 * SPDX-License-Identifier: MIT */
#define COBJMACROS
#include <windows.h>
#include <objbase.h>
#include <stdio.h>
#include <string.h>

typedef struct HSTRING__ *HS;
typedef struct { void **v; } obj;   /* 按第几格叫 */
#define P(x) ((void *)(ULONG_PTR)(x))
#define C0(o, n) ((HRESULT (WINAPI *)(obj *))(o)->v[n])(o)
#define C1(o, n, a) ((HRESULT (WINAPI *)(obj *, void *))(o)->v[n])(o, P(a))
#define C2(o, n, a, b) ((HRESULT (WINAPI *)(obj *, void *, void *))(o)->v[n])(o, P(a), P(b))
#define C3(o, n, a, b, c) ((HRESULT (WINAPI *)(obj *, void *, void *, void *))(o)->v[n])(o, P(a), P(b), P(c))
#define C4(o, n, a, b, c, d) ((HRESULT (WINAPI *)(obj *, void *, void *, void *, void *))(o)->v[n])(o, P(a), P(b), P(c), P(d))
#define REL(o) ((ULONG (WINAPI *)(obj *))(o)->v[2])(o)
#define G(n, a, b, c, d, e, f, g, h, i, j, k) static const GUID n = {a, b, c, {d, e, f, g, h, i, j, k}}
G(unk, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46); G(info, 0x36, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46); G(agile, 0x94ea2b94, 0xe9cc, 0x49e0, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90);
G(files, 0x5984c710, 0xdaf2, 0x43c8, 0x8b, 0xb4, 0xa4, 0xd3, 0xea, 0xcf, 0xd0, 0x3f); G(folders, 0x08f327ff, 0x85d5, 0x48b9, 0xae, 0xe9, 0x28, 0x51, 0x1e, 0x33, 0x9f, 0x9f);
G(item, 0x4207a996, 0xca2f, 0x42f7, 0xbd, 0xe8, 0x8b, 0x10, 0x45, 0x7a, 0x7f, 0x30); G(item2, 0x53f926d2, 0x083c, 0x4283, 0xb4, 0x5b, 0x81, 0xc0, 0x07, 0x23, 0x7e, 0x44);
G(props, 0x86664478, 0x8029, 0x46fe, 0xa7, 0x89, 0x1c, 0x2f, 0x3e, 0x2f, 0xfb, 0x5c); G(filei, 0xfa3f6186, 0x4214, 0x428c, 0xa6, 0x4c, 0x14, 0xc9, 0xac, 0x73, 0x15, 0xea);
G(file2, 0x954e4bcf, 0x0a77, 0x42fb, 0xb7, 0x77, 0xc2, 0xed, 0x58, 0xa5, 0x2e, 0x44); G(avail, 0xafcbbe9b, 0x582b, 0x4133, 0x96, 0x48, 0xe4, 0x4c, 0xa4, 0x6e, 0xe4, 0x91);
G(folder, 0x72d1cb78, 0xb3ef, 0x4f75, 0xa8, 0x0b, 0x6f, 0xd9, 0xda, 0xe2, 0x94, 0x4b); G(folder2, 0xe827e8b9, 0x08d9, 0x4a8e, 0xa0, 0xac, 0xfe, 0x5e, 0xd3, 0xcb, 0xbb, 0xd3);
G(fileio, 0x887411eb, 0x7f54, 0x4732, 0xa5, 0xf0, 0x5e, 0x43, 0xe3, 0xb8, 0xc2, 0xf5); G(pathio, 0x0f2f3758, 0x8ec7, 0x4381, 0x92, 0x2b, 0x8f, 0x6c, 0x07, 0xd2, 0x88, 0xf3);
G(power, 0x1394825d, 0x62ce, 0x4364, 0x98, 0xd5, 0xaa, 0x28, 0xc7, 0xfb, 0xd1, 0x5b); G(rastr, 0x905a0fe1, 0xbc53, 0x11df, 0x8c, 0x49, 0x00, 0x1e, 0x4f, 0xc6, 0x86, 0xda);
G(instr, 0x905a0fe2, 0xbc53, 0x11df, 0x8c, 0x49, 0x00, 0x1e, 0x4f, 0xc6, 0x86, 0xda); G(outstr, 0x905a0fe6, 0xbc53, 0x11df, 0x8c, 0x49, 0x00, 0x1e, 0x4f, 0xc6, 0x86, 0xda);
G(bytes, 0x905a0fef, 0xbc53, 0x11df, 0x8c, 0x49, 0x00, 0x1e, 0x4f, 0xc6, 0x86, 0xda); G(bufs, 0x71af914d, 0xc10f, 0x484b, 0xbc, 0x50, 0x14, 0xbc, 0x62, 0x3b, 0x3a, 0x27);
G(closer, 0x30d5a829, 0x7fa4, 0x4026, 0x83, 0xbb, 0xd7, 0x5b, 0xae, 0x4e, 0xa9, 0x9e); G(frs, 0x73550107, 0x3b57, 0x4b5d, 0x83, 0x45, 0x55, 0x4d, 0x2f, 0xc6, 0x21, 0xf0);
G(typed, 0xcc254827, 0x4b3d, 0x438f, 0x92, 0x32, 0x10, 0xc7, 0x6b, 0xc7, 0xe0, 0x38);
G(kind, 0x97d098a5, 0x3b99, 0x4de9, 0x88, 0xa5, 0xe1, 0x1d, 0x2f, 0x50, 0xc7, 0x95); G(refer, 0x33ee3134, 0x1dd6, 0x4e3a, 0x80, 0x67, 0xd1, 0xc1, 0x62, 0xe8, 0x64, 0x2b); G(seqref, 0x43929d18, 0x5ec9, 0x4b5a, 0x91, 0x9c, 0x42, 0x05, 0xb0, 0xc8, 0x04, 0xb6);
G(uris, 0x44a9796f, 0x723e, 0x4fdf, 0xa2, 0x18, 0x03, 0x3e, 0x75, 0xb0, 0xc0, 0x84); G(query, 0xcb43ccc9, 0x446b, 0x4a4f, 0xbe, 0x97, 0x75, 0x77, 0x71, 0xbe, 0x52, 0x03); G(extra, 0xc54361b2, 0x54cd, 0x432b, 0xbd, 0xbc, 0x4b, 0x19, 0xc4, 0xb4, 0x70, 0xd7);
G(content, 0x05294bad, 0xbc38, 0x48bf, 0x85, 0xd7, 0x77, 0x0e, 0x0e, 0x2a, 0xe0, 0xba); G(known, 0x5a2a7520, 0x4802, 0x452d, 0x9a, 0xd9, 0x43, 0x51, 0xad, 0xa7, 0xec, 0x35); G(copier, 0x524cedcf, 0x6e29, 0x4ce5, 0x95, 0x73, 0x6b, 0x75, 0x3d, 0xb6, 0x6c, 0x3a);
G(iterable, 0xe2fcc7c1, 0x3bfc, 0x5a0b, 0xb2, 0xb0, 0x72, 0xe7, 0x69, 0xd1, 0xcb, 0x7e); G(mapping, 0x1b0d3570, 0x0877, 0x5ec2, 0x8a, 0x2c, 0x3b, 0x95, 0x39, 0x50, 0x6a, 0xca);

static HRESULT (WINAPI *factory)(HS, const GUID *, void **); static HRESULT (WINAPI *mk)(const WCHAR *, UINT32, HS *); static const WCHAR *(WINAPI *raw)(HS, UINT32 *); static HRESULT (WINAPI *drop)(HS);
static WCHAR root[MAX_PATH]; static volatile int at_line;
static HS str(const WCHAR *s) { HS h = NULL; if (s) mk(s, lstrlenW(s), &h); return h; }
/* 打一个字符串：我们自己的夹子写成 <T>，看不见的字写成号码 */
static const char *show(HS h)
{
    static char store[8][700]; static int n; char *b = store[n++ & 7], *q = b; UINT32 len = 0, i; const WCHAR *s = raw(h, &len); int r = lstrlenW(root);
    if (!h) return "(null)";
    *q++ = '"'; for (i = 0; i < len && q < b + 640; i++)
    {
        if (len - i >= (UINT32)r && CompareStringOrdinal(s + i, r, root, r, TRUE) == CSTR_EQUAL) { memcpy(q, "<T>", 3); q += 3; i += r - 1; continue; }
        { const WCHAR *leaf = wcsrchr(root, '\\') + 1; int n = lstrlenW(leaf); if (len - i >= (UINT32)n && CompareStringOrdinal(s + i, n, leaf, n, TRUE) == CSTR_EQUAL) { memcpy(q, "<t>", 3); q += 3; i += n - 1; continue; } }
        if (s[i] >= 32 && s[i] < 127) *q++ = s[i]; else q += sprintf(q, "{%x}", s[i]);
    }
    *q++ = '"'; *q = 0; return b;
}
static obj *klass(const WCHAR *name, const GUID *i) { void *o = NULL; HRESULT hr = factory(str(name), i, &o); printf("%ls: %08lx\n", name, hr); return o; }
static obj *as(obj *o, const GUID *i) { void *p = NULL; if (o) C2(o, 0, i, &p); return p; }
static const char *name_of(obj *o) { HS h = NULL; return o && !C1(o, 4, &h) ? show(h) : "-"; }
/* 等一个异步动作：打出叫的答案、最后的状态、错误、取结果的答案；取到的放 out */
static HRESULT ended(const char *what, HRESULT hr, obj *op, int slot, void *out)
{
    obj *i; int st = 0, k; HRESULT err = 0x77, r;
    if (hr) { printf("%s: call %08lx%s\n", what, hr, op ? " with an object" : ""); return hr; }
    i = as(op, &info); for (k = 0; k < 2000 && !C1(i, 7, &st) && !st; k++) Sleep(5);
    C1(i, 8, &err); r = out ? C1(op, slot, out) : C0(op, slot); printf("%s: %s%08lx %08lx\n", what, st == 1 ? "" : st == 3 ? "error " : st ? "canceled " : "never ", err, r); REL(i); REL(op); return r;
}
#define OP(what, call, out) (at_line = __LINE__, op = NULL, hr = (call), ended(what, hr, op, 8, out))
static obj *op; static HRESULT hr;
static WCHAR *in(const WCHAR *n) { static WCHAR b[8][MAX_PATH]; static int k; WCHAR *p = b[k++ & 7]; wsprintfW(p, L"%s\\%s", root, n); return p; }
static void put_(const WCHAR *n, const void *d, DWORD len) { HANDLE h = CreateFileW(in(n), GENERIC_WRITE, 7, 0, CREATE_ALWAYS, 0, 0); WriteFile(h, d, len, &len, 0); CloseHandle(h); }
#define put(n, d, l) (at_line = __LINE__, put_(n, d, l))
static void peek(const char *what, const WCHAR *n)
{
    BYTE b[80]; DWORD len = 0, i; HANDLE h = CreateFileW(in(n), GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) { printf("%s: on disk no (%lu)\n", what, GetLastError()); return; }
    ReadFile(h, b, sizeof b, &len, 0); printf("%s: on disk %lu:", what, GetFileSize(h, 0)); for (i = 0; i < len && i < 48; i++) printf(" %02x", b[i]); printf("\n"); CloseHandle(h);
}
static void list(const char *what)
{
    WIN32_FIND_DATAW f; HANDLE h = FindFirstFileW(in(L"*"), &f); printf("%s: holds", what);
    do if (f.cFileName[0] != '.') printf(" %s%s", show(str(f.cFileName)), f.dwFileAttributes & 16 ? "/" : ""); while (FindNextFileW(h, &f)); printf("\n"); FindClose(h);
}
static void about(const char *what, obj *o)
{
    obj *i = as(o, &item), *p = as(o, &props); HS n = NULL, t = NULL, d = NULL; UINT a = 0x77; HRESULT x, y, z, w; if (!i) { printf("%s: no item\n", what); return; }
    x = C1(i, 11, &n); y = C1(i, 12, &t); z = C1(i, 13, &a); w = p ? C1(p, 9, &d) : 1;
    printf("%s: %s name %08lx %s path %08lx %s attributes %08lx %x display %08lx %s\n", what, name_of(o), x, show(n), y, show(t), z, a, w, show(d)); REL(i); if (p) REL(p);
}
static void clean(const WCHAR *d)
{
    WCHAR p[MAX_PATH]; WIN32_FIND_DATAW f; HANDLE h; wsprintfW(p, L"%s\\*", d); h = FindFirstFileW(p, &f); if (h == INVALID_HANDLE_VALUE) return;
    do { if (!lstrcmpW(f.cFileName, L".") || !lstrcmpW(f.cFileName, L"..")) continue; wsprintfW(p, L"%s\\%s", d, f.cFileName); SetFileAttributesW(p, 128); if (f.dwFileAttributes & 16) clean(p); else DeleteFileW(p); } while (FindNextFileW(h, &f));
    FindClose(h); RemoveDirectoryW(d);
}
static obj *F, *D;
static obj *open_file(const WCHAR *n) { obj *o = NULL, *a = NULL, *i; int st = 0, k; if (C2(F, 6, str(in(n)), &a)) return NULL; i = as(a, &info); for (k = 0; k < 2000 && !C1(i, 7, &st) && !st; k++) Sleep(5); if ((hr = C1(a, 8, &o))) printf("not opened %ls: %08lx\n", n, hr); return o; }
static obj *open_dir(const WCHAR *n) { obj *o = NULL, *a = NULL, *i; int st = 0, k; if (C2(D, 6, str(n ? in(n) : root), &a)) return NULL; i = as(a, &info); for (k = 0; k < 2000 && !C1(i, 7, &st) && !st; k++) Sleep(5); C1(a, 8, &o); return o; }

static HRESULT ask(obj *f, int slot, void *x, void *y) { return f ? C2(f, slot, x, y) : (HRESULT)0xdead; } /* 没拿到对象的，答 dead，不崩 */
static void path(void)
{
    static const WCHAR *t[] = { L"", L"a.txt", L"C:a.txt", L"\\Windows\\win.ini", L"C:/Windows/win.ini", L"C:\\Windows\\win.ini", L"c:\\windows\\WIN.INI", L"C:\\Windows\\.\\win.ini", L"C:\\Windows\\..\\Windows\\win.ini",
        L"C:\\Windows\\\\win.ini", L"C:\\Windows\\win.ini\\", L"C:\\Windows\\win.ini ", L"C:\\Windows\\win.ini.", L" C:\\Windows\\win.ini", L"\"C:\\Windows\\win.ini\"", L"\\\\?\\C:\\Windows\\win.ini", L"\\\\.\\C:\\Windows\\win.ini",
        L"C:\\Windows\\w?n.ini", L"C:\\Windows\\win.ini:x", L"C:\\Windows\\win.ini::$DATA", L"C:\\Windows\\no such.txt", L"C:\\no such\\a.txt", L"Q:\\a.txt", L"C:", L"C:\\", L"C:\\Windows", L"C:\\Windows\\", L"NUL", L"C:\\Windows\\nul",
        L"\\\\?\\UNC\\localhost\\c$\\Windows\\win.ini", L"file:///C:/Windows/win.ini", L"C:\\Windows\\a<b.txt", L"C:\\Windows\\a|b.txt", L"%windir%\\win.ini" };
    int k, i; char w[80]; HS s;
    for (k = 0; k < 2; k++)
    {
        obj *o = NULL; sprintf(w, "%s none", k ? "folder" : "file"); OP(w, C2(k ? D : F, 6, NULL, &op), &o);
        for (i = 0; i < (int)(sizeof t / sizeof *t); i++) { o = NULL; sprintf(w, "%s %.60s", k ? "folder" : "file", show(str(t[i]))); if (!OP(w, C2(k ? D : F, 6, str(t[i]), &op), &o)) about("  is", o); }
    }
}

static void items(void)
{
    static const WCHAR *t[] = { L"a.txt", L"b.PNG", L"c", L"d.nosuch", L"e.tar.gz", L".hidden", L"f.", L"g.jpeg", L"h.htm", L"i.json", L"j.exe", L"k.pdf", L"l.zip", L"m.mp3", L"n.mp4", L"o.xml", L"p.lnk", L"q.svg", L"r.wav", L"s.css", L"t.js" };
    int i, k; char w[80]; obj *o, *f, *p, *q; HS a, b, d; FILETIME c, m; HRESULT x, y, z; BOOLEAN is; HANDLE h; ULONG n; GUID *g; UINT u;
    for (i = 0; i < (int)(sizeof t / sizeof *t); i++)
    {
        put(t[i], "abc", 3); o = open_file(t[i]); a = b = d = NULL; if (!o) { printf("%ls: not opened\n", t[i]); continue; }
        f = as(o, &filei); p = as(o, &props); x = C1(f, 6, &a); y = C1(f, 7, &b); z = C1(p, 9, &d); printf("%ls: type %08lx %s content %08lx %s display %08lx %s\n", t[i], x, show(a), y, show(b), z, show(d));
    }
    o = open_file(L"a.txt"); about("file", o); f = as(o, &item);
    for (k = 0; k < 5; k++) { is = 9; x = C2(f, 15, k, &is); printf("file is type %d: %08lx %d\n", k, x, is); }
    n = 0; g = NULL; x = C2(o, 3, &n, &g); printf("file faces: %08lx %lu", x, n); for (u = 0; u < n; u++) printf(" %08lx", g[u].Data1); printf("\n");
    p = as(o, &agile); printf("file agile: %d, second look same: %d\n", !!p, open_file(L"a.txt") == o);
    p = as(o, &avail); is = 9; x = p ? C1(p, 6, &is) : 1; printf("file available: %08lx %d\n", x, is);
    h = CreateFileW(in(L"a.txt"), GENERIC_READ | GENERIC_WRITE, 7, 0, OPEN_EXISTING, 0, 0); c.dwHighDateTime = m.dwHighDateTime = 0x01d00000; c.dwLowDateTime = 0x12345678; m.dwLowDateTime = 0x23456789; SetFileTime(h, &c, 0, &m); CloseHandle(h);
    { ULONGLONG v = 0; x = C1(f, 14, &v); printf("made, old object: %08lx %d\n", x, v == ((ULONGLONG)c.dwHighDateTime << 32 | c.dwLowDateTime)); f = as(o = open_file(L"a.txt"), &item); x = C1(f, 14, &v); printf("made, new object: %08lx %08lx%08lx\n", x, (ULONG)(v >> 32), (ULONG)v); }
    p = NULL; if (!OP("basic", C1(f, 10, &op), &p)) { ULONGLONG s = 0, v = 0, e = 0; obj *bp = p; x = C1(bp, 6, &s); y = C1(bp, 7, &v); z = C1(bp, 8, &e); printf("basic %s: size %08lx %lu modified %08lx %08lx%08lx item %08lx %08lx%08lx\n", name_of(bp), x, (ULONG)s, y, (ULONG)(v >> 32), (ULONG)v, z, (ULONG)(e >> 32), (ULONG)e); }
    SetFileAttributesW(in(L"a.txt"), FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_ARCHIVE); x = C1(f, 13, &u); printf("read only, old object: %08lx %x\n", x, u); f = as(open_file(L"a.txt"), &item); x = ask(f, 13, &u, 0); printf("read only, new object: %08lx %x\n", x, u);
    SetFileAttributesW(in(L"b.PNG"), FILE_ATTRIBUTE_NORMAL); f = as(open_file(L"b.PNG"), &item); x = ask(f, 13, &u, 0); printf("plain: %08lx %x\n", x, u); SetFileAttributesW(in(L"b.PNG"), FILE_ATTRIBUTE_TEMPORARY); f = as(open_file(L"b.PNG"), &item); x = ask(f, 13, &u, 0); printf("temporary: %08lx %x\n", x, u);
    q = as(f, &item2); p = NULL; if (!q) q = as(open_file(L"g.jpeg"), &item2); if (q) { if (!OP("parent", C1(q, 6, &op), &p)) about("  is", p); is = 9; x = C2(q, 7, as(open_file(L"b.PNG"), &item), &is); printf("equal to itself: %08lx %d", x, is); is = 9; x = C2(q, 7, as(open_file(L"i.json"), &item), &is); printf(", to another %08lx %d", x, is); printf("\n"); }
    DeleteFileW(in(L"c")); /* 拿到以后没了 */
    o = open_file(L"d.nosuch"); DeleteFileW(in(L"d.nosuch")); about("gone", o); f = as(o, &item); { ULONGLONG v = 0; x = C1(f, 14, &v); printf("gone made: %08lx %d\n", x, !!v); } p = NULL; OP("gone basic", C1(f, 10, &op), &p); p = as(o, &avail); is = 9; x = p ? C1(p, 6, &is) : 1; printf("gone available: %08lx %d\n", x, is);
    CreateDirectoryW(in(L"Sub.Dir"), 0); o = open_dir(L"Sub.Dir"); about("folder", o); f = as(o, &item); for (k = 0; k < 3; k++) { is = 9; x = C2(f, 15, k, &is); printf("folder is type %d: %08lx %d\n", k, x, is); }
    n = 0; g = NULL; x = C2(o, 3, &n, &g); printf("folder faces: %08lx %lu", x, n); for (u = 0; u < n; u++) printf(" %08lx", g[u].Data1); printf("\n");
    p = NULL; if (!OP("folder basic", C1(f, 10, &op), &p)) { ULONGLONG s = 7; x = C1(p, 6, &s); printf("folder size: %08lx %lu\n", x, (ULONG)s); }
    { HS s = str(L"C:\\"); p = NULL; if (!OP("root", C2(D, 6, s, &op), &p)) { q = as(p, &item2); p = NULL; if (!OP("root parent", C1(q, 6, &op), &p)) printf("root parent is %s\n", p ? "something" : "nothing"); } }
}

static void make(void)
{
    static const WCHAR *bad[] = { L"", L"x/y", L"x\\y", L"sub\\y.txt", L"..\\y", L".", L"..", L"a:b", L"a?b", L"a*b", L"con", L"nul.txt", L"trail ", L"trail.", L" lead", L"C:\\Windows\\y", L"\\y", L"tab\tb" };
    obj *o = open_dir(NULL), *f = as(o, &folder), *f2 = as(o, &folder2), *r; char w[90]; int i, k; UINT n;
    CreateDirectoryW(in(L"sub"), 0); put(L"was.txt", "old", 3);
    for (i = 0; i < 6; i++) { r = NULL; sprintf(w, "file again %d", i); if (!OP(w, C3(f, 7, str(L"was.txt"), i, &op), &r)) about("  is", r); peek("  was", L"was.txt"); if (i == 1) put(L"was.txt", "old", 3); }
    r = NULL; if (!OP("file again plain", C2(f, 6, str(L"was.txt"), &op), &r)) about("  is", r); r = NULL; if (!OP("file new", C2(f, 6, str(L"New One.dat"), &op), &r)) about("  is", r);
    r = NULL; if (!OP("file no name end", C3(f, 7, str(L"noext"), 0, &op), &r)) about("  is", r); r = NULL; if (!OP("file no name end again", C3(f, 7, str(L"noext"), 0, &op), &r)) about("  is", r);
    put(L"two (2).txt", "", 0); put(L"two.txt", "", 0); r = NULL; if (!OP("file two", C3(f, 7, str(L"two.txt"), 0, &op), &r)) about("  is", r); r = NULL; if (!OP("file two (2)", C3(f, 7, str(L"two (2).txt"), 0, &op), &r)) about("  is", r);
    for (i = 0; i < 5; i++) { r = NULL; sprintf(w, "folder again %d", i); if (!OP(w, C3(f, 9, str(L"sub"), i, &op), &r)) about("  is", r); if (i == 1) put(L"sub\\in.txt", "", 0); }
    peek("in the folder", L"sub\\in.txt"); r = NULL; if (!OP("folder plain", C2(f, 8, str(L"fresh"), &op), &r)) about("  is", r);
    for (i = 0; i < 4; i++) { r = NULL; sprintf(w, "file where a folder is %d", i); if (!OP(w, C3(f, 7, str(L"fresh"), i, &op), &r)) about("  is", r); } for (i = 0; i < 4; i++) { r = NULL; sprintf(w, "folder where a file is %d", i); if (!OP(w, C3(f, 9, str(L"noext"), i, &op), &r)) about("  is", r); }
    for (i = 0; i < (int)(sizeof bad / sizeof *bad); i++) for (k = 0; k < 2; k++) { r = NULL; sprintf(w, "make %s %s", k ? "folder" : "file", show(str(bad[i]))); if (!OP(w, C3(f, k ? 9 : 7, str(bad[i]), 2, &op), &r)) about("  is", r); }
    list("after");
    for (i = 0; i < 9; i++)
    {
        static const WCHAR *n[] = { L"was.txt", L"WAS.TXT", L"sub", L"no.txt", L"", L"sub\\in.txt", L"no\\in.txt", L"a?b", L"C:\\Windows\\win.ini" }; static const char *how[] = { "file", "folder", "item", "try" };
        for (k = 0; k < 4; k++) { r = NULL; sprintf(w, "get %s %s", how[k], show(str(n[i]))); if (!OP(w, k == 3 ? C2(f2, 6, str(n[i]), &op) : C2(f, 10 + k, str(n[i]), &op), &r)) { if (r) about("  is", r); else printf("  is nothing\n"); } }
    }
    clean(root); CreateDirectoryW(root, 0); o = open_dir(NULL); f = as(o, &folder);
    { static const WCHAR *n[] = { L"b.txt", L"A.txt", L"a10.txt", L"a2.txt", L"Zed", L"c", L"_x", L"hid.txt", L"sys.txt" }; for (i = 0; i < 9; i++) if (i == 4 || i == 5) CreateDirectoryW(in(n[i]), 0); else put(n[i], "", 0); SetFileAttributesW(in(L"hid.txt"), 2); SetFileAttributesW(in(L"sys.txt"), 6); }
    for (k = 0; k < 3; k++)
    {
        static const char *how[] = { "files", "folders", "items" }; r = NULL; if (OP(how[k], C1(f, 13 + k, &op), &r)) continue; n = 99; hr = C1(r, 7, &n); printf("%s %s: %08lx %u", how[k], name_of(r), hr, n);
        for (i = 0; i < (int)n && i < 20; i++) { obj *e = NULL, *t; HS s = NULL; C2(r, 6, i, &e); t = as(e, &item); C1(t, 11, &s); printf(" %s", show(s)); } { obj *e = NULL; printf(", past the end %08lx\n", C2(r, 6, n, &e)); }
    }
    o = open_dir(L"Zed"); RemoveDirectoryW(in(L"Zed")); f = as(o, &folder); r = NULL; OP("files of a folder gone", C1(f, 13, &op), &r); r = NULL; OP("file in a folder gone", C2(f, 6, str(L"x"), &op), &r);
}

static obj *buffer(const void *d, UINT cap, UINT len) { static obj *fac; obj *b = NULL, *a; BYTE *p = NULL; void *o = NULL; if (!fac) { factory(str(L"Windows.Storage.Streams.Buffer"), &bufs, &o); fac = o; } C2(fac, 6, cap, &b); a = as(b, &bytes); C1(a, 3, &p); if (d) memcpy(p, d, len); C1(b, 8, len); return b; }
static void seen(const char *what, obj *b) { obj *a = as(b, &bytes); BYTE *p = NULL; UINT n = 0, i; if (!b) { printf("%s: nothing\n", what); return; } C1(b, 7, &n); C1(a, 3, &p); printf("%s: %u", what, n); for (i = 0; i < n && i < 48; i++) printf(" %02x", p[i]); printf("\n"); }
static void where(const char *what, obj *s) { ULONGLONG n = 77, p = 77; BOOLEAN r = 9, w = 9; HRESULT a = C1(s, 6, &n), b = C1(s, 10, &p), c = C1(s, 13, &r), d = C1(s, 14, &w); printf("%s: size %08lx %lu at %08lx %lu reads %08lx %d writes %08lx %d\n", what, a, (ULONG)n, b, (ULONG)p, c, r, d, w); }
static HRESULT seek(obj *s, ULONGLONG p) { return ((HRESULT (WINAPI *)(obj *, ULONGLONG))s->v[11])(s, p); }
static HRESULT size(obj *s, ULONGLONG p) { return ((HRESULT (WINAPI *)(obj *, ULONGLONG))s->v[7])(s, p); }
static HRESULT at(obj *s, int n, ULONGLONG p, obj **o) { return ((HRESULT (WINAPI *)(obj *, ULONGLONG, obj **))s->v[n])(s, p, o); }
static const char *taken(const WCHAR *n) { static char b[8][60]; static int k; char *q = b[k++ & 7]; HANDLE r = CreateFileW(in(n), GENERIC_READ, 7, 0, 3, 0, 0), w = CreateFileW(in(n), GENERIC_WRITE, 7, 0, 3, 0, 0), d = CreateFileW(in(n), DELETE, 7, 0, 3, 0, 0), r1 = CreateFileW(in(n), GENERIC_READ, 1, 0, 3, 0, 0);
    sprintf(q, "others read %d write %d delete %d, read alone %d", r != INVALID_HANDLE_VALUE, w != INVALID_HANDLE_VALUE, d != INVALID_HANDLE_VALUE, r1 != INVALID_HANDLE_VALUE); if (r != INVALID_HANDLE_VALUE) CloseHandle(r); if (w != INVALID_HANDLE_VALUE) CloseHandle(w); if (d != INVALID_HANDLE_VALUE) CloseHandle(d); if (r1 != INVALID_HANDLE_VALUE) CloseHandle(r1); return q; }
static void opens(void)
{
    obj *o, *f, *g, *s = NULL, *t = NULL, *i, *w, *b, *c, *x; int k, m; UINT u; char z[80]; put(L"a.txt", "0123456789", 10); o = open_file(L"a.txt"); f = as(o, &filei); g = as(o, &file2); printf("untouched: %s\n", taken(L"a.txt"));
    for (m = 0; m < 3; m++) { s = NULL; sprintf(z, "open %d", m); if (!OP(z, C2(f, 8, m, &op), &s)) { printf("  %s, %s\n", name_of(s), taken(L"a.txt")); where("  stream", s); x = as(s, &closer); printf("  close %08lx again %08lx\n", C0(x, 6), C0(x, 6)); where("  closed", s); REL(x); while (REL(s)); } }
    for (m = 0; m < 2; m++) for (k = 0; k < 4; k++) { s = NULL; sprintf(z, "open %d with %d", m, k); if (!OP(z, C3(g, 6, m, k, &op), &s)) { printf("  %s\n", taken(L"a.txt")); C0(as(s, &closer), 6); } }
    s = NULL; OP("read", C2(f, 8, 0, &op), &s); i = as(s, &instr); w = as(s, &outstr); b = buffer(NULL, 100, 0); x = NULL; op = NULL; hr = C4(i, 6, b, 4, 0, &op); ended("read 4", hr, op, 10, &x); seen("  got", x); printf("  same buffer %d\n", x == b); where("  after", s);
    x = NULL; op = NULL; hr = C4(i, 6, b, 50, 0, &op); ended("read 50", hr, op, 10, &x); seen("  got", x); x = NULL; op = NULL; hr = C4(i, 6, b, 5, 0, &op); ended("read at the end", hr, op, 10, &x); seen("  got", x);
    b = buffer(NULL, 3, 0); x = NULL; op = NULL; hr = C4(i, 6, b, 5, 0, &op); ended("read more than fits", hr, op, 10, &x); op = NULL; hr = C4(i, 6, NULL, 5, 0, &op); ended("read nowhere", hr, op, 10, &x); op = NULL; hr = C4(i, 6, b, 0, 0, &op); x = NULL; ended("read none", hr, op, 10, &x); seen("  got", x);
    printf("seek 3 %08lx", seek(s, 3)); printf(", 1000 %08lx", seek(s, 1000)); where("", s); printf("seek -1 %08lx\n", seek(s, ~0ull)); seek(s, 2); printf("write to a reader: %d\n", !!w); if (w) { op = NULL; hr = C2(w, 6, buffer("zz", 2, 2), &op); ended("  write", hr, op, 10, &u); } printf("size of a reader %08lx\n", size(s, 4));
    c = NULL; printf("clone %08lx", C1(s, 12, &c)); if (c) { where("", c); seek(c, 7); where("  first after moving the clone", s); } else printf("\n"); t = NULL; printf("input at 5 %08lx", at(s, 8, 5, &t)); if (t) { x = NULL; op = NULL; hr = C4(t, 6, buffer(NULL, 9, 0), 2, 0, &op); ended("  read", hr, op, 10, &x); seen("  got", x); where("  stream after", s); } t = NULL; printf("output at 5 of a reader %08lx %d\n", at(s, 9, 5, &t), !!t);
    C0(as(s, &closer), 6); op = NULL; hr = C4(i, 6, buffer(NULL, 9, 0), 2, 0, &op); ended("read closed", hr, op, 10, &x); if (c) { seek(c, 0); op = NULL; x = NULL; hr = C4(as(c, &instr), 6, buffer(NULL, 9, 0), 2, 0, &op); ended("read the clone of a closed one", hr, op, 10, &x); C0(as(c, &closer), 6); }
    s = NULL; OP("write", C2(f, 8, 1, &op), &s); w = as(s, &outstr); u = 77; op = NULL; hr = C2(w, 6, buffer("AB", 2, 2), &op); ended("write 2", hr, op, 10, &u); printf("  wrote %u\n", u); where("  after", s); peek("  before flush", L"a.txt"); { BOOLEAN y = 9; op = NULL; hr = C1(w, 7, &op); ended("flush", hr, op, 8, &y); printf("  said %d\n", y); }
    seek(s, 14); op = NULL; hr = C2(w, 6, buffer("Z", 1, 1), &op); ended("write past the end", hr, op, 10, &u); peek("  after", L"a.txt"); printf("size 5 %08lx", size(s, 5)); where("", s); printf("size 8 %08lx", size(s, 8)); where("", s); peek("  after", L"a.txt");
    t = NULL; printf("output at 6 %08lx\n", at(s, 9, 6, &t)); if (t) { op = NULL; hr = C2(t, 6, buffer("qq", 2, 2), &op); ended("  write", hr, op, 10, &u); where("  stream after", s); peek("  after", L"a.txt"); } op = NULL; hr = C2(w, 6, NULL, &op); ended("write nothing", hr, op, 10, &u); op = NULL; hr = C2(w, 6, buffer("", 1, 0), &op); u = 77; ended("write zero", hr, op, 10, &u); printf("  wrote %u\n", u);
    C0(as(s, &closer), 6); { HANDLE h = CreateFileW(in(L"a.txt"), GENERIC_WRITE, 0, 0, 3, 0, 0); s = NULL; OP("open while taken", C2(f, 8, 0, &op), &s); CloseHandle(h); h = CreateFileW(in(L"a.txt"), GENERIC_READ, 1, 0, 3, 0, 0); s = NULL; OP("open to write while read", C2(f, 8, 1, &op), &s); s = NULL; OP("open to read while read", C2(f, 8, 0, &op), &s); if (s) C0(as(s, &closer), 6); CloseHandle(h); }
    SetFileAttributesW(in(L"a.txt"), 1); s = NULL; OP("open a read only one to write", C2(f, 8, 1, &op), &s); SetFileAttributesW(in(L"a.txt"), 128); DeleteFileW(in(L"a.txt")); s = NULL; OP("open one gone", C2(f, 8, 0, &op), &s); s = NULL; OP("open one gone to write", C2(f, 8, 1, &op), &s); peek("  after", L"a.txt");
    put(L"a.txt", "0123456789", 10); t = NULL; if (!OP("transacted", C1(f, 9, &op), &t)) { s = NULL; printf("  %s stream %08lx\n", name_of(t), C1(t, 6, &s)); where("  stream", s); op = NULL; hr = C2(as(s, &outstr), 6, buffer("XY", 2, 2), &op); ended("  write", hr, op, 10, &u); peek("  before commit", L"a.txt"); printf("  %s\n", taken(L"a.txt")); list("  meanwhile"); OP("  commit", C1(t, 7, &op), NULL); peek("  after commit", L"a.txt"); C0(as(t, &closer), 6); peek("  after close", L"a.txt"); list("  then"); }
    { obj *r = klass(L"Windows.Storage.Streams.FileRandomAccessStream", &frs); if (r) for (k = 0; k < 6; k++) { static const char *how[] = { "existing", "always", "new", "always new", "cut", "past" }; s = NULL; sprintf(z, "by path, %s", how[k]); op = NULL; hr = ((HRESULT (WINAPI *)(obj *, HS, int, int, int, obj **))r->v[7])(r, str(in(k == 2 ? L"n.txt" : L"a.txt")), 1, 0, k, &op); if (!ended(z, hr, op, 8, &s)) { printf("  %s", name_of(s)); where("", s); C0(as(s, &closer), 6); } } s = NULL; if (r) OP("by path, missing", C3(r, 6, str(in(L"none.txt")), 0, &op), &s); }
}

static void moves(void)
{
    obj *a, *d, *r, *i, *f; int k; char w[80]; CreateDirectoryW(in(L"to"), 0); d = open_dir(L"to");
    for (k = 0; k < 4; k++) { put(L"a.txt", "aaa", 3); put(L"to\\a.txt", "was", 3); a = as(open_file(L"a.txt"), &filei); r = NULL; sprintf(w, "copy %d", k); if (!OP(w, C4(a, 12, as(d, &folder), str(L"a.txt"), k, &op), &r)) about("  is", r); peek("  there", L"to\\a.txt"); }
    r = NULL; if (!OP("copy plain", C2(a, 10, as(d, &folder), &op), &r)) about("  is", r); r = NULL; if (!OP("copy named", C3(a, 11, as(d, &folder), str(L"b.txt"), &op), &r)) about("  is", r); r = NULL; if (!OP("copy no name", C4(a, 12, as(d, &folder), NULL, 0, &op), &r)) about("  is", r); r = NULL; OP("copy nowhere", C2(a, 10, NULL, &op), &r); r = NULL; OP("copy bad name", C4(a, 12, as(d, &folder), str(L"x?y"), 1, &op), &r);
    r = NULL; if (!OP("copy onto itself 1", C4(a, 12, as(open_dir(NULL), &folder), str(L"a.txt"), 1, &op), &r)) about("  is", r); peek("  left", L"a.txt"); r = NULL; if (!OP("copy onto itself 0", C4(a, 12, as(open_dir(NULL), &folder), str(L"a.txt"), 0, &op), &r)) about("  is", r); list("after copies"); put(L"c.txt", "ccc", 3); OP("copy and replace", C2(a, 13, as(open_file(L"c.txt"), &filei), &op), NULL); peek("  there", L"c.txt"); about("  copied", a);
    for (k = 0; k < 4; k++) { put(L"m.txt", "mmm", 3); put(L"to\\m.txt", "was", 3); a = as(open_file(L"m.txt"), &filei); sprintf(w, "move %d", k); OP(w, C4(a, 16, as(d, &folder), str(L"m.txt"), k, &op), NULL); about("  now", a); peek("  there", L"to\\m.txt"); peek("  here", L"m.txt"); }
    put(L"n.txt", "nnn", 3); a = as(open_file(L"n.txt"), &filei); OP("move plain", C2(a, 14, as(d, &folder), &op), NULL); about("  now", a); OP("move named", C3(a, 15, as(open_dir(NULL), &folder), str(L"o.txt"), &op), NULL); about("  now", a); OP("move and replace", C2(a, 17, as(open_file(L"c.txt"), &filei), &op), NULL); about("  now", a); peek("  there", L"c.txt"); peek("  here", L"o.txt");
    for (k = 0; k < 4; k++) { put(L"r.txt", "rrr", 3); put(L"s.txt", "was", 3); i = as(open_file(L"r.txt"), &item); sprintf(w, "rename %d", k); OP(w, C3(i, 7, str(L"s.txt"), k, &op), NULL); about("  now", i); peek("  there", L"s.txt"); }
    { static const WCHAR *n[] = { L"", L"to\\x.txt", L"x?y", L"R.TXT", L"r.txt", L"con", L"end." }; for (k = 0; k < 7; k++) { put(L"r.txt", "rrr", 3); i = as(open_file(L"r.txt"), &item); sprintf(w, "rename to %s", show(str(n[k]))); OP(w, C2(i, 6, str(n[k]), &op), NULL); about("  now", i); } }
    put(L"to\\in.txt", "", 0); f = as(open_dir(L"to"), &item); OP("rename a folder", C2(f, 6, str(L"to2"), &op), NULL); about("  now", f); peek("  inside", L"to2\\in.txt"); i = as(open_file(L"to2\\in.txt"), &item); OP("delete a folder", C2(f, 9, 1, &op), NULL); peek("  inside", L"to2\\in.txt"); about("  now", f); OP("delete one gone", C2(i, 9, 1, &op), NULL);
    put(L"d.txt", "", 0); i = as(open_file(L"d.txt"), &item); OP("delete", C2(i, 9, 1, &op), NULL); peek("  after", L"d.txt"); OP("delete again", C2(i, 9, 1, &op), NULL); put(L"d.txt", "", 0); SetFileAttributesW(in(L"d.txt"), 1); i = as(open_file(L"d.txt"), &item); OP("delete a read only one", C2(i, 9, 1, &op), NULL); peek("  after", L"d.txt"); OP("delete, how 2", C2(i, 9, 2, &op), NULL);
    put(L"t.txt", "", 0); i = as(open_file(L"t.txt"), &item); { HANDLE h = CreateFileW(in(L"t.txt"), GENERIC_READ, 1, 0, 3, 0, 0); OP("delete one taken", C2(i, 9, 1, &op), NULL); OP("rename one taken", C2(i, 6, str(L"u.txt"), &op), NULL); CloseHandle(h); }
}

static void lines(const char *what, obj *v) { UINT n = 99, k; if (!v) return; hr = C1(v, 7, &n); printf("%s: %08lx %u", what, hr, n); for (k = 0; k < n && k < 20; k++) { HS s = NULL; C2(v, 6, k, &s); printf(" %s", show(s)); } printf("\n"); }
static void texts(void)
{
    static const struct { const char *n, *d; int len; } t[] = { {"empty", "", 0}, {"plain", "a\r\nb\nc\rd", 8}, {"utf8 mark", "\xef\xbb\xbf\xe4\xb8\xad", 6}, {"utf8", "\xe4\xb8\xad!", 4}, {"bad utf8", "a\xff" "b\xe4\xb8", 5}, {"utf16le mark", "\xff\xfe" "a\0-N", 6}, {"utf16be mark", "\xfe\xff\0aN-", 6}, {"utf16le odd", "\xff\xfe" "a\0b", 5}, {"nul", "a\0b", 3}, {"only a mark", "\xef\xbb\xbf", 3}, {"ends in a line", "a\r\n", 3}, {"blank lines", "\n\r\n\n", 4}, {"other breaks", "a\x0b" "b\x0c" "c\xc2\x85" "d\xe2\x80\xa8" "e", 12} };
    obj *io = klass(L"Windows.Storage.FileIO", &fileio), *pio = klass(L"Windows.Storage.PathIO", &pathio), *f, *v; int i, k; HS s; char w[80]; if (!io || !pio) return;
    for (i = 0; i < (int)(sizeof t / sizeof *t); i++)
    {
        put(L"a.txt", t[i].d, t[i].len); f = as(open_file(L"a.txt"), &filei); s = NULL; if (!OP(t[i].n, C2(io, 6, f, &op), &s)) printf("  text %s\n", show(s)); for (k = 0; k < 4; k++) { s = NULL; sprintf(w, "  as %d", k); if (!OP(w, C3(io, 7, f, k, &op), &s)) printf("    text %s\n", show(s)); }
        v = NULL; sprintf(w, "  lines"); if (!OP(w, C2(io, 12, f, &op), &v)) lines("    are", v);
    }
    f = as(open_file(L"a.txt"), &filei); OP("write", C3(io, 8, f, str(L"\x4e2d" "a\n"), &op), NULL); peek("  after", L"a.txt"); for (k = 0; k < 4; k++) { sprintf(w, "write as %d", k); OP(w, C4(io, 9, f, str(L"\x4e2d" "a"), k, &op), NULL); peek("  after", L"a.txt"); }
    OP("append to utf16be", C3(io, 10, f, str(L"b"), &op), NULL); peek("  after", L"a.txt"); OP("write none", C3(io, 8, f, NULL, &op), NULL); peek("  after", L"a.txt"); OP("append to empty", C3(io, 10, f, str(L"x"), &op), NULL); peek("  after", L"a.txt"); OP("append as 1", C4(io, 11, f, str(L"y"), 1, &op), NULL); peek("  after", L"a.txt"); put(L"a.txt", "", 0); OP("append to empty as 1", C4(io, 11, f, str(L"y"), 1, &op), NULL); peek("  after", L"a.txt"); OP("append more", C3(io, 10, f, str(L"z"), &op), NULL); peek("  after", L"a.txt");
    put(L"a.txt", "a\nb", 3); v = NULL; OP("lines to write", C2(io, 12, f, &op), &v); if (v) { static const GUID iter = {0xe2fcc7c1, 0x3bfc, 0x5a0b, {0xb2, 0xb0, 0x72, 0xe7, 0x69, 0xd1, 0xcb, 0x7e}}; obj *it = as(v, &iter); printf("  %s iterable %d\n", name_of(v), !!it); if (it) { OP("write lines", C3(io, 14, f, it, &op), NULL); peek("  after", L"a.txt"); OP("append lines", C3(io, 16, f, it, &op), NULL); peek("  after", L"a.txt"); OP("write lines as 1", C4(io, 15, f, it, 1, &op), NULL); peek("  after", L"a.txt"); } }
    OP("write bytes", C4(io, 20, f, 3, "\0\1\2", &op), NULL); peek("  after", L"a.txt"); v = NULL; if (!OP("read buffer", C2(io, 18, f, &op), &v)) { printf("  %s", name_of(v)); seen("", v); OP("write buffer", C3(io, 19, f, buffer("hi", 5, 2), &op), NULL); peek("  after", L"a.txt"); } put(L"a.txt", "", 0); v = NULL; if (!OP("read buffer of empty", C2(io, 18, f, &op), &v)) seen("  got", v);
    OP("read no file", C2(io, 6, NULL, &op), &s); s = str(in(L"p.txt")); OP("path write missing", C3(pio, 8, s, str(L"x"), &op), NULL); put(L"p.txt", "path", 4); { HS r = NULL; if (!OP("path read", C2(pio, 6, s, &op), &r)) printf("  text %s\n", show(r)); } OP("path write", C3(pio, 8, s, str(L"new"), &op), NULL); peek("  after", L"p.txt"); { HS r = NULL; OP("path read relative", C2(pio, 6, str(L"p.txt"), &op), &r); OP("path read nothing", C2(pio, 6, NULL, &op), &r); }
    DeleteFileW(in(L"a.txt")); OP("write one gone", C3(io, 8, f, str(L"x"), &op), NULL); peek("  after", L"a.txt"); s = NULL; OP("read one gone", C2(io, 6, f, &op), &s); put(L"a.txt", "abc", 3); SetFileAttributesW(in(L"a.txt"), 1); OP("write a read only one", C3(io, 8, f, str(L"x"), &op), NULL); list("then");
}

struct call { void **v; LONG refs, times; HANDLE ran; int second; DWORD thread; };
static HRESULT WINAPI cq(struct call *c, const GUID *i, void **o) { if (!memcmp(i, &unk, 16) || !memcmp(i, &agile, 16) || i->Data1 == 0xe521c894) { *o = c; c->refs++; return 0; } *o = NULL; return E_NOINTERFACE; }
static ULONG WINAPI ca(struct call *c) { return InterlockedIncrement(&c->refs); }
static ULONG WINAPI cr(struct call *c) { return InterlockedDecrement(&c->refs); }
static HRESULT WINAPI c2(struct call *c, obj *a, int b) { c->second = b; c->thread = GetCurrentThreadId(); InterlockedIncrement(&c->times); SetEvent(c->ran); return 0; }
static void *cv[] = { cq, ca, cr, c2 };
static void asyncs(void)
{
    struct call c = { cv, 1 }, d = { cv, 1 }; obj *a = NULL, *i, *o = NULL, *p = NULL; int st = 9; UINT id = 0, id2 = 0; void *h = NULL; HRESULT e = 0x77; c.ran = CreateEventA(0, 0, 0, 0); d.ran = CreateEventA(0, 0, 0, 0); put(L"a.txt", "", 0);
    hr = C2(F, 6, str(in(L"a.txt")), &a); printf("call %08lx %s agile %d\n", hr, name_of(a), !!as(a, &agile)); hr = C1(a, 6, &c); printf("completed %08lx", hr); printf(" came %d", WaitForSingleObject(c.ran, 5000) == 0); printf(" with %d, on this thread %d\n", c.second, c.thread == GetCurrentThreadId());
    printf("completed again %08lx, came %d\n", C1(a, 6, &d), WaitForSingleObject(d.ran, 200) == 0); hr = C1(a, 7, &h); printf("whose %08lx %d\n", hr, h == (void *)&c); i = as(a, &info); C1(i, 7, &st); hr = C1(i, 6, &id); printf("status %d id %08lx %d\n", st, hr, !!id); hr = C1(a, 8, &o); printf("results %08lx", hr); hr = C1(a, 8, &p); printf(", again %08lx same %d\n", hr, o == p);
    printf("cancel %08lx", C0(i, 9)); C1(i, 7, &st); printf(" status %d", st); printf(", close %08lx", C0(i, 10)); hr = C1(i, 7, &st); printf(", status %08lx %d", hr, st); p = NULL; hr = C1(a, 8, &p); printf(", results %08lx %d\n", hr, !!p); a = NULL; C2(F, 6, str(in(L"none.txt")), &a); i = as(a, &info); C1(i, 6, &id2); printf("ids differ %d\n", id != id2); c.times = 0; ResetEvent(c.ran); C1(a, 6, &c); printf("failed came %d", WaitForSingleObject(c.ran, 5000) == 0); C1(i, 8, &e); printf(" with %d error %08lx\n", c.second, e); hr = C1(a, 8, &p); printf("results of the failed %08lx\n", hr);
    { obj *t = as(o, &item); obj *b = NULL; hr = C1(t, 10, &b); printf("basic %s\n", name_of(b)); b = NULL; hr = C2(t, 6, str(L"b.txt"), &b); printf("rename %s\n", name_of(b)); Sleep(300); b = NULL; hr = C2(as(o, &filei), 8, 0, &b); printf("open %s\n", name_of(b)); b = NULL; hr = C1(as(open_dir(NULL), &folder), 13, &b); printf("files %s\n", name_of(b)); b = NULL; hr = C1(as(open_dir(NULL), &folder), 15, &b); printf("items %s\n", name_of(b)); b = NULL; hr = C2(D, 6, str(root), &b); printf("folder %s\n", name_of(b)); }
}
static void powers(void)
{
    obj *m = klass(L"Windows.System.Power.PowerManager", &power); struct call c = { cv, 1 }; int k; static const char *n[] = { "saver", "battery", "supply", "percent" }; SYSTEM_POWER_STATUS s; if (!m) return; GetSystemPowerStatus(&s); printf("this machine: line %d battery flag %d percent %d\n", s.ACLineStatus, s.BatteryFlag, s.BatteryLifePercent);
    for (k = 0; k < 5; k++) { ULONGLONG v = 0x77, t = 0; HRESULT x = C1(m, 6 + 3 * k, &v), y = C2(m, 7 + 3 * k, &c, &t), z = ((HRESULT (WINAPI *)(obj *, ULONGLONG))m->v[8 + 3 * k])(m, t); if (k < 4) printf("%s: %08lx %d", n[k], x, (int)v); else printf("time: %08lx %08lx%08lx", x, (ULONG)(v >> 32), (ULONG)v); printf(", tell me %08lx %d, stop %08lx\n", y, !!t, z); }
    { ULONGLONG t = 0; printf("tell nobody: %08lx", C2(m, 7, NULL, &t)); printf(", stop nothing: %08lx\n", ((HRESULT (WINAPI *)(obj *, ULONGLONG))m->v[8])(m, 0)); } printf("calls %ld\n", c.times);
}
static void bins(void) { obj *i; put(L"a.txt", "", 0); i = as(open_file(L"a.txt"), &item); OP("delete plain", C1(i, 8, &op), NULL); peek("  after", L"a.txt"); about("  now", i); put(L"a.txt", "", 0); i = as(open_file(L"a.txt"), &item); OP("delete 0", C2(i, 9, 0, &op), NULL); peek("  after", L"a.txt"); about("  now", i); }

static void faces(const char *what, obj *o) { ULONG n = 0, u; GUID *g = NULL; HRESULT x = C2(o, 3, &n, &g); printf("%s faces: %08lx %lu", what, x, n); for (u = 0; u < n; u++) printf(" %08lx", g[u].Data1); printf("\n"); }
static void some(const char *what, obj *r) { UINT n = 99, i; if (!r) { printf("%s: nothing\n", what); return; } hr = C1(r, 7, &n); printf("%s: %08lx %u", what, hr, n); for (i = 0; i < n && i < 20; i++) { obj *e = NULL, *t; HS s = NULL; C2(r, 6, i, &e); t = as(e, &item); C1(t, 11, &s); printf(" %s", show(s)); } printf("\n"); }
static void mores(void)
{
    static const WCHAR *u[] = { L"ms-appx:///a.txt", L"ms-appdata:///local/a.txt", L"file:///C:/Windows/win.ini", L"http://localhost/a.txt", L"ms-appx:///", L"ms-resource:///a" }; obj *us = klass(L"Windows.Foundation.Uri", &uris), *r, *o, *q, *s, *d; int i, k; char w[90]; BOOLEAN b; UINT n;
    for (i = 0; i < 6; i++) { obj *x = NULL; C2(us, 6, str(u[i]), &x); r = NULL; sprintf(w, "app uri %s", show(str(u[i]))); if (!OP(w, C2(F, 7, x, &op), &r)) about("  is", r); } r = NULL; OP("app uri none", C2(F, 7, NULL, &op), &r);
    put(L"hid.txt", "abc", 3); SetFileAttributesW(in(L"hid.txt"), 2); r = NULL; if (!OP("hidden file", C2(F, 6, str(in(L"hid.txt")), &op), &r)) about("  is", r); CreateDirectoryW(in(L"hidd"), 0); SetFileAttributesW(in(L"hidd"), 0x12); r = NULL; if (!OP("hidden folder", C2(D, 6, str(in(L"hidd")), &op), &r)) about("  is", r); put(L"sys.txt", "abc", 3); SetFileAttributesW(in(L"sys.txt"), 4); r = NULL; if (!OP("system file", C2(F, 6, str(in(L"sys.txt")), &op), &r)) about("  is", r); put(L"both.txt", "abc", 3); SetFileAttributesW(in(L"both.txt"), 6); r = NULL; if (!OP("hidden system file", C2(F, 6, str(in(L"both.txt")), &op), &r)) about("  is", r);
    d = as(open_dir(NULL), &folder); for (i = 0; i < 3; i++) for (k = 0; k < 2; k++) { static const WCHAR *h[] = { L"hid.txt", L"sys.txt", L"both.txt" }; r = NULL; sprintf(w, "%s %s", k ? "try" : "get", show(str(h[i]))); if (!OP(w, k ? C2(as(d, &folder2), 6, str(h[i]), &op) : C2(d, 10, str(h[i]), &op), &r)) { if (r) about("  is", r); else printf("  is nothing\n"); } } r = NULL; if (!OP("open or make a hidden one", C3(d, 7, str(L"hid.txt"), 3, &op), &r)) about("  is", r);
    put(L"a.txt", "0123456789", 10); put(L"b.png", "x", 1); put(L"c.txt", "", 0); CreateDirectoryW(in(L"sub"), 0); o = open_file(L"a.txt"); s = NULL; if (!OP("open to read", C1(as(o, &refer), 6, &op), &s)) { HS h = NULL; q = as(s, &kind); printf("  %s typed %d", name_of(s), !!as(s, &typed)); hr = q ? C1(q, 6, &h) : 1; printf(" content %08lx %s\n", hr, show(h)); where("  stream", as(s, &rastr)); faces("  stream", s); printf("  %s\n", taken(L"a.txt")); C0(as(s, &closer), 6); } s = NULL; if (!OP("open in order", C1(as(o, &seqref), 6, &op), &s)) { printf("  %s\n", name_of(s)); faces("  stream", s); C0(as(s, &closer), 6); } s = NULL; if (!OP("open", C2(as(o, &filei), 8, 0, &op), &s)) { faces("  stream", s); }
    { obj *cp = klass(L"Windows.Storage.Streams.RandomAccessStream", &copier), *t = NULL; ULONGLONG m = 77; C2(as(open_file(L"c.txt"), &filei), 8, 1, &op); Sleep(300); C1(op, 8, &t); if (cp && s && t) { op = NULL; hr = C3(cp, 6, as(s, &instr), as(t, &outstr), &op); ended("copy stream", hr, op, 10, &m); printf("  said %lu\n", (ULONG)m); where("  from", s); where("  to", t); m = 77; op = NULL; hr = C3(cp, 8, as(s, &instr), as(t, &outstr), &op); ended("copy and close", hr, op, 10, &m); printf("  said %lu\n", (ULONG)m); where("  from", s); where("  to", t); } }
    d = open_dir(NULL); q = as(d, &query); faces("folder", d); if (q) for (i = 0; i < 8; i++) { r = NULL; sprintf(w, "files how %d", i); if (!OP(w, C2(q, 16, i, &op), &r)) some("  are", r); b = 9; hr = C2(q, 22, i, &b); printf("  known %08lx %d\n", hr, b); } if (q) for (i = 0; i < 3; i++) { static const int g[] = { 0, 100, 7 }; r = NULL; sprintf(w, "folders how %d", g[i]); if (!OP(w, C2(q, 18, g[i], &op), &r)) some("  are", r); b = 9; hr = C2(q, 21, g[i], &b); printf("  known %08lx %d\n", hr, b); }
    if (q) { static const UINT g[][2] = { {0, 2}, {1, 2}, {3, 50}, {9, 5}, {0, 0}, {0, 0xffffffff}, {2, 0xffffffff} }; for (i = 0; i < 7; i++) { r = NULL; sprintf(w, "items from %u, %d", g[i][0], (int)g[i][1]); if (!OP(w, C3(q, 19, g[i][0], g[i][1], &op), &r)) some("  are", r); r = NULL; sprintf(w, "files from %u, %d", g[i][0], (int)g[i][1]); if (!OP(w, C4(q, 15, 0, g[i][0], g[i][1], &op), &r)) some("  are", r); } r = NULL; hr = C1(q, 7, &r); printf("file query %08lx %s\n", hr, name_of(r)); }
    for (i = 0; i < 6; i++) { obj *p = as(o, &props); n = 0; r = NULL; sprintf(w, "picture for %d", i); if (!OP(w, C2(p, 6, i, &op), &r)) { printf("  %s\n", r ? name_of(r) : "nothing"); if (r) { HS h = NULL; ULONGLONG z = 0; C1(r, 6, &z); if (as(r, &kind)) C1(as(r, &kind), 6, &h); printf("  size over 100: %d content %s\n", z > 100, show(h)); } } }
    { obj *p = NULL, *e, *v = NULL, *it, *m = NULL, *io = klass(L"Windows.Storage.FileIO", &fileio); hr = C1(as(o, &props), 12, &p); printf("properties %08lx %s\n", hr, name_of(p)); e = as(p, &extra); put(L"names.txt", "System.Size\nSystem.FileName\nSystem.DateModified\nSystem.ItemTypeText\nSystem.No.Such\nSystem.Title\nSystem.FileAttributes\nSystem.ItemPathDisplay", 0x8e); if (e && !C2(io, 12, as(open_file(L"names.txt"), &filei), &op)) { Sleep(300); C1(op, 8, &v); it = as(v, &iterable); if (!OP("retrieve", C2(e, 6, it, &op), &m) && m) { n = 99; hr = C1(m, 7, &n); printf("  %s %08lx %u\n", name_of(m), hr, n); for (i = 0; i < 8; i++) { HS k2 = NULL; obj *val = NULL; b = 9; C2(v, 6, i, &k2); hr = C2(m, 8, k2, &b); printf("  %s there %d", show(k2), b); hr = C2(m, 6, k2, &val); printf(" %08lx %s\n", hr, val ? name_of(val) : "nothing"); } } } p = p ? as(p, &content) : NULL; for (i = 0; p && i < 4; i++) { r = NULL; sprintf(w, "content properties %d", i); if (!OP(w, C1(p, 6 + i, &op), &r)) printf("  %s\n", r ? name_of(r) : "nothing"); } }
    { obj *kf = klass(L"Windows.Storage.KnownFolders", &known); static const char *nm[] = { "music", "pictures", "videos", "documents", "homegroup", "removable", "media" }; if (kf) for (i = 0; i < 7; i++) { r = NULL; hr = C1(kf, 6 + i, &r); printf("known %s: %08lx %s\n", nm[i], hr, r ? name_of(r) : "nothing"); } }
}

/* 不同的地方、不同的属性 */
static void spots(void)
{
    static const WCHAR *e[] = { L"%TEMP%", L"%LOCALAPPDATA%", L"%APPDATA%", L"%USERPROFILE%", L"%USERPROFILE%\\Documents", L"%USERPROFILE%\\Desktop", L"%USERPROFILE%\\Downloads", L"%PUBLIC%", L"%ProgramData%", L"C:", L"C:\\Windows\\Temp", L"%LOCALAPPDATA%\\Packages", L"%LOCALAPPDATA%\\Temp\\deep\\er", L"%USERPROFILE%\\AppData" };
    static const DWORD at[] = { 0x80, 0x20, 1, 0x21, 2, 4, 0x100, 0x1000, 0x2000, 0x120, 0x24, 0x22 }; WCHAR save[MAX_PATH], d[MAX_PATH]; int i; obj *r, *x, *f; char w[90]; lstrcpyW(save, root);
    for (i = 0; i < (int)(sizeof e / sizeof *e); i++)
    {
        ExpandEnvironmentStringsW(e[i], d, MAX_PATH); GetLongPathNameW(d, d, MAX_PATH); if (i == 12) { WCHAR *b = wcsrchr(d, '\\'); *b = 0; CreateDirectoryW(d, 0); *b = '\\'; CreateDirectoryW(d, 0); } wsprintfW(root, L"%s\\ksto%lu", d, GetCurrentProcessId()); CreateDirectoryW(root, 0);
        put(L"Mixed.TXT", "abc", 3); r = NULL; sprintf(w, "in %ls", e[i]); if (!OP(w, C2(F, 6, str(in(L"mixed.txt")), &op), &r)) about("  is", r); r = NULL; f = as(open_dir(NULL), &folder); if (f) { if (!OP("  get", C2(f, 10, str(L"mixed.txt"), &op), &r)) about("  is", r); r = NULL; if (!OP("  make", C3(f, 7, str(L"new.txt"), 0, &op), &r)) about("  is", r); r = NULL; if (!OP("  make another", C3(f, 7, str(L"new.txt"), 0, &op), &r)) about("  is", r); r = NULL; if (!OP("  make folder", C3(f, 9, str(L"Dir"), 0, &op), &r)) about("  is", r); r = NULL; if (!OP("  copy", C4(as(open_file(L"Mixed.TXT"), &filei), 12, f, str(L"c.txt"), 0, &op), &r)) about("  is", r); }
        clean(root);
    }
    lstrcpyW(root, save); CreateDirectoryW(root, 0);
    for (i = 0; i < (int)(sizeof at / sizeof *at); i++) { WCHAR n[20]; wsprintfW(n, L"at%lx.txt", at[i]); put(n, "abc", 3); SetFileAttributesW(in(n), at[i]); r = NULL; sprintf(w, "attributes %lx, really %lx", at[i], GetFileAttributesW(in(n))); if (!OP(w, C2(F, 6, str(in(n)), &op), &r)) about("  is", r); }
    x = open_dir(NULL); r = NULL; if (!OP("listed", C1(as(x, &folder), 13, &op), &r)) some("  are", r);
}
/* 「替换」碰上里头有东西的夹子、只读的、藏起来的、开着的：东西还在不在（会丢数据的地方） */
static void fill(const WCHAR *d)
{
    WCHAR a[60]; CreateDirectoryW(in(d), 0); wsprintfW(a, L"%s\\sub", d); CreateDirectoryW(in(a), 0); wsprintfW(a, L"%s\\sub\\deep.txt", d); put(a, "deep", 4); wsprintfW(a, L"%s\\in.txt", d); put(a, "in", 2);
    wsprintfW(a, L"%s\\ro.txt", d); put(a, "ro", 2); SetFileAttributesW(in(a), 1); wsprintfW(a, L"%s\\hid.txt", d); put(a, "hid", 3); SetFileAttributesW(in(a), 2);
}
static void holds(const char *what, const WCHAR *d)
{
    WCHAR a[60]; WIN32_FIND_DATAW f; HANDLE h; DWORD at = GetFileAttributesW(in(d)); wsprintfW(a, L"%s\\*", d); printf("%s: %ls %lx", what, d, at == ~0ul ? at : at & 0x37); h = FindFirstFileW(in(a), &f); if (h == INVALID_HANDLE_VALUE) { printf(" no list\n"); return; }
    do if (f.cFileName[0] != '.') printf(" %ls", f.cFileName); while (FindNextFileW(h, &f)); printf("\n"); FindClose(h); wsprintfW(a, L"%s\\sub\\deep.txt", d); peek("  deep", a);
}
static void swaps(void)
{
    obj *d = as(open_dir(NULL), &folder), *r, *i; HANDLE h; int k; char w[60];
    fill(L"r"); r = NULL; if (!OP("replace a full folder", C3(d, 9, str(L"r"), 1, &op), &r)) about("  is", r); holds("  now", L"r"); list("  beside");
    fill(L"o"); h = CreateFileW(in(L"o\\in.txt"), GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0); r = NULL; if (!OP("replace one with a file in use", C3(d, 9, str(L"o"), 1, &op), &r)) about("  is", r); holds("  now", L"o"); CloseHandle(h);
    for (k = 0; k < 4; k++) { fill(L"p"); r = NULL; sprintf(w, "full folder, option %d", k); if (!OP(w, C3(d, 9, str(L"p"), k, &op), &r)) about("  is", r); holds("  now", L"p"); }
    put(L"ro.txt", "read only", 9); SetFileAttributesW(in(L"ro.txt"), 1); put(L"hid.txt", "hidden", 6); SetFileAttributesW(in(L"hid.txt"), 2); put(L"use.txt", "in use", 6); h = CreateFileW(in(L"use.txt"), GENERIC_READ, 1, 0, OPEN_EXISTING, 0, 0);
    { static const WCHAR *n[] = { L"ro.txt", L"hid.txt", L"use.txt" }; for (k = 0; k < 9; k++) { r = NULL; sprintf(w, "make %ls, option %d", n[k / 3], k % 3 ? k % 3 + 1 - (k % 3 == 1) : 3); if (!OP(w, C3(d, 7, str(n[k / 3]), k % 3 ? k % 3 + 1 - (k % 3 == 1) : 3, &op), &r)) about("  is", r); peek("  now", n[k / 3]); printf("  attributes %lx\n", GetFileAttributesW(in(n[k / 3]))); } } CloseHandle(h);
    /* 夹子改名撞上夹子、撞上文件；文件改名撞上夹子 */
    for (k = 0; k < 3; k++) { fill(L"one"); CreateDirectoryW(in(L"two"), 0); put(L"two\\old.txt", "old", 3); i = as(open_dir(L"one"), &item); sprintf(w, "folder onto folder %d", k); OP(w, C3(i, 7, str(L"two"), k, &op), NULL); about("  is", i); holds("  one", L"one"); holds("  two", L"two"); clean(in(L"one")); clean(in(L"two")); clean(in(L"two (2)")); }
    for (k = 0; k < 3; k++) { fill(L"one"); put(L"f.txt", "file", 4); i = as(open_dir(L"one"), &item); sprintf(w, "folder onto file %d", k); OP(w, C3(i, 7, str(L"f.txt"), k, &op), NULL); about("  is", i); peek("  file", L"f.txt"); clean(in(L"one")); clean(in(L"f.txt (2)")); clean(in(L"f (2).txt")); }
    for (k = 0; k < 3; k++) { fill(L"one"); put(L"g.txt", "file", 4); i = as(open_file(L"g.txt"), &item); sprintf(w, "file onto folder %d", k); OP(w, C3(i, 7, str(L"one"), k, &op), NULL); about("  is", i); holds("  one", L"one"); clean(in(L"one")); DeleteFileW(in(L"one (2)")); }
    /* 搬到有同名夹子、只读文件的地方 */
    CreateDirectoryW(in(L"to"), 0); fill(L"to\\m.txt"); put(L"to\\n.txt", "old", 3); SetFileAttributesW(in(L"to\\n.txt"), 1);
    for (k = 0; k < 6; k++) { const WCHAR *n = k < 3 ? L"m.txt" : L"n.txt"; put(n, "new", 3); r = open_file(n); sprintf(w, "move onto %s %d", k < 3 ? "a folder" : "a read only file", k % 3); OP(w, ((HRESULT (WINAPI *)(obj *, obj *, HS, int, obj **))r->v[16])(r, as(open_dir(L"to"), &folder), str(n), k % 3, &op), NULL); about("  is", r); peek("  there", k < 3 ? L"to\\m.txt\\in.txt" : L"to\\n.txt"); peek("  here", n); }
}
/* 名字只有空格和点、文件是链接、事务里先清空、夹子里有正在跑的程序：答错了就丢用户的东西 */
static void three(void) { static const WCHAR *n[] = { L"a", L"a\\b", L"a\\b\\x" }; int i; for (i = 0; i < 3; i++) { WCHAR a[60]; WIN32_FIND_DATAW f; HANDLE h; wsprintfW(a, L"%s\\*", n[i]); printf("%s%ls:", i ? "; " : "  ", n[i]); h = FindFirstFileW(in(a), &f); if (h == INVALID_HANDLE_VALUE) { printf(" gone"); continue; } do if (f.cFileName[0] != '.') printf(" %s", show(str(f.cFileName))); while (FindNextFileW(h, &f)); FindClose(h); } printf("\n"); }
static void plant(void) { clean(in(L"a")); CreateDirectoryW(in(L"a"), 0); CreateDirectoryW(in(L"a\\b"), 0); CreateDirectoryW(in(L"a\\b\\x"), 0); put(L"a\\side.txt", "side", 4); put(L"a\\b\\in.txt", "in", 2); put(L"a\\b\\x\\deep.txt", "deep", 4); }
static void kept(const char *what, const WCHAR *n) { DWORD a = GetFileAttributesW(in(n)); if (*n > 126) n++; printf("%s: %ls attributes %lx\n", what, n, a == ~0ul ? a : a & 0x437); }
static HANDLE runs(const WCHAR *exe, const WCHAR *dir) { STARTUPINFOW si = {sizeof si}; PROCESS_INFORMATION pi = {0}; WCHAR line[MAX_PATH + 20]; wsprintfW(line, L"\"%s\" sleep", exe); if (!CreateProcessW(exe, line, 0, 0, 0, 0, 0, dir, &si, &pi)) { printf("not started %lu\n", GetLastError()); return 0; } CloseHandle(pi.hThread); Sleep(700); return pi.hProcess; }
static void blanks(void)
{
    static const WCHAR *bad[] = { L" ", L"   ", L". ", L".. ", L"x\\ ", L"x\\.. ", L"x \\y", L" .", L" x", L"x\\ \\y", L"  .. ", L"q \\ z " }; static const int how[] = { 1, 3, 2, 0 };
    obj *d, *r, *i, *f, *io, *b, *s, *t; int k, m; char w[90]; UINT u; HANDLE h; WCHAR me[MAX_PATH];
    for (k = 0; k < 12; k++) for (m = 0; m < 4; m++)
    {
        plant(); d = as(open_dir(L"a\\b"), &folder); r = NULL; sprintf(w, "folder %s, option %d", show(str(bad[k])), how[m]); if (!OP(w, C3(d, 9, str(bad[k]), how[m], &op), &r)) about("  is", r); three();
        plant(); r = NULL; sprintf(w, "file %s, option %d", show(str(bad[k])), how[m]); if (!OP(w, C3(d, 7, str(bad[k]), how[m], &op), &r)) about("  is", r); three();
    }
    plant(); d = as(open_dir(L"a\\b"), &folder);
    for (k = 0; k < 12; k++) { r = NULL; sprintf(w, "get folder %s", show(str(bad[k]))); if (!OP(w, C2(d, 11, str(bad[k]), &op), &r)) about("  is", r); r = NULL; sprintf(w, "get item %s", show(str(bad[k]))); if (!OP(w, C2(d, 12, str(bad[k]), &op), &r)) about("  is", r); }
    for (k = 0; k < 4; k++) { plant(); i = as(open_dir(L"a\\b\\x"), &item); sprintf(w, "rename a folder to %s", show(str(bad[k]))); OP(w, C3(i, 7, str(bad[k]), 1, &op), NULL); about("  now", i); three(); plant(); f = as(open_file(L"a\\b\\in.txt"), &filei); r = NULL; sprintf(w, "copy as %s", show(str(bad[k]))); if (!OP(w, C4(f, 12, as(open_dir(L"a"), &folder), str(bad[k]), 1, &op), &r)) about("  is", r); three(); }

    io = klass(L"Windows.Storage.FileIO", &fileio); b = klass(L"Windows.Storage.Streams.FileRandomAccessStream", &frs); if (!io || !b) return;
    put(L"real.txt", "old", 3); printf("link %d\n", CreateSymbolicLinkW(in(L"l.txt"), in(L"real.txt"), 2)); kept("made", L"l.txt"); f = as(open_file(L"l.txt"), &filei); if (f) about("  is", f);
    if (f) { OP("write text through a link", C3(io, 8, f, str(L"new"), &op), NULL); kept("  link", L"l.txt"); peek("  real", L"real.txt"); OP("append through a link", C3(io, 10, f, str(L"!"), &op), NULL); kept("  link", L"l.txt"); peek("  real", L"real.txt");
      t = NULL; if (!OP("transacted through a link", C1(f, 9, &op), &t)) { s = NULL; C1(t, 6, &s); op = NULL; hr = C2(as(s, &outstr), 6, buffer("XY", 2, 2), &op); ended("  write", hr, op, 10, &u); OP("  commit", C1(t, 7, &op), NULL); C0(as(t, &closer), 6); kept("  link", L"l.txt"); peek("  real", L"real.txt"); }
      put(L"c.txt", "ccc", 3); OP("copy onto a link", C2(as(open_file(L"c.txt"), &filei), 13, f, &op), NULL); kept("  link", L"l.txt"); peek("  real", L"real.txt"); OP("move onto a link", C2(as(open_file(L"c.txt"), &filei), 17, f, &op), NULL); kept("  link", L"l.txt"); peek("  real", L"real.txt"); }
    for (k = 0; k < 5; k++) { put(L"t.txt", "0123456789", 10); t = NULL; sprintf(w, "transacted by path %d", k); op = NULL; hr = ((HRESULT (WINAPI *)(obj *, HS, int, int, obj **))b->v[9])(b, str(in(k == 2 ? L"n.txt" : L"t.txt")), 0, k, &op); if (ended(w, hr, op, 8, &t)) continue; peek("  open", L"t.txt"); s = NULL; C1(t, 6, &s); where("  stream", s); op = NULL; hr = C2(as(s, &outstr), 6, buffer("XY", 2, 2), &op); ended("  write", hr, op, 10, &u); C0(as(t, &closer), 6); while (REL(s)); peek("  closed, no commit", L"t.txt"); }

    plant(); MoveFileW(in(L"a"), in(L"\xc9")); put(L"\xc9\\ro.txt", "ro", 2); SetFileAttributesW(in(L"\xc9\\ro.txt"), 1); i = as(open_dir(L"\xc9"), &item); OP("other case, not a to z", C3(i, 7, str(L"\xe9"), 1, &op), NULL); about("  now", i); list("  beside"); kept("  inside", L"\xe9\\ro.txt"); kept("  inside", L"\xe9\\b\\in.txt"); clean(in(L"\xe9"));
    for (k = 0; k < 6; k++) { plant(); i = as(k < 3 ? open_dir(L"a\\b") : open_file(L"a\\side.txt"), &item); sprintf(w, "only the case, %s, option %d", k < 3 ? "folder" : "file", k % 3); OP(w, C3(i, 7, str(k < 3 ? L"B" : L"SIDE.txt"), k % 3, &op), NULL); about("  now", i); three(); }
    plant(); CreateDirectoryW(in(L"two"), 0); put(L"two\\old.txt", "old", 3); printf("folder link %d\n", CreateSymbolicLinkW(in(L"la"), in(L"a"), 3)); i = as(open_dir(L"la"), &item); if (i) { OP("rename a linked folder onto a folder", C3(i, 7, str(L"two"), 1, &op), NULL); about("  now", i); kept("  link", L"la"); kept("  target", L"two"); holds("  two", L"two"); three(); } RemoveDirectoryW(in(L"la"));
    plant(); CreateSymbolicLinkW(in(L"la"), in(L"a"), 3); d = as(open_dir(NULL), &folder); r = NULL; if (!OP("replace a linked folder", C3(d, 9, str(L"la"), 1, &op), &r)) about("  is", r); kept("  link", L"la"); three(); RemoveDirectoryW(in(L"la"));
    plant(); SetFileAttributesW(in(L"a"), 2); r = NULL; if (!OP("replace a hidden folder", C3(d, 9, str(L"a"), 1, &op), &r)) about("  is", r); kept("  now", L"a"); three(); SetFileAttributesW(in(L"a"), 16);

    for (k = 0; k < 3; k++) /* the end of the source cannot be read: is the old one still there? */
    {
        static char big[3 << 20]; OVERLAPPED o = {0}; put(L"big.bin", big, sizeof big); put(L"was.bin", "old", 3); if (k == 1) SetFileAttributesW(in(L"was.bin"), 1);
        f = as(open_file(L"big.bin"), &filei); h = CreateFileW(in(L"big.bin"), GENERIC_READ | GENERIC_WRITE, 7, 0, 3, 0, 0); o.Offset = 2 << 20; printf("locked %d\n", LockFileEx(h, LOCKFILE_EXCLUSIVE_LOCK, 0, 100, 0, &o)); r = NULL;
        if (k < 2) OP(k ? "copy over a read only one stops half way" : "copy stops half way", C4(f, 12, as(open_dir(NULL), &folder), str(L"was.bin"), 1, &op), &r); else OP("copy to a new name stops half way", C4(f, 12, as(open_dir(NULL), &folder), str(L"new.bin"), 0, &op), &r);
        peek("  old", L"was.bin"); kept("  old", L"was.bin"); kept("  new", L"new.bin"); CloseHandle(h); SetFileAttributesW(in(L"was.bin"), 128); list("  beside");
    }
    /* the source cannot be opened at all, and somebody has files with the names a half made one could get */
    put(L"was.bin", "old", 3); put(L"was.bin.~tmp", "mine", 4); put(L"new.bin.~tmp", "mine", 4); put(L"big.bin.~tmp", "mine", 4); f = as(open_file(L"big.bin"), &filei); h = CreateFileW(in(L"big.bin"), GENERIC_READ, 0, 0, 3, 0, 0);
    for (k = 0; k < 3; k++) { static const char *z[] = { "copy one that is taken, over another", "copy one that is taken, to a new name", "transacted open of one that is taken" }; r = NULL; if (k < 2) OP(z[k], C4(f, 12, as(open_dir(NULL), &folder), str(k ? L"new.bin" : L"was.bin"), !k, &op), &r); else OP(z[k], C1(f, 9, &op), &r); }
    peek("  old", L"was.bin"); peek("  mine", L"was.bin.~tmp"); peek("  mine", L"new.bin.~tmp"); peek("  mine", L"big.bin.~tmp"); CloseHandle(h);
    r = NULL; OP("copy, not taken", C4(f, 12, as(open_dir(NULL), &folder), str(L"was.bin"), 1, &op), &r); peek("  mine", L"was.bin.~tmp"); list("  beside");
    GetModuleFileNameW(0, me, MAX_PATH); d = as(open_dir(NULL), &folder);
    plant(); CopyFileW(me, in(L"a\\run.exe"), 0); h = runs(in(L"a\\run.exe"), in(L".")); r = NULL; if (!OP("replace a folder with a program running", C3(d, 9, str(L"a"), 1, &op), &r)) about("  is", r); three(); TerminateProcess(h, 0); WaitForSingleObject(h, 5000);
    plant(); h = runs(me, in(L"a\\b")); r = NULL; if (!OP("replace a folder somebody is in", C3(d, 9, str(L"a"), 1, &op), &r)) about("  is", r); three(); TerminateProcess(h, 0); WaitForSingleObject(h, 5000);
    plant(); h = runs(me, in(L"a")); r = NULL; if (!OP("replace a folder somebody is in itself", C3(d, 9, str(L"a"), 1, &op), &r)) about("  is", r); three(); TerminateProcess(h, 0); WaitForSingleObject(h, 5000);
}
static LONG WINAPI fell(EXCEPTION_POINTERS *e)
{
    HMODULE m = NULL; char n[MAX_PATH] = "?"; GetModuleHandleExA(6, e->ExceptionRecord->ExceptionAddress, &m); GetModuleFileNameA(m, n, MAX_PATH);
    printf("fell %08lx in %s+%lx, line %d\n", e->ExceptionRecord->ExceptionCode, strrchr(n, '\\') ? strrchr(n, '\\') + 1 : n, (ULONG)((char *)e->ExceptionRecord->ExceptionAddress - (char *)m), at_line); ExitProcess(3);
}

int main(int c, char **v)
{
    static const struct { const char *n; void (*f)(void); } t[] = { {"path", path}, {"item", items}, {"make", make}, {"open", opens}, {"move", moves}, {"text", texts}, {"async", asyncs}, {"power", powers}, {"bin", bins}, {"more", mores}, {"spots", spots}, {"swap", swaps}, {"blank", blanks} };
    HMODULE m = LoadLibraryA("combase.dll"); WCHAR q[MAX_PATH]; int i; if (c > 1 && !strcmp(v[1], "sleep")) { Sleep(20000); return 0; } setvbuf(stdout, NULL, _IONBF, 0); SetUnhandledExceptionFilter(fell);
    factory = (void *)GetProcAddress(m, "RoGetActivationFactory"); mk = (void *)GetProcAddress(m, "WindowsCreateString"); raw = (void *)GetProcAddress(m, "WindowsGetStringRawBuffer"); drop = (void *)GetProcAddress(m, "WindowsDeleteString"); CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (c > 1 && strchr(v[1], '2')) { lstrcpyW(q, L"C:\\"); *strchr(v[1], '2') = 0; } else { GetTempPathW(MAX_PATH, q); GetLongPathNameW(q, q, MAX_PATH); } wsprintfW(root, L"%sksto%lu", q, GetCurrentProcessId()); CreateDirectoryW(root, 0); /* 带 2 的在 C 盘根下另建一个夹子 */
    if (c > 1) for (i = 0; i < 13; i++) if (!strcmp(v[1], t[i].n)) { if (i != 7) { F = klass(L"Windows.Storage.StorageFile", &files); D = klass(L"Windows.Storage.StorageFolder", &folders); } if (i == 7 || (F && D)) t[i].f(); }
    clean(root); printf("done\n"); return 0;
}
