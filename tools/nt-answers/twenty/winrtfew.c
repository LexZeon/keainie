/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* 每个 XAML 程序一开就问的几个系统类：界面设置、程序语言、网址。参数 ui、lang、uri、more 各一份。
 * 出处：微软文档 Windows.UI.ViewManagement.UISettings、Windows.Globalization.ApplicationLanguages、Windows.Foundation.Uri。 */
#include <stdio.h>
#include <wchar.h>
#include <windows.h>
#include <roapi.h>
#include <winstring.h>

typedef void *method;
typedef struct { method *f; } object;
/* 参数都当成和指针一样宽的，注册的号（8 个字节）在 32 位上拆成两个 */
#define N(_0, _1, _2, _3, _4, _5, n, ...) n
#define CALL(...) N(__VA_ARGS__, C5, C4, C3, C2, C1, C0)(__VA_ARGS__)
#define A(x) ((UINT_PTR)(x))
#define C1(o, n) (((HRESULT (WINAPI *)(object *))(o)->f[n])(o))
#define C2(o, n, a) (((HRESULT (WINAPI *)(object *, UINT_PTR))(o)->f[n])(o, A(a)))
#define C3(o, n, a, b) (((HRESULT (WINAPI *)(object *, UINT_PTR, UINT_PTR))(o)->f[n])(o, A(a), A(b)))
#define C4(o, n, a, b, c) (((HRESULT (WINAPI *)(object *, UINT_PTR, UINT_PTR, UINT_PTR))(o)->f[n])(o, A(a), A(b), A(c)))
#define C5(o, n, a, b, c, d) (((HRESULT (WINAPI *)(object *, UINT_PTR, UINT_PTR, UINT_PTR, UINT_PTR))(o)->f[n])(o, A(a), A(b), A(c), A(d)))
#ifdef _WIN64
#define TAKE(o, n, cookie) CALL(o, n, cookie)
#else
#define TAKE(o, n, cookie) CALL(o, n, cookie, (cookie) >> 32)
#endif
static const GUID ui1 = {0x85361600,0x1c63,0x4627,{0xbc,0xb1,0x3a,0x89,0xe0,0xbc,0x9c,0x55}}, ui2 = {0xbad82401,0x2721,0x44f9,{0xbb,0x91,0x2b,0xb2,0x28,0xbe,0x44,0x2f}},
    ui3 = {0x03021be4,0x5254,0x4781,{0x81,0x94,0x51,0x68,0xf7,0xd0,0x6d,0x7b}}, ui4 = {0x52bb3002,0x919b,0x4d6b,{0x9b,0x78,0x8d,0xd6,0x6f,0xf4,0xb9,0x3b}},
    ui5 = {0x5349d588,0x0cb5,0x5f05,{0xbd,0x34,0x70,0x6b,0x32,0x31,0xf0,0xbd}}, ui6 = {0xaef19bd7,0xfe31,0x5a04,{0xad,0xa4,0x46,0x9a,0xae,0xc6,0xdf,0xa9}},
    langs = {0x75b40847,0x0a4c,0x4a92,{0x95,0x65,0xfd,0x63,0xc9,0x5f,0x7a,0xed}},
    urimake = {0x44a9796f,0x723e,0x4fdf,{0xa2,0x18,0x03,0x3e,0x75,0xb0,0xc0,0x84}}, uriesc = {0xc1d432ba,0xc824,0x4452,{0xa7,0xfd,0x51,0x2b,0xc3,0xbb,0xe9,0xa1}},
    uri2 = {0x758d9661,0x221c,0x480f,{0xa3,0x39,0x50,0x65,0x66,0x73,0xf4,0x6f}}, tostring = {0x96369f54,0x8eb6,0x48f0,{0xab,0xce,0xc1,0xb2,0x11,0xe6,0x27,0xc3}},
    agile = {0x94ea2b94,0xe9cc,0x49e0,{0xc0,0xff,0xee,0x64,0xca,0x8f,0x5b,0x90}}, weak = {0x00000038,0,0,{0xc0,0,0,0,0,0,0,0x46}};

