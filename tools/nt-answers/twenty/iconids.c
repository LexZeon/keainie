/* ids：系统库里图标按什么次序排、各是几号。只记号，不记图；imageres 的哪一张和 shell32 的哪一张是同一张图也只记号 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static int group[2000], count, named;
static BOOL CALLBACK each(HMODULE m, LPCWSTR t, LPWSTR n, LONG_PTR l) { if (IS_INTRESOURCE(n)) { if (count < 2000) group[count++] = (int)(UINT_PTR)n; } else named++; return 1; }
static int list(const WCHAR *w) { HMODULE m = LoadLibraryExW(w, 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE); count = named = 0; if (!m) return 0; EnumResourceNamesW(m, MAKEINTRESOURCEW(14), each, 0); return 1; }
static unsigned hash(const WCHAR *file, int id, int size)
{
    HICON h = 0; UINT x; if (PrivateExtractIconsW(file, -id, size, size, &h, &x, 1, 0) != 1 || !h) return 0; BITMAPINFO bi = {{sizeof(bi.bmiHeader), size, -size, 1, 32}}; UINT32 *b; HDC d = CreateCompatibleDC(0); HBITMAP m = CreateDIBSection(d, &bi, 0, (void **)&b, 0, 0); HGDIOBJ o = SelectObject(d, m); int i; unsigned v = 2166136261u; for (i = 0; i < size * size; i++) b[i] = 0x808080; DrawIconEx(d, 0, 0, h, size, size, 0, 0, DI_NORMAL); GdiFlush(); for (i = 0; i < size * size; i++) v = (v ^ (b[i] & 0xffffff)) * 16777619u; SelectObject(d, o); DeleteObject(m); DeleteDC(d); DestroyIcon(h); return v ? v : 1;
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "shell32"; WCHAR f[300]; int i, j; setvbuf(stdout, 0, _IONBF, 0); printf("%s\n", p);
    if (!strcmp(p, "same")) { static unsigned a[2000]; static int ids[2000]; int n, got = 0, all; list(L"shell32.dll"); n = count; for (i = 0; i < n; i++) { ids[i] = group[i]; a[i] = hash(L"shell32.dll", group[i], 32); } list(L"imageres.dll"); all = count; for (i = 0; i < all; i++) { unsigned h = hash(L"imageres.dll", group[i], 32); for (j = 0; j < n; j++) if (h && a[j] == h) { printf("%s%d=%d", got++ % 12 ? " " : "\n  ", group[i], ids[j]); break; } } printf("\n  same %d of %d\n", got, all); return 0; }
    swprintf(f, 300, L"%hs", p); if (!strchr(p, '.')) wcscat(f, L".dll"); if (!list(f)) { printf("  no file\n"); return 0; } printf("  count %d named %d extract %d", count, named, (int)(INT_PTR)ExtractIconW(0, f, -1)); for (i = 0; i < count; ) { for (j = i; j + 1 < count && group[j + 1] == group[j] + 1; j++); printf("%s%d", i % 1 ? " " : "\n  ", group[i]); if (j > i) printf("-%d", group[j]); i = j + 1; } printf("\n"); return 0;
}
