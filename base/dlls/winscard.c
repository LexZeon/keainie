/* SPDX-License-Identifier: MIT
 * winscard.dll（文档「Smart Card Resource Manager」）：智能卡、U2F 钥匙的读卡器。密码管理器、浏览器直接链着它，没有这个 dll 起不来。
 *
 * Mac 上没有给 Windows 程序看的读卡器，所以照没接读卡器的 Windows 答：那样的机器上读卡器服务（SCardSvr）不开着，
 * 建上下文答 SCARD_E_NO_SERVICE（Card/establish_0、establish_2），程序就当没有读卡器。上下文、卡的句柄一个也没给出去过，
 * 所以别的函数拿到的句柄都是错的，先查参数还是先查句柄照真 Windows 一个个来（tools/nt-answers/winscard.c）。
 * 不要服务也能问的（上下文给 0：有哪些读卡器、组、认得的卡）答一张空的单子：读卡器、组和真 Windows 一样，认得的卡 Windows 自带几种，我们没有。 */
#define WINSCARDAPI __declspec(dllexport)
#define WINSCARDDATA __declspec(dllexport)
#include <windows.h>
#include <winscard.h>

#ifndef SCARD_E_NO_SERVICE
#define SCARD_E_NO_SERVICE ((LONG)0x8010001D)
#endif
#define NULLS ((LONG)0x80100004)    /* SCARD_E_INVALID_PARAMETER */
#define BAD_VALUE ((LONG)0x80100011) /* SCARD_E_INVALID_VALUE */
#define BAD_TARGET ((LONG)0x80100005) /* SCARD_E_INVALID_TARGET */
#define UNKNOWN_CARD ((LONG)0x8010000D)
#define SMALL ((LONG)0x80100008) /* SCARD_E_INSUFFICIENT_BUFFER */
#define EXPORT __declspec(dllexport)

/* 文档「SCARD_IO_REQUEST」：协议、结构多大（Card/g_rgSCardT0Pci 等三条） */
EXPORT const SCARD_IO_REQUEST g_rgSCardT0Pci = {SCARD_PROTOCOL_T0, sizeof(SCARD_IO_REQUEST)};
EXPORT const SCARD_IO_REQUEST g_rgSCardT1Pci = {SCARD_PROTOCOL_T1, sizeof(SCARD_IO_REQUEST)};
EXPORT const SCARD_IO_REQUEST g_rgSCardRawPci = {SCARD_PROTOCOL_RAW, sizeof(SCARD_IO_REQUEST)};

/* 一张空的单子：只有最后那个 0（文档「multi-string」）。`count` 是几个字；SCARD_AUTOALLOCATE 时 `out` 是放指针的地方，用 SCardFreeMemory 还 */
static LONG empty_list(void *out, DWORD *count, SIZE_T unit)
{
    if (!count) return NULLS;
    if (out && *count == SCARD_AUTOALLOCATE) {
        void *room = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, unit);
        if (!room) return (LONG)0x80100006; /* SCARD_E_NO_MEMORY */
        *(void **)out = room;
    } else if (out) {
        if (*count < 1) { *count = 1; return SMALL; }
        ZeroMemory(out, unit);
    }
    *count = 1;
    return SCARD_S_SUCCESS;
}

EXPORT LONG WINAPI SCardEstablishContext(DWORD scope, LPCVOID a, LPCVOID b, LPSCARDCONTEXT context)
{
    (void)a; (void)b;
    if (scope != SCARD_SCOPE_USER && scope != SCARD_SCOPE_SYSTEM) return BAD_VALUE;
    if (!context) return NULLS;
    *context = 0;
    SetLastError(0); /* Card/establish_0 的 last=0 */
    return SCARD_E_NO_SERVICE;
}

