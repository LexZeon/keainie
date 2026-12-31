/* SPDX-License-Identifier: MIT */
/* 一个文件自己身上有好几种语言的同一份资源，没指名语言时给哪一份：线程说的界面语言、进程说的、线程的地区各管多少。
 * 资源写在自己的一份拷贝里（UpdateResource），当数据装。 */
#include <windows.h>
#include <stdio.h>
static HMODULE m;
static void find(const char *what, WORD type, WORD lang)
{
    HRSRC r; HGLOBAL g; SetLastError(0xdead); r = FindResourceExW(m, MAKEINTRESOURCEW(type), MAKEINTRESOURCEW(1), lang);
    if (!r) { printf("%s, %u, %x: none %lu\n", what, type, lang, GetLastError()); return; } g = LoadResource(m, r); printf("%s, %u, %x: %.4s\n", what, type, lang, (char *)LockResource(g));
}
static void every(const char *what) { find(what, 100, 0); find(what, 101, 0); find(what, 102, 0); find(what, 103, 0); find(what, 100, 0x400); find(what, 100, 0x800); }
int main(void)
{
    static const struct { WORD type, lang; const char *tag; } r[] = {{100, 0x407, "0407"}, {100, 0x409, "0409"}, {100, 0x40c, "040c"}, {100, 0x411, "0411"}, {100, 0, "0000"}, {101, 0x407, "0407"}, {101, 0x40c, "040c"}, {101, 0x411, "0411"}, {102, 0x7, "0007"}, {102, 0x9, "0009"}, {102, 0xc0c, "0c0c"}, {103, 0x407, "0407"}, {103, 0x409, "0409"}, {103, 0x40c, "040c"}, {103, 0x411, "0411"}};
    WCHAR path[MAX_PATH], me[MAX_PATH]; HANDLE u; unsigned i; ULONG n; LCID was = GetThreadLocale(); static const WORD langs[] = {0x409, 0x809, 0xc0c, 0x80c, 0x410, 0x9, 0x7f};
    setvbuf(stdout, NULL, _IONBF, 0); GetTempPathW(MAX_PATH, path); wsprintfW(path + lstrlenW(path), L"reslang%lu.dll", GetCurrentProcessId()); GetModuleFileNameW(NULL, me, MAX_PATH); CopyFileW(me, path, FALSE); u = BeginUpdateResourceW(path, TRUE);
    for (i = 0; i < sizeof(r) / sizeof(*r); i++) UpdateResourceW(u, MAKEINTRESOURCEW(r[i].type), MAKEINTRESOURCEW(1), r[i].lang, (void *)r[i].tag, 4); printf("written %d\n", EndUpdateResourceW(u, FALSE)); m = LoadLibraryExW(path, NULL, LOAD_LIBRARY_AS_DATAFILE); printf("loaded %d\n", !!m);
    every("nothing said"); for (i = 0; i < 7; i++) { find("asked for", 100, langs[i]); find("asked for", 102, langs[i]); find("asked for", 103, langs[i]); }
    SetThreadLocale(0x40c); every("locale french"); SetThreadPreferredUILanguages(8, L"de-DE\0", &n); every("locale french, thread german"); SetThreadLocale(was); every("thread german");
    SetThreadPreferredUILanguages(8, L"it-IT\0ja-JP\0", &n); every("thread italian and japanese"); SetThreadPreferredUILanguages(8, NULL, &n); SetProcessPreferredUILanguages(8, L"fr-CA\0", &n); every("process canadian french"); SetProcessPreferredUILanguages(8, NULL, &n); SetThreadUILanguage(0x411); every("the old way, japanese");
    FreeLibrary(m); DeleteFileW(path); printf("done\n"); return 0;
}
