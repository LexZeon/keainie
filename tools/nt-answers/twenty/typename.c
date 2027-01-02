#include <windows.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <stdio.h>
/* 类型名从哪来：默认值、FriendlyTypeName 的各种写法、都没有时怎么说 */
static void put(const WCHAR *key, const WCHAR *val, DWORD type, const WCHAR *s)
{
    WCHAR k[300]; HKEY h; wsprintfW(k, L"Software\\Classes\\%s", key);
    if (RegCreateKeyExW(HKEY_CURRENT_USER, k, 0, 0, 0, KEY_ALL_ACCESS, 0, &h, 0)) return;
    if (s) RegSetValueExW(h, val, 0, type, (const BYTE *)s, (lstrlenW(s) + 1) * 2);
    RegCloseKey(h);
}
static void ask(const WCHAR *ext)
{
    WCHAR f[64], b[300]; SHFILEINFOW s; DWORD n; HRESULT r; DWORD_PTR q;
    wsprintfW(f, L"qq%s", ext); memset(&s, 0, sizeof(s));
    q = SHGetFileInfoW(f, FILE_ATTRIBUTE_NORMAL, &s, sizeof(s), SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES);
    printf("%ls info %d [%ls]", ext, (int)q, s.szTypeName);
    n = 300; b[0] = 0; r = AssocQueryStringW(0, ASSOCSTR_FRIENDLYDOCNAME, ext, 0, b, &n);
    printf(" doc %08lx [%ls] %lu", r, r ? L"" : b, r ? 0 : n);
    n = 300; b[0] = 0; r = AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_FRIENDLYDOCNAME, ext, 0, b, &n);
    printf(" known %08lx [%ls]", r, r ? L"" : b);
    n = 300; b[0] = 0; r = AssocQueryStringW(0, ASSOCSTR_FRIENDLYDOCNAME, ext, L"open", b, &n);
    printf(" open %08lx [%ls]\n", r, r ? L"" : b);
}
int main(void)
{
    static const WCHAR *const all[] = {L".kq1", L".kq2", L".kq3", L".kq4", L".kq5", L".kq6", L".kq7", L".kq8", L".kq9", L".kqa", L".kqb", L".kqc", L".kqd", L".kqnone", L".dll", L".cpl", L".ini", L".ico", L".cur", L".js", L".sys", L".ttf", L".otf", L".hlp", L".nfo", L".exe", L".txt", L".reg", L".scr"};
    int i; setvbuf(stdout, 0, _IONBF, 0); CoInitialize(0);
    for (i = 0; i < 12; i++) { WCHAR c[20]; wsprintfW(c, L"kq.type%d", i + 1); put(all[i], L"", REG_SZ, c); }
    put(L"kq.type1", L"", REG_SZ, L"Plain One");
    put(L"kq.type2", L"", REG_SZ, L"Plain Two"); put(L"kq.type2", L"FriendlyTypeName", REG_SZ, L"Friendly Two");
    put(L"kq.type3", L"FriendlyTypeName", REG_SZ, L"Friendly Three");
    put(L"kq.type4", L"", REG_SZ, L"Plain Four"); put(L"kq.type4", L"FriendlyTypeName", REG_SZ, L"@C:\\Windows\\System32\\kernel32.dll,-9999");
    put(L"kq.type5", L"", REG_SZ, L"Plain Five"); put(L"kq.type5", L"FriendlyTypeName", REG_EXPAND_SZ, L"%SystemRoot% Five");
    put(L"kq.type6", L"", REG_SZ, L"Plain Six"); put(L"kq.type6", L"FriendlyTypeName", REG_SZ, L"%SystemRoot% Six");
    put(L"kq.type7", L"", REG_SZ, L"Plain Seven"); put(L"kq.type7", L"FriendlyTypeName", REG_SZ, L"");
    put(L"kq.type8", L"", REG_SZ, L""); put(L"kq.type8", L"FriendlyTypeName", REG_SZ, L"Friendly Eight");
    put(L"kq.type9", 0, 0, 0);
    put(L"kq.type10", L"", REG_SZ, L"Plain Ten"); put(L"kq.type10", L"FriendlyTypeName", REG_SZ, L"@nosuch.dll,-1");
    put(L"kq.type11", L"", REG_SZ, L"@%SystemRoot%\\System32\\kernel32.dll,-9999");
    /* 12：类名没登记；13：扩展名自己写名字 */
    put(L".kqd", L"FriendlyTypeName", REG_SZ, L"Own Friendly");
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_FLUSH, 0, 0);
    for (i = 0; i < sizeof(all) / sizeof(*all); i++) ask(all[i]);
    for (i = 0; i < 13; i++) { WCHAR k[99]; wsprintfW(k, L"Software\\Classes\\%s", all[i]); RegDeleteTreeW(HKEY_CURRENT_USER, k); wsprintfW(k, L"Software\\Classes\\kq.type%d", i + 1); RegDeleteTreeW(HKEY_CURRENT_USER, k); }
    printf("end\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
