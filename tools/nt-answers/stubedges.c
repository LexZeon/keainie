// SPDX-License-Identifier: MIT
// 微软 ParseNetworkString、GetPointerDeviceRects、IStream_WritePidl、IStream_ReadPidl。
// 待真机答。只用文档示例地址、空桌面 PIDL 和内存流。-liphlpapi -luser32 -lole32 -lshlwapi -lwtsapi32
#define _WIN32_WINNT 0x0a00
#define COBJMACROS
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windns.h>
#include <iphlpapi.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <wtsapi32.h>
#include <stdio.h>

static void address(const char *tag, const WCHAR *input)
{
    BYTE prefix = 77;
    NET_ADDRESS_INFO info = {0};
    const BYTE *ip = (const BYTE *)&info.Ipv4Address.sin_addr;
    DWORD status = ParseNetworkString(input, NET_STRING_IPV4_NETWORK, &info, NULL, &prefix);
    printf("%s %lu %u %u %u.%u.%u.%u\n", tag, status, info.Format, prefix, ip[0], ip[1], ip[2], ip[3]);
}

static void pidl(void)
{
    typedef HRESULT (WINAPI *write_fn)(IStream *, PCUIDLIST_RELATIVE);
    typedef HRESULT (WINAPI *read_fn)(IStream *, PIDLIST_RELATIVE *);
    HMODULE lib = LoadLibraryW(L"shlwapi.dll");
    IStream *stream;
    LARGE_INTEGER zero = {0};
    ITEMIDLIST desktop = {0};
    PIDLIST_RELATIVE out = NULL;
    BYTE buf[32] = {0};
    ULONG n = 0;
    HRESULT hr;
    if (!lib) return;
    write_fn write_pidl = (write_fn)(void *)GetProcAddress(lib, "IStream_WritePidl");
    read_fn read_pidl = (read_fn)(void *)GetProcAddress(lib, "IStream_ReadPidl");
    if (write_pidl && read_pidl && SUCCEEDED(CreateStreamOnHGlobal(NULL, TRUE, &stream)))
    {
        hr = write_pidl(stream, &desktop);
        IStream_Seek(stream, zero, STREAM_SEEK_SET, NULL);
        IStream_Read(stream, buf, sizeof(buf), &n);
        printf("pidl/write %lx %lu ", hr, n);
        for (ULONG i = 0; i < n; ++i) printf("%02x", buf[i]);
        puts("");
        IStream_Seek(stream, zero, STREAM_SEEK_SET, NULL);
        hr = read_pidl(stream, &out);
        printf("pidl/read %lx %d\n", hr, out && !out->mkid.cb);
        CoTaskMemFree(out);
        IStream_Release(stream);
    }
    else puts("pidl/unavailable");
    FreeLibrary(lib);
}

int main(void)
{
    RECT device = {0}, display = {0};
    address("ip/short", L"192.0.2/24");
    address("ip/host", L"192.0.2.7/24");
    address("ip/long", L"192.0.2.0/33");
    SetLastError(0xdead);
    BOOL ok = GetPointerDeviceRects((HANDLE)-1, &device, &display);
    printf("rect %d %lx %ld %ld %ld %ld %ld %ld %ld %ld\n", ok, GetLastError(),
           device.left, device.top, device.right, device.bottom,
           display.left, display.top, display.right, display.bottom);
    printf("screen %d %d %d %d\n", GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN),
           GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    /* 微软 UrlFixupW 说明拼错时用启发式规则。补问歧义和空间不足。 */
    WCHAR url[80] = {0};
    HRESULT hr = UrlFixupW(L"htps://example.test", url, 80);
    printf("url/ambiguous %lx %d %d\n", hr, !wcsicmp(url, L"http://example.test"),
           !wcsicmp(url, L"https://example.test"));
    url[0] = 0x51;
    hr = UrlFixupW(L"http:example.test", url, 2);
    printf("url/small %lx %x\n", hr, url[0]);
    /* 微软 WTS_INFO_CLASS 没写 WTSIsRemoteSession 的输出宽度。 */
    WCHAR *buffer = NULL;
    DWORD bytes = 0;
    ok = WTSQuerySessionInformationW(NULL, WTS_CURRENT_SESSION, WTSIsRemoteSession, &buffer, &bytes);
    printf("wts/remote %d %lu\n", ok, bytes);
    if (ok) WTSFreeMemory(buffer);
    pidl();
    return 0;
}
