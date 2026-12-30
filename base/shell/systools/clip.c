/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands「clip」、Using the Clipboard、Standard Clipboard Formats。
 * 只通过环境的 Win32 剪贴板交接，先收完标准输入再打开剪贴板。 */
#include "common.h"

static HGLOBAL text(BYTE *raw, DWORD size)
{
    /* 微软 MultiByteToWideChar。cmd /u 的 UTF-16LE 和带签名的 UTF-8 优先；
     * 同目录工具重定向是 UTF-8，不能解成 UTF-8 的用控制台输出代码页。 */
    BOOL wide = size >= 2 && raw[0] == 0xff && raw[1] == 0xfe;
    if (wide) { raw += 2; size -= 2; }
    else if (size >= 3 && !memcmp(raw, "\xef\xbb\xbf", 3)) { raw += 3; size -= 3; }
    else if (!(size % 2) && memchr(raw, 0, size)) wide = TRUE;
    UINT cp = CP_UTF8;
    DWORD flags = MB_ERR_INVALID_CHARS;
    int count = 0;
    if (wide) {
        if (size % 2) return NULL;
        count = size / 2;
    } else if (size) {
        count = MultiByteToWideChar(cp, flags, (char *)raw, size, NULL, 0);
        if (!count) {
            cp = GetConsoleOutputCP();
            if (!cp) cp = CP_OEMCP;
            flags = 0;
            count = MultiByteToWideChar(cp, flags, (char *)raw, size, NULL, 0);
            if (!count) return NULL;
        }
    }
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, (count+1) * sizeof(WCHAR));
    if (!data) return NULL;
    WCHAR *p = GlobalLock(data);
    if (!p) { GlobalFree(data); return NULL; }
    BOOL ok = TRUE;
    if (wide) memcpy(p, raw, size);
    else if (count) ok = MultiByteToWideChar(cp, flags, (char *)raw, size, p, count) == count;
    p[count] = 0;
    if (wcslen(p) != (size_t)count) ok = FALSE;
    GlobalUnlock(data);
    if (!ok) { GlobalFree(data); return NULL; }
    return data;
}

static HGLOBAL read_input(void)
{
    HANDLE input = GetStdHandle(STD_INPUT_HANDLE);
    DWORD mode;
    if (GetConsoleMode(input, &mode)) return NULL;
    BYTE buf[16384], *data = NULL;
    DWORD cap = 0, size = 0, n;
    for (;;) {
        if (!ReadFile(input, buf, sizeof(buf), &n, NULL)) {
            if (GetLastError() == ERROR_BROKEN_PIPE) break;
            free(data);
            return NULL;
        }
        if (!n) break;
        if (size + n > cap) {
            if (cap >= 32 * 1024 * 1024) { free(data); return NULL; }
            cap = cap ? cap * 2 : sizeof(buf);
            BYTE *larger = realloc(data, cap);
            if (!larger) { free(data); return NULL; }
            data = larger;
        }
        memcpy(data+size, buf, n);
        size += n;
    }
    HGLOBAL block = size ? text(data, size) : NULL;
    free(data);
    return block;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 2 && same(argv[1], L"/?")) return !put(L"<command> | clip\r\nclip < <file>\r\n");
    if (argc != 1) return 1;
    HGLOBAL data = read_input();
    if (!data) return 1;
    /* 微软 OpenClipboard、EmptyClipboard：NULL 打开再清空会没有主人。
     * 用只收消息的窗口，不显示。SetClipboardData 成功后所有权交给系统。 */
    HWND owner = CreateWindowExW(0, L"STATIC", NULL, 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    BOOL sent = FALSE;
    if (owner && OpenClipboard(owner)) {
        sent = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, data);
        CloseClipboard();
    }
    if (owner) DestroyWindow(owner);
    if (!sent) GlobalFree(data);
    return !sent;
}
