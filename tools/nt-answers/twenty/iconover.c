/* over：系统图像列表里的叠加图；问叠加号的两个函数；取出来的图标带不带箭头 */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initguid.h>
#include <shellapi.h>
#include <shlobj.h>
#include <commctrl.h>
#include <commoncontrols.h>
static unsigned hash(HICON h, int size)
{
    int i; BITMAPINFO bi = {{sizeof(bi.bmiHeader), size, -size, 1, 32}}; UINT32 *b; HDC d; HBITMAP m; HGDIOBJ o; unsigned v = 2166136261u; if (!h) return 0; d = CreateCompatibleDC(0); m = CreateDIBSection(d, &bi, 0, (void **)&b, 0, 0); o = SelectObject(d, m); for (i = 0; i < size * size; i++) b[i] = 0x808080; DrawIconEx(d, 0, 0, h, size, size, 0, 0, DI_NORMAL); GdiFlush(); for (i = 0; i < size * size; i++) v = (v ^ (b[i] & 0xffffff)) * 16777619u; SelectObject(d, o); DeleteObject(m); DeleteDC(d); return v ? v : 1;
}
static unsigned at(int which, int i, UINT style) { IImageList *l; HICON h = 0; unsigned v; int w = 0, x; if (SHGetImageList(which, &IID_IImageList, (void **)&l)) return 0; IImageList_GetIconSize(l, &w, &x); IImageList_GetIcon(l, i, style, &h); v = hash(h, w); DestroyIcon(h); IImageList_Release(l); return v; }
static void link(const WCHAR *file, const WCHAR *to) { IShellLinkW *l; IPersistFile *f; CoCreateInstance(&CLSID_ShellLink, 0, 1, &IID_IShellLinkW, (void **)&l); IShellLinkW_SetPath(l, to); IShellLinkW_QueryInterface(l, &IID_IPersistFile, (void **)&f); IPersistFile_Save(f, file, 1); IPersistFile_Release(f); IShellLinkW_Release(l); }
int main(int argc, char **argv)
{
    static const WCHAR *const dll[] = {0, L"shell32.dll", L"C:\\Windows\\System32\\shell32.dll", L"C:\\Windows\\System32\\imageres.dll", L"C:\\Windows\\notepad.exe"}; static const int ix[] = {0x0fffffff, 0x0ffffffe, 0x0ffffffd, 0x0ffffffc, 0x0ffffffb, 28, 29, 30, -29, -30, -31, -164, -163, -97, 0, 1, -1}; int i, k; IImageList *l; WCHAR t[MAX_PATH], p[2][MAX_PATH]; setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); CoInitialize(0);
    for (k = 0; k < 5; k++) { printf("%ls:", dll[k] ? dll[k] : L"null"); for (i = 0; i < 17; i++) printf(" %d=%d", ix[i], SHGetIconOverlayIndexW(dll[k], ix[i])); printf("\n"); }
    for (k = 0; k < 5; k++) if (!SHGetImageList(k, &IID_IImageList, (void **)&l)) { int w = 0, h = 0, n = 0, c; IImageList_GetIconSize(l, &w, &h); printf("list %d %dx%d:", k, w, h); for (i = 0; i < 17; i++) { n = -9; HRESULT r = IImageList_GetOverlayImage(l, i, &n); if (r) printf(" %lx", r); else printf(" %s", n < 0 ? "neg" : "ok"); } printf("\n"); IImageList_Release(l); }
    GetTempPathW(MAX_PATH, t); GetLongPathNameW(t, t, MAX_PATH); swprintf(p[0], MAX_PATH, L"%lsicotarget.txt", t); CloseHandle(CreateFileW(p[0], GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0)); swprintf(p[1], MAX_PATH, L"%lsicotarget.lnk", t); link(p[1], p[0]);
    for (k = 0; k < 2; k++) for (i = 0; i < 2; i++)
    {
        static const struct { const char *w; UINT f; } fl[] = {{"icon", SHGFI_ICON}, {"icon add", SHGFI_ICON | SHGFI_ADDOVERLAYS}, {"icon over", SHGFI_ICON | SHGFI_OVERLAYINDEX}, {"icon link", SHGFI_ICON | SHGFI_LINKOVERLAY}, {"icon sys", SHGFI_ICON | SHGFI_SYSICONINDEX}, {"icon selected", SHGFI_ICON | SHGFI_SELECTED}}; SHFILEINFOW s, b; int j, w = k ? 16 : 32; UINT small = k ? SHGFI_SMALLICON : 0; SHGetFileInfoW(p[0], 0, &b, sizeof(b), SHGFI_SYSICONINDEX | small); printf("%s %s: plain %d\n", i ? "link" : "file", k ? "small" : "large", at(k, b.iIcon, ILD_NORMAL) == at(k, b.iIcon, ILD_TRANSPARENT));
        for (j = 0; j < 6; j++) { unsigned v; memset(&s, 0, sizeof(s)); SHGetFileInfoW(p[i], 0, &s, sizeof(s), fl[j].f | small); v = hash(s.hIcon, w); printf("  %s: index same %d high %x icon plain %d arrow %d\n", fl[j].w, (s.iIcon & 0xffffff) == b.iIcon, (UINT)s.iIcon >> 24, v == at(k, b.iIcon, ILD_TRANSPARENT), v == at(k, b.iIcon, ILD_TRANSPARENT | INDEXTOOVERLAYMASK(2))); DestroyIcon(s.hIcon); }
        printf("  arrow differs %d share differs %d slow differs %d\n", at(k, b.iIcon, ILD_TRANSPARENT) != at(k, b.iIcon, ILD_TRANSPARENT | INDEXTOOVERLAYMASK(2)), at(k, b.iIcon, ILD_TRANSPARENT) != at(k, b.iIcon, ILD_TRANSPARENT | INDEXTOOVERLAYMASK(1)), at(k, b.iIcon, ILD_TRANSPARENT) != at(k, b.iIcon, ILD_TRANSPARENT | INDEXTOOVERLAYMASK(3)));
    }
    for (k = 0; k < 4; k++) { SHSTOCKICONINFO s = {sizeof(s)}, b = {sizeof(b)}; UINT f = SHGSI_ICON | SHGSI_SYSICONINDEX | (k & 1 ? SHGSI_LINKOVERLAY : 0) | (k & 2 ? SHGSI_SELECTED : 0); SHGetStockIconInfo(SIID_FOLDER, SHGSI_SYSICONINDEX, &b); SHGetStockIconInfo(SIID_FOLDER, f, &s); printf("stock %x: index same %d plain %d arrow %d\n", f, s.iSysImageIndex == b.iSysImageIndex, hash(s.hIcon, 32) == at(0, b.iSysImageIndex, ILD_TRANSPARENT), hash(s.hIcon, 32) == at(0, b.iSysImageIndex, ILD_TRANSPARENT | INDEXTOOVERLAYMASK(2))); }
    DeleteFileW(p[0]); DeleteFileW(p[1]); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
