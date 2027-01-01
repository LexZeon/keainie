/* where：系统图标在哪个库、第几号。只记号和对不对得上，不记图
 * stock 系统自带图标；reg 登记表里指着系统库的图标；info 问一个文件的图标，各种标志；user user32 那几张 */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initguid.h>
#include <shellapi.h>
#include <shlobj.h>
#include <commctrl.h>
#include <commoncontrols.h>
#include <shlwapi.h>
static unsigned hash(HICON h)
{
    int size = 32, i; BITMAPINFO bi = {{sizeof(bi.bmiHeader), 32, -32, 1, 32}}; UINT32 *b; HDC d; HBITMAP m; HGDIOBJ o; unsigned v = 2166136261u; if (!h) return 0; d = CreateCompatibleDC(0); m = CreateDIBSection(d, &bi, 0, (void **)&b, 0, 0); o = SelectObject(d, m); for (i = 0; i < size * size; i++) b[i] = 0x808080; DrawIconEx(d, 0, 0, h, size, size, 0, 0, DI_NORMAL); GdiFlush(); for (i = 0; i < size * size; i++) v = (v ^ (b[i] & 0xffffff)) * 16777619u; SelectObject(d, o); DeleteObject(m); DeleteDC(d); return v ? v : 1;
}
static const WCHAR *leaf(const WCHAR *p) { const WCHAR *s = wcsrchr(p, '\\'); return s ? s + 1 : p; }
static unsigned sums[2][700]; static int ids[2][700], n[2];
static BOOL CALLBACK each(HMODULE m, LPCWSTR t, LPWSTR r, LONG_PTR l) { if (IS_INTRESOURCE(r) && n[l] < 700) ids[l][n[l]++] = (int)(UINT_PTR)r; return 1; }
static void learn(void)
{
    static const WCHAR *const f[] = {L"imageres.dll", L"shell32.dll"}; int k, i; for (k = 0; k < 2; k++) { HMODULE m = LoadLibraryExW(f[k], 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE); if (!m) continue; EnumResourceNamesW(m, MAKEINTRESOURCEW(14), each, k); for (i = 0; i < n[k]; i++) { HICON h = 0; UINT x; PrivateExtractIconsW(f[k], -ids[k][i], 32, 32, &h, &x, 1, 0); sums[k][i] = hash(h); DestroyIcon(h); } }
}
/* 图的样子和号在表里排第几各机器不同，不打 */
static const char *who(unsigned v) { return v ? "*" : "none"; } static const char *whose(unsigned v) { static char t[4][40]; static int c; char *s = t[c++ & 3]; int k, i; if (!v) return "none"; for (k = 0; k < 2; k++) for (i = 0; i < n[k]; i++) if (sums[k][i] == v) { sprintf(s, "%c%d", k ? 's' : 'i', ids[k][i]); return s; } return "other"; }
static unsigned at(int i) { IImageList *l; HICON h = 0; unsigned v; if (SHGetImageList(SHIL_LARGE, &IID_IImageList, (void **)&l)) return 0; IImageList_GetIcon(l, i, ILD_TRANSPARENT, &h); v = hash(h); DestroyIcon(h); return v; }
static void stock(void)
{
    int i; for (i = 0; i < 182; i++) { SHSTOCKICONINFO s = {sizeof(s)}; HRESULT r = SHGetStockIconInfo(i, SHGSI_ICONLOCATION, &s); if (r) printf("%d: %lx\n", i, r); else printf("%d: %ls %d\n", i, leaf(s.szPath), s.iIcon); }
}
static int system_icon(const WCHAR *v) { static const WCHAR *const d[] = {L"imageres.dll", L"shell32.dll", L"user32.dll", L"ddores.dll", L"moricons.dll", L"pifmgr.dll", L"setupapi.dll", L"explorer.exe", L"netshell.dll", L"wmploc.dll", L"comres.dll"}; int i; for (i = 0; i < 11; i++) if (StrStrIW(v, d[i])) return 1; return 0; }
static void reg(void)
{
    WCHAR k[300], p[400], v[600]; DWORD i, c; for (i = 0; c = 300, !RegEnumKeyExW(HKEY_CLASSES_ROOT, i, k, &c, 0, 0, 0, 0); i++) { swprintf(p, 400, L"%ls\\DefaultIcon", k); c = sizeof(v); if (!RegGetValueW(HKEY_CLASSES_ROOT, p, 0, RRF_RT_ANY | RRF_NOEXPAND, 0, v, &c) && system_icon(v)) printf("%ls = %ls\n", k, leaf(v)); }
}
static void clsid(void)
{
    WCHAR k[300], p[400], v[600], w[300]; DWORD i, c; HKEY h; RegOpenKeyExW(HKEY_CLASSES_ROOT, L"CLSID", 0, KEY_READ, &h); for (i = 0; c = 300, !RegEnumKeyExW(h, i, k, &c, 0, 0, 0, 0); i++) { swprintf(p, 400, L"%ls\\DefaultIcon", k); c = sizeof(v); if (!RegGetValueW(h, p, 0, RRF_RT_ANY | RRF_NOEXPAND, 0, v, &c) && system_icon(v)) { c = sizeof(w); w[0] = 0; RegGetValueW(h, k, 0, RRF_RT_ANY, 0, w, &c); printf("%ls %ls = %ls\n", k, w, leaf(v)); } }
}
static void folders(void)
{
    WCHAR k[300], v[600], w[300]; DWORD i, c; HKEY h; RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FolderDescriptions", 0, KEY_READ, &h); for (i = 0; c = 300, !RegEnumKeyExW(h, i, k, &c, 0, 0, 0, 0); i++) { c = sizeof(v); if (!RegGetValueW(h, k, L"Icon", RRF_RT_ANY | RRF_NOEXPAND, 0, v, &c)) { c = sizeof(w); w[0] = 0; RegGetValueW(h, k, L"Name", RRF_RT_ANY, 0, w, &c); printf("%ls %ls = %ls\n", k, w, leaf(v)); } }
}
static WCHAR dir[300];
static void touch(const WCHAR *w) { WCHAR p[400]; swprintf(p, 400, L"%ls\\%ls", dir, w); CloseHandle(CreateFileW(p, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0)); }
static void info(int pidl)
{
    static const struct { const char *w; UINT f; } fl[] = {{"sys", SHGFI_SYSICONINDEX}, {"sys small", SHGFI_SYSICONINDEX | SHGFI_SMALLICON}, {"sys open", SHGFI_SYSICONINDEX | SHGFI_OPENICON}, {"sys link", SHGFI_SYSICONINDEX | SHGFI_LINKOVERLAY}, {"sys over", SHGFI_SYSICONINDEX | SHGFI_OVERLAYINDEX}, {"sys add", SHGFI_SYSICONINDEX | SHGFI_ADDOVERLAYS}, {"icon", SHGFI_ICON}, {"icon small", SHGFI_ICON | SHGFI_SMALLICON}, {"icon over", SHGFI_ICON | SHGFI_OVERLAYINDEX}, {"icon small over", SHGFI_ICON | SHGFI_SMALLICON | SHGFI_OVERLAYINDEX}, {"icon add", SHGFI_ICON | SHGFI_ADDOVERLAYS}, {"icon add over", SHGFI_ICON | SHGFI_ADDOVERLAYS | SHGFI_OVERLAYINDEX}, {"icon link", SHGFI_ICON | SHGFI_LINKOVERLAY}, {"icon link over", SHGFI_ICON | SHGFI_LINKOVERLAY | SHGFI_OVERLAYINDEX}, {"icon open", SHGFI_ICON | SHGFI_OPENICON}, {"both", SHGFI_ICON | SHGFI_SYSICONINDEX}, {"both over", SHGFI_ICON | SHGFI_SYSICONINDEX | SHGFI_OVERLAYINDEX}, {"over", SHGFI_OVERLAYINDEX}, {"place", SHGFI_ICONLOCATION}, {"place open", SHGFI_ICONLOCATION | SHGFI_OPENICON}, {"place icon", SHGFI_ICONLOCATION | SHGFI_ICON}};
    static const WCHAR *const it[] = {L"C:\\", L"C:\\Windows", L"C:\\Windows\\win.ini", L"C:\\Windows\\regedit.exe", L"*a.txt", L"*b.bat", L"*c.dll", L"*d.lnk", L"*dir.lnk", L"*noext", L"*e.zzq", L"*sub", L"*f.cmd", L"*g.ttf", L"*h.zip", L"*i.png", L"*j.mp3", L"*k.html"}; WCHAR t[MAX_PATH], p[400], q[400]; int i, k; IShellLinkW *l; IPersistFile *f;
    GetTempPathW(MAX_PATH, t); GetLongPathNameW(t, t, MAX_PATH); swprintf(dir, 300, L"%lsicowhere", t); CreateDirectoryW(dir, 0); for (i = 4; i < 18; i++) if (i != 7 && i != 8 && i != 11) touch(it[i] + 1); swprintf(p, 400, L"%ls\\sub", dir); CreateDirectoryW(p, 0);
    for (i = 0; i < 2; i++) { CoCreateInstance(&CLSID_ShellLink, 0, 1, &IID_IShellLinkW, (void **)&l); swprintf(q, 400, i ? L"%ls\\sub" : L"%ls\\a.txt", dir); IShellLinkW_SetPath(l, q); IShellLinkW_QueryInterface(l, &IID_IPersistFile, (void **)&f); swprintf(q, 400, i ? L"%ls\\dir.lnk" : L"%ls\\d.lnk", dir); IPersistFile_Save(f, q, 1); IPersistFile_Release(f); IShellLinkW_Release(l); }
    for (i = 0; i < 18; i++)
    {
        LPITEMIDLIST id = 0; if (it[i][0] == '*') swprintf(p, 400, L"%ls\\%ls", dir, it[i] + 1); else wcscpy(p, it[i]); printf("%ls\n", it[i]); if (pidl) SHParseDisplayName(p, 0, &id, 0, 0);
        for (k = 0; k < sizeof(fl) / sizeof(*fl); k++)
        {
            SHFILEINFOW s; DWORD_PTR r; memset(&s, 0, sizeof(s)); s.iIcon = -7; r = SHGetFileInfoW(pidl ? (WCHAR *)id : p, 0, &s, sizeof(s), fl[k].f | (pidl ? SHGFI_PIDL : 0)); printf("  %s: ret %s", fl[k].w, !r ? "0" : r == 1 ? "1" : "list");
            if (fl[k].f & SHGFI_ICONLOCATION) { printf(" %ls", !lstrcmpiW(s.szDisplayName, p) ? L"itself" : leaf(s.szDisplayName)); if (!s.szDisplayName[0] && s.iIcon > 0 && !(fl[k].f & SHGFI_ICON)) printf(" NN"); else printf(" %d", fl[k].f & SHGFI_ICON ? 0 : s.iIcon); } else if (fl[k].f & (SHGFI_ICON | SHGFI_SYSICONINDEX)) printf(" high %x pic %s", (UINT)s.iIcon >> 24, who(at(s.iIcon & 0xffffff))); else printf(" icon %x", s.iIcon); if (s.hIcon) { printf(" h %s", who(hash(s.hIcon))); DestroyIcon(s.hIcon); } printf("\n");
        }
    }
}
static void attr(void)
{
    static const WCHAR *const it[] = {L"dummy", L"C:\\", L"Q:\\", L"Q:", L"C:\\Windows", L"C:\\nothere\\x", L"x.txt", L"x.bat", L"x.cmd", L"x.dll", L"x.ini", L"x.exe", L"x.lnk", L"x.zzq", L"x.ttf", L"x.zip", L"x.png", L"x.mp3", L"x.html", L"x.", L".txt", L"", L"\\\\srv\\share", L"x.com", L"x.sys", L"x.url", L"x.cpl", L"x.msi", L"x.reg", L"x.inf", L"x.hlp", L"x.chm", L"x.js", L"x.xml", L"x.jpg", L"x.avi", L"x.wav", L"x.rtf", L"x.ico", L"x.cur", L"x.scr", L"x.pif"}; static const DWORD at_[] = {0, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN}; static const UINT fl[] = {SHGFI_SYSICONINDEX, SHGFI_ICON | SHGFI_SMALLICON, SHGFI_ICON | SHGFI_OVERLAYINDEX, SHGFI_ICON | SHGFI_LINKOVERLAY | SHGFI_OVERLAYINDEX, SHGFI_SYSICONINDEX | SHGFI_OPENICON, SHGFI_ICONLOCATION, SHGFI_TYPENAME | SHGFI_DISPLAYNAME}; int i, a, k;
    for (i = 0; i < sizeof(it) / sizeof(*it); i++) for (a = 0; a < (i < 7 ? 4 : 1); a++) { printf("[%ls] %lx:", it[i], at_[a]); for (k = 0; k < 7; k++) { SHFILEINFOW s; DWORD_PTR r; memset(&s, 0, sizeof(s)); s.iIcon = -7; r = SHGetFileInfoW(it[i], at_[a], &s, sizeof(s), fl[k] | SHGFI_USEFILEATTRIBUTES); printf(" | %s", !r ? "0" : r == 1 ? "1" : "l"); if (k == 6) printf(" [%ls] [%ls]", s.szDisplayName, s.szTypeName); else if (k == 5) { if (!s.szDisplayName[0] && s.iIcon > 0) printf("  NN"); else printf(" %ls %d", leaf(s.szDisplayName), s.iIcon); } else printf(" %x %s", (UINT)s.iIcon >> 24, who(at(s.iIcon & 0xffffff))); if (s.hIcon) { printf(" h %s", who(hash(s.hIcon))); DestroyIcon(s.hIcon); } } printf("\n"); }
}
static void user(void)
{
    HMODULE m = GetModuleHandleW(L"user32.dll"); unsigned std[7]; int i, k; for (i = 0; i < 7; i++) std[i] = hash(LoadIconW(0, MAKEINTRESOURCEW(32512 + i))); for (i = 0; i < 7; i++) for (k = i + 1; k < 7; k++) if (std[i] == std[k]) printf("%d looks like %d\n", 32512 + i, 32512 + k);
#define SAY(x) do { HICON h = (x); DWORD e = GetLastError(); unsigned v = hash(h); int j; if (!h) printf(" none %lu", e); else { for (j = 0; j < 7 && std[j] != v; j++); if (j < 7) printf(" %d", 32512 + j); else printf(" other"); } } while (0)
    for (i = 0; i < 14; i++) { int id = i < 7 ? 100 + i : 32512 + i - 7; HICON h = 0; UINT x = 0; printf("%d:", id); SetLastError(77); SAY(LoadIconW(m, MAKEINTRESOURCEW(id))); SetLastError(77); SAY(LoadImageW(m, MAKEINTRESOURCEW(id), IMAGE_ICON, 32, 32, 0)); SetLastError(77); SAY(LoadImageW(0, MAKEINTRESOURCEW(id), IMAGE_ICON, 32, 32, LR_SHARED)); printf(" res %d", !!FindResourceW(m, MAKEINTRESOURCEW(id), MAKEINTRESOURCEW(14))); k = PrivateExtractIconsW(L"user32.dll", -id, 32, 32, &h, &x, 1, 0); printf(" by id %d", k); SetLastError(77); SAY(h); printf("\n"); }
    for (i = -1; i < 8; i++) { HICON h = ExtractIconW(0, L"user32.dll", i); if (i < 0) printf("count %d\n", (int)(INT_PTR)h); else { printf("index %d:", i); SAY(h > (HICON)1 ? h : 0); printf("\n"); } }
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "stock"; setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); CoInitialize(0); if (!strcmp(p, "info") || !strcmp(p, "pidl") || !strcmp(p, "attr")) learn();
    if (!strcmp(p, "stock")) stock(); else if (!strcmp(p, "reg")) reg(); else if (!strcmp(p, "clsid")) clsid(); else if (!strcmp(p, "folders")) folders(); else if (!strcmp(p, "info")) info(0); else if (!strcmp(p, "pidl")) info(1); else if (!strcmp(p, "attr")) attr(); else if (!strcmp(p, "user")) user(); printf("end\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
