/* SPDX-License-Identifier: MIT
 * 记事本里现在有什么字、弹没弹着对话框（M11-app.sh 的第 8 条，另开一个程序去看）：打一行 <字>|<ask 或空>。没有记事本打 none。
 * 字从 Mac 的键盘来，只会是 ASCII。x86_64-w64-mingw32-gcc -Os -s -static -o text.exe text.c -luser32 */
#include <windows.h>
#include <stdio.h>
int main(void)
{
    char words[200] = ""; HWND note = FindWindowA("Notepad", NULL), edit = note ? FindWindowExA(note, NULL, "Edit", NULL) : NULL;
    if (!note) { printf("none\n"); return 1; }
    /* 别的程序的窗口里的字，GetWindowText 不给，要发消息拿 */
    if (edit) SendMessageA(edit, WM_GETTEXT, sizeof words, (LPARAM)words);
    printf("%s|%s\n", words, FindWindowA("#32770", NULL) ? "ask" : "");
    return 0;
}