static HSTRING text(const WCHAR *w) { HSTRING s = NULL; WindowsCreateString(w, wcslen(w), &s); return s; }
static void say(const char *n, HRESULT hr, HSTRING s)
{
    const WCHAR *w = WindowsGetStringRawBuffer(s, NULL);
    printf("  %s %08lx ", n, (unsigned long)hr);
    if (!s) printf("null");
    else { putchar('"'); for (; *w; w++) if (*w > 31 && *w < 127 && *w != '@') putchar(*w); else printf("\\u%04x", *w); putchar('"'); }
    printf("\n"); WindowsDeleteString(s);
}
static void about(object *o)
{
    ULONG n = 0, i; IID *ids = NULL; HSTRING s = NULL; int trust = 77; HRESULT hr = CALL(o, 3, &n, &ids); object *x;
    printf("  ids %08lx %lu\n", (unsigned long)hr, n);
    for (i = 0; i < n; i++) { WCHAR g[40]; StringFromGUID2(&ids[i], g, 40); printf("    %ls\n", g); }
    CoTaskMemFree(ids); hr = CALL(o, 4, &s); say("name", hr, s); hr = CALL(o, 5, &trust); printf("  trust %08lx %d\n", (unsigned long)hr, trust);
    x = NULL; hr = CALL(o, 0, &agile, &x); printf("  agile %08lx\n", (unsigned long)hr); if (x) CALL(x, 2);
    x = NULL; hr = CALL(o, 0, &weak, &x); printf("  weak %08lx\n", (unsigned long)hr); if (x) CALL(x, 2);
}
static object *factory(const WCHAR *name, const GUID *iid) { HSTRING s = text(name); object *o = NULL; HRESULT hr = RoGetActivationFactory(s, iid, (void **)&o); if (FAILED(hr)) printf("factory %ls %08lx\n", name, (unsigned long)hr); WindowsDeleteString(s); return o; }

