/* SPDX-License-Identifier: MIT
 * 比 8 字节短的参数，高位放垃圾（文档「x64 calling convention」的 Parameter passing：没用到的高位没定，被调的不能看）：
 * 答的要和高位是 0 时一样。每样问两遍，头一遍干净、第二遍脏。每行 HighHalf/<题>\t<干净的> <脏的>。只有 64 位才有这回事。
 * 库：-lntdll -luser32 -lgdi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef unsigned long long u64;
/* 照 8 个字节一个的样子调：高位才放得进去。没有参数用到浮点 */
typedef u64(WINAPI *Any)(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64);
static u64 high;
#define N(x) ((u64)(DWORD)(x) | high)                    /* 32 位的 */
#define B(x) ((u64)(BYTE)(x) | high | (high >> 32 << 8)) /* BOOLEAN、BYTE */
#define P(x) ((u64)(x))
#define CALL(f, ...) CALL_(((Any)(void *)(f)), __VA_ARGS__, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
#define CALL_(f, a, b, c, d, e, g, h, i, j, k, l, m, ...) f(P(a), P(b), P(c), P(d), P(e), P(g), P(h), P(i), P(j), P(k), P(l), P(m))
#define TWICE(name, ...) do { \
        high = 0; printf("HighHalf/%s\t", name); { __VA_ARGS__ } \
        high = 0xDEADBEEF00000000ull; printf(" | "); { __VA_ARGS__ } printf("\n"); fflush(stdout); } while (0)

static unsigned char room[4096];
static void clean(void) { memset(room, 0x5a, sizeof room); }
/* 写到了第几个字节 */
static int written(void) { int i = sizeof room; while (i && room[i - 1] == 0x5a) i--; return i; }
#define NT(name) GetProcAddress(GetModuleHandleA("ntdll.dll"), #name)

