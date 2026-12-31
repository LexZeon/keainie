/* SPDX-License-Identifier: MIT */
/* Windows App SDK（WinUI 3）的那些 dll 直接链着、平常程序不大用的系统函数：包名字的几个换算、没有包时怎么答、
 * 让出内存、线程池定时和等待的 Ex、功能开关、开发者模式、窗口在不在拆。
 * 照公开文档「Appmodel.h」「OfferVirtualMemory」「SetThreadpoolWaitEx」「featurestagingapi.h」写的考题；答案是真 Windows 的。
 * SPDX-License-Identifier: MIT */
/* 自己从 dll 里取，头文件里的声明让开 */
#define PackageFamilyNameFromFullName declared_PackageFamilyNameFromFullName
#define PackageFamilyNameFromId declared_PackageFamilyNameFromId
#define PackageFullNameFromId declared_PackageFullNameFromId
#define FormatApplicationUserModelId declared_FormatApplicationUserModelId
#define VerifyPackageFamilyName declared_VerifyPackageFamilyName
#define VerifyPackageFullName declared_VerifyPackageFullName
#define OpenPackageInfoByFullName declared_OpenPackageInfoByFullName
#define FindPackagesByPackageFamily declared_FindPackagesByPackageFamily
#define GetPackageFamilyNameFromToken declared_GetPackageFamilyNameFromToken
#define OfferVirtualMemory declared_OfferVirtualMemory
#define ReclaimVirtualMemory declared_ReclaimVirtualMemory
#define SetThreadpoolWaitEx declared_SetThreadpoolWaitEx
#define SetThreadpoolTimerEx declared_SetThreadpoolTimerEx
#include <windows.h>
#include <appmodel.h>
#undef PackageFamilyNameFromFullName
#undef PackageFamilyNameFromId
#undef PackageFullNameFromId
#undef FormatApplicationUserModelId
#undef VerifyPackageFamilyName
#undef VerifyPackageFullName
#undef OpenPackageInfoByFullName
#undef FindPackagesByPackageFamily
#undef GetPackageFamilyNameFromToken
#undef OfferVirtualMemory
#undef ReclaimVirtualMemory
#undef SetThreadpoolWaitEx
#undef SetThreadpoolTimerEx
#include <stdio.h>
#include <string.h>

#define F(r, m, n, a) static r (WINAPI *n) a; static void load_##n(void) { n = (void *)GetProcAddress(LoadLibraryW(m), #n); if (!n) printf(#n " is not in %ls\n", m); }
F(LONG, L"kernelbase.dll", PackageFamilyNameFromFullName, (PCWSTR, UINT32 *, PWSTR))
F(LONG, L"kernelbase.dll", PackageFamilyNameFromId, (const PACKAGE_ID *, UINT32 *, PWSTR))
F(LONG, L"kernelbase.dll", PackageFullNameFromId, (const PACKAGE_ID *, UINT32 *, PWSTR))
F(LONG, L"kernelbase.dll", FormatApplicationUserModelId, (PCWSTR, PCWSTR, UINT32 *, PWSTR))
F(LONG, L"kernelbase.dll", VerifyPackageFamilyName, (PCWSTR))
F(LONG, L"kernelbase.dll", VerifyPackageFullName, (PCWSTR))
F(LONG, L"kernelbase.dll", OpenPackageInfoByFullName, (PCWSTR, UINT32, void **))
F(LONG, L"kernelbase.dll", FindPackagesByPackageFamily, (PCWSTR, UINT32, UINT32 *, PWSTR *, UINT32 *, WCHAR *, UINT32 *))
F(LONG, L"kernelbase.dll", GetPackageFamilyNameFromToken, (HANDLE, UINT32 *, PWSTR))
F(DWORD, L"kernelbase.dll", OfferVirtualMemory, (PVOID, SIZE_T, int))
F(DWORD, L"kernelbase.dll", ReclaimVirtualMemory, (void const *, SIZE_T))
F(BOOL, L"kernelbase.dll", SetThreadpoolWaitEx, (PTP_WAIT, HANDLE, PFILETIME, PVOID))
F(BOOL, L"kernelbase.dll", SetThreadpoolTimerEx, (PTP_TIMER, PFILETIME, DWORD, DWORD))
F(BOOL, L"user32.dll", GetWindowBand, (HWND, DWORD *))
F(BOOL, L"user32.dll", IsWindowInDestroy, (HWND))

