// SPDX-License-Identifier: MIT
// 微软 ParseNetworkString、NET_ADDRESS_INFO。只解析字面量，不连网络。-liphlpapi
#define _WIN32_WINNT 0x0601
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windns.h>
#include <iphlpapi.h>
#include <stdio.h>

static void check(const char *label, const WCHAR *str, DWORD type, int family, BYTE bits, USHORT port)
{
    NET_ADDRESS_INFO info;
    BYTE mask = 42;
    USHORT number = 42;
    DWORD ret;
    memset(&info, 0x55, sizeof(info));
    ret = ParseNetworkString(str, type, &info, &number, &mask);
    if (!family) printf("ip/%s %d\n", label, ret == ERROR_INVALID_PARAMETER);
    else printf("ip/%s %d\n", label, !ret && mask == bits && number == port
                && info.Format == (family == AF_INET ? NET_ADDRESS_IPV4 : NET_ADDRESS_IPV6)
                && info.IpAddress.sa_family == family &&
                (family == AF_INET ? ((BYTE *)&info.Ipv4Address.sin_addr)[0] == 192 :
                 info.Ipv6Address.sin6_addr.s6_addr[0] == 0x20));
}

int main(void)
{
    check("v4", L"192.0.2.1", NET_STRING_IPV4_ADDRESS, AF_INET, 255, 0);
    check("v4net", L"192.0.2.0/24", NET_STRING_IP_NETWORK, AF_INET, 24, 0);
    check("v4full", L"192.0.2.3/32", NET_STRING_IPV4_NETWORK, AF_INET, 32, 0);
    check("v4bad", L"192.0.2.0/33", NET_STRING_IPV4_NETWORK, 0, 0, 0);
    check("v4port", L"192.0.2.0:80/24", NET_STRING_IPV4_NETWORK, 0, 0, 0);
    check("v6", L"2001:db8::1", NET_STRING_IPV6_ADDRESS_NO_SCOPE, AF_INET6, 255, 0);
    check("v6net", L"2001:db8::/32", NET_STRING_IP_NETWORK, AF_INET6, 32, 0);
    check("v6full", L"2001:db8::1/128", NET_STRING_IPV6_NETWORK, AF_INET6, 128, 0);
    check("v6bad", L"2001:db8::/129", NET_STRING_IPV6_NETWORK, 0, 0, 0);
    check("v6scope", L"2001:db8::%2/32", NET_STRING_IPV6_NETWORK, 0, 0, 0);
    check("v6service", L"[2001:db8::1]:80", NET_STRING_IPV6_SERVICE_NO_SCOPE, AF_INET6, 255, 80);
    check("scope", L"2001:db8::1%2", NET_STRING_IPV6_ADDRESS_NO_SCOPE, 0, 0, 0);
    check("empty", L"2001:db8::/", NET_STRING_IPV6_NETWORK, 0, 0, 0);
    check("suffix", L"192.0.2.0/24a", NET_STRING_IPV4_NETWORK, 0, 0, 0);
    printf("ip/optional %d\n", !ParseNetworkString(L"::/0", NET_STRING_IP_NETWORK, NULL, NULL, NULL));
    return 0;
}
