/* SPDX-License-Identifier: MIT
 * winscard.dll（文档「Smart Card Resource Manager」）：没有读卡器的机器上每个函数答什么。密码管理器、浏览器直接链着它，没有这个 dll 起不来。
 * 每问一次开一个子进程：给空指针可能会崩，崩了记崩的码。CI 上的 Windows Server 没有读卡器。
 *   x86_64-w64-mingw32-gcc -O1 -o winscard.exe winscard.c -ladvapi32 */
#include <windows.h>
#include <winscard.h>
#include <stdio.h>
typedef LONG(WINAPI *Any)(ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR);
static const char *const names[] = {"SCardAccessNewReaderEvent", "SCardAccessStartedEvent", "SCardAddReaderToGroupA", "SCardAddReaderToGroupW", "SCardAudit", "SCardBeginTransaction", "SCardCancel", "SCardCancelTransaction", "SCardConnectA", "SCardConnectW", "SCardControl", "SCardDisconnect", "SCardEndTransaction", "SCardEstablishContext",
    "SCardForgetCardTypeA", "SCardForgetCardTypeW", "SCardForgetReaderA", "SCardForgetReaderGroupA", "SCardForgetReaderGroupW", "SCardForgetReaderW", "SCardFreeMemory", "SCardGetAttrib", "SCardGetCardTypeProviderNameA", "SCardGetCardTypeProviderNameW", "SCardGetDeviceTypeIdA", "SCardGetDeviceTypeIdW", "SCardGetProviderIdA", "SCardGetProviderIdW",
    "SCardGetReaderDeviceInstanceIdA", "SCardGetReaderDeviceInstanceIdW", "SCardGetReaderIconA", "SCardGetReaderIconW", "SCardGetStatusChangeA", "SCardGetStatusChangeW", "SCardGetTransmitCount", "SCardIntroduceCardTypeA", "SCardIntroduceCardTypeW", "SCardIntroduceReaderA", "SCardIntroduceReaderGroupA", "SCardIntroduceReaderGroupW", "SCardIntroduceReaderW",
    "SCardIsValidContext", "SCardListCardsA", "SCardListCardsW", "SCardListInterfacesA", "SCardListInterfacesW", "SCardListReaderGroupsA", "SCardListReaderGroupsW", "SCardListReadersA", "SCardListReadersW", "SCardListReadersWithDeviceInstanceIdA", "SCardListReadersWithDeviceInstanceIdW", "SCardLocateCardsA", "SCardLocateCardsByATRA", "SCardLocateCardsByATRW", "SCardLocateCardsW",
    "SCardReadCacheA", "SCardReadCacheW", "SCardReconnect", "SCardReleaseContext", "SCardRemoveReaderFromGroupA", "SCardRemoveReaderFromGroupW", "SCardSetAttrib", "SCardSetCardTypeProviderNameA", "SCardSetCardTypeProviderNameW", "SCardState", "SCardStatusA", "SCardStatusW", "SCardTransmit", "SCardWriteCacheA", "SCardWriteCacheW"};
enum { COUNT = sizeof(names) / sizeof(names[0]) };

static int one(int i, int how)
{
    HMODULE m = LoadLibraryW(L"winscard.dll"); Any f = m ? (Any)(void *)GetProcAddress(m, names[i]) : NULL;
    static ULONG_PTR room[8][64]; int k; LONG r;
    if (!f) { printf("missing"); return 0; }
    for (k = 0; k < 8; k++) memset(room[k], 0, sizeof(room[k]));
    if (how == 0) r = f(0, 0, 0, 0, 0, 0, 0, 0);
    else if (how == 1) r = f(0x4B1D, 0, 0, 0, 0, 0, 0, 0);
    else r = f(0x4B1D, (ULONG_PTR)room[1], (ULONG_PTR)room[2], (ULONG_PTR)room[3], (ULONG_PTR)room[4], (ULONG_PTR)room[5], (ULONG_PTR)room[6], (ULONG_PTR)room[7]);
    printf("%08lX", (unsigned long)r); fflush(stdout);
    return 0;
}

