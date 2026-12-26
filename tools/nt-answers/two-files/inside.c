/* SPDX-License-Identifier: MIT
 * 文件夹里的里面有开着的文件（只要了读的）：上层文件夹改不了名，关了就改得了。
 *   inside.exe <文件夹，写成 Z:\…\ 那样>
 * 真 Windows Server 2025 答 5（../window 的 watch_rename_over_open 是同一件事）；认开着的文件靠的东西每种盘不一样，所以四种盘都要跑（disks.sh）。 */
#include <windows.h>
#include <stdio.h>

static void move(const char *when)
{
    BOOL moved = MoveFileA("inside", "moved");
    printf("%s %lu\n", when, moved ? 0 : GetLastError());
}

int main(int argc, char **argv)
{
    HANDLE file;
    if (argc < 2 || !SetCurrentDirectoryA(argv[1])) return 2;
    CreateDirectoryA("inside", NULL);
    CreateDirectoryA("inside\\deeper", NULL);
    CloseHandle(CreateFileA("inside\\deeper\\file", GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL));
    file = CreateFileA("inside\\deeper\\file", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 2;
    move("open");
    CloseHandle(file);
    move("closed");
    return 0;
}
