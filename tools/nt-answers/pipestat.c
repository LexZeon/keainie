/* SPDX-License-Identifier: MIT
 * piperoot.c 的第 4、5、6、18 类只记长度。照文档 FILE_BASIC_INFORMATION、FILE_STANDARD_INFORMATION、
 * FILE_INTERNAL_INFORMATION、FILE_ALL_INFORMATION 再问内容。时间和内部号不打原值，只比是否为零、是否相同。
 * 两种位数都编，库 -lntdll。只用本进程新建的管道。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef union {
    ULONGLONG q[64];
    ULONG d[128];
    BYTE b[512];
} Room;

static NTSTATUS get(HANDLE h, int c, ULONG len, Room *out, const char *tag)
{
    IO_STATUS_BLOCK io;
    memset(&io, 0xcc, sizeof io);
    memset(out, 0xcc, sizeof *out);
    NTSTATUS s = NtQueryInformationFile(h, &io, out, len, (FILE_INFORMATION_CLASS)c);
    unsigned n = sizeof out->b;
    while (n && out->b[n - 1] == 0xcc) --n;
    printf("%s_%d_%lu\t%08lx io=%08lx info=%lx changed=%u\n",
           tag, c, len, (ULONG)s, (ULONG)io.Status, (ULONG)io.Information, n);
    return s;
}

static ULONGLONG describe(const char *tag, HANDLE h)
{
    Room b, s, id, all;
    if (!h || h == INVALID_HANDLE_VALUE) return 0;
    NTSTATUS basic = get(h, 4, 40, &b, tag);
    NTSTATUS standard = get(h, 5, 24, &s, tag);
    NTSTATUS internal = get(h, 6, 8, &id, tag);
    if (!basic)
        printf("%s_basic\t%d%d%d%d equal=%d attr=%lx tail=%lx\n", tag,
               !!b.q[0], !!b.q[1], !!b.q[2], !!b.q[3],
               b.q[0] == b.q[1] && b.q[1] == b.q[2] && b.q[2] == b.q[3], b.d[8], b.d[9]);
    if (!standard)
        printf("%s_standard\t%llu %llu %lu %u %u %02x%02x\n", tag, s.q[0], s.q[1],
               s.d[4], s.b[20], s.b[21], s.b[22], s.b[23]);
    get(h, 18, 99, &all, tag);
    get(h, 18, 100, &all, tag);
    if (!get(h, 18, sizeof all, &all, tag))
        printf("%s_all\tbasic=%d standard=%d id=%d ea=%lx access=%lx pos=%llu mode=%lx align=%lx namebytes=%lu\n",
               tag, !basic && !memcmp(&b, &all, 40), !standard && !memcmp(&s, all.b + 40, 24),
               !internal && id.q[0] == all.q[8], all.d[18], all.d[19], all.q[10], all.d[22], all.d[23], all.d[24]);
    printf("%s_id\t%d\n", tag, !internal && id.q[0] != 0);
    return internal ? 0 : id.q[0];
}

/* chromium/pipeinfo.c 的 PI/disk 和 pipemode.c 的 PM/disk 都答参数错，但 IO_STATUS_BLOCK 不同。
 * 区分只读、可写、共享、关闭时删除和正在运行的文件。 */
static void disk(const char *name, HANDLE h)
{
    if (h == INVALID_HANDLE_VALUE) { printf("%s_open\t%lu\n", name, GetLastError()); return; }
    Room data;
    get(h, 23, 8, &data, name);
    get(h, 24, 40, &data, name);
    CloseHandle(h);
}

static void compare_disks(void)
{
    WCHAR path[MAX_PATH];
    DWORD n = GetModuleFileNameW(NULL, path, MAX_PATH);
    if (n && n < MAX_PATH)
        disk("self", CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL));
    swprintf(path, MAX_PATH, L"KeainieDisk%08lx.tmp", GetCurrentProcessId());
    HANDLE h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { printf("create\t%lu\n", GetLastError()); return; }
    disk("created", h);
    disk("disk_read", CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL));
    disk("shared", CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL));
    disk("writable", CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL));
    h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("delete_open\t%lu\n", GetLastError());
        DeleteFileW(path);
    } else disk("delete", h);
}

int main(void)
{
    compare_disks();
    HANDLE root = NULL, r = NULL, w = NULL;
    OBJECT_ATTRIBUTES oa;
    UNICODE_STRING text;
    IO_STATUS_BLOCK io;
    RtlInitUnicodeString(&text, L"\\Device\\NamedPipe\\");
    InitializeObjectAttributes(&oa, &text, OBJ_CASE_INSENSITIVE, NULL, NULL);
    NTSTATUS status = NtOpenFile(&root, FILE_READ_ATTRIBUTES | SYNCHRONIZE, &oa, &io, 3, 0);
    printf("root_open\t%08lx\n", (ULONG)status);
    if (!status) {
        describe("root", root);
        CloseHandle(root);
    }
    HANDLE nul = CreateFileW(L"NUL", GENERIC_READ, 3, NULL, OPEN_EXISTING, 0, NULL);
    if (nul != INVALID_HANDLE_VALUE) {
        describe("null", nul);
        CloseHandle(nul);
    }
    WCHAR path[96];
    swprintf(path, 96, L"\\\\.\\pipe\\KeainieStat%08lx", GetCurrentProcessId());
    HANDLE server = CreateNamedPipeW(path, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                     PIPE_TYPE_BYTE, 1, 8192, 4096, 100, NULL);
    if (server == INVALID_HANDLE_VALUE) return 1;
    ULONGLONG before = describe("listening", server);
    HANDLE client = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (client == INVALID_HANDLE_VALUE) { CloseHandle(server); return 2; }
    ULONGLONG a = describe("server", server), b = describe("client", client);
    if (!CreatePipe(&r, &w, NULL, 4096)) { CloseHandle(client); CloseHandle(server); return 3; }
    ULONGLONG c = describe("read", r), d = describe("write", w);
    printf("same\tbefore=%d ends=%d anonymous=%d unrelated=%d\n", before == a, a == b, c == d, a == c);
    CloseHandle(w);
    CloseHandle(r);
    CloseHandle(client);
    CloseHandle(server);
    return 0;
}
