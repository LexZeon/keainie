// SPDX-License-Identifier: MIT
// 照 xmlcut.c 编。XML 1.0 [2]、[39]、[66] 和附录 F。只在本地跑，bench 量读 20 MiB 的时间。
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <xmllite.h>
#include <shlwapi.h>
#include <stdio.h>
DEFINE_GUID(IID_Reader, 0x7279fc81, 0x709d, 0x4095, 0xb6, 0x3d, 0x69, 0xfe, 0x4b, 0x0d, 0x90, 0x30);
static LONG progress;
static DWORD WINAPI watch(void *p)
{
    LONG last = -1;
    (void)p;
    for (;;) {
        LONG now = InterlockedCompareExchange(&progress, 0, 0);
        if (last == now) ExitProcess(4);
        last = now;
        Sleep(10000);
    }
}
static int check(const char *label, const void *data, UINT size, int expected, BOOL deep)
{
    IXmlReader *r;
    IStream *in = SHCreateMemStream(data, size);
    HRESULT hr;
    UINT count = 0;
    LARGE_INTEGER start, end, freq;
    if (!in) return 1;
    if (FAILED(CreateXmlReader(&IID_Reader, (void **)&r, NULL))) {
        IStream_Release(in);
        return 1;
    }
    if ((deep && FAILED(IXmlReader_SetProperty(r, XmlReaderProperty_MaxElementDepth, 0))) ||
        FAILED(IXmlReader_SetInput(r, (IUnknown *)in))) {
        IXmlReader_Release(r);
        IStream_Release(in);
        return 1;
    }
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&start);
    while ((hr = IXmlReader_Read(r, NULL)) == S_OK && count <= size) count++;
    QueryPerformanceCounter(&end);
    printf("%s bytes=%u hr=%08lx nodes=%u ms=%.3f\n", label, size, hr, count,
           1000.0 * (end.QuadPart - start.QuadPart) / freq.QuadPart);
    IXmlReader_Release(r);
    IStream_Release(in);
    InterlockedIncrement(&progress);
    return expected < 0 ? !FAILED(hr) : hr != S_FALSE || count != (UINT)expected;
}
#define BAD(x) failed |= check(#x, x, sizeof(x)-1, -1, FALSE)
int main(int argc, char **argv)
{
    const UINT size = 20 * 1024 * 1024, depth = 50000;
    char *p = malloc(size);
    int failed = 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    HANDLE thread = CreateThread(NULL, 0, watch, NULL, 0, NULL);
    if (!p || !thread) return 2;
    CloseHandle(thread);
    if (argc > 1 && strcmp(argv[1], "bench")) return 2;
    CoInitialize(NULL);
    if (argc > 1) {
        memcpy(p, "<root>", 6);
        for (UINT i = 0; i < size/1024-1; i++) {
            char *item = p+6+1024*i;
            memcpy(item, "<item>", 6);
            memset(item+6, 'a', 1011);
            memcpy(item+1017, "</item>", 7);
        }
        memset(p+size-1018, ' ', 1011);
        memcpy(p+size-7, "</root>", 7);
        for (int i = 0; i < 7; i++)
            failed |= check("bench", p, size, 3*(size/1024), FALSE);
    } else {
        const WCHAR wide[] = L"\xfeff<r>中</r>";
        const UINT n = sizeof(wide)-2;
        for (int be = 0; be < 2; be++) {
            for (UINT i = 0; i < n; i++) p[i] = ((char *)wide)[i^be];
            failed |= check(be ? "BE" : "LE", p, n, 3, FALSE);
            failed |= check("odd", p, n-1, -1, FALSE);
        }
        const WCHAR mismatch[] = L"\xfeff<?xml version='1.0' encoding='utf-8'?><a/>";
        failed |= check("mismatch", mismatch, sizeof(mismatch)-2, -1, FALSE);
        BAD("<?x");
        BAD("<r>\xca/r>");
        BAD("<r>\xf0\x80\x80\x80</r>");
        BAD("<r>\xed\xa0\x80</r>");
        BAD("<r>\xf4\x90\x80\x80</r>");
        BAD("<?xml version='1.0' encoding='utf-16'?><a/>");
        BAD("<r>&#x110000;</r>");
        BAD("<r>&#xD800;</r>");
        BAD("<r>&#4294967361;</r>");
        BAD("<r>&#0;</r>");
        BAD("<r>&#x;</r>");
        failed |= check("pair", "<r>&#x10ffff;</r>", 17, 3, FALSE);
        // XML 1.0 [14-21]、[67]。让字符、引用、结束符分别横跨 8192 字节的边界。
        static const struct { const char *head, *tail; } cuts[] = {
            {"<r>", "\xe4\xb8\xad</r>"}, {"<r>", "\xf0\x90\x80\x80</r>"},
            {"<r>", "&amp;</r>"}, {"<r>", "&#x10000;</r>"},
            {"<r><!--", "--></r>"}, {"<r><![CDATA[", "]]></r>"}, {"<r><?p ", "?></r>"}
        };
        for (UINT i = 0; i < ARRAYSIZE(cuts); i++) {
            UINT head = strlen(cuts[i].head), tail = strlen(cuts[i].tail);
            memcpy(p, cuts[i].head, head);
            memset(p+head, 'a', 8191-head);
            memcpy(p+8191, cuts[i].tail, tail);
            failed |= check("split", p, 8191+tail, 3, FALSE);
        }
        for (UINT i = 0; i < depth; i++) {
            memcpy(p+i*3, "<a>", 3);
            memcpy(p+depth*3+i*4, "</a>", 4);
        }
        failed |= check("limit", p, depth*7, -1, FALSE);
        failed |= check("deep", p, depth*7, depth*2, TRUE);
        p[0] = '<';
        memset(p+1, 'a', 1000000);
        memcpy(p+1000001, "/>", 2);
        failed |= check("name", p, 1000003, 1, FALSE);
    }
    free(p);
    CoUninitialize();
    return failed;
}
