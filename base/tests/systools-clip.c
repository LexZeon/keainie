/* SPDX-License-Identifier: MIT
 * 微软 GetClipboardData。只在 systools.py 的无头临时环境里编、跑。
 * 同进程查写入后的内容，另起进程查交接时只比样本，不输出剪贴板文字。 */
#define wmain send_text
#include "../shell/systools/clip.c"
#undef wmain

int wmain(int argc, WCHAR **argv)
{
    if (argc == 1 && send_text(argc, argv)) return 1;
    if (!OpenClipboard(NULL)) return 2;
    HANDLE data = GetClipboardData(CF_UNICODETEXT);
    if (!data) { CloseClipboard(); return 3; }
    WCHAR *s = GlobalLock(data);
    BOOL ok = s && !wcscmp(s, L"中文\r\n");
    if (s) GlobalUnlock(data);
    CloseClipboard();
    return ok ? 0 : 4;
}