int main(void)
{
    HRGN all = CreateRectRgn(0, 0, 50, 50), hole = CreateRectRgn(10, 10, 20, 20);
    HANDLE event = CreateEventA(NULL, TRUE, TRUE, NULL), file, section;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bitmap = CreateBitmap(16, 16, 1, 1, NULL);
    IO_STATUS_BLOCK io;
    char path[MAX_PATH], folder[MAX_PATH];
    HWND w;

    CombineRgn(all, all, hole, RGN_DIFF); /* 四个矩形：32 + 64 个字节 */
    TWICE("region_data_short", clean(); SetLastError(0); printf("%d", (int)CALL(GetRegionData, all, N(95), room)); printf(" wrote=%d", written()););
    TWICE("region_data", clean(); printf("%d", (int)CALL(GetRegionData, all, N(96), room)); printf(" wrote=%d", written()););
    TWICE("region_create_short", HRGN made; GetRegionData(all, 96, (RGNDATA *)room); made = (HRGN)CALL(ExtCreateRegion, 0, N(95), room); printf("%d", made != NULL); if (made) DeleteObject(made););
    TWICE("region_create", HRGN made; GetRegionData(all, 96, (RGNDATA *)room); made = (HRGN)CALL(ExtCreateRegion, 0, N(96), room); printf("%d", made && EqualRgn(made, all)); if (made) DeleteObject(made););
    TWICE("bitmap_bits", clean(); printf("%d", (int)CALL(GetBitmapBits, bitmap, N(7), room)); printf(" wrote=%d", written()););
    TWICE("get_object", clean(); printf("%d", (int)CALL(GetObjectW, bitmap, N(sizeof(BITMAP)), room)); printf(" wrote=%d", written()););
    SelectObject(dc, GetStockObject(SYSTEM_FONT));
    TWICE("text_face", clean(); printf("%d", (int)CALL(GetTextFaceW, dc, N(3), room)); printf(" wrote=%d", written()););
    TWICE("pixel", printf("%lx", (DWORD)CALL(GetPixel, dc, N(-1), N(0))););
    TWICE("event_info", ULONG got = 0; clean(); printf("%lx", (DWORD)CALL(NT(NtQueryEvent), event, N(0), room, N(8), &got)); printf(" got=%lu wrote=%d", got, written()););
    TWICE("event_info_short", clean(); printf("%lx", (DWORD)CALL(NT(NtQueryEvent), event, N(0), room, N(4), 0)); printf(" wrote=%d", written()););
    TWICE("object_type_short", clean(); printf("%lx", (DWORD)CALL(NT(NtQueryObject), event, N(2), room, N(16), 0)); printf(" wrote=%d", written() > 16););
    TWICE("process_info_short", clean(); printf("%lx", (DWORD)CALL(NT(NtQueryInformationProcess), -1, N(0), room, N(47), 0)); printf(" wrote=%d", written()););
    TWICE("process_info", ULONG got = 0; printf("%lx", (DWORD)CALL(NT(NtQueryInformationProcess), -1, N(0), room, N(48), &got)); printf(" got=%lu", got););
    TWICE("system_info_short", clean(); printf("%lx", (DWORD)CALL(NT(NtQuerySystemInformation), N(0), room, N(32), 0)); printf(" wrote=%d", written()););
    TWICE("wait", LARGE_INTEGER none = { 0 }; ResetEvent(event); printf("%lx", (DWORD)CALL(NT(NtWaitForSingleObject), event, B(0), &none)););
    TWICE("wait_many", LARGE_INTEGER none = { 0 }; SetEvent(event); printf("%lx", (DWORD)CALL(NT(NtWaitForMultipleObjects), N(1), &event, N(1), B(0), &none)););
    TWICE("create_event", HANDLE made = 0; DWORD status = (DWORD)CALL(NT(NtCreateEvent), &made, N(EVENT_ALL_ACCESS), 0, N(1), B(0)); printf("%lx set=%lx", status, WaitForSingleObject(made, 0)); CloseHandle(made););
    TWICE("allocate", void *at = NULL; SIZE_T size = 4096; DWORD status = (DWORD)CALL(NT(NtAllocateVirtualMemory), -1, &at, 0, &size, N(MEM_COMMIT | MEM_RESERVE), N(PAGE_READWRITE)); printf("%lx size=%llx", status, (u64)size); VirtualFree(at, 0, MEM_RELEASE););
    TWICE("read_memory", SIZE_T got = 0; clean(); printf("%lx", (DWORD)CALL(NT(NtReadVirtualMemory), -1, path, room, 7, &got)); printf(" got=%d", (int)got););

    GetTempPathA(sizeof folder, folder);
    GetTempFileNameA(folder, "hh", 0, path);
    file = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    TWICE("write", LARGE_INTEGER from = { 0 }; printf("%lx", (DWORD)CALL(NT(NtWriteFile), file, 0, 0, 0, &io, "0123456789", N(10), &from, 0)); printf(" did=%d", (int)io.Information););
    TWICE("read", LARGE_INTEGER from = { 0 }; clean(); printf("%lx", (DWORD)CALL(NT(NtReadFile), file, 0, 0, 0, &io, room, N(4), &from, 0)); printf(" did=%d wrote=%d", (int)io.Information, written()););
    TWICE("file_info_short", clean(); printf("%lx", (DWORD)CALL(NT(NtQueryInformationFile), file, &io, room, N(23), N(5))); printf(" wrote=%d", written()););
    TWICE("volume_info", clean(); printf("%lx", (DWORD)CALL(NT(NtQueryVolumeInformationFile), file, &io, room, N(8), N(4))); printf(" wrote=%d", written()););
    /* 锁一段：Key 是 ULONG（文档「NtLockFile」），锁和解锁高位不一样也对得上 */
    TWICE("lock", LARGE_INTEGER from = { 0 }; LARGE_INTEGER some = { .QuadPart = 4 }; printf("%lx", (DWORD)CALL(NT(NtLockFile), file, 0, 0, 0, &io, &from, &some, N(7), B(1), B(1))); printf(" %lx", (DWORD)CALL(NT(NtUnlockFile), file, &io, &from, &some, 7)););
    TWICE("section", LARGE_INTEGER size = { .QuadPart = 4096 }; section = NULL; printf("%lx", (DWORD)CALL(NT(NtCreateSection), &section, N(SECTION_ALL_ACCESS), 0, &size, N(PAGE_READWRITE), N(SEC_COMMIT), 0)); void *at = NULL; SIZE_T many = 0; printf(" %lx", (DWORD)CALL(NT(NtMapViewOfSection), section, -1, &at, 0, 0, 0, &many, N(1), N(0), N(PAGE_READWRITE))); printf(" %llx", (u64)many); UnmapViewOfFile(at); CloseHandle(section););

    w = CreateWindowExA(0, "STATIC", "high", WS_POPUP, 1, 2, 30, 40, NULL, NULL, NULL, NULL);
    TWICE("window_long", printf("%lx", (DWORD)CALL(GetWindowLongW, w, N(GWL_STYLE))););
    TWICE("set_pos", RECT r; printf("%d", (int)CALL(SetWindowPos, w, 0, N(-5), N(6), N(70), N(80), N(SWP_NOZORDER | SWP_NOACTIVATE))); GetWindowRect(w, &r); printf(" %ld,%ld,%ld,%ld", r.left, r.top, r.right, r.bottom););
    TWICE("move", RECT r; printf("%d", (int)CALL(MoveWindow, w, N(-9), N(8), N(33), N(44), N(0))); GetWindowRect(w, &r); printf(" %ld,%ld,%ld,%ld", r.left, r.top, r.right, r.bottom););
    TWICE("class_name", clean(); printf("%d", (int)CALL(GetClassNameW, w, room, N(4))); printf(" wrote=%d", written()););
    TWICE("text", clean(); printf("%d", (int)CALL(GetWindowTextW, w, room, N(9))); printf(" wrote=%d", written()););
    TWICE("post", MSG m; printf("%d", (int)CALL(PostMessageW, w, N(WM_USER + 1), 0x123456789Aull, 0x1ABCDEF012ull)); printf(" %d", (int)CALL(PeekMessageW, &m, w, N(WM_USER + 1), N(WM_USER + 1), N(PM_REMOVE))); printf(" %x %llx %llx", m.message, (u64)m.wParam, (u64)m.lParam););
    TWICE("send", printf("%d", (int)CALL(SendMessageW, w, N(WM_GETTEXTLENGTH), 0, 0)););
    TWICE("enable", printf("%d", (int)CALL(EnableWindow, w, N(0))); printf(" %d", IsWindowEnabled(w)); EnableWindow(w, TRUE););
    TWICE("metrics", printf("%d", (int)CALL(GetSystemMetrics, N(SM_CXICON))););
    TWICE("spi", UINT lines = 0; printf("%d", (int)CALL(SystemParametersInfoW, N(SPI_GETWHEELSCROLLLINES), N(0), &lines, N(0))); printf(" %u", lines););
    DestroyWindow(w);
    return 0;
}
