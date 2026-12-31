/* SPDX-License-Identifier: MIT */
/* 语言文件（<语言>\<名字>.mui）：FindResourceEx 在程序自己身上找不到时去不去那里找、哪几种类型、哪种语言、
 * 对不上号的认不认（微软文档 MUI Resource Management）。要用的 dll 和 .mui 都是这里当场拼出来的，只有资源。 */
#include <windows.h>
#include <winternl.h>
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
static DWORD place = 2;
/* “MUI”那种资源：样子照 kernelbase 的 GetFileMUIInfo 认的那份 */
struct config { BYTE b[0x140]; DWORD size; };
static const struct config *config(BOOL neutral, BYTE sum, const DWORD *ln, int lns, const DWORD *mui, int muis, const WCHAR *lang)
{
    static struct config c[4]; static int next; struct config *o = &c[next++ % 4]; DWORD at = 0x88, n = (wcslen(lang) + 1) * 2;
    memset(o, 0, sizeof(*o)); put(o->b, 0, 0xfecdfecd); put(o->b, 8, 0x10000); put(o->b, 16, neutral ? 0x11 : 0x12); put(o->b, 24, neutral ? place : 0); memset(o->b + 28, sum & 0x3f, 32); if (sum & 0x40) o->b[28] ^= 1; if (sum & 0x80) o->b[44] ^= 1;
    put(o->b, 92, at); put(o->b, 96, lns * 4); memcpy(o->b + at, ln, lns * 4); at = (at + lns * 4 + 7) & ~7;
    if (neutral) { put(o->b, 108, at); put(o->b, 112, muis * 4); memcpy(o->b + at, mui, muis * 4); at = (at + muis * 4 + 7) & ~7; put(o->b, 124, at); put(o->b, 128, n); }
    else { put(o->b, 116, at); put(o->b, 120, n); }
    memcpy(o->b + at, lang, n); at = (at + n + 7) & ~7; put(o->b, 4, at); o->size = at; return o;
}
static WCHAR *where(const WCHAR *folder, const WCHAR *name, const WCHAR *tail)
{
    static WCHAR p[4][MAX_PATH]; static int next; WCHAR *o = p[next++ % 4];
    lstrcpyW(o, dir); if (folder) { lstrcatW(o, L"\\"); lstrcatW(o, folder); CreateDirectoryW(o, NULL); } lstrcatW(o, L"\\"); lstrcatW(o, name); lstrcatW(o, tail); return o;
}
/* 会弹 windres 认不出的名字类型，所以“MUI”这个名字单独加：用 UpdateResource 写进去 */
static void add_config(const WCHAR *path, const struct config *c)
{
    HANDLE u = BeginUpdateResourceW(path, FALSE); if (!u || !UpdateResourceW(u, L"MUI", MAKEINTRESOURCEW(1), 0x409, (void *)c->b, c->size) || !EndUpdateResourceW(u, FALSE)) printf("cannot add the config %lu\n", GetLastError());
}
static const DWORD ln_types[] = {101}, mui_types[] = {100, 103};
static void neutral(const WCHAR *name, BYTE sum, const WCHAR *fallback, BOOL with)
{
    const struct res r[] = {{100, 2, 0x409, "main", 4}, {101, 1, 0x409, "main", 4}, {105, 1, 0x409, "main", 4}}; WCHAR *p = where(NULL, name, L""); image(p, r, 3); if (with) add_config(p, config(TRUE, sum, ln_types, 1, mui_types, 2, fallback));
}
static void satellite(const WCHAR *folder, const WCHAR *name, BYTE sum, const WCHAR *lang, WORD id, const char *tag, BOOL with)
{
    const struct res r[] = {{100, 1, id, tag, 2}, {100, 2, id, tag, 2}, {100, id == 0x409 ? 3 : 4, id, tag, 2}, {101, 1, id, tag, 2}, {101, 2, id, tag, 2}, {102, 1, id, tag, 2}, {103, 1, id, tag, 2}}; WCHAR *p = where(folder, name, L".mui"); image(p, r, 7); if (with) add_config(p, config(FALSE, sum, mui_types, 2, NULL, 0, lang));
}
static void find(const char *what, HMODULE m, WORD type, WORD name, WORD lang)
{
    HRSRC r; HGLOBAL g; const char *p; DWORD size, e; MEMORY_BASIC_INFORMATION i = {0}, me = {0}; char tag[8] = "";
    SetLastError(0xdead); r = FindResourceExW(m, MAKEINTRESOURCEW(type), MAKEINTRESOURCEW(name), lang); e = GetLastError(); printf("  %s %u/%u lang %x: ", what, type, name, lang);
    if (!r) { printf("none, %lu\n", e); return; }
    SetLastError(0xdead); g = LoadResource(m, r); size = SizeofResource(m, r); p = LockResource(g); if (p) lstrcpynA(tag, p, size + 1 < 8 ? size + 1 : 8); VirtualQuery((void *)r, &i, sizeof(i)); VirtualQuery((void *)((ULONG_PTR)m & ~(ULONG_PTR)3), &me, sizeof(me));
    printf("%s, %lu bytes, %s, %s, found leaves %lx\n", tag, size, i.AllocationBase == me.AllocationBase ? "in itself" : "in another file", i.Type == MEM_IMAGE ? "image" : i.Type == MEM_MAPPED ? "mapped" : "private", e);
}
static HMODULE open(const char *what, const WCHAR *name, DWORD flags) { HMODULE m = LoadLibraryExW(where(NULL, name, L""), NULL, flags); printf("%s: %s\n", what, m ? "loaded" : "not loaded"); if (!m) printf("  error %lu\n", GetLastError()); return m; }
static BOOL CALLBACK lang_seen(HMODULE m, const WCHAR *t, const WCHAR *n, WORD l, LONG_PTR p) { printf(" %x", l); return TRUE; }
static BOOL CALLBACK name_seen(HMODULE m, const WCHAR *t, WCHAR *n, LONG_PTR p) { if (IS_INTRESOURCE(n)) printf(" %u", (UINT)(ULONG_PTR)n); else printf(" %ls", n); return TRUE; }
static BOOL CALLBACK type_seen(HMODULE m, WCHAR *t, LONG_PTR p) { if (IS_INTRESOURCE(t)) printf(" %u", (UINT)(ULONG_PTR)t); else printf(" %ls", t); return TRUE; }
static void list(HMODULE m, const char *what, DWORD flags)
{
    BOOL b; printf("  %s: types", what); b = EnumResourceTypesExW(m, type_seen, 0, flags, 0); printf(" (%d %lu)", b, b ? 0 : GetLastError()); printf(", names of 100"); b = EnumResourceNamesExW(m, MAKEINTRESOURCEW(100), name_seen, 0, flags, 0); printf(" (%d %lu)", b, b ? 0 : GetLastError()); printf(", languages of 100/1"); b = EnumResourceLanguagesExW(m, MAKEINTRESOURCEW(100), MAKEINTRESOURCEW(1), lang_seen, 0, flags, 0); printf(" (%d %lu)\n", b, b ? 0 : GetLastError());
}
int main(void)
{
    static const WCHAR *const names[] = {L"a.dll", L"b.dll", L"c.dll", L"d.dll", L"e.dll", L"f.dll", L"g.dll", L"h.dll", L"i.dll", L"j.dll", L"k.dll", L"l.dll", L"m.dll", L"n.dll", L"o.dll", L"p.dll", L"q.dll", L"r.dll"}; static const WCHAR *const folders[] = {L"en-US", L"en", L"fr-FR", L"de-DE"}; HMODULE m; ULONG n; unsigned i, k;
    setvbuf(stdout, NULL, _IONBF, 0); GetTempPathW(MAX_PATH, dir); wsprintfW(dir + lstrlenW(dir), L"muifile%lu", GetCurrentProcessId()); CreateDirectoryW(dir, NULL);
    neutral(L"a.dll", 1, L"en-US", TRUE); satellite(L"en-US", L"a.dll", 1, L"en-US", 0x409, "en", TRUE); satellite(L"fr-FR", L"a.dll", 1, L"fr-FR", 0x40c, "fr", TRUE);
    m = open("both languages", L"a.dll", 0); for (i = 1; i <= 4; i++) find("listed type", m, 100, i, 0); find("neutral type", m, 101, 1, 0); find("neutral type", m, 101, 2, 0); find("type in no list", m, 102, 1, 0); find("listed type", m, 103, 1, 0); find("listed type", m, 103, 2, 0); find("no such type", m, 104, 1, 0); find("own type in no list", m, 105, 1, 0); printf("  its own config %d\n", !!FindResourceW(m, MAKEINTRESOURCEW(1), L"MUI"));
    { static const WORD langs[] = {0x409, 0x809, 0x9, 0x40c, 0xc, 0x407, 0x400, 0x800, 0x7f}; for (i = 0; i < 9; i++) { find("asked for", m, 100, 1, langs[i]); find("asked for", m, 100, 2, langs[i]); } find("asked for", m, 100, 4, 0x40c); }
    list(m, "plain", 0); list(m, "itself", RESOURCE_ENUM_LN); list(m, "files", RESOURCE_ENUM_MUI); list(m, "both", RESOURCE_ENUM_LN | RESOURCE_ENUM_MUI);
    printf("  the language file by name %d\n", !!GetModuleHandleW(L"a.dll.mui")); SetLastError(0); i = DeleteFileW(where(L"en-US", L"a.dll", L".mui")); printf("  deleting it while in use %d %lu\n", i, GetLastError()); FreeLibrary(m); SetLastError(0); i = DeleteFileW(where(L"en-US", L"a.dll", L".mui")); printf("  after letting go %d %lu\n", i, i ? 0 : GetLastError());
    neutral(L"b.dll", 2, L"en-US", FALSE); satellite(L"en-US", L"b.dll", 2, L"en-US", 0x409, "en", TRUE); m = open("no config in itself", L"b.dll", 0); find("", m, 100, 1, 0); find("", m, 100, 2, 0);
    neutral(L"c.dll", 3, L"en-US", TRUE); satellite(L"en-US", L"c.dll", 4, L"en-US", 0x409, "en", TRUE); m = open("another sum", L"c.dll", 0); find("", m, 100, 1, 0);
    neutral(L"d.dll", 5, L"en-US", TRUE); satellite(L"en", L"d.dll", 5, L"en", 0x9, "en", TRUE); m = open("only the parent language", L"d.dll", 0); find("", m, 100, 1, 0);
    neutral(L"e.dll", 6, L"fr-FR", TRUE); satellite(L"fr-FR", L"e.dll", 6, L"fr-FR", 0x40c, "fr", TRUE); m = open("only its own fallback", L"e.dll", 0); find("", m, 100, 1, 0); find("", m, 100, 1, 0x409); find("", m, 100, 1, 0x40c);
    neutral(L"f.dll", 7, L"en-US", TRUE); satellite(L"fr-FR", L"f.dll", 7, L"fr-FR", 0x40c, "fr", TRUE); m = open("only a stranger", L"f.dll", 0); find("", m, 100, 1, 0); find("", m, 100, 1, 0x40c);
    neutral(L"g.dll", 8, L"en-US", TRUE); satellite(NULL, L"g.dll", 8, L"en-US", 0x409, "en", TRUE); m = open("beside itself", L"g.dll", 0); find("", m, 100, 1, 0);
    neutral(L"h.dll", 9, L"en-US", TRUE); satellite(L"en-US", L"h.dll", 9, L"en-US", 0x409, "en", FALSE); m = open("no config in the file", L"h.dll", 0); find("", m, 100, 1, 0);
    neutral(L"i.dll", 10, L"en-US", TRUE); satellite(L"en-US", L"i.dll", 10, L"en-US", 0x409, "en", TRUE); satellite(L"de-DE", L"i.dll", 10, L"de-DE", 0x407, "de", TRUE); m = open("german wanted by the thread", L"i.dll", 0); find("before", m, 100, 1, 0); n = 0; SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, L"de-DE\0", &n); find("german", m, 100, 1, 0); find("german", m, 100, 3, 0); SetThreadPreferredUILanguages(0, NULL, NULL); find("after", m, 100, 1, 0); { LANGID was = GetThreadUILanguage(); SetThreadUILanguage(0x407); find("the old way", m, 100, 1, 0); SetThreadUILanguage(was); }
    neutral(L"j.dll", 11, L"en-US", TRUE); satellite(L"en-US", L"j.dll", 11, L"en-US", 0x409, "en", TRUE); m = open("as data", L"j.dll", LOAD_LIBRARY_AS_DATAFILE); find("", m, 100, 1, 0); find("", m, 100, 2, 0);
    neutral(L"k.dll", 12, L"en-US", TRUE); satellite(L"en-US", L"k.dll", 12, L"en-US", 0x409, "en", TRUE); m = open("as an image resource", L"k.dll", LOAD_LIBRARY_AS_IMAGE_RESOURCE); find("", m, 100, 1, 0);
    neutral(L"l.dll", 13, L"en-US", TRUE); m = open("came later", L"l.dll", 0); find("before", m, 100, 1, 0); satellite(L"en-US", L"l.dll", 13, L"en-US", 0x409, "en", TRUE); find("after", m, 100, 1, 0);
    { static WORD strings[32]; const struct res r[] = {{100, 1, 0x409, "main", 4}}, s[] = {{6, 1, 0x409, strings, sizeof(strings)}}; static const DWORD six[] = {6}; WCHAR *p = where(NULL, L"m.dll", L""), text[16] = {0}; int got; strings[5] = 3; strings[6] = 'y'; strings[7] = 'e'; strings[8] = 's'; image(p, r, 1); add_config(p, config(TRUE, 14, ln_types, 1, six, 1, L"en-US")); p = where(L"en-US", L"m.dll", L".mui"); image(p, s, 1); add_config(p, config(FALSE, 14, six, 1, NULL, 0, L"en-US")); m = open("a string", L"m.dll", 0); got = LoadStringW(m, 5, text, 16); printf("  LoadString %d %ls\n", got, text); got = FormatMessageW(FORMAT_MESSAGE_FROM_HMODULE, m, 5, 0, text, 16, NULL); printf("  FormatMessage %d %lu\n", got, got ? 0 : GetLastError()); }
    neutral(L"n.dll", 15 | 0x40, L"en-US", TRUE); satellite(L"en-US", L"n.dll", 15, L"en-US", 0x409, "en", TRUE); m = open("first sum differs", L"n.dll", 0); find("", m, 100, 1, 0);
    neutral(L"o.dll", 16 | 0x80, L"en-US", TRUE); satellite(L"en-US", L"o.dll", 16, L"en-US", 0x409, "en", TRUE); m = open("second sum differs", L"o.dll", 0); find("", m, 100, 1, 0);
    place = 1; neutral(L"p.dll", 17, L"en-US", TRUE); m = open("fallback inside", L"p.dll", 0); find("", m, 100, 1, 0); find("", m, 100, 2, 0); find("", m, 100, 2, 0x409); find("", m, 100, 2, 0x40c); satellite(L"fr-FR", L"p.dll", 17, L"fr-FR", 0x40c, "fr", TRUE); find("", m, 100, 2, 0); find("", m, 100, 4, 0x40c); list(m, "both", 0); place = 2;
    neutral(L"q.dll", 18, L"en-US", TRUE); satellite(L"en-US", L"q.dll", 18, L"fr-FR", 0x40c, "fr", TRUE); m = open("another language inside the file", L"q.dll", 0); find("", m, 100, 1, 0); find("", m, 100, 1, 0x409);
    neutral(L"r.dll", 19, L"en-US", TRUE); satellite(L"en", L"r.dll", 19, L"en", 0x9, "en", TRUE); m = open("parent for a child", L"r.dll", 0); find("", m, 100, 1, 0x809); find("", m, 100, 1, 0x409); find("", m, 100, 1, 0x9);
    for (i = 0; i < 18; i++) { while ((m = GetModuleHandleW(names[i])) && FreeLibrary(m)) ; DeleteFileW(where(NULL, names[i], L"")); DeleteFileW(where(NULL, names[i], L".mui")); for (k = 0; k < 4; k++) DeleteFileW(where(folders[k], names[i], L".mui")); }
    for (k = 0; k < 4; k++) { WCHAR p[MAX_PATH]; wsprintfW(p, L"%s\\%s", dir, folders[k]); RemoveDirectoryW(p); } printf("done\n"); RemoveDirectoryW(dir); return 0;
}
