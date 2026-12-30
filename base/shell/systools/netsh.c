/* SPDX-License-Identifier: MIT
 * 微软「netsh interface」、GetAdaptersAddresses、IP_ADAPTER_ADDRESSES_LH。
 * 只列环境可见的本地接口，不配置接口、代理和防火墙，不做网络探测。 */
#include "common.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <iphlpapi.h>

static BOOL row(IP_ADAPTER_ADDRESSES *a, ULONG family, BOOL addresses)
{
    WCHAR line[96];
    ULONG id = family == AF_INET6 ? a->Ipv6IfIndex : a->IfIndex;
    ULONG metric = family == AF_INET6 ? a->Ipv6Metric : a->Ipv4Metric;
    /* 微软 IF_OPER_STATUS。未实现的状态用编号，避免误报为已连接。 */
    const WCHAR *state = a->OperStatus == IfOperStatusUp ? L"connected" :
                         a->OperStatus == IfOperStatusDown ? L"disconnected" : NULL;
    WCHAR value[24];
    _snwprintf(value, ARRAYSIZE(value), L"%u", (unsigned)a->OperStatus);
    _snwprintf(line, ARRAYSIZE(line), L"%lu\t%lu\t%lu\t", id, metric, a->Mtu);
    if (!put(line) || !put(state ? state : value) || !put(L"\t") ||
        !put(a->FriendlyName ? a->FriendlyName : L"") || !put(L"\r\n")) return FALSE;
    if (!addresses) return TRUE;
    for (IP_ADAPTER_UNICAST_ADDRESS *u = a->FirstUnicastAddress; u; u = u->Next) {
        const SOCKADDR *sa = u->Address.lpSockaddr;
        if (!sa || sa->sa_family != family) continue;
        const void *addr = family == AF_INET ? (const void *)&((const SOCKADDR_IN *)sa)->sin_addr
                                            : (const void *)&((const SOCKADDR_IN6 *)sa)->sin6_addr;
        WCHAR ip[INET6_ADDRSTRLEN];
        if (!InetNtopW(family, (void *)addr, ip, ARRAYSIZE(ip))) return FALSE;
        _snwprintf(line, ARRAYSIZE(line), L"/%u\r\n", (unsigned)u->OnLinkPrefixLength);
        if (!put(L"\t") || !put(ip) || !put(line)) return FALSE;
    }
    return TRUE;
}

static DWORD show(ULONG family, BOOL addresses, const WCHAR *filter)
{
    ULONG len = 15000;
    DWORD err = ERROR_BUFFER_OVERFLOW;
    IP_ADAPTER_ADDRESSES *list = NULL;
    for (int i = 0; i < 3 && err == ERROR_BUFFER_OVERFLOW; i++) {
        free(list);
        if (len > 16*1024*1024 || !(list = malloc(len))) return ERROR_OUTOFMEMORY;
        err = GetAdaptersAddresses(family, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST |
                                    GAA_FLAG_SKIP_DNS_SERVER, NULL, list, &len);
    }
    if (!err) {
        BOOL found = FALSE;
        for (IP_ADAPTER_ADDRESSES *a = list; a; a = a->Next) {
            ULONGLONG index;
            if (filter && !(a->FriendlyName && same(filter, a->FriendlyName)) &&
                (!number(filter, MAXDWORD, &index) ||
                 index != (family == AF_INET6 ? a->Ipv6IfIndex : a->IfIndex))) continue;
            if ((!found && !put(L"Idx\tMet\tMTU\tState\tName\r\n")) || !row(a, family, addresses)) {
                err = ERROR_WRITE_FAULT;
                break;
            }
            found = TRUE;
        }
        if (!err && !found && filter) err = ERROR_NOT_FOUND;
    }
    free(list);
    return err;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 2 && same(argv[1], L"/?"))
        return !put(L"netsh interface show interface [name=...]\r\n"
                    L"netsh interface ipv4|ipv6 show interfaces|addresses [interface=...]\r\n");
    if (argc < 4 || !same(argv[1], L"interface")) goto unsupported;
    ULONG family = AF_UNSPEC;
    int i = 2;
    if (same(argv[i], L"ipv4")) { family = AF_INET; i++; }
    else if (same(argv[i], L"ipv6")) { family = AF_INET6; i++; }
    if (i+1 >= argc || !same(argv[i++], L"show")) goto unsupported;
    BOOL addresses = family != AF_UNSPEC && same(argv[i], L"addresses");
    if (!addresses && !same(argv[i], family == AF_UNSPEC ? L"interface" : L"interfaces")) goto unsupported;
    const WCHAR *filter = ++i < argc ? argv[i] : NULL;
    if (filter) {
        if (i+1 != argc) goto unsupported;
        if (!_wcsnicmp(filter, L"name=", 5)) filter += 5;
        else if (!_wcsnicmp(filter, L"interface=", 10)) filter += 10;
        if (!*filter) goto unsupported;
    }
    WSADATA data;
    if (WSAStartup(MAKEWORD(2,2), &data)) return 1;
    DWORD err = show(family, addresses, filter);
    WSACleanup();
    if (err) report(err, NULL);
    return !!err;
unsupported:
    report(ERROR_NOT_SUPPORTED, NULL);
    return 1;
}
