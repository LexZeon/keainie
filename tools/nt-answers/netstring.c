/* SPDX-License-Identifier: MIT
 * 微软《ParseNetworkString》《NET_ADDRESS_INFO》《UrlFixupW》。
 * 网段能不能少写几段、主机位不是零收不收、前缀的边界；网址纠错认哪些写错的协议名、放不下时写不写。
 * 全是写死的字，不碰网络。链接 iphlpapi ws2_32 shlwapi。 */
#define _WIN32_WINNT 0x0a00
#define UNICODE
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windns.h>
#include <iphlpapi.h>
#include <shlwapi.h>
#include <stdio.h>
#include <string.h>

static void network(const WCHAR *text, DWORD type)
{
    NET_ADDRESS_INFO info;
    BYTE prefix = 77;
    USHORT port = 7777;
    memset(&info, 0, sizeof(info));
    DWORD e = ParseNetworkString(text, type, &info, &port, &prefix);
    printf("Net/%lx/%ls\te=%lu format=%d prefix=%u port=%u", type, text, e, info.Format, prefix, port);
    const BYTE *b = info.Format == NET_ADDRESS_IPV6 ? (const BYTE *)&info.Ipv6Address.sin6_addr
                                                    : (const BYTE *)&info.Ipv4Address.sin_addr;
    int n = info.Format == NET_ADDRESS_IPV6 ? 16 : 4;
    printf(" ");
    for (int i = 0; i < n && !e; ++i) printf("%02x", b[i]);
    printf("\n");
}

static void fixup(const WCHAR *text, DWORD room)
{
    typedef HRESULT (WINAPI *fix)(const WCHAR *, WCHAR *, DWORD);
    static fix call;
    WCHAR out[64];
    if (!call) call = (fix)(void *)GetProcAddress(GetModuleHandleW(L"shlwapi"), (char *)462);
    if (!call) { printf("Fix\t没有\n"); return; }
    for (int i = 0; i < 64; ++i) out[i] = '#';
    HRESULT hr = call(text, out, room);
    int kept = 0;
    for (int i = room; i < 64; ++i) kept += out[i] == '#';
    out[63] = 0;
    for (int i = 0; i < 63; ++i) if (out[i] == '#') { out[i] = 0; break; }
    printf("Fix/%ls/%lu\thr=%lx out=[%ls] kept=%d\n", text, room, hr, out, kept == 64 - (int)room);
}

int main(void)
{
    static const WCHAR *const v4[] = { L"10/8", L"192.168/16", L"192.0.2/24", L"192.0.2/16", L"192.0/24", L"0/0", L"1.2.3.4/32",
        L"1.2.3.4/31", L"192.0.2.0/24", L"192.0.2.128/25", L"192.0.2.0/024", L"192.0.2.0/", L"192.0.2.0", L"0x0a.0.0.0/8",
        L"192.0.2.0/-1", L"192.0.2.0/2 4", L"/8", L"10./8", L"256/8" };
    static const WCHAR *const v6[] = { L"2001:db8::/32", L"2001:db8::1/32", L"2001:db8::1/128", L"2001:db8/32", L"::/0", L"2001:db8::/129",
        L"fe80::%1/64" };
    static const WCHAR *const urls[] = { L"htp://example.test", L"httpp://example.test", L"htttp://example.test", L"http:/example.test",
        L"http:example.test", L"http//example.test", L"ttp://example.test", L"hhtp://example.test", L"htps://example.test",
        L"fttp://example.test", L"ht://example.test", L"mail:a@example.test", L"example.test", L"http:\\\\example.test", L"xyz://example.test" };
    LoadLibraryW(L"shlwapi");
    for (int i = 0; i < 19; ++i) network(v4[i], NET_STRING_IPV4_NETWORK);
    for (int i = 0; i < 7; ++i) network(v6[i], NET_STRING_IPV6_NETWORK);
    network(L"192.0.2/24", NET_STRING_IP_NETWORK);
    for (int i = 0; i < 15; ++i) fixup(urls[i], 63);
    fixup(L"htp://example.test", 4);
    fixup(L"htp://example.test", 19);
    fixup(L"htp://example.test", 20);
    fixup(L"http://example.test", 5);
    return 0;
}