static const char *const sizes[] = {"cursor","scroll bar","scroll arrow","scroll thumb"}, *const numbers[] = {"message seconds","animations","caret browsing","caret blink","caret width","double click","hover"};
static void settings(object *o, object *two, object *four, object *five)
{
    int i, v = 77; float z[2]; HRESULT hr = CALL(o, 6, &v); double d = 0;
    printf("  hand %08lx %d\n", (unsigned long)hr, v);
    for (i = 0; i < 4; i++) { z[0] = z[1] = -1; hr = CALL(o, 7 + i, z); printf("  %s %08lx %g x %g\n", sizes[i], (unsigned long)hr, z[0], z[1]); }
    for (i = 0; i < 7; i++) { v = 0x77777777; hr = CALL(o, 11 + i, &v); if (i == 1 || i == 2) v &= 0xff; printf("  %s %08lx %d\n", numbers[i], (unsigned long)hr, v); }
    hr = CALL(two, 6, &d); printf("  text scale %08lx %g\n", (unsigned long)hr, d);
    v = 0; hr = CALL(four, 6, &v); printf("  effects %08lx %d\n", (unsigned long)hr, v & 0xff);
    v = 0; hr = CALL(five, 6, &v); printf("  hide scroll bars %08lx %d\n", (unsigned long)hr, v & 0xff);
}
/* 回调只认 IUnknown、IAgileObject 和它自己的几个接口号：对什么都答「有」会把真机弄崩 */
static const GUID known[] = {{0,0,0,{0xc0,0,0,0,0,0,0,0x46}}, {0x94ea2b94,0xe9cc,0x49e0,{0xc0,0xff,0xee,0x64,0xca,0x8f,0x5b,0x90}}, {0x2dbdba9d,0x20da,0x519d,{0x90,0x78,0x09,0xf8,0x35,0xbc,0x5b,0xc7}}, {0xdeff0f90,0x59e1,0x5859,{0xa2,0x45,0x3d,0x27,0x50,0x81,0xc2,0xad}}, {0x808aef30,0x2660,0x51b0,{0x9c,0x11,0xf7,0x5d,0xd4,0x20,0x06,0xb4}}, {0xec807b08,0x1ac6,0x5b37,{0x9a,0xf7,0x1a,0xaf,0x1c,0x93,0x57,0x7e}}};
struct handler { method *f; LONG called; DWORD thread; int who, has; WCHAR name[96]; };
static HRESULT WINAPI h_qi(object *o, const GUID *g, void **out) { unsigned i; for (i = 0; i < ARRAYSIZE(known); i++) if (!memcmp(g, &known[i], 16)) { *out = o; return S_OK; } *out = NULL; return E_NOINTERFACE; }
static ULONG WINAPI h_ref(object *o) { (void)o; return 2; }
static HRESULT WINAPI h_call(object *o, object *who, object *args)
{
    struct handler *h = (void *)o; HSTRING s = NULL;
    h->who = who != NULL; h->has = args != NULL; h->thread = GetCurrentThreadId();
    if (args && !CALL(args, 4, &s)) { lstrcpynW(h->name, WindowsGetStringRawBuffer(s, NULL), 96); WindowsDeleteString(s); }
    InterlockedIncrement(&h->called); return S_OK;
}
static void settle(void) { DWORD end = GetTickCount() + 700; MSG m; while ((int)(end - GetTickCount()) > 0) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); } }
static void put(const WCHAR *key, const WCHAR *name, DWORD v) { HKEY k; if (RegCreateKeyExW(HKEY_CURRENT_USER, key, 0, NULL, 0, KEY_SET_VALUE, NULL, &k, NULL)) return; RegSetValueExW(k, name, 0, REG_DWORD, (BYTE *)&v, 4); RegCloseKey(k); }
static void ui(void)
{
    static method vt[] = {(method)h_qi, (method)h_ref, (method)h_ref, (method)h_call}; static struct handler h[8]; static const char *const kinds[8] = {"","","text","colours","effects","scroll bars","animations","message"}; LONGLONG kept[8] = {0};
    HSTRING s = text(L"Windows.UI.ViewManagement.UISettings"); object *i = NULL, *o[7] = {0}; const GUID *g[] = {NULL,&ui1,&ui2,&ui3,&ui4,&ui5,&ui6}; int k, i6; UINT v; BOOL b; LONGLONG cookie;
    HRESULT hr = RoActivateInstance(s, (IInspectable **)&i);
    printf("made %08lx\n", (unsigned long)hr); if (!i) return;
    about(i);
    for (k = 1; k < 7; k++) { hr = CALL(i, 0, g[k], &o[k]); printf("  settings %d %08lx\n", k, (unsigned long)hr); }
    if (!o[1] || !o[2] || !o[4] || !o[5]) return;
    settings(o[1], o[2], o[4], o[5]);
    printf("  asked of the old way: cursor %d x %d, bar %d x %d, arrow %d x %d, thumb %d x %d, blink %u, double %u\n", GetSystemMetrics(SM_CXCURSOR), GetSystemMetrics(SM_CYCURSOR), GetSystemMetrics(SM_CXVSCROLL), GetSystemMetrics(SM_CYHSCROLL),
        GetSystemMetrics(SM_CXHSCROLL), GetSystemMetrics(SM_CYVSCROLL), GetSystemMetrics(SM_CXHTHUMB), GetSystemMetrics(SM_CYVTHUMB), GetCaretBlinkTime(), GetDoubleClickTime());
    v = 0; SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, &v, 0); printf("  message %u", v); b = 7; SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &b, 0); printf(", area animation %d", b);
    { ANIMATIONINFO a = { sizeof a, 7 }; SystemParametersInfoW(SPI_GETANIMATION, sizeof a, &a, 0); printf(", window animation %d", a.iMinAnimate); } b = 7; SystemParametersInfoW(SPI_GETUIEFFECTS, 0, &b, 0); printf(", effects %d", b);
    v = 0; SystemParametersInfoW(SPI_GETCARETWIDTH, 0, &v, 0); printf(", caret %u", v); b = 7; SystemParametersInfoW(SPI_GETCARETBROWSING, 0, &b, 0); printf(", browsing %d", b); v = 0; SystemParametersInfoW(SPI_GETMOUSEHOVERTIME, 0, &v, 0); printf(", hover %u\n", v);
    for (k = 0; k < 31; k++) { union { DWORD all; BYTE b[4]; } c = {0xdeadbeef}; hr = CALL(o[1], 18, k, &c); printf("  element %d %08lx %02x %02x %02x %02x, system %06lx\n", k, (unsigned long)hr, c.b[0], c.b[1], c.b[2], c.b[3], k < 31 ? (unsigned long)GetSysColor(k) : 0); }
    for (k = 1000; k < 1016; k++) { union { DWORD all; BYTE b[4]; } c = {0xdeadbeef}; hr = CALL(o[1], 18, k, &c); printf("  element %d %08lx %02x %02x %02x %02x\n", k, (unsigned long)hr, c.b[0], c.b[1], c.b[2], c.b[3]); }
    printf("after a change\n");
    SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, (void *)FALSE, 0); SystemParametersInfoW(SPI_SETMESSAGEDURATION, 0, (void *)9, 0); SystemParametersInfoW(SPI_SETMOUSEHOVERTIME, 555, NULL, 0); SystemParametersInfoW(SPI_SETCARETWIDTH, 0, (void *)3, 0); SetDoubleClickTime(321); SetCaretBlinkTime(432);
    settings(o[1], o[2], o[4], o[5]);
    { ANIMATIONINFO a = { sizeof a, 0 }; SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, (void *)TRUE, 0); SystemParametersInfoW(SPI_SETANIMATION, sizeof a, &a, 0); k = 77; CALL(o[1], 12, &k); printf("  only window animation off: %d\n", k & 0xff); }
    SystemParametersInfoW(SPI_SETUIEFFECTS, 0, (void *)FALSE, 0); k = 77; CALL(o[1], 12, &k); printf("  effects off: %d\n", k & 0xff);
    SystemParametersInfoW(SPI_SETUIEFFECTS, 0, (void *)TRUE, 0);
    for (k = 2; k < 8; k++)
    {
        object *e = o[k < 7 ? k : 6]; int at = k == 6 ? 6 : k == 7 ? 8 : 7; if (!e) continue;
        h[k].f = vt; cookie = 77; hr = CALL(e, at, &h[k], &cookie); printf("  add %s %08lx %d\n", kinds[k], (unsigned long)hr, cookie != 0 && cookie != 77);
        hr = TAKE(e, at + 1, cookie); printf("  remove %08lx\n", (unsigned long)hr); hr = TAKE(e, at + 1, cookie); printf("  again %08lx\n", (unsigned long)hr);
        cookie = 77; hr = CALL(e, at, NULL, &cookie); printf("  add nothing %08lx\n", (unsigned long)hr); CALL(e, at, &h[k], &kept[k]);
    }
    for (i6 = 0; i6 < 6; i6++)
    {
        static const char *const what[] = {"animations off","message 12","transparency off","scroll bars shown","text 150","light and dark"}; DWORD light = 1, size = 4;
        for (k = 0; k < 8; k++) { h[k].called = 0; h[k].name[0] = 0; }
        if (i6 == 0) SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, (void *)FALSE, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
        if (i6 == 1) SystemParametersInfoW(SPI_SETMESSAGEDURATION, 0, (void *)12, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
        if (i6 == 2) put(L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", L"EnableTransparency", 0);
        if (i6 == 3) put(L"Control Panel\\Accessibility", L"DynamicScrollbars", 0);
        if (i6 == 4) put(L"Software\\Microsoft\\Accessibility", L"TextScaleFactor", 150);
        if (i6 == 5) { RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", L"AppsUseLightTheme", RRF_RT_REG_DWORD, NULL, &light, &size); put(L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", L"AppsUseLightTheme", !light); }
        settle(); printf("%s:", what[i6]); for (k = 2; k < 8; k++) if (h[k].called) printf(" %s (sender %d, args %d %ls, same thread %d)", kinds[k], h[k].who, h[k].has, h[k].name, h[k].thread == GetCurrentThreadId());
        { double d = 0; int a1 = 0, a2 = 0, a3 = 0, a4 = 0; CALL(o[1], 12, &a1); CALL(o[1], 11, &a2); CALL(o[2], 6, &d); CALL(o[4], 6, &a3); CALL(o[5], 6, &a4); printf("\n  now %d %d %g %d %d\n", a1 & 0xff, a2, d, a3 & 0xff, a4 & 0xff); }
    }
}
static void list(const char *n, HRESULT hr, object *v)
{
    UINT c = 0, i; printf("  %s %08lx %d\n", n, (unsigned long)hr, v != NULL); if (!v || FAILED(hr)) return;
    CALL(v, 7, &c); printf("  size %u\n", c); for (i = 0; i < c && i < 8; i++) { HSTRING s = NULL; hr = CALL(v, 6, i, &s); say("one", hr, s); }
    { HSTRING s = NULL; hr = CALL(v, 6, c, &s); say("past", hr, s); s = NULL; CALL(v, 6, 0, &s); { UINT at = 77; char found = 7; hr = CALL(v, 8, s, &at, &found); printf("  index of the first %08lx %u %d\n", (unsigned long)hr, at, found); } WindowsDeleteString(s); s = text(L"xx-YY"); { UINT at = 77; char found = 7; hr = CALL(v, 8, s, &at, &found); printf("  index of none %08lx %u %d\n", (unsigned long)hr, at, found); } WindowsDeleteString(s); }
    { HSTRING got[4] = {0}; UINT n2 = 77; hr = CALL(v, 9, 0, 4, got, &n2); printf("  many %08lx %u\n", (unsigned long)hr, n2); hr = CALL(v, 9, c + 1, 4, got, &n2); printf("  many past %08lx %u\n", (unsigned long)hr, n2); }
    about(v); CALL(v, 2);
}
static void lang(void)
{
    object *o = factory(L"Windows.Globalization.ApplicationLanguages", &langs), *v = NULL; HSTRING s = NULL; HRESULT hr; if (!o) return;
    hr = CALL(o, 6, &s); say("override", hr, s); hr = CALL(o, 8, &v); list("languages", hr, v); v = NULL; hr = CALL(o, 9, &v); list("manifest", hr, v);
    s = text(L"fr-FR"); hr = CALL(o, 7, s); printf("  put fr-FR %08lx\n", (unsigned long)hr); s = NULL; hr = CALL(o, 6, &s); say("override", hr, s); v = NULL; hr = CALL(o, 8, &v); list("languages", hr, v);
    s = text(L"no such thing"); hr = CALL(o, 7, s); printf("  put rubbish %08lx\n", (unsigned long)hr); s = NULL; hr = CALL(o, 6, &s); say("override", hr, s); hr = CALL(o, 7, NULL); printf("  put nothing %08lx\n", (unsigned long)hr); s = NULL; hr = CALL(o, 6, &s); say("override", hr, s);
}
static const char *const parts[] = {"absolute","display","domain","extension","fragment","host","password","path","query",NULL,"raw","scheme","user"};
static void one(object *u)
{
    int i; HSTRING s; HRESULT hr; object *x = NULL; int v = 0x77777777;
    for (i = 0; i < 13; i++) if (parts[i]) { s = NULL; hr = CALL(u, 6 + i, &s); say(parts[i], hr, s); }
    hr = CALL(u, 19, &v); printf("  port %08lx %d\n", (unsigned long)hr, v); v = 0; hr = CALL(u, 20, &v); printf("  suspicious %08lx %d\n", (unsigned long)hr, v & 0xff);
    hr = CALL(u, 0, &uri2, &x); if (x) { s = NULL; hr = CALL(x, 6, &s); say("canonical", hr, s); s = NULL; hr = CALL(x, 7, &s); say("iri", hr, s); CALL(x, 2); } else printf("  second %08lx\n", (unsigned long)hr);
    x = NULL; hr = CALL(u, 0, &tostring, &x); if (x) { s = NULL; hr = CALL(x, 6, &s); say("string", hr, s); CALL(x, 2); } else printf("  tostring %08lx\n", (unsigned long)hr);
}
static const WCHAR *const uris[] = {L"http://www.example.com/", L"http://www.example.com", L"HTTP://User:Pass@WWW.Example.COM:8080/a/b/../c%20d/file.name.TXT?x=1&y=a+b#Frag%20ment", L"https://example.co.uk:443/a b/\x4e2d\x6587?q=\x4e2d#\x4e2d",
    L"ms-appx:///Microsoft.UI.Xaml/Themes/generic.xaml", L"ms-appx:///Views/MainWindow.xaml", L"ms-appx://app/Assets/a%20b.png", L"ms-appdata:///local/x.png", L"ms-resource:///Files/a", L"file:///C:/Dir/a b.txt", L"file://server/share/x.txt", L"C:\\Dir\\a b.txt", L"\\\\server\\share\\x.txt",
    L"mailto:someone@example.com", L"about:blank", L"javascript:alert(1)", L"data:text/plain,hello", L"urn:isbn:123", L"ftp://ftp.example.com/a.zip", L"http://[::1]:80/x", L"http://127.0.0.1/x", L"http://\x4f8b\x5b50.\x6d4b\x8bd5/", L"http://xn--fsqu00a.xn--0zwm56d/", L"http://localhost/a.b/c", L"http://a/b/./c/../d//e", L"ms-settings:display", L"custom://Host/Path/x", L"custom:/a/b.c",
    L"http://example.com/%7Euser/%zz", L"http://example.com?x", L"http://example.com#y", L"http://a.b.example.com.cn/", L"x:y", L"http://example.com:99999/", L"http:///nohost", L"http://", L"relative/path", L"/rooted", L"", L" http://example.com/ ", L"http://exa mple.com/", L"http://user@example.com/"};
