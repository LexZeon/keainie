/* SPDX-License-Identifier: MIT
 * 文档「KUSER_SHARED_DATA structure」：0x7ffe0000 那一页每个程序都直接读得到。运行库、防篡改、任务管理器一类的软件从这里取系统目录、
 * 版本号、处理器特性，不调系统函数。一栏一栏对：跟别的函数答得一致的说「对」，跟着机器走的只说是不是 0。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

#define AT(type, offset) (*(const volatile type *)(0x7ffe0000 + (offset)))

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "fields"; HMODULE nt = GetModuleHandleA("ntdll");
    if (!strcmp(what, "fields")) {
        RTL_OSVERSIONINFOEXW v = {sizeof v}; WCHAR root[MAX_PATH]; SYSTEM_INFO si; MEMORYSTATUSEX m = {sizeof m}; LARGE_INTEGER f; int bad = 0, set = 0; TIME_ZONE_INFORMATION z; DWORD zone = GetTimeZoneInformation(&z);
        ((LONG (WINAPI *)(void *))(void *)GetProcAddress(nt, "RtlGetVersion"))(&v); GetWindowsDirectoryW(root, MAX_PATH); GetNativeSystemInfo(&si); GlobalMemoryStatusEx(&m); QueryPerformanceFrequency(&f);
        printf("000 旧钟低 零%d 乘数 %lx\n", !AT(ULONG, 0), AT(ULONG, 4));
        printf("02c 映像号 %x %x\n", AT(USHORT, 0x2c), AT(USHORT, 0x2e));
        printf("030 系统目录 [%ls] 对%d\n", (const WCHAR *)0x7ffe0030, !lstrcmpiW((const WCHAR *)0x7ffe0030, root));
        printf("238 栈深 %lx 密码指数 %lx 时区号 %lx 对%d 大页 %lx\n", AT(ULONG, 0x238), AT(ULONG, 0x23c), AT(ULONG, 0x240), AT(ULONG, 0x240) == zone, AT(ULONG, 0x244));
        printf("248 %lx %lx 种子零%d %lx 时区戳零%d\n", AT(ULONG, 0x248), AT(ULONG, 0x24c), !AT(ULONG64, 0x250), AT(ULONG, 0x258), !AT(ULONG, 0x25c));
        printf("260 内部版本 低对%d 高 %lx 产品 %lx 对%d 有效 %x 处理器 %x\n", (AT(ULONG, 0x260) & 0xffff) == v.dwBuildNumber, AT(ULONG, 0x260) >> 16, AT(ULONG, 0x264) > 1, AT(ULONG, 0x264) == v.wProductType, AT(UCHAR, 0x268), AT(USHORT, 0x26a));
        printf("26c 版本 %lu.%lu 对%d\n", AT(ULONG, 0x26c), AT(ULONG, 0x270), AT(ULONG, 0x26c) == v.dwMajorVersion);
        for (int i = 0; i < 64; i++) { set += AT(UCHAR, 0x274 + i) != 0; bad += (AT(UCHAR, 0x274 + i) != 0) != (IsProcessorFeaturePresent(i) != 0); } printf("274 特性 几样零%d 不对%d\n", !set, bad);
        printf("2b4 %lx %lx 滑 %lx 别的架构 %lx 开机次数零%d 到期 %llx\n", AT(ULONG, 0x2b4), AT(ULONG, 0x2b8), AT(ULONG, 0x2bc), AT(ULONG, 0x2c0), !AT(ULONG, 0x2c4), AT(ULONG64, 0x2c8));
        printf("2d0 套件 低16对%d 高 %lx 内核调试 %x 防执行 %x 让一下几拍零%d\n", (AT(ULONG, 0x2d0) & 0xffff) == v.wSuiteMask, AT(ULONG, 0x2d0) >> 16, AT(UCHAR, 0x2d4), AT(UCHAR, 0x2d5), !AT(USHORT, 0x2d6));
        printf("2d8 前台会话对%d %lx 上回输入零%d 内存页对%d\n", AT(ULONG, 0x2d8) == WTSGetActiveConsoleSessionId(), AT(ULONG, 0x2e0), !AT(ULONG, 0x2e4), AT(ULONG, 0x2e8) >> 8 == m.ullTotalPhys >> 20 || (AT(ULONG, 0x2e8) >> 8) + 1 == m.ullTotalPhys >> 20);
        printf("2ec 安全模式 %x 虚拟化 %x 标志 %lx %lx\n", AT(UCHAR, 0x2ec), AT(UCHAR, 0x2ed), AT(ULONG, 0x2f0), AT(ULONG, 0x2f4));
        printf("2f8 试 %llx 计数频率 %llx 对%d 系统调用 %lx %lx\n", AT(ULONG64, 0x2f8), AT(ULONG64, 0x300), AT(LONG64, 0x300) == f.QuadPart, AT(ULONG, 0x308), AT(ULONG, 0x30c));
        { ULONG64 t = GetTickCount64(), s = AT(ULONG64, 0x320) * AT(ULONG, 4) >> 24; printf("320 钟对%d 饼干零%d %lx 前台进程零%d\n", s - t + 40 < 80, !AT(ULONG, 0x330), AT(ULONG, 0x334), !AT(ULONG64, 0x338)); }
        printf("36c 飞地 %lx %lx %lx %lx 遥测零%d 记录", AT(ULONG, 0x36c), AT(ULONG, 0x370), AT(ULONG, 0x374), AT(ULONG, 0x378), !AT(ULONG, 0x37c)); for (int i = 0; i < 16; i++) printf(" %x", AT(USHORT, 0x380 + 2 * i)); printf("\n");
        printf("3a0 %lx 语言 %lx 处理器 %lx %lx 偏零%d %d\n", AT(ULONG, 0x3a0), AT(ULONG, 0x3a4), AT(ULONG, 0x3a8), AT(ULONG, 0x3ac), !AT(ULONG64, 0x3b0), !AT(ULONG64, 0x3b8));
        printf("3c0 几个处理器对%d 几组 %x %x 计数怎么读 %x\n", AT(ULONG, 0x3c0) == si.dwNumberOfProcessors, AT(UCHAR, 0x3c4), AT(UCHAR, 0x3c5), AT(USHORT, 0x3c6));
        printf("3c8 时区从零%d 到零%d 扩展状态 %llx %llx\n", !AT(ULONG64, 0x3c8), !AT(ULONG64, 0x3d0), AT(ULONG64, 0x3d8) ? 1ull : 0, AT(ULONG64, 0x3e0) ? 1ull : 0);
    } else if (!strcmp(what, "calls")) {
        static const char *const all[] = {"RtlGetNtSystemRoot", "RtlIsMultiSessionSku", "RtlGetSuiteMask", "RtlGetActiveConsoleId", "RtlGetCurrentServiceSessionId", "RtlGetConsoleSessionForegroundProcessId", "RtlIsStateSeparationEnabled", "RtlGetSystemGlobalData", "RtlIsMultiUsersInSessionSku", "RtlGetNtProductType", "RtlGetMultiTimePrecise", "RtlQueryUnbiasedInterruptTime", "RtlGetInterruptTimePrecise", "RtlGetSystemTimePrecise"};
        for (int i = 0; i < (int)ARRAYSIZE(all); i++) printf("%s %d\n", all[i], GetProcAddress(nt, all[i]) != NULL);
        { const WCHAR *(WINAPI *root)(void) = (void *)GetProcAddress(nt, "RtlGetNtSystemRoot"); if (root) printf("目录 [%ls] 就是共享页%d\n", root(), root() == (const WCHAR *)0x7ffe0030); }
        { ULONG (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlGetSuiteMask"); if (p) printf("套件对%d\n", p() == AT(ULONG, 0x2d0)); }
        { ULONG (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlGetActiveConsoleId"); if (p) printf("前台会话对%d\n", p() == WTSGetActiveConsoleSessionId()); }
        { ULONG (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlGetCurrentServiceSessionId"); if (p) printf("服务会话 %lx\n", p()); }
        { ULONG64 (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlGetConsoleSessionForegroundProcessId"); if (p) printf("前台进程对%d\n", p() == AT(ULONG64, 0x338)); }
        { BOOLEAN (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlIsMultiSessionSku"); if (p) printf("多会话版 %d\n", p()); }
        { BOOLEAN (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlIsMultiUsersInSessionSku"); if (p) printf("一会话多人版 %d\n", p()); }
        { BOOLEAN (WINAPI *p)(void) = (void *)GetProcAddress(nt, "RtlIsStateSeparationEnabled"); if (p) printf("分开存 %d\n", p()); }
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
