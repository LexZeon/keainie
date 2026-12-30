// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0344、微软「SHFileOperationW」「MessageBoxW」。照 daily-dialog.py 直接测补丁里的函数。
// 用计数器代替弹窗和删除，不打开文件。第一问每次都同意，第二问必须另算。
#include <stdio.h>
#include <string.h>
#include <wchar.h>

typedef int BOOL;
typedef unsigned DWORD;
typedef wchar_t WCHAR;
struct item_id { int number; };
typedef struct { DWORD attributes; WCHAR *szFullPath; BOOL bFromWildcard, bExists; struct item_id confirmed; } FILE_ENTRY;
typedef struct { DWORD dwNumFiles; FILE_ENTRY *feFiles; } FILE_LIST;
typedef struct { DWORD fFlags; BOOL fAnyOperationsAborted; } SHFILEOPSTRUCTW, *LPSHFILEOPSTRUCTW;

enum { FALSE = 0, TRUE = 1, ERROR_SUCCESS = 0, ERROR_FILE_NOT_FOUND = 2, ERROR_SHARING_VIOLATION = 32,
       DE_OPCANCELLED = 0x75, DE_INVALIDFILES = 0x7c, MAX_PATH = 260,
       FOF_ALLOWUNDO = 64, FOF_NOCONFIRMATION = 16, FOF_FILESONLY = 128, FOF_NOERRORUI = 1024,
       FOF_WANTNUKEWARNING = 16384, MB_YESNO = 4, MB_DEFBUTTON2 = 256, MB_ICONWARNING = 48, IDYES = 6 };
static int confirmed, recycled;
static int fake_result, answer, changed, asked, deleted;
#define ARRAY_SIZE(a) (sizeof(a)/sizeof(*(a)))
// 修补前再跑一遍，模拟没有 WINEHOMEDIR。
#define is_trash_available() FALSE
#define SHELL_ConfirmDialogW(...) (++asked, answer == IDYES)
#define trash_mode() 1
#define trash_file(path, moved, size) (++recycled, fake_result)
#define confirm_delete_list(...) (++confirmed, TRUE)
#define IsAttribFile(a) TRUE
#define PathIsRootW(p) FALSE
#define get_item_id(p, follow, id) ((id)->number = (asked && changed == 1) || (confirmed && changed == 2), TRUE)
#define GetFileAttributesW(p) 0u
#define is_dir_link(...) FALSE
#define delete_dir_link(p) (++deleted, 0)
#define DeleteFileW(p) (++deleted, TRUE)
#define SHNotifyDeleteFileW(p) (++deleted, 0)
#define GetLastError() 1
#define SHELL_DeleteDirectoryW(...) (++deleted, 0)
#define MessageBoxW(h, text, title, style) ((style) & MB_DEFBUTTON2 ? (++asked, answer) : 0)
// 只验选择，宽字符串格式由 Windows 运行库负责。
#define swprintf(dst, ...) ((void)(dst), 1)
#include "trash-delete.inc"

static int test(int flags, int reply, int button, int swap, int prompts, int remove, int cancel)
{
    FILE_ENTRY file = {0, L"C:\\sample", FALSE, TRUE};
    FILE_LIST list = {1, &file};
    SHFILEOPSTRUCTW op = {flags, FALSE};
    fake_result = reply;
    answer = button;
    changed = swap;
    confirmed = recycled = asked = deleted = 0;
    int rc = delete_files(&op, &list, NULL);
    return (swap != 2 || !recycled) && asked == prompts && deleted == remove && op.fAnyOperationsAborted == cancel &&
           rc == (cancel ? DE_OPCANCELLED : reply == 5 ? ERROR_SHARING_VIOLATION : 0);
}

int main(void)
{
    const int undo = FOF_ALLOWUNDO;
    int pass = test(undo, 1, 0, 0, 0, 0, 0)
             // GetFileInformationByHandle：第一次确认回收期间换了同名文件。
             + test(undo, 1, IDYES, 2, 0, 0, 1)
             + test(undo, 0, IDYES, 0, 0, 0, 1)
             + test(undo, 4, 0, 0, 1, 0, 1)
             + test(undo, 4, IDYES, 0, 1, 1, 0)
             + test(undo, 4, IDYES, 1, 1, 0, 1)
             + test(undo | FOF_NOCONFIRMATION, 4, IDYES, 0, 0, 0, 1)
             + test(undo | FOF_NOERRORUI, 4, IDYES, 0, 0, 0, 1)
             + test(undo | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING, 4, IDYES, 0, 0, 0, 1)
             + test(FOF_NOCONFIRMATION, 4, 0, 0, 0, 1, 0)
             // 有人开着：直接说，不问要不要永久删除。
             + test(undo, 5, IDYES, 0, 0, 0, 0);
    printf("confirm %d/11\n", pass);
    return pass != 11;
}
