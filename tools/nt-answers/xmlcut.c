// SPDX-License-Identifier: MIT
// XmlLite（IXmlReader）读坏掉的 XML：一份什么都有的小文档，每个字节处截断一遍、换成几种坏字节各一遍，
// 印读了几个节点、最后的返回值、读到的内容的哈希。一直答 S_OK 又不往前走的算「转圈」。
// gcc -O2 -static xmlcut.c -o xmlcut.exe -lxmllite -lshlwapi -lole32 -luuid
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <xmllite.h>
#include <shlwapi.h>
#include <stdio.h>

DEFINE_GUID(IID_Reader, 0x7279fc81, 0x709d, 0x4095, 0xb6, 0x3d, 0x69, 0xfe, 0x4b, 0x0d, 0x90, 0x30);
static const char doc[] =
"<?xml version='1.0' encoding='utf-8'?>\r\n<!-- c1 --><?pi some data?>\r\n"
"<a:root xmlns:a='urn:a' xmlns='urn:d' x='1' a:y=\"two &amp; &lt;three&gt;\">\r\n"
"  text &#65;&#x42; \xe4\xb8\xad <b/><c d='&quot;'>in<!--x-->ner</c><![CDATA[ <raw> ]]>\r\n"
"  <e><f>deep</f></e>tail</a:root>\r\n<!-- end -->";
static LONG current;
static DWORD WINAPI watchdog(void *p)
{
    LONG last = -1;
    (void)p;
    for (;;)
    {
        LONG now = InterlockedCompareExchange(&current, 0, 0);
        if (now == last) { printf("卡死\t%ld\n", now); fflush(stdout); ExitProcess(4); }
        last = now;
        Sleep(5000);
    }
}
static void mix(DWORD *h, const WCHAR *s, UINT n)
{
    for (UINT i = 0; i < n; i++) { *h ^= s[i]; *h *= 16777619; }
    *h ^= 0xffff; *h *= 16777619;
}
static void run(const char *name, UINT at, const char *data, UINT n)
{
    IXmlReader *r; IStream *in = SHCreateMemStream((const BYTE *)data, n);
    XmlNodeType t = 0; HRESULT hr; UINT nodes = 0; DWORD h = 2166136261u; const WCHAR *s; UINT len;
    InterlockedIncrement(&current);
    CreateXmlReader(&IID_Reader, (void **)&r, NULL);
    IXmlReader_SetInput(r, (IUnknown *)in);
    while ((hr = IXmlReader_Read(r, &t)) == S_OK && nodes < 200)
    {
        WCHAR kind = t;
        nodes++;
        mix(&h, &kind, 1);
        if (SUCCEEDED(IXmlReader_GetQualifiedName(r, &s, &len))) mix(&h, s, len);
        if (t == XmlNodeType_Element && IXmlReader_MoveToFirstAttribute(r) == S_OK)
        {
            UINT k = 0;
            do {
                if (SUCCEEDED(IXmlReader_GetQualifiedName(r, &s, &len))) mix(&h, s, len);
                if (SUCCEEDED(IXmlReader_GetValue(r, &s, &len))) mix(&h, s, len);
            } while (IXmlReader_MoveToNextAttribute(r) == S_OK && ++k < 50);
            IXmlReader_MoveToElement(r);
        }
        else if (SUCCEEDED(IXmlReader_GetValue(r, &s, &len))) mix(&h, s, len);
    }
    if (nodes >= 200) printf("%s/%03u\t转圈\n", name, at);
    else printf("%s/%03u\t%08lx %u %08lx\n", name, at, hr, nodes, h);
    IXmlReader_Release(r); IStream_Release(in);
}
int main(void)
{
    static const BYTE bad[] = {0, 0xca, '<', '>', '&', '\'', 'x', ' ', 0xff, '/'};
    char copy[sizeof(doc)];
    SetConsoleOutputCP(CP_UTF8);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateThread(NULL, 0, watchdog, NULL, 0, NULL);
    run("whole", 0, doc, sizeof(doc) - 1);
    for (UINT i = 0; i < sizeof(doc) - 1; i++) run("cut", i, doc, i);
    for (UINT k = 0; k < sizeof(bad); k++) for (UINT i = 0; i < sizeof(doc) - 1; i++)
    {
        char name[16];
        memcpy(copy, doc, sizeof(doc)); copy[i] = bad[k];
        snprintf(name, sizeof(name), "set%02x", bad[k]);
        run(name, i, copy, sizeof(doc) - 1);
    }
    for (UINT i = 0; i < sizeof(doc) - 1; i++)
    {
        memcpy(copy, doc, i); memcpy(copy + i, doc + i + 1, sizeof(doc) - 1 - i);
        run("drop", i, copy, sizeof(doc) - 2);
    }
    puts("END");
    fflush(stdout);
    ExitProcess(0);
}