static const WCHAR *const pairs[][2] = {{L"http://example.com/a/b/c?x#y", L"d"}, {L"http://example.com/a/b/c", L"../d/e.txt"}, {L"http://example.com/a/b/", L"/root"}, {L"http://example.com/a", L"?q=1"}, {L"http://example.com/a", L"#f"}, {L"http://example.com/a", L"//other.org/x"}, {L"http://example.com/a", L"https://new.org/"}, {L"http://example.com/a", L""},
    {L"ms-appx:///Views/Main.xaml", L"Assets/logo.png"}, {L"ms-appx:///Views/Main.xaml", L"/Assets/logo.png"}, {L"ms-appx:///", L"Themes/generic.xaml"}, {L"file:///C:/Dir/x.txt", L"y z.txt"}, {L"relative", L"x"}, {L"http://example.com", L"x y"}};
static void uri(void)
{
    object *f = factory(L"Windows.Foundation.Uri", &urimake), *u; unsigned i; HRESULT hr; if (!f) return;
    for (i = 0; i < ARRAYSIZE(uris); i++) { HSTRING s = text(uris[i]); u = NULL; printf("uri %u\n", i); hr = CALL(f, 6, s, &u); printf("  %08lx %d\n", (unsigned long)hr, u != NULL); if (u) { if (!i) about(u); one(u); CALL(u, 2); } WindowsDeleteString(s); }
}
static void more(void)
{
    object *f = factory(L"Windows.Foundation.Uri", &urimake), *e = factory(L"Windows.Foundation.Uri", &uriesc), *u, *b, *c; unsigned i, k; HRESULT hr; HSTRING s, r; char same;
    static const WCHAR *const esc[] = {L"a b/c?d=e&f#g", L"\x4e2d\x6587", L"%41%zz%20", L"A-Z_a.z~0!*'()", L"", L"%e4%b8%ad", L"a+b", L"\xd83d\xde00", L"\xd800"}; static const unsigned like[][2] = {{0,1},{0,2},{7,7},{1,0},{19,20},{21,22}};
    if (!f) return;
    for (i = 0; i < ARRAYSIZE(pairs); i++)
    {
        s = text(pairs[i][0]); r = text(pairs[i][1]); u = b = c = NULL; printf("pair %u\n", i); hr = CALL(f, 7, s, r, &u); printf("  %08lx %d\n", (unsigned long)hr, u != NULL); if (u) one(u);
        CALL(f, 6, s, &b); if (b) { hr = CALL(b, 22, r, &c); printf("  combined %08lx %d\n", (unsigned long)hr, c != NULL); if (c) { HSTRING a = NULL; hr = CALL(c, 6, &a); say("absolute", hr, a); if (u) { same = 7; hr = CALL(c, 21, u, &same); printf("  same %08lx %d\n", (unsigned long)hr, same); } CALL(c, 2); } CALL(b, 2); } if (u) CALL(u, 2);
    }
    for (i = 0; i < ARRAYSIZE(like); i++) { s = text(uris[like[i][0]]); r = text(uris[like[i][1]]); b = c = NULL; CALL(f, 6, s, &b); CALL(f, 6, r, &c); same = 7; hr = b && c ? CALL(b, 21, c, &same) : E_FAIL; printf("equal %u %u %08lx %d\n", like[i][0], like[i][1], (unsigned long)hr, same); if (b) { same = 7; hr = CALL(b, 21, NULL, &same); printf("  to nothing %08lx %d\n", (unsigned long)hr, same); } }
    if (e) for (i = 0; i < ARRAYSIZE(esc); i++) for (k = 0; k < 2; k++) { s = text(esc[i]); r = NULL; hr = CALL(e, 6 + k, s, &r); printf("escape %u", i); say(k ? "to" : "from", hr, r); }
    { object *q = NULL; s = text(uris[2]); u = NULL; CALL(f, 6, s, &u); hr = u ? CALL(u, 15, &q) : E_FAIL; printf("query %08lx %d\n", (unsigned long)hr, q != NULL); if (q) { about(q); r = text(L"y"); s = NULL; hr = CALL(q, 6, r, &s); say("y", hr, s); r = text(L"none"); s = NULL; hr = CALL(q, 6, r, &s); say("none", hr, s); } }
    {
        static const GUID make = {0x5b8c6b3d,0x24ae,0x41b5,{0xa1,0xbf,0xf0,0xc3,0xd5,0x44,0x84,0x5b}}, all = {0xb1f00d3b,0x1f06,0x5117,{0x93,0xea,0x2a,0x0d,0x79,0x11,0x67,0x01}};
        static const WCHAR *const q[] = {L"?a=1&b=2", L"a=1&b=2", L"?x", L"?a=", L"?=b", L"?a&b", L"?a=1&a=2&A=3", L"?%41=%zz%20+", L"?a=b=c", L"?&&a=1&", L"?a=1;b=2", L"", L"?", L"??a=1", L"?a=%E4%B8%AD", L"&"};
        object *m = factory(L"Windows.Foundation.WwwFormUrlDecoder", &make), *d, *v, *one1;
        if (m) for (i = 0; i < ARRAYSIZE(q); i++)
        {
            UINT n = 77; s = text(q[i]); d = v = NULL; hr = CALL(m, 6, s, &d); printf("decode %u %08lx %d\n", i, (unsigned long)hr, d != NULL); if (!d) continue;
            r = text(L"a"); s = NULL; hr = CALL(d, 6, r, &s); say("a", hr, s); hr = CALL(d, 0, &all, &v); if (!v) { printf("  view %08lx\n", (unsigned long)hr); continue; }
            hr = CALL(v, 7, &n); printf("  size %08lx %u\n", (unsigned long)hr, n);
            for (k = 0; k < n && k < 5; k++) { one1 = NULL; hr = CALL(v, 6, k, &one1); if (!one1) { printf("  entry %08lx\n", (unsigned long)hr); continue; } s = NULL; hr = CALL(one1, 6, &s); say("name", hr, s); s = NULL; hr = CALL(one1, 7, &s); say("value", hr, s); if (!i && !k) about(one1); CALL(one1, 2); }
            one1 = NULL; hr = CALL(v, 6, n, &one1); printf("  past %08lx\n", (unsigned long)hr); if (!i) about(v); CALL(d, 2);
        }
    }
    { object *q = NULL; s = text(L"http://example.com/"); u = NULL; CALL(f, 6, s, &u); hr = u ? CALL(u, 15, &q) : E_FAIL; printf("no query %08lx %d\n", (unsigned long)hr, q != NULL); }
}
int main(int c, char **v)
{
    setvbuf(stdout, NULL, _IONBF, 0); RoInitialize(RO_INIT_MULTITHREADED); if (c < 2) return 1;
    if (!strcmp(v[1], "ui")) ui(); else if (!strcmp(v[1], "lang")) lang(); else if (!strcmp(v[1], "uri")) uri(); else more();
    printf("done\n"); return 0;
}
