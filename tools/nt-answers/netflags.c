/* SPDX-License-Identifier: MIT
 * 文档 GetAdaptersAddresses、IP_ADAPTER_ADDRESSES_LH、DnsQuery_W、DNS_RECORDW。
 * 只印环回和各链是否按要求省略，不印本机配置。链接 dnsapi iphlpapi ws2_32。 */
#define _WIN32_WINNT 0x0a00
#define UNICODE
#include <winsock2.h>
#include <ws2tcpip.h>
#include <iphlpapi.h>
#include <windns.h>
#include <stdio.h>

static void adapters(ULONG family, ULONG flags)
{
    IP_ADAPTER_ADDRESSES *a, *list = NULL;
    ULONG n = 0, e;
    int wrong = 0, loops = 0;
    for (int i = 0; i < 4; i++) {
        e = GetAdaptersAddresses(family, flags, NULL, list, &n);
        if (e != ERROR_BUFFER_OVERFLOW) break;
        free(list);
        if (!(list = malloc(n))) return;
    }
    for (a = e ? NULL : list; a; a = a->Next) {
        int u4 = 0, u6 = 0, p4 = 0, p6 = 0;
        for (IP_ADAPTER_UNICAST_ADDRESS *u = a->FirstUnicastAddress; u; u = u->Next) {
            u4 += u->Address.lpSockaddr->sa_family == AF_INET;
            u6 += u->Address.lpSockaddr->sa_family == AF_INET6;
        }
        for (IP_ADAPTER_PREFIX *p = a->FirstPrefix; p; p = p->Next) {
            p4 += p->Address.lpSockaddr->sa_family == AF_INET;
            p6 += p->Address.lpSockaddr->sa_family == AF_INET6;
        }
        wrong |= (flags & GAA_FLAG_SKIP_UNICAST) && a->FirstUnicastAddress;
        wrong |= (flags & GAA_FLAG_SKIP_ANYCAST) && a->FirstAnycastAddress;
        wrong |= (flags & GAA_FLAG_SKIP_MULTICAST) && a->FirstMulticastAddress;
        wrong |= (flags & GAA_FLAG_SKIP_DNS_SERVER) && a->FirstDnsServerAddress;
        wrong |= !(flags & GAA_FLAG_INCLUDE_PREFIX) && a->FirstPrefix;
        wrong |= !(flags & GAA_FLAG_INCLUDE_GATEWAYS) && a->FirstGatewayAddress;
        wrong |= !(flags & GAA_FLAG_INCLUDE_WINS_INFO) && a->FirstWinsServerAddress;
        wrong |= (family == AF_INET && (u6 || p6)) || (family == AF_INET6 && (u4 || p4));
        if (!(flags & GAA_FLAG_INCLUDE_ALL_INTERFACES)) {
            wrong |= family == AF_INET && !a->Ipv4Enabled;
            wrong |= family == AF_INET6 && !a->Ipv6Enabled;
            wrong |= !a->Ipv4Enabled && !a->Ipv6Enabled;
        }
        if (a->IfType != IF_TYPE_SOFTWARE_LOOPBACK) continue;
        loops++;
        printf("Loop/%lu/%lx\tu=%d,%d p=%d,%d name=%d flags=%lx index6=%lu compartment=%u metric=%lu,%lu\n",
               family, flags, u4, u6, p4, p6, !!(a->FriendlyName && *a->FriendlyName),
               a->Flags, a->Ipv6IfIndex, a->CompartmentId, a->Ipv4Metric, a->Ipv6Metric);
    }
    printf("Gaa/%lu/%lx\te=%lu loop=%d wrong=%d\n", family, flags, e, loops, wrong);
    free(list);
}

static void query(const WCHAR *name, WORD type)
{
    DNS_RECORDW *r = NULL;
    LONG e = DnsQuery_W(name, type, DNS_QUERY_NO_WIRE_QUERY | DNS_QUERY_NO_NETBT, NULL, &r, NULL);
    printf("Query/%ls/%u\te=%ld", name, type, e);
    for (DNS_RECORDW *p = r; p; p = p->pNext) {
        int loop = p->wType == DNS_TYPE_A ? p->Data.A.IpAddress == htonl(INADDR_LOOPBACK) :
                   p->wType == DNS_TYPE_AAAA && !memcmp(&p->Data.AAAA, &in6addr_loopback, 16);
        printf(" type=%u loop=%d wide=%u", p->wType, loop, p->Flags.S.CharSet == DnsCharSetUnicode);
    }
    puts("");
    if (r) DnsRecordListFree(r, DnsFreeRecordList);
}

int main(int argc, char **argv)
{
    ULONG families[] = {AF_UNSPEC, AF_INET, AF_INET6};
    ULONG flags[] = {0, GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST |
                     GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_FRIENDLY_NAME, 0x90, 0x9f, 0x1d0, 0x400};
    for (int f = 0; f < 3; f++)
        for (int i = 0; i < 6; i++) adapters(families[f], flags[i]);
    adapters(999, 0);
    query(L"127.0.0.1", DNS_TYPE_A);
    query(L"::1", DNS_TYPE_AAAA);
    /* 旧运行时忽略 NO_WIRE_QUERY，只有补过的版本或真机才传 local。 */
    if (argc == 2 && !strcmp(argv[1], "local")) {
        query(L"localhost", DNS_TYPE_A);
        query(L"LOCALHOST.", DNS_TYPE_AAAA);
        query(L"sub.localhost", DNS_TYPE_A);
        query(L"localhost", DNS_TYPE_TEXT);
    }
    return 0;
}
