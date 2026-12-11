/* Keainie 的网页控件探针（MIT）：检查 Wine 里的 Gecko（mshtml）能不能解析 HTML、读出 DOM。
 * 用法：wine mshtml-probe.exe ；最后一行是 RESULT ok 或 RESULT bad，退出码 0 表示通过。
 * Gecko 没装或被禁用时，CoCreateInstance 会失败。 */
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <mshtml.h>
#include <stdio.h>

/* {25336920-03F9-11CF-8FD0-00AA00686F13}，mingw 的 libuuid 里没有 */
static const CLSID clsid_html_document = {0x25336920, 0x03f9, 0x11cf, {0x8f, 0xd0, 0x00, 0xaa, 0x00, 0x68, 0x6f, 0x13}};

static int fail(const char *what, HRESULT hr)
{
    printf("%s failed hr=0x%08lx\nRESULT bad\n", what, (unsigned long)hr);
    return 1;
}

int wmain(void)
{
    IHTMLDocument2 *doc = NULL;
    IHTMLElement *body = NULL;
    IHTMLElementCollection *all = NULL;
    SAFEARRAY *sa;
    VARIANT *var;
    BSTR text = NULL;
    long count = 0;
    HRESULT hr;
    int ok;

    setvbuf(stdout, NULL, _IONBF, 0);
    if (FAILED(hr = OleInitialize(NULL))) return fail("OleInitialize", hr);
    hr = CoCreateInstance(&clsid_html_document, NULL, CLSCTX_INPROC_SERVER, &IID_IHTMLDocument2, (void **)&doc);
    if (FAILED(hr)) return fail("CoCreateInstance(HTMLDocument)", hr);

    sa = SafeArrayCreateVector(VT_VARIANT, 0, 1);
    SafeArrayAccessData(sa, (void **)&var);
    V_VT(var) = VT_BSTR;
    V_BSTR(var) = SysAllocString(L"<html><body>keainie<p>a</p><p>b</p><p>c</p></body></html>");
    SafeArrayUnaccessData(sa);
    if (FAILED(hr = IHTMLDocument2_write(doc, sa))) return fail("IHTMLDocument2::write", hr);
    IHTMLDocument2_close(doc);
    SafeArrayDestroy(sa);

    if (FAILED(hr = IHTMLDocument2_get_body(doc, &body)) || !body) return fail("get_body", hr);
    if (FAILED(hr = IHTMLElement_get_innerText(body, &text))) return fail("get_innerText", hr);
    if (FAILED(hr = IHTMLDocument2_get_all(doc, &all))) return fail("get_all", hr);
    IHTMLElementCollection_get_length(all, &count);

    printf("inner_text_prefix=%.7ls\n", text ? text : L"");
    printf("element_count=%ld\n", count);
    ok = text && !wcsncmp(text, L"keainie", 7) && count >= 6;
    printf(ok ? "RESULT ok\n" : "RESULT bad\n");

    SysFreeString(text);
    IHTMLElementCollection_Release(all);
    IHTMLElement_Release(body);
    IHTMLDocument2_Release(doc);
    OleUninitialize();
    return ok ? 0 : 1;
}
