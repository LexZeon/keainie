/* oem：系统自带图标报自己是哪个库的第几号 */
#include <windows.h>
#include <stdio.h>
static void say(const char *w, HICON h) { ICONINFOEXW i = {sizeof(i)}; WCHAR *l; BOOL r; SetLastError(5); r = GetIconInfoExW(h, &i); l = wcsrchr(i.szModName, '\\'); printf("%s: %d err %lu id %d mod %ls name %ls icon %d\n", w, r, r ? 0 : GetLastError(), i.wResID, l ? l + 1 : i.szModName, i.szResName, i.fIcon); }
int main(void)
{
    char t[40]; int i; HMODULE m = GetModuleHandleW(L"user32.dll"); setvbuf(stdout, 0, _IONBF, 0);
    for (i = 32512; i < 32519; i++) { sprintf(t, "load %d", i); say(t, LoadIconW(0, MAKEINTRESOURCEW(i))); sprintf(t, "image %d", i); say(t, LoadImageW(0, MAKEINTRESOURCEW(i), IMAGE_ICON, 16, 16, LR_SHARED)); sprintf(t, "own %d", i); say(t, LoadImageW(0, MAKEINTRESOURCEW(i), IMAGE_ICON, 32, 32, 0)); }
    say("user 100", LoadIconW(m, MAKEINTRESOURCEW(100))); say("user 103", LoadImageW(m, MAKEINTRESOURCEW(103), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE)); say("zero 100", LoadIconW(0, MAKEINTRESOURCEW(100))); say("zero 103", LoadImageW(0, MAKEINTRESOURCEW(103), IMAGE_ICON, 0, 0, LR_SHARED)); say("zero 32519", LoadIconW(0, MAKEINTRESOURCEW(32519)));
    printf("same %d %d %d\n", LoadIconW(0, MAKEINTRESOURCEW(32512)) == LoadIconW(0, MAKEINTRESOURCEW(32512)), LoadIconW(0, MAKEINTRESOURCEW(32512)) == LoadIconW(m, MAKEINTRESOURCEW(100)), LoadIconW(0, MAKEINTRESOURCEW(32512)) == LoadIconW(0, MAKEINTRESOURCEW(100))); return 0;
}
