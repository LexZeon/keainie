// SPDX-License-Identifier: MIT
// 依据 NtQueryVolumeInformationFile、FileIsRemoteDeviceInformation。只读查卷，
// 用本题和所在卷，不从命令行收路径。不输出名字、序列号、机器或账户信息。
#define wmain bounds
#define probe bounds_probe
#define block bounds_block
#include "../volbounds.c"
#undef block
#undef probe
#undef wmain
#define wmain labels
#define probe label_probe
#include "../sharelabel.c"
#undef probe
#undef wmain
#define wmain remote
#include "../remotevol.c"
#undef wmain

int main(void)
{
    WCHAR exe[MAX_PATH], root[MAX_PATH], folder[] = L".";
    DWORD n = GetModuleFileNameW(NULL, exe, MAX_PATH);
    if (!n || n >= MAX_PATH || !GetVolumePathNameW(exe, root, MAX_PATH)) return 1;
    WCHAR *a[] = {exe, root, folder, exe};
    WCHAR *b[] = {exe, folder, exe};
    WCHAR *c[] = {exe, exe, folder};
    int x = labels(4, a);
    int y = bounds(3, b);
    int z = remote(3, c);
    return x | (y << 4) | (z << 8);
}
