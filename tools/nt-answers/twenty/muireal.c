/* SPDX-License-Identifier: MIT */
/* 语言文件里照真文件的样子写的说明：“MUI”这个名字和 16 号（版本）在“自己身上”和“语言文件里”两张单子上都有，
 * 24 号（清单）哪张都没有。问系统自己读这几样时照不照说明走：GetFileMUIInfo、GetFileVersionInfo、清单、CreateActCtx。
 * 依据：微软文档 GetFileVersionInfoEx（版本从哪份取）、GetFileMUIInfo、ACTCTX。dll 都是这里当场拼的。 */
#include <windows.h>
#include <winver.h>
#include <stdio.h>
struct res { WORD type, name, lang; const void *data; DWORD size; };
static WCHAR dir[MAX_PATH];
static void put(BYTE *b, DWORD at, DWORD v) { memcpy(b + at, &v, 4); }
/* 只有一节 .rsrc 的 dll；资源照类型、名字、语言排好了给进来 */
static DWORD resources(BYTE *b, DWORD rva, const struct res *r, int n)
{
    DWORD at, types = 0, names = 0, i, j, k, tdir = 0, ndir, ldir, data; int t, m;
    for (i = 0; i < n; i++) { if (!i || r[i].type != r[i - 1].type) types++; if (!i || r[i].type != r[i - 1].type || r[i].name != r[i - 1].name) names++; }
    ndir = 16 + types * 8; ldir = ndir + types * 16 + names * 8; data = ldir + names * 16 + n * 8; at = data + n * 16;
    *(WORD *)(b + tdir + 14) = types; tdir += 16;
    for (i = 0; i < n; i = j)
    {
        for (j = i, m = 0; j < n && r[j].type == r[i].type; j++) if (j == i || r[j].name != r[j - 1].name) m++;
        put(b, tdir, r[i].type); put(b, tdir + 4, ndir | 0x80000000); tdir += 8; *(WORD *)(b + ndir + 14) = m; ndir += 16;
        for (k = i; k < j; k += t)
        {
            for (t = 0; k + t < j && r[k + t].name == r[k].name; t++) ;
            put(b, ndir, r[k].name); put(b, ndir + 4, ldir | 0x80000000); ndir += 8; *(WORD *)(b + ldir + 14) = t; ldir += 16;
            for (m = 0; m < t; m++, ldir += 8, data += 16) { put(b, ldir, r[k + m].lang); put(b, ldir + 4, data); at = (at + 7) & ~7; put(b, data, rva + at); put(b, data + 4, r[k + m].size); memcpy(b + at, r[k + m].data, r[k + m].size); at += r[k + m].size; }
        }
    }
    return at;
}
static void image(const WCHAR *path, const struct res *r, int n)
{
    static BYTE b[0x4000]; IMAGE_DOS_HEADER *dos = (void *)b; IMAGE_NT_HEADERS *nt = (void *)(b + 64); IMAGE_SECTION_HEADER *s; DWORD size, wrote; HANDLE f;
    memset(b, 0, sizeof(b)); dos->e_magic = IMAGE_DOS_SIGNATURE; dos->e_lfanew = 64; nt->Signature = IMAGE_NT_SIGNATURE; size = resources(b + 0x400, 0x1000, r, n);
    nt->FileHeader.Machine = sizeof(void *) == 8 ? IMAGE_FILE_MACHINE_AMD64 : IMAGE_FILE_MACHINE_I386; nt->FileHeader.NumberOfSections = 1; nt->FileHeader.SizeOfOptionalHeader = sizeof(nt->OptionalHeader); nt->FileHeader.Characteristics = IMAGE_FILE_EXECUTABLE_IMAGE | IMAGE_FILE_DLL | (sizeof(void *) == 8 ? IMAGE_FILE_LARGE_ADDRESS_AWARE : IMAGE_FILE_32BIT_MACHINE);
    nt->OptionalHeader.Magic = IMAGE_NT_OPTIONAL_HDR_MAGIC; nt->OptionalHeader.SizeOfInitializedData = 0x1000; nt->OptionalHeader.ImageBase = 0x10000000; nt->OptionalHeader.SectionAlignment = 0x1000; nt->OptionalHeader.FileAlignment = 0x200; nt->OptionalHeader.MajorOperatingSystemVersion = 6; nt->OptionalHeader.MajorSubsystemVersion = 6; nt->OptionalHeader.SizeOfImage = 0x1000 + ((size + 0xfff) & ~0xfff); nt->OptionalHeader.SizeOfHeaders = 0x400; nt->OptionalHeader.Subsystem = IMAGE_SUBSYSTEM_WINDOWS_GUI; nt->OptionalHeader.DllCharacteristics = 0x140; nt->OptionalHeader.NumberOfRvaAndSizes = 16;
    nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_RESOURCE].VirtualAddress = 0x1000; nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_RESOURCE].Size = size;
    s = IMAGE_FIRST_SECTION(nt); memcpy(s->Name, ".rsrc", 5); s->Misc.VirtualSize = size; s->VirtualAddress = 0x1000; s->PointerToRawData = 0x400; s->SizeOfRawData = (size + 0x1ff) & ~0x1ff; s->Characteristics = IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ;
    f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, b, 0x400 + s->SizeOfRawData, &wrote, NULL); CloseHandle(f);
}
/* “MUI”那种资源。名字单子用 | 隔开 */
struct config { BYTE b[0x200]; DWORD size; };
/* 32 位的 mingw 导入库里没有带 Ex 的这两个 */
static DWORD (WINAPI *size_ex)(DWORD, const WCHAR *, DWORD *); static BOOL (WINAPI *info_ex)(DWORD, const WCHAR *, DWORD, DWORD, void *);
static DWORD names(struct config *o, DWORD slot, DWORD at, const WCHAR *l) { DWORD n = 0; if (!l) return at; for (; *l; l++) ((WCHAR *)(o->b + at))[n++] = *l == '|' ? 0 : *l; n += 4; put(o->b, slot, at); put(o->b, slot + 4, n * 2 - 2); return (at + n * 2 + 7) & ~7; }
static DWORD ids(struct config *o, DWORD slot, DWORD at, const DWORD *l) { DWORD n = 0; if (!l) return at; for (; l[n]; n++) put(o->b, at + n * 4, l[n]); put(o->b, slot, at); put(o->b, slot + 4, n * 4); return (at + n * 4 + 7) & ~7; }
static const struct config *config(BOOL neutral, const WCHAR *own_names, const DWORD *own, const WCHAR *file_names, const DWORD *file)
{
    static struct config o; DWORD at = 0x88; memset(&o, 0, sizeof(o)); put(o.b, 0, 0xfecdfecd); put(o.b, 8, 0x10000); put(o.b, 16, neutral ? 0x11 : 0x12); put(o.b, 24, neutral ? 2 : 0); memset(o.b + 28, 7, 32);
    at = names(&o, 84, at, own_names); at = ids(&o, 92, at, own); at = names(&o, 100, at, file_names); at = ids(&o, 108, at, file);
    put(o.b, neutral ? 124 : 116, at); put(o.b, neutral ? 128 : 120, 12); memcpy(o.b + at, L"en-US", 12); at += 16; put(o.b, 4, at); o.size = at; return &o;
}
static WCHAR *where(const WCHAR *tail) { static WCHAR p[4][MAX_PATH]; static int next; WCHAR *o = p[next++ % 4]; lstrcpyW(o, dir); lstrcatW(o, tail); return o; }
static BOOL update(const WCHAR *path, const WCHAR *type, WORD name, WORD lang, const void *data, DWORD size)
{
    HANDLE u = BeginUpdateResourceW(path, FALSE); BOOL ok = u && UpdateResourceW(u, type, MAKEINTRESOURCEW(name), lang, (void *)data, size) && EndUpdateResourceW(u, FALSE); if (!ok) printf("cannot update %lu\n", GetLastError()); return ok;
}
/* 一份版本资源：固定那部分 + 一条 FileDescription */
static DWORD vput(BYTE *b, DWORD at, WORD vlen, WORD type, const WCHAR *key, const void *value, DWORD bytes)
{
    WORD *w = (WORD *)(b + at); w[1] = vlen; w[2] = type; lstrcpyW((WCHAR *)(w + 3), key); at = (at + 6 + (lstrlenW(key) + 1) * 2 + 3) & ~3; if (value) memcpy(b + at, value, bytes); return at + bytes;
}
static DWORD version(BYTE *b, WORD first, const WCHAR *text)
{
    VS_FIXEDFILEINFO f = {VS_FFI_SIGNATURE, VS_FFI_STRUCVERSION, MAKELONG(first + 1, first), MAKELONG(first + 3, first + 2), MAKELONG(first + 1, first), MAKELONG(first + 3, first + 2), 0x3f, 0, VOS_NT_WINDOWS32, VFT_DLL}; DWORD at, info, table, str;
    memset(b, 0, 0x400); at = vput(b, 0, sizeof(f), 0, L"VS_VERSION_INFO", &f, sizeof(f)); info = at = (at + 3) & ~3; at = vput(b, at, 0, 1, L"StringFileInfo", 0, 0); table = at = (at + 3) & ~3; at = vput(b, at, 0, 1, L"040904b0", 0, 0); str = at = (at + 3) & ~3;
    at = vput(b, at, lstrlenW(text) + 1, 1, L"FileDescription", text, (lstrlenW(text) + 1) * 2); *(WORD *)(b + str) = at - str; *(WORD *)(b + table) = at - table; *(WORD *)(b + info) = at - info; { DWORD tr = 0x04b00409; info = at = (at + 3) & ~3; at = vput(b, at, 0, 1, L"VarFileInfo", 0, 0); table = at = (at + 3) & ~3; at = vput(b, at, 4, 0, L"Translation", &tr, 4); *(WORD *)(b + table) = at - table; *(WORD *)(b + info) = at - info; } *(WORD *)b = at; return at;
}
static void show(const char *what, const WCHAR *path, DWORD flags, BOOL ex)
{
    static BYTE b[0x2000]; DWORD h = 0xcc, n, e; VS_FIXEDFILEINFO *f = 0; WCHAR *s = 0; UINT l; BOOL ok; SetLastError(0xdead); n = ex ? size_ex(flags, path, &h) : GetFileVersionInfoSizeW(path, &h); e = GetLastError(); printf("  %s: ", what); if (!n) { printf("no version, %lu\n", e); return; }
    memset(b, 0, sizeof(b)); ok = ex ? info_ex(flags, path, 0, n, b) : GetFileVersionInfoW(path, 0, n, b); e = GetLastError(); if (!ok) { printf("size but no data, %lu\n", e); return; }
    VerQueryValueW(b, L"\\", (void **)&f, &l); VerQueryValueW(b, L"\\StringFileInfo\\040904b0\\FileDescription", (void **)&s, &l); printf("fixed %lu, text %ls\n", f ? f->dwFileVersionMS >> 16 : 0, s ? s : L"(none)");
}
static void info(const WCHAR *path)
{
    static union { FILEMUIINFO i; BYTE b[0x400]; } u; DWORD n = sizeof(u), e; BOOL ok; memset(&u, 0, sizeof(u)); u.i.dwSize = n; u.i.dwVersion = MUI_FILEINFO_VERSION; SetLastError(0xdead); ok = GetFileMUIInfo(MUI_QUERY_TYPE | MUI_QUERY_CHECKSUM | MUI_QUERY_LANGUAGE_NAME, path, &u.i, &n); e = GetLastError();
    printf("  file info: %d", ok); if (!ok) printf(", %lu", e); else printf(", type %lu, language %ls", u.i.dwFileType, u.i.dwLanguageNameOffset ? (WCHAR *)(u.b + u.i.dwLanguageNameOffset) : L"(none)"); printf("\n");
}
static void find(const char *how, const WCHAR *path, DWORD flags)
{
    static const struct { const char *n; const WCHAR *t; } types[] = {{"MUI", L"MUI"}, {"version", MAKEINTRESOURCEW(16)}, {"manifest", MAKEINTRESOURCEW(24)}, {"extra", L"EXTRA"}}; HMODULE m = LoadLibraryExW(path, 0, flags); unsigned i;
    printf("  %s:", how); if (!m) { printf(" not loaded %lu\n", GetLastError()); return; }
    for (i = 0; i < 4; i++) { HRSRC r; const BYTE *p; SetLastError(0xdead); r = FindResourceW(m, MAKEINTRESOURCEW(1), types[i].t); if (!r) { printf(" %s none %lu", types[i].n, GetLastError()); continue; } p = LockResource(LoadResource(m, r)); printf(" %s %s", types[i].n, !p ? "null" : i == 0 ? (p[16] & 1 ? "main" : "file") : i == 1 ? (*(WORD *)(p + 50) == 1 ? "main" : "file") : i == 3 ? (*p == 'm' ? "main" : "file") : "found"); }
    printf("\n"); FreeLibrary(m);
}
static BOOL CALLBACK type_seen(HMODULE m, WCHAR *t, LONG_PTR p) { if (IS_INTRESOURCE(t)) printf(" %u", (UINT)(ULONG_PTR)t); else printf(" %ls", t); return TRUE; }
static BOOL CALLBACK name_seen(HMODULE m, const WCHAR *t, WCHAR *n, LONG_PTR p) { if (IS_INTRESOURCE(n)) printf(" %u", (UINT)(ULONG_PTR)n); else printf(" %ls", n); return TRUE; }
static BOOL CALLBACK lang_seen(HMODULE m, const WCHAR *t, const WCHAR *n, WORD l, LONG_PTR p) { printf(" %x", l); return TRUE; }
static void list(const WCHAR *path)
{
    static const struct { const char *n; const WCHAR *t; } types[] = {{"MUI", L"MUI"}, {"version", MAKEINTRESOURCEW(16)}, {"manifest", MAKEINTRESOURCEW(24)}, {"extra", L"EXTRA"}}; HMODULE m = LoadLibraryExW(path, 0, LOAD_LIBRARY_AS_DATAFILE); unsigned i; HRSRC f; BOOL ok; DWORD e;
    SetLastError(0xdead); printf("  types:"); ok = EnumResourceTypesW(m, type_seen, 0); e = GetLastError(); printf(ok ? "\n" : " failed %lu\n", e); printf("  names:"); for (i = 0; i < 4; i++) { printf(" %s", types[i].n); SetLastError(0xdead); if (!EnumResourceNamesW(m, types[i].t, name_seen, 0)) printf(" failed %lu", GetLastError()); } printf("\n");
    printf("  languages:"); for (i = 0; i < 4; i++) { printf(" %s", types[i].n); SetLastError(0xdead); if (!EnumResourceLanguagesW(m, types[i].t, MAKEINTRESOURCEW(1), lang_seen, 0)) printf(" failed %lu", GetLastError()); } printf("\n");
    SetLastError(0xdead); f = FindResourceW(m, MAKEINTRESOURCEW(2), L"EXTRA"); printf("  a name only the main file has: %s", f ? "" : "none"); if (f) printf("%.4s\n", (char *)LockResource(LoadResource(m, f))); else printf(" %lu\n", GetLastError()); SetLastError(0xdead); f = FindResourceExW(m, L"EXTRA", MAKEINTRESOURCEW(1), 0x407); printf("  a language nobody has: %s", f ? "" : "none"); if (f) printf("%.4s\n", (char *)LockResource(LoadResource(m, f))); else printf(" %lu\n", GetLastError()); FreeLibrary(m);
}
static void context(const char *what, const WCHAR *path, HMODULE m) { ACTCTXW c = {sizeof(c)}; HANDLE h; c.dwFlags = ACTCTX_FLAG_RESOURCE_NAME_VALID | (m ? ACTCTX_FLAG_HMODULE_VALID : 0); c.lpSource = path; c.hModule = m; c.lpResourceName = MAKEINTRESOURCEW(1); SetLastError(0xdead); h = CreateActCtxW(&c); if (h == INVALID_HANDLE_VALUE) printf("  %s: %lu\n", what, GetLastError()); else { printf("  %s: made\n", what); ReleaseActCtx(h); } }
static const char manifest[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
static void one(const char *what, const WCHAR *own_names, const DWORD *own, const WCHAR *file_names, const DWORD *file)
{
    static BYTE v[0x400], w[0x400]; DWORD nv = version(v, 1, L"main text"), nw = version(w, 5, L"file text"); int with; WCHAR *p = where(L"\\a.dll"), *q = where(L"\\en-US\\a.dll.mui"); HMODULE m;
    struct res r[] = {{16, 1, 0x409, v, nv}, {24, 1, 0x409, manifest, sizeof(manifest) - 1}}, s[] = {{16, 1, 0x409, w, nw}}; printf("%s\n", what);
    image(p, r, 2); update(p, L"EXTRA", 1, 0x409, "main", 4); update(p, L"EXTRA", 2, 0x409, "main", 4); update(p, L"MUI", 1, 0x409, config(TRUE, own_names, own, file_names, file)->b, config(TRUE, own_names, own, file_names, file)->size);
    for (with = 0; with < 2; with++)
    {
        printf(" %s the language file\n", with ? "with" : "without"); if (with) { image(q, s, 1); update(q, L"EXTRA", 1, 0x409, "file", 4); update(q, L"MUI", 1, 0x409, config(FALSE, 0, 0, file_names, file)->b, config(FALSE, 0, 0, file_names, file)->size); } else DeleteFileW(q);
        find("as data", p, LOAD_LIBRARY_AS_DATAFILE); find("as data and image", p, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE); find("loaded", p, 0); list(p); info(p); show("version", p, 0, FALSE); show("version, neutral", p, FILE_VER_GET_NEUTRAL, TRUE); show("version, localised", p, FILE_VER_GET_LOCALISED, TRUE); show("version, both", p, FILE_VER_GET_LOCALISED | FILE_VER_GET_NEUTRAL, TRUE); show("version, no flags", p, 0, TRUE);
        context("context by file", p, 0); m = LoadLibraryW(p); context("context by module", 0, m); FreeLibrary(m); if (with) { info(q); show("version of the file itself", q, 0, FALSE); show("the same, neutral", q, FILE_VER_GET_NEUTRAL, TRUE); }
    }
    DeleteFileW(q); DeleteFileW(p);
}
/* 同一个程序抄一份，换上清单和说明再开：拿到哪一版 comctl32 */
static void child(const char *what, const DWORD *own, const DWORD *file, BOOL with)
{
    WCHAR me[MAX_PATH], line[MAX_PATH + 16], *p = where(L"\\child.exe"); STARTUPINFOW si = {sizeof(si)}; PROCESS_INFORMATION pi; DWORD code = 0xdead; GetModuleFileNameW(0, me, MAX_PATH); CopyFileW(me, p, FALSE); update(p, MAKEINTRESOURCEW(24), 1, 0, manifest, sizeof(manifest) - 1); if (with) update(p, L"MUI", 1, 0x409, config(TRUE, 0, own, L"MUI", file)->b, config(TRUE, 0, own, L"MUI", file)->size);
    lstrcpyW(line, L"\""); lstrcatW(line, p); lstrcatW(line, L"\" child"); if (!CreateProcessW(0, line, 0, 0, FALSE, 0, 0, 0, &si, &pi)) { printf("%s: not started %lu\n", what, GetLastError()); return; } WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); printf("%s: comctl32 %lu\n", what, code); DeleteFileW(p);
}
static const DWORD both[] = {10, 16, 0}, theirs[] = {6, 11, 16, 0}, only_own[] = {16, 0}, six[] = {6, 0}, with24[] = {16, 24, 0}, their24[] = {6, 24, 0};
int main(int argc, char **argv)
{
    if (argc > 1) { HMODULE m = LoadLibraryW(L"comctl32.dll"); return GetProcAddress(m, "TaskDialogIndirect") ? 6 : 5; }
    size_ex = (void *)GetProcAddress(LoadLibraryW(L"version.dll"), "GetFileVersionInfoSizeExW"); info_ex = (void *)GetProcAddress(GetModuleHandleW(L"version.dll"), "GetFileVersionInfoExW");
    setvbuf(stdout, 0, _IONBF, 0); GetTempPathW(MAX_PATH, dir); lstrcatW(dir, L"muireal"); CreateDirectoryW(dir, 0); CreateDirectoryW(where(L"\\en-US"), 0);
    one("version in both lists, named types in both", L"EXTRA|MUI", both, L"EXTRA|MUI", theirs); one("version only in its own list", L"EXTRA|MUI", only_own, L"MUI", six); one("version only in the file's list", L"MUI", six, L"EXTRA|MUI", theirs); one("version in no list, no names", 0, six, 0, six);
    child("no config", 0, 0, FALSE); child("manifest in no list", both, theirs, TRUE); child("manifest in its own list", with24, theirs, TRUE); child("manifest only in the file's list", six, their24, TRUE);
    RemoveDirectoryW(where(L"\\en-US")); RemoveDirectoryW(dir); return 0;
}