static const WCHAR *const names[] = { L"Contoso.App_1.2.3.4_x64__8wekyb3d8bbwe", L"Contoso.App_1.2.3.4_neutral_split.scale-100_8wekyb3d8bbwe", L"Contoso.App_1.2.3.4_neutral_~_8wekyb3d8bbwe", L"Contoso.App_8wekyb3d8bbwe", L"contoso.app_8WEKYB3D8BBWE", L"Co_8wekyb3d8bbwe", L"Con_8wekyb3d8bbwe",
    L"Contoso App_8wekyb3d8bbwe", L"Contoso.App_8wekyb3d8bbw", L"Contoso.App_8wekyb3d8bbwel", L"Contoso.App_8wekyb3d8bbwu", L"Contoso.App", L"", L"_8wekyb3d8bbwe", L"Contoso.App_1.2.3_x64__8wekyb3d8bbwe", L"Contoso.App_1.2.3.65536_x64__8wekyb3d8bbwe", L"Contoso.App_01.2.3.4_x64__8wekyb3d8bbwe", L"Contoso.App_1.2.3.4_mips__8wekyb3d8bbwe", L"Contoso.App_1.2.3.4_ARM64__8wekyb3d8bbwe",
    L"Contoso.App_1.2.3.4_x64_8wekyb3d8bbwe", L"Contoso.App_1.2.3.4_x64__8wekyb3d8bbwe_", L"Con-toso.9_8wekyb3d8bbwe", L"Contoso..App_8wekyb3d8bbwe", L"Contoso.App._8wekyb3d8bbwe", L".Contoso_8wekyb3d8bbwe", L"con.app_8wekyb3d8bbwe", L"A12345678901234567890123456789012345678901234567890_8wekyb3d8bbwe", L"A1234567890123456789012345678901234567890123456789_8wekyb3d8bbwe" };

static void CALLBACK waited(PTP_CALLBACK_INSTANCE i, void *c, PTP_WAIT w, TP_WAIT_RESULT r) { InterlockedIncrement(c); }
static void CALLBACK ticked(PTP_CALLBACK_INSTANCE i, void *c, PTP_TIMER t) { InterlockedIncrement(c); }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if ((m == WM_DESTROY || m == WM_NCDESTROY || m == WM_CREATE || m == WM_CLOSE) && IsWindowInDestroy) printf("in message %x: in destroy %d\n", m, IsWindowInDestroy(w));
    return DefWindowProcW(w, m, a, b);
}