/* 0 也不是有过的上下文（Card/SCardReleaseContext_zeros） */
EXPORT LONG WINAPI SCardReleaseContext(SCARDCONTEXT c) { (void)c; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardIsValidContext(SCARDCONTEXT c) { (void)c; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardCancel(SCARDCONTEXT c) { (void)c; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardFreeMemory(SCARDCONTEXT c, LPCVOID memory)
{
    if (memory && c) return ERROR_INVALID_HANDLE;
    if (memory) HeapFree(GetProcessHeap(), 0, (void *)memory);
    return SCARD_S_SUCCESS;
}

/* 服务开了没有、来了新读卡器：两个都是永远不亮的事件（Card/started_event 的 wait=102） */
static HANDLE never(void)
{
    static HANDLE event;
    if (!event) {
        HANDLE made = CreateEventW(NULL, TRUE, FALSE, NULL);
        if (made && InterlockedCompareExchangePointer(&event, made, NULL)) CloseHandle(made);
    }
    return event;
}
EXPORT HANDLE WINAPI SCardAccessStartedEvent(void) { return never(); }
EXPORT void WINAPI SCardReleaseStartedEvent(void) {}
EXPORT HANDLE WINAPI SCardAccessNewReaderEvent(void) { return never(); }
EXPORT void WINAPI SCardReleaseNewReaderEvent(void) {}
EXPORT void WINAPI SCardReleaseAllEvents(void) {}

/* 上下文给 0 能问的单子 */
#define LIST(c, out, count, unit) ((c) ? ERROR_INVALID_HANDLE : empty_list(out, count, unit))
EXPORT LONG WINAPI SCardListReaderGroupsA(SCARDCONTEXT c, LPSTR out, LPDWORD n) { return LIST(c, out, n, 1); }
EXPORT LONG WINAPI SCardListReaderGroupsW(SCARDCONTEXT c, LPWSTR out, LPDWORD n) { return LIST(c, out, n, 2); }
EXPORT LONG WINAPI SCardListReadersA(SCARDCONTEXT c, LPCSTR g, LPSTR out, LPDWORD n) { (void)g; return LIST(c, out, n, 1); }
EXPORT LONG WINAPI SCardListReadersW(SCARDCONTEXT c, LPCWSTR g, LPWSTR out, LPDWORD n) { (void)g; return LIST(c, out, n, 2); }
EXPORT LONG WINAPI SCardListCardsA(SCARDCONTEXT c, LPCBYTE a, LPCGUID g, DWORD k, LPSTR out, LPDWORD n) { (void)a; (void)g; (void)k; return LIST(c, out, n, 1); }
EXPORT LONG WINAPI SCardListCardsW(SCARDCONTEXT c, LPCBYTE a, LPCGUID g, DWORD k, LPWSTR out, LPDWORD n) { (void)a; (void)g; (void)k; return LIST(c, out, n, 2); }
EXPORT LONG WINAPI SCardListReadersWithDeviceInstanceIdA(SCARDCONTEXT c, LPCSTR id, LPSTR out, LPDWORD n) { return !id ? NULLS : LIST(c, out, n, 1); }
EXPORT LONG WINAPI SCardListReadersWithDeviceInstanceIdW(SCARDCONTEXT c, LPCWSTR id, LPWSTR out, LPDWORD n) { return !id ? NULLS : LIST(c, out, n, 2); }

/* 问一种卡：没有名字答 `none`，有名字的一种也不认得（文档「Smart Card Return Values」的 SCARD_E_UNKNOWN_CARD；上下文给 0、给名字的没问过） */
#define CARD(c, name, none) ((c) ? ERROR_INVALID_HANDLE : (name) ? UNKNOWN_CARD : (none))
EXPORT LONG WINAPI SCardListInterfacesA(SCARDCONTEXT c, LPCSTR card, LPGUID g, LPDWORD n) { (void)g; (void)n; return CARD(c, card, NULLS); }
EXPORT LONG WINAPI SCardListInterfacesW(SCARDCONTEXT c, LPCWSTR card, LPGUID g, LPDWORD n) { (void)g; (void)n; return CARD(c, card, NULLS); }
EXPORT LONG WINAPI SCardGetProviderIdA(SCARDCONTEXT c, LPCSTR card, LPGUID g) { (void)g; return CARD(c, card, BAD_TARGET); }
EXPORT LONG WINAPI SCardGetProviderIdW(SCARDCONTEXT c, LPCWSTR card, LPGUID g) { (void)g; return CARD(c, card, BAD_TARGET); }
EXPORT LONG WINAPI SCardGetCardTypeProviderNameA(SCARDCONTEXT c, LPCSTR card, DWORD id, LPSTR out, LPDWORD n) { (void)id; (void)out; (void)n; return CARD(c, card, NULLS); }
EXPORT LONG WINAPI SCardGetCardTypeProviderNameW(SCARDCONTEXT c, LPCWSTR card, DWORD id, LPWSTR out, LPDWORD n) { (void)id; (void)out; (void)n; return CARD(c, card, NULLS); }

/* 改读卡器、卡的登记：没有名字答 SCARD_E_INVALID_VALUE；有名字的答服务没开着，不假装记下了（上下文给 0、给名字的没问过） */
#define CHANGE(c, name) ((c) ? ERROR_INVALID_HANDLE : (name) ? SCARD_E_NO_SERVICE : BAD_VALUE)
EXPORT LONG WINAPI SCardIntroduceReaderGroupA(SCARDCONTEXT c, LPCSTR g) { return CHANGE(c, g); }
EXPORT LONG WINAPI SCardIntroduceReaderGroupW(SCARDCONTEXT c, LPCWSTR g) { return CHANGE(c, g); }
EXPORT LONG WINAPI SCardForgetReaderGroupA(SCARDCONTEXT c, LPCSTR g) { return CHANGE(c, g); }
EXPORT LONG WINAPI SCardForgetReaderGroupW(SCARDCONTEXT c, LPCWSTR g) { return CHANGE(c, g); }
EXPORT LONG WINAPI SCardIntroduceReaderA(SCARDCONTEXT c, LPCSTR r, LPCSTR d) { (void)d; return CHANGE(c, r); }
EXPORT LONG WINAPI SCardIntroduceReaderW(SCARDCONTEXT c, LPCWSTR r, LPCWSTR d) { (void)d; return CHANGE(c, r); }
EXPORT LONG WINAPI SCardForgetReaderA(SCARDCONTEXT c, LPCSTR r) { return CHANGE(c, r); }
EXPORT LONG WINAPI SCardForgetReaderW(SCARDCONTEXT c, LPCWSTR r) { return CHANGE(c, r); }
EXPORT LONG WINAPI SCardAddReaderToGroupA(SCARDCONTEXT c, LPCSTR r, LPCSTR g) { (void)g; return CHANGE(c, r); }
EXPORT LONG WINAPI SCardAddReaderToGroupW(SCARDCONTEXT c, LPCWSTR r, LPCWSTR g) { (void)g; return CHANGE(c, r); }
EXPORT LONG WINAPI SCardRemoveReaderFromGroupA(SCARDCONTEXT c, LPCSTR r, LPCSTR g) { (void)g; return CHANGE(c, r); }
EXPORT LONG WINAPI SCardRemoveReaderFromGroupW(SCARDCONTEXT c, LPCWSTR r, LPCWSTR g) { (void)g; return CHANGE(c, r); }
EXPORT LONG WINAPI SCardIntroduceCardTypeA(SCARDCONTEXT c, LPCSTR n, LPCGUID p, LPCGUID g, DWORD k, LPCBYTE a, LPCBYTE m, DWORD l) { (void)p; (void)g; (void)k; (void)a; (void)m; (void)l; return CHANGE(c, n); }
EXPORT LONG WINAPI SCardIntroduceCardTypeW(SCARDCONTEXT c, LPCWSTR n, LPCGUID p, LPCGUID g, DWORD k, LPCBYTE a, LPCBYTE m, DWORD l) { (void)p; (void)g; (void)k; (void)a; (void)m; (void)l; return CHANGE(c, n); }
EXPORT LONG WINAPI SCardSetCardTypeProviderNameA(SCARDCONTEXT c, LPCSTR n, DWORD id, LPCSTR p) { (void)id; (void)p; return CHANGE(c, n); }
EXPORT LONG WINAPI SCardSetCardTypeProviderNameW(SCARDCONTEXT c, LPCWSTR n, DWORD id, LPCWSTR p) { (void)id; (void)p; return CHANGE(c, n); }
EXPORT LONG WINAPI SCardForgetCardTypeA(SCARDCONTEXT c, LPCSTR n) { return CHANGE(c, n); }
EXPORT LONG WINAPI SCardForgetCardTypeW(SCARDCONTEXT c, LPCWSTR n) { return CHANGE(c, n); }

/* 先查参数的：该给的没给答 SCARD_E_INVALID_PARAMETER，给了才说句柄不对 */
#define FIRST(there) ((there) ? ERROR_INVALID_HANDLE : NULLS)
EXPORT LONG WINAPI SCardLocateCardsA(SCARDCONTEXT c, LPCSTR cards, LPSCARD_READERSTATEA s, DWORD n) { (void)c; (void)n; return FIRST(cards && s); }
EXPORT LONG WINAPI SCardLocateCardsW(SCARDCONTEXT c, LPCWSTR cards, LPSCARD_READERSTATEW s, DWORD n) { (void)c; (void)n; return FIRST(cards && s); }
EXPORT LONG WINAPI SCardLocateCardsByATRA(SCARDCONTEXT c, LPSCARD_ATRMASK m, DWORD k, LPSCARD_READERSTATEA s, DWORD n) { (void)c; (void)k; (void)n; return FIRST(m && s); }
EXPORT LONG WINAPI SCardLocateCardsByATRW(SCARDCONTEXT c, LPSCARD_ATRMASK m, DWORD k, LPSCARD_READERSTATEW s, DWORD n) { (void)c; (void)k; (void)n; return FIRST(m && s); }
EXPORT LONG WINAPI SCardConnectA(SCARDCONTEXT c, LPCSTR r, DWORD share, DWORD want, LPSCARDHANDLE card, LPDWORD got) { (void)c; (void)share; (void)want; if (card) *card = 0; return FIRST(r && card && got); }
EXPORT LONG WINAPI SCardConnectW(SCARDCONTEXT c, LPCWSTR r, DWORD share, DWORD want, LPSCARDHANDLE card, LPDWORD got) { (void)c; (void)share; (void)want; if (card) *card = 0; return FIRST(r && card && got); }
EXPORT LONG WINAPI SCardGetReaderDeviceInstanceIdA(SCARDCONTEXT c, LPCSTR r, LPSTR out, LPDWORD n) { (void)c; (void)out; (void)n; return FIRST(r); }
EXPORT LONG WINAPI SCardGetReaderDeviceInstanceIdW(SCARDCONTEXT c, LPCWSTR r, LPWSTR out, LPDWORD n) { (void)c; (void)out; (void)n; return FIRST(r); }

/* 要真的上下文、真的卡的：一个也没给出去过 */
EXPORT LONG WINAPI SCardGetStatusChangeA(SCARDCONTEXT c, DWORD t, LPSCARD_READERSTATEA s, DWORD n) { (void)c; (void)t; (void)s; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetStatusChangeW(SCARDCONTEXT c, DWORD t, LPSCARD_READERSTATEW s, DWORD n) { (void)c; (void)t; (void)s; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardReconnect(SCARDHANDLE h, DWORD s, DWORD p, DWORD i, LPDWORD got) { (void)h; (void)s; (void)p; (void)i; (void)got; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardDisconnect(SCARDHANDLE h, DWORD d) { (void)h; (void)d; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardBeginTransaction(SCARDHANDLE h) { (void)h; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardEndTransaction(SCARDHANDLE h, DWORD d) { (void)h; (void)d; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardState(SCARDHANDLE h, LPDWORD s, LPDWORD p, LPBYTE a, LPDWORD n) { (void)h; (void)s; (void)p; (void)a; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardStatusA(SCARDHANDLE h, LPSTR r, LPDWORD k, LPDWORD s, LPDWORD p, LPBYTE a, LPDWORD n) { (void)h; (void)r; (void)k; (void)s; (void)p; (void)a; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardStatusW(SCARDHANDLE h, LPWSTR r, LPDWORD k, LPDWORD s, LPDWORD p, LPBYTE a, LPDWORD n) { (void)h; (void)r; (void)k; (void)s; (void)p; (void)a; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardTransmit(SCARDHANDLE h, LPCSCARD_IO_REQUEST p, LPCBYTE in, DWORD k, LPSCARD_IO_REQUEST q, LPBYTE out, LPDWORD n) { (void)h; (void)p; (void)in; (void)k; (void)q; (void)out; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardControl(SCARDHANDLE h, DWORD code, LPCVOID in, DWORD k, LPVOID out, DWORD room, LPDWORD n) { (void)h; (void)code; (void)in; (void)k; (void)out; (void)room; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetAttrib(SCARDHANDLE h, DWORD id, LPBYTE out, LPDWORD n) { (void)h; (void)id; (void)out; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardSetAttrib(SCARDHANDLE h, DWORD id, LPCBYTE in, DWORD n) { (void)h; (void)id; (void)in; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetTransmitCount(SCARDHANDLE h, LPDWORD n) { (void)h; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetDeviceTypeIdA(SCARDCONTEXT c, LPCSTR r, LPDWORD id) { (void)c; (void)r; (void)id; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetDeviceTypeIdW(SCARDCONTEXT c, LPCWSTR r, LPDWORD id) { (void)c; (void)r; (void)id; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetReaderIconA(SCARDCONTEXT c, LPCSTR r, LPBYTE out, LPDWORD n) { (void)c; (void)r; (void)out; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardGetReaderIconW(SCARDCONTEXT c, LPCWSTR r, LPBYTE out, LPDWORD n) { (void)c; (void)r; (void)out; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardReadCacheA(SCARDCONTEXT c, UUID *id, DWORD f, LPSTR key, PBYTE data, DWORD *n) { (void)c; (void)id; (void)f; (void)key; (void)data; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardReadCacheW(SCARDCONTEXT c, UUID *id, DWORD f, LPWSTR key, PBYTE data, DWORD *n) { (void)c; (void)id; (void)f; (void)key; (void)data; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardWriteCacheA(SCARDCONTEXT c, UUID *id, DWORD f, LPSTR key, PBYTE data, DWORD n) { (void)c; (void)id; (void)f; (void)key; (void)data; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardWriteCacheW(SCARDCONTEXT c, UUID *id, DWORD f, LPWSTR key, PBYTE data, DWORD n) { (void)c; (void)id; (void)f; (void)key; (void)data; (void)n; return ERROR_INVALID_HANDLE; }
EXPORT LONG WINAPI SCardAudit(SCARDCONTEXT c, DWORD event) { (void)c; (void)event; return ERROR_INVALID_HANDLE; }

BOOL WINAPI DllMain(HINSTANCE module, DWORD why, void *reserved)
{
    (void)reserved;
    if (why == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(module);
    return TRUE;
}
