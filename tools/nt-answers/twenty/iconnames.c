/* names：图标库里用名字登记的那几张叫什么，按序号取和按编号取是不是同一张 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <shellapi.h>
static unsigned hash(HICON h)
{
    int i; BITMAPINFO bi = {{sizeof(bi.bmiHeader), 32, -32, 1, 32}}; UINT32 *b; HDC d; HBITMAP m; HGDIOBJ o; unsigned v = 2166136261u; if (!h) return 0; d = CreateCompatibleDC(0); m = CreateDIBSection(d, &bi, 0, (void **)&b, 0, 0); o = SelectObject(d, m); for (i = 0; i < 1024; i++) b[i] = 0x808080; DrawIconEx(d, 0, 0, h, 32, 32, 0, 0, DI_NORMAL); GdiFlush(); for (i = 0; i < 1024; i++) v = (v ^ (b[i] & 0xffffff)) * 16777619u; SelectObject(d, o); DeleteObject(m); DeleteDC(d); return v ? v : 1;
}
static WCHAR nm[40][60]; static int id[2000], n, k;
static BOOL CALLBACK each(HMODULE m, LPCWSTR t, LPWSTR r, LONG_PTR l) { if (IS_INTRESOURCE(r)) id[n++] = (int)(UINT_PTR)r; else { lstrcpynW(nm[k], r, 60); id[n++] = -1 - k++; } return 1; }
int main(int argc, char **argv)
{
    WCHAR f[100]; HMODULE m; int i, same = 0, total = 0; const char *p = argc > 1 ? argv[1] : "imageres.dll"; setvbuf(stdout, 0, _IONBF, 0); swprintf(f, 100, L"%hs", p); m = LoadLibraryExW(f, 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE); if (!m) { printf("no file\n"); return 0; }
    EnumResourceNamesW(m, MAKEINTRESOURCEW(14), each, 0); for (i = 0; i < k; i++) printf("name %ls\n", nm[i]); printf("first"); for (i = 0; i < n && i < 8; i++) printf(" %d", id[i]); printf("\n");
    for (i = 0; i < n && i < 60; i++) { HICON a = 0, b = 0, c = 0; UINT x, y; int r = PrivateExtractIconsW(f, i, 32, 32, &a, &x, 1, 0), q = 0; if (id[i] > 0) q = PrivateExtractIconsW(f, -id[i], 32, 32, &b, &y, 1, 0); c = ExtractIconW(0, f, i); total++; if (r == 1 && q == 1 && hash(a) == hash(b) && hash(c) == hash(a)) same++; else printf("%d: id %d by index %d by id %d extract %d same %d\n", i, id[i], r, q, c != 0 && c != (HICON)1, hash(a) == hash(b)); DestroyIcon(a); DestroyIcon(b); DestroyIcon(c); }
    printf("same %d of %d\n", same, total); { HICON big[3] = {0}, small[3] = {0}; UINT r = ExtractIconExW(f, 0, big, small, 3); printf("ex %u %d %d %d %d\n", r, !!big[0], !!big[2], !!small[0], !!small[2]); r = ExtractIconExW(f, -3, big, small, 1); printf("ex -3: %u\n", r); r = ExtractIconExW(f, -1, 0, 0, 0); printf("ex count %u\n", r); } fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
