/* SPDX-License-Identifier: MIT
 * 程序里嵌的网页（文档「MSHTML Reference」）：不开窗口，建一个 HTMLDocument，写进一页，再从里面读出来。.NET 的 WebBrowser 控件、
 * 老软件的帮助和关于页都走它。每行一个答案：Html/<问什么>\t<答案>。
 * 库：-lole32 -loleaut32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <mshtml.h>
#include <stdio.h>

static const CLSID document = {0x25336920, 0x03f9, 0x11cf, {0x8f, 0xd0, 0x00, 0xaa, 0x00, 0x68, 0x6f, 0x13}};

static void say(const char *what, HRESULT e, BSTR text)
{
    printf("Html/%s\t%08lx %ls\n", what, e, text ? text : L"");
    SysFreeString(text);
}

static void pump(DWORD how_long)
{
    DWORD start = GetTickCount();
    MSG m;
    while (GetTickCount() - start < how_long) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        MsgWaitForMultipleObjects(0, NULL, FALSE, 20, QS_ALLINPUT);
    }
}

int main(void)
{
    static const OLECHAR page[] = L"<html><head><title>page</title></head><body><p id=one class=k>first <b>bold</b></p><ul><li>a<li>b</ul></body></html>";
    IHTMLDocument2 *doc = NULL;
    IHTMLDocument3 *third = NULL;
    IHTMLElement *body = NULL, *one = NULL;
    IHTMLElementCollection *all = NULL;
    SAFEARRAY *array;
    VARIANT *cell;
    BSTR text = NULL;
    HRESULT e;
    long count = -1;
    int i;
    setvbuf(stdout, NULL, _IONBF, 0);
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    e = CoCreateInstance(&document, NULL, CLSCTX_INPROC_SERVER, &IID_IHTMLDocument2, (void **)&doc);
    printf("Html/create\t%08lx\n", e);
    if (e) return 1;
    array = SafeArrayCreateVector(VT_VARIANT, 0, 1);
    SafeArrayAccessData(array, (void **)&cell);
    V_VT(cell) = VT_BSTR;
    V_BSTR(cell) = SysAllocString(page);
    SafeArrayUnaccessData(array);
    printf("Html/write\t%08lx\n", IHTMLDocument2_write(doc, array));
    printf("Html/close\t%08lx\n", IHTMLDocument2_close(doc));
    SafeArrayDestroy(array);
    for (i = 0; i < 50; i++) {
        pump(50);
        if (!IHTMLDocument2_get_body(doc, &body) && body) break;
    }
    e = IHTMLDocument2_get_title(doc, &text);
    say("title", e, text);
    if (!body) { printf("Html/body\t没有\n"); return 1; }
    e = IHTMLDocument2_QueryInterface(doc, &IID_IHTMLDocument3, (void **)&third);
    if (!e) {
        BSTR id = SysAllocString(L"one");
        e = IHTMLDocument3_getElementById(third, id, &one);
        SysFreeString(id);
    }
    printf("Html/by_id\t%08lx %s\n", e, one ? "有" : "没有");
    if (one) {
        text = NULL; e = IHTMLElement_get_tagName(one, &text); say("tag", e, text);
        text = NULL; e = IHTMLElement_get_className(one, &text); say("class", e, text);
        text = NULL; e = IHTMLElement_get_innerText(one, &text); say("text", e, text);
        text = SysAllocString(L"second");
        e = IHTMLElement_put_innerText(one, text);
        SysFreeString(text);
        text = NULL; IHTMLElement_get_innerText(one, &text); say("changed", e, text);
    }
    e = IHTMLDocument2_get_all(doc, &all);
    if (!e) IHTMLElementCollection_get_length(all, &count);
    printf("Html/all\t%08lx %ld\n", e, count);
    return 0;
}
