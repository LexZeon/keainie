/* SPDX-License-Identifier: MIT
 * 32 位程序问 Vulkan 要自己备好数组的属性，和要一个只对齐到 4 字节的句柄。官方的 vulkaninfo 32 位版两处都碰到。
 * 依据：Vulkan 规范 VkPhysicalDeviceVulkan14Properties（pCopySrcLayouts 是空就答个数，不是空就最多写 copySrcLayoutCount 个）；
 * 微软「x86 stack usage」：32 位栈上的 64 位变量只保证 4 字节对齐。
 * 只问规范定死的，不问显卡各自的数，所以答案不用问真机：vkprops.expected.txt */
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define UNTOUCHED 0x5a5a5a5a
typedef unsigned __int64 Handle;
typedef struct { int type; const void *next; const char *app; UINT version; const char *engine; UINT engine_version, api; } App;
typedef struct { int type; const void *next; UINT flags; const App *app; UINT layers; const char **layer; UINT count; const char **name; } Create;
typedef struct { int type; void *next; Handle data[256]; } Properties;
typedef struct
{
    int type;
    void *next;
    UINT before[19]; /* lineSubPixelPrecisionBits 到 defaultRobustnessImages */
    UINT source_count;
    UINT *source;
    UINT target_count;
    UINT *target;
    BYTE uuid[16];
    UINT identical;
} Core14;
typedef struct { int type; const void *next; UINT flags; HINSTANCE instance; HWND window; } Win32;

int main(void)
{
    static const char *names[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    static Properties all;
    static UINT source[256], target[256];
    App app = {0, NULL, "vkprops", 1, NULL, 0, (1 << 22) | (4 << 12)};
    Create create = {1, NULL, 0, &app, 0, NULL, 2, names};
    Core14 core = {56};
    HMODULE m = LoadLibraryA("vulkan-1.dll");
    void *(WINAPI *get)(void *, const char *) = (void *)GetProcAddress(m, "vkGetInstanceProcAddr");
    int (WINAPI *make)(const Create *, const void *, void **) = (void *)get(NULL, "vkCreateInstance");
    int (WINAPI *devices)(void *, UINT *, void **);
    int (WINAPI *surface)(void *, const Win32 *, const void *, void *);
    void (WINAPI *properties)(void *, Properties *);
    void (WINAPI *drop)(void *, Handle, const void *);
    void *instance = NULL, *device = NULL;
    UINT n = 1, sources, targets, i, written = 0;
    DWORD slot[5] = {UNTOUCHED, UNTOUCHED, UNTOUCHED, UNTOUCHED, UNTOUCHED};
    DWORD *odd = slot + (((UINT_PTR)slot & 7) ? 2 : 1); /* 对 8 字节错开 4 */
    Win32 window = {1000009000};
    Handle made;
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("建实例 %d\n", make(&create, NULL, &instance));
    devices = (void *)get(instance, "vkEnumeratePhysicalDevices");
    properties = (void *)get(instance, "vkGetPhysicalDeviceProperties2");
    surface = (void *)get(instance, "vkCreateWin32SurfaceKHR");
    drop = (void *)get(instance, "vkDestroySurfaceKHR");
    printf("有显卡 %d\n", devices(instance, &n, &device) >= 0 && n);

    all.type = 1000059001;
    all.next = &core;
    properties(device, &all);
    sources = core.source_count;
    targets = core.target_count;
    printf("只问个数：有 %d %d 指针还空 %d\n", sources && sources < 256, targets && targets < 256, !core.source && !core.target);
    memset(source, 0x5a, sizeof(source));
    memset(target, 0x5a, sizeof(target));
    core.source = source;
    core.target = target;
    properties(device, &all);
    for (i = 0; i < 256; ++i) written += (source[i] != UNTOUCHED) + (target[i] != UNTOUCHED);
    printf("给了数组：个数没变 %d 写满 %d 指针还是我的 %d\n", core.source_count == sources && core.target_count == targets,
           written == sources + targets, core.source == source && core.target == target);
    memset(source, 0x5a, sizeof(source));
    core.source_count = 1;
    properties(device, &all);
    printf("只给一格：写了 %u 后面没动 %d\n", core.source_count, source[0] != UNTOUCHED && source[1] == UNTOUCHED);

    window.instance = GetModuleHandleA(NULL);
    window.window = CreateWindowA("static", "", WS_POPUP, 0, 0, 64, 64, NULL, NULL, window.instance, NULL);
    printf("错开 %u 建表面 %d", (UINT)((UINT_PTR)odd & 7), surface(instance, &window, NULL, odd));
    memcpy(&made, odd, sizeof(made));
    printf(" 句柄写上了 %d 旁边没动 %d\n", made && made != 0x5a5a5a5a5a5a5a5aull, odd[-1] == UNTOUCHED && odd[2] == UNTOUCHED);
    drop(instance, made, NULL);
    puts("END");
    return 0;
}