int main(void)
{
    unsigned i; WCHAR b[300]; UINT32 n, c; LONG r; HANDLE token, e; char *m; DWORD old; LONG hits = 0; PTP_WAIT w; PTP_TIMER t; FILETIME ft; BOOL ok;
    setvbuf(stdout, NULL, _IONBF, 0);
    load_PackageFamilyNameFromFullName(); load_PackageFamilyNameFromId(); load_PackageFullNameFromId(); load_FormatApplicationUserModelId(); load_VerifyPackageFamilyName(); load_VerifyPackageFullName(); load_OpenPackageInfoByFullName(); load_FindPackagesByPackageFamily(); load_GetPackageFamilyNameFromToken();
    load_OfferVirtualMemory(); load_ReclaimVirtualMemory(); load_SetThreadpoolWaitEx(); load_SetThreadpoolTimerEx(); load_GetWindowBand(); load_IsWindowInDestroy();

    for (i = 0; i < sizeof names / sizeof names[0]; i++) {
        printf("\"%ls\"", names[i]);
        if (VerifyPackageFamilyName) printf(" family %ld", VerifyPackageFamilyName(names[i]));
        if (VerifyPackageFullName) printf(" full %ld", VerifyPackageFullName(names[i]));
        if (PackageFamilyNameFromFullName) { n = 300; b[0] = 0; r = PackageFamilyNameFromFullName(names[i], &n, b); printf(" family of it %ld %u \"%ls\"", r, n, b); }
        if (OpenPackageInfoByFullName) { void *p = (void *)5; r = OpenPackageInfoByFullName(names[i], 0, &p); printf(" open %ld %s", r, p == (void *)5 ? "untouched" : p ? "some" : "null"); }
        if (FindPackagesByPackageFamily) { c = 0; n = 0; r = FindPackagesByPackageFamily(names[i], 0x10, &c, NULL, &n, NULL, NULL); printf(" find %ld %u %u", r, c, n); }
        printf("\n");
    }
    if (VerifyPackageFamilyName) printf("nothing: %ld %ld\n", VerifyPackageFamilyName(NULL), VerifyPackageFullName(NULL));
    if (PackageFamilyNameFromFullName) {
        n = 0; r = PackageFamilyNameFromFullName(names[0], &n, NULL); printf("no room: %ld %u\n", r, n); n = 5; b[0] = 'z'; r = PackageFamilyNameFromFullName(names[0], &n, b); printf("little room: %ld %u %d\n", r, n, b[0]);
        n = 0; r = PackageFamilyNameFromFullName(NULL, &n, NULL); printf("no name: %ld %u\n", r, n); r = PackageFamilyNameFromFullName(names[0], NULL, NULL); printf("no length: %ld\n", r); n = 300; r = PackageFamilyNameFromFullName(names[0], &n, NULL); printf("no buffer: %ld %u\n", r, n);
    }
    if (PackageFamilyNameFromId) {
        PACKAGE_ID id; memset(&id, 0, sizeof id); id.processorArchitecture = PROCESSOR_ARCHITECTURE_AMD64; id.version.Major = 1; id.version.Minor = 2; id.version.Build = 3; id.version.Revision = 4; id.name = (PWSTR)L"Contoso.App";
        id.publisher = (PWSTR)L"CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
        n = 300; b[0] = 0; r = PackageFamilyNameFromId(&id, &n, b); printf("from the publisher: %ld %u \"%ls\"\n", r, n, b); n = 300; b[0] = 0; r = PackageFullNameFromId(&id, &n, b); printf("  full: %ld %u \"%ls\"\n", r, n, b);
        id.publisher = (PWSTR)L"CN=Contoso"; n = 300; b[0] = 0; r = PackageFamilyNameFromId(&id, &n, b); printf("another: %ld %u \"%ls\"\n", r, n, b); id.publisher = (PWSTR)L"cn=contoso"; n = 300; b[0] = 0; r = PackageFamilyNameFromId(&id, &n, b); printf("small letters: %ld %u \"%ls\"\n", r, n, b);
        id.publisher = NULL; n = 300; b[0] = 0; r = PackageFamilyNameFromId(&id, &n, b); printf("nobody: %ld %u \"%ls\"\n", r, n, b);
        id.publisherId = (PWSTR)L"8wekyb3d8bbwe"; n = 300; b[0] = 0; r = PackageFamilyNameFromId(&id, &n, b); printf("by its id: %ld %u \"%ls\"\n", r, n, b); id.resourceId = (PWSTR)L"split"; n = 300; b[0] = 0; r = PackageFullNameFromId(&id, &n, b); printf("  full: %ld %u \"%ls\"\n", r, n, b);
        id.name = NULL; n = 300; r = PackageFamilyNameFromId(&id, &n, b); printf("no name: %ld %u\n", r, n);
    }
    if (FormatApplicationUserModelId) {
        static const WCHAR *const apps[] = { L"App", L"", L"A.B", L"a b", L"1App", L"App!x", L"A.1b" };
        for (i = 0; i < 7; i++) { n = 300; b[0] = 0; r = FormatApplicationUserModelId(L"Contoso.App_8wekyb3d8bbwe", apps[i], &n, b); printf("app \"%ls\": %ld %u \"%ls\"\n", apps[i], r, n, b); }
        n = 0; r = FormatApplicationUserModelId(L"Contoso.App_8wekyb3d8bbwe", L"App", &n, NULL); printf("no room: %ld %u\n", r, n); n = 300; r = FormatApplicationUserModelId(L"bad", L"App", &n, b); printf("bad family: %ld %u\n", r, n);
    }
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    if (GetPackageFamilyNameFromToken) { n = 300; r = GetPackageFamilyNameFromToken(token, &n, b); printf("my token: %ld %u\n", r, n); n = 0; r = GetPackageFamilyNameFromToken(token, &n, NULL); printf("my token, no room: %ld %u\n", r, n); n = 300; r = GetPackageFamilyNameFromToken(NULL, &n, b); printf("no token: %ld %u\n", r, n); }

    m = VirtualAlloc(NULL, 0x10000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); memset(m, 7, 0x10000);
    if (OfferVirtualMemory) {
        MEMORY_BASIC_INFORMATION q; int k;
        for (k = 0; k < 6; k++) { r = OfferVirtualMemory(m, 0x4000, k); printf("offer %d: %ld", k, r); if (!r) { VirtualQuery(m, &q, sizeof q); printf(", state %lx protect %lx size %lx", q.State, q.Protect, (long)q.RegionSize); r = ReclaimVirtualMemory(m, 0x4000); printf(", back %ld", r); VirtualQuery(m, &q, sizeof q); printf(", state %lx protect %lx, still there %d", q.State, q.Protect, m[0] == 7 && m[0x3fff] == 7); } printf("\n"); }
        printf("half a page %ld, not aligned %ld, nothing %ld, zero %ld, not mine %ld\n", OfferVirtualMemory(m, 0x800, 1), OfferVirtualMemory(m + 1, 0x1000, 1), OfferVirtualMemory(NULL, 0x1000, 1), OfferVirtualMemory(m, 0, 1), OfferVirtualMemory(m + 0x100000000ull * (sizeof(void *) == 8), 0x1000, 9));
        printf("back without offering %ld\n", ReclaimVirtualMemory(m + 0x8000, 0x1000));
        VirtualProtect(m + 0x9000, 0x1000, PAGE_READONLY, &old); printf("offer a read only page %ld\n", OfferVirtualMemory(m + 0x9000, 0x1000, 1)); VirtualFree(m + 0xa000, 0x1000, MEM_DECOMMIT); printf("offer a page that is not there %ld\n", OfferVirtualMemory(m + 0xa000, 0x1000, 1));
    }
    e = CreateEventW(NULL, FALSE, FALSE, NULL); w = CreateThreadpoolWait(waited, &hits, NULL); t = CreateThreadpoolTimer(ticked, &hits, NULL);
    if (SetThreadpoolWaitEx) {
        ok = SetThreadpoolWaitEx(w, e, NULL, NULL); printf("first wait %d", ok); ok = SetThreadpoolWaitEx(w, e, NULL, NULL); printf(", again %d", ok); SetEvent(e); Sleep(200); WaitForThreadpoolWaitCallbacks(w, FALSE); printf(", hits %ld", hits); ok = SetThreadpoolWaitEx(w, NULL, NULL, NULL); printf(", off when done %d", ok);
        SetThreadpoolWait(w, e, NULL); ok = SetThreadpoolWaitEx(w, NULL, NULL, NULL); printf(", off when waiting %d", ok); ok = SetThreadpoolWaitEx(w, NULL, NULL, NULL); printf(", off when off %d\n", ok);
    }
    hits = 0; ft.dwLowDateTime = -10000000; ft.dwHighDateTime = -1;
    if (SetThreadpoolTimerEx) {
        ok = SetThreadpoolTimerEx(t, &ft, 0, 0); printf("first timer %d", ok); ok = SetThreadpoolTimerEx(t, &ft, 0, 0); printf(", again %d", ok); ok = SetThreadpoolTimerEx(t, NULL, 0, 0); printf(", off %d", ok); ok = SetThreadpoolTimerEx(t, NULL, 0, 0); printf(", off when off %d", ok);
        ft.dwLowDateTime = -10000; SetThreadpoolTimer(t, &ft, 0, 0); Sleep(200); WaitForThreadpoolTimerCallbacks(t, FALSE); printf(", hits %ld", hits); ok = SetThreadpoolTimerEx(t, NULL, 0, 0); printf(", off when done %d", ok); SetThreadpoolTimer(t, &ft, 50, 0); Sleep(120); ok = SetThreadpoolTimerEx(t, NULL, 0, 0); printf(", off when it repeats %d\n", ok);
    }
    { WNDCLASSW wc = { 0 }; HWND h; DWORD band; wc.lpfnWndProc = proc; wc.lpszClassName = L"appkit"; RegisterClassW(&wc); h = CreateWindowExW(0, L"appkit", L"", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
      if (GetWindowBand) { band = 77; SetLastError(0); ok = GetWindowBand(h, &band); printf("band %d %lu %lu\n", ok, band, GetLastError()); band = 77; SetLastError(0); ok = GetWindowBand(NULL, &band); printf("band of nothing %d %lu %lu\n", ok, band, GetLastError()); band = 77; ok = GetWindowBand(GetDesktopWindow(), &band); printf("band of the desktop %d %lu\n", ok, band); SetLastError(0); ok = GetWindowBand(h, NULL); printf("band to nowhere %d %lu\n", ok, GetLastError()); }
      if (IsWindowInDestroy) printf("in destroy %d\n", IsWindowInDestroy(h)); SendMessageW(h, WM_CLOSE, 0, 0); if (IsWindowInDestroy) { SetLastError(0); printf("after %d %lu, nothing %d\n", IsWindowInDestroy(h), GetLastError(), IsWindowInDestroy(NULL)); } }
    { static const WCHAR *const dlls[] = { L"api-ms-win-appmodel-unlock-l1-1-0.dll", L"kernel.appcore.dll", L"kernelbase.dll" }; HMODULE d; int k; WCHAR path[MAX_PATH];
      for (k = 0; k < 3; k++) { d = LoadLibraryW(dlls[k]); path[0] = 0; if (d) GetModuleFileNameW(d, path, MAX_PATH); { HRESULT (WINAPI *dev)(void *) = (void *)GetProcAddress(d, "IsDeveloperModeEnabled"); printf("%ls is %ls, has it %d", dlls[k], path[0] ? wcsrchr(path, '\\') + 1 : L"nowhere", !!dev);
        if (dev) { DWORD out[4] = { 0xcccccccc, 0xcccccccc, 0xcccccccc, 0xcccccccc }; HRESULT hr = dev(out); printf(", answers %08lx, wrote %08lx %08lx", (long)hr, out[0], out[1]); } printf("\n"); } } }
    { HMODULE s = LoadLibraryW(L"shcore.dll"); static const char *const fs[] = { "RecordFeatureUsage", "RecordFeatureError", "UnsubscribeFeatureStateChangeNotification", "SubscribeFeatureStateChangeNotification", "GetFeatureEnabledState", "GetFeatureVariant" }; int k; for (k = 0; k < 6; k++) printf("%s %d\n", fs[k], !!GetProcAddress(s, fs[k]));
      { int (WINAPI *st)(UINT32, int) = (void *)GetProcAddress(s, "GetFeatureEnabledState"); void (WINAPI *sub)(void **, void *, void *) = (void *)GetProcAddress(s, "SubscribeFeatureStateChangeNotification"); void (WINAPI *un)(void *) = (void *)GetProcAddress(s, "UnsubscribeFeatureStateChangeNotification"); void *h = (void *)9; if (st) printf("a feature nobody knows %d\n", st(0x7654321, 0)); if (sub && un) { sub(&h, (void *)proc, NULL); printf("subscribed: %s\n", h == (void *)9 ? "untouched" : h ? "some" : "null"); un(h); } } }
    return 0;
}