static void real(void)
{
    static const DWORD scopes[] = {0, 1, 2, 3, 99}; unsigned i; LONG r; SCARDCONTEXT c; HANDLE e; HMODULE m = LoadLibraryW(L"winscard.dll");
    for (i = 0; i < 5; i++) { c = 0x5555; SetLastError(77); r = SCardEstablishContext(scopes[i], NULL, NULL, &c); printf("Card/establish_%lu\t%08lX context=%d last=%lu\n", scopes[i], (unsigned long)r, c == 0x5555 ? 2 : c != 0, GetLastError());
        if (!r) { DWORD n = 0; LONG q = SCardIsValidContext(c); printf("Card/established_%lu\tvalid=%08lX", scopes[i], (unsigned long)q); q = SCardListReadersW(c, NULL, NULL, &n); printf(" readers=%08lX,%lu", (unsigned long)q, n); q = SCardReleaseContext(c); printf(" release=%08lX", (unsigned long)q); q = SCardReleaseContext(c); printf(" again=%08lX\n", (unsigned long)q); } }
    { WCHAR text[200] = L""; DWORD n = 200; char a[200] = ""; r = SCardListReadersW(0, NULL, text, &n); printf("Card/readers_no_context\t%08lX n=%lu\n", (unsigned long)r, n); n = 200; r = SCardListReadersA(0, "SCard$AllReaders\0", a, &n); printf("Card/readers_no_context_a\t%08lX n=%lu\n", (unsigned long)r, n);
      n = 200; r = SCardListReaderGroupsW(0, text, &n); printf("Card/groups_no_context\t%08lX n=%lu %ls\n", (unsigned long)r, n, text); n = 0; r = SCardListCardsW(0, NULL, NULL, 0, NULL, &n); printf("Card/cards_no_context\t%08lX some=%d\n", (unsigned long)r, n > 1); }
    { SCARD_READERSTATEW s; DWORD t; memset(&s, 0, sizeof s); s.szReader = L"\\\\?PnP?\\Notification"; t = GetTickCount(); r = SCardGetStatusChangeW(0, 100, &s, 1); t = GetTickCount() - t; printf("Card/change_no_context\t%08lX state=%lx waited=%d\n", (unsigned long)r, s.dwEventState, t > 60); r = SCardGetStatusChangeW(0, 0, NULL, 0); printf("Card/change_nothing\t%08lX\n", (unsigned long)r); }
    { SCARDHANDLE h = 0x77; DWORD p = 9; r = SCardConnectW(0, L"nobody", SCARD_SHARE_SHARED, 3, &h, &p); printf("Card/connect_no_context\t%08lX h=%llx p=%lu\n", (unsigned long)r, (unsigned long long)h, p); }
    SetLastError(77); e = SCardAccessStartedEvent(); printf("Card/started_event\t%d last=%lu", e != NULL, GetLastError()); if (e) printf(" wait=%lx", WaitForSingleObject(e, 0)); printf("\n");
    { const char *const pci[] = {"g_rgSCardT0Pci", "g_rgSCardT1Pci", "g_rgSCardRawPci"}; for (i = 0; i < 3; i++) { const SCARD_IO_REQUEST *q = (const void *)GetProcAddress(m, pci[i]); if (q) printf("Card/%s\t%lx %lu\n", pci[i], q->dwProtocol, q->cbPciLength); else printf("Card/%s\tmissing\n", pci[i]); } }
    { SC_HANDLE sm = OpenSCManagerW(NULL, NULL, SC_MANAGER_CONNECT), s = sm ? OpenServiceW(sm, L"SCardSvr", SERVICE_QUERY_STATUS) : NULL; SERVICE_STATUS st; memset(&st, 0, sizeof st); if (s) QueryServiceStatus(s, &st); printf("Card/service\t%d state=%lu\n", s != NULL, st.dwCurrentState); }
}

int main(int argc, char **argv)
{
    int i, how; static const char *const ways[] = {"zeros", "bogus", "bogus_room"}; WCHAR exe[MAX_PATH], line[MAX_PATH + 40];
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 2) return one(atoi(argv[1]), atoi(argv[2]));
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    real(); GetModuleFileNameW(NULL, exe, MAX_PATH);
    for (i = 0; i < COUNT; i++) for (how = 0; how < 3; how++) {
        STARTUPINFOW si; PROCESS_INFORMATION pi; DWORD code = 0; memset(&si, 0, sizeof si); si.cb = sizeof si;
        printf("Card/%s_%s\t", names[i], ways[how]); swprintf(line, MAX_PATH + 40, L"\"%ls\" %d %d", exe, i, how);
        if (CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { if (WaitForSingleObject(pi.hProcess, 8000)) { TerminateProcess(pi.hProcess, 9); printf("hangs"); WaitForSingleObject(pi.hProcess, 2000); } GetExitCodeProcess(pi.hProcess, &code); if (code) printf(" exit=%lx", code); CloseHandle(pi.hThread); CloseHandle(pi.hProcess); }
        printf("\n");
    }
    printf("END\n"); return 0;
}
