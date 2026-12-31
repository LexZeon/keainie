/* 问 D3DKMTQueryAdapterInfo（公开文档，d3dkmthk）：驱动模型的版本（第 13 类）、适配器种类（第 15 类）、
 * 大小和参数不对时怎么答；还有列显卡、从 DC 开显卡的边角。号码随机器变的不打。结构照公开文档自己写。
 * SPDX-License-Identifier: MIT */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { LUID luid; UINT adapter; } open_luid;
typedef struct { HDC dc; UINT adapter; LUID luid; UINT source; } open_dc;
typedef struct { UINT adapter; UINT type; void *data; UINT size; } query_info;
typedef struct { UINT adapter; } close_adapter;
typedef struct { UINT adapter; LUID luid; ULONG sources; BOOL precise; } one_adapter;
typedef struct { ULONG count; one_adapter *adapters; } enum_adapters2;
typedef struct { ULONG count; one_adapter adapters[16]; } enum_adapters;

static LONG (WINAPI *ask)(query_info *);
static UINT adapter;

static void show(const char *what, UINT type, void *at, UINT size)
{
    BYTE b[64]; query_info q; LONG st; int i, wrote = 0; memset(b, 0xcc, sizeof b);
    q.adapter = adapter; q.type = type; q.data = at ? b : NULL; q.size = size;
    st = ask(&q); for (i = 0; i < 64; i++) wrote += b[i] != 0xcc;
    printf("%s, type %u, %u bytes: %08lx", what, type, size, st);
    if (!st) printf(" first %u", *(UINT *)b);
    printf("%s\n", wrote ? " (wrote)" : "");
}

int main(void)
{
    HMODULE g = LoadLibraryA("gdi32.dll"); enum_adapters2 e = { 0 }; one_adapter all[16]; UINT i; close_adapter c; char here;
    LONG (WINAPI *list)(enum_adapters2 *) = (void *)GetProcAddress(g, "D3DKMTEnumAdapters2");
    LONG (WINAPI *shut)(close_adapter *) = (void *)GetProcAddress(g, "D3DKMTCloseAdapter");
    LONG (WINAPI *from_dc)(open_dc *) = (void *)GetProcAddress(g, "D3DKMTOpenAdapterFromHdc");
    LONG (WINAPI *from_luid)(open_luid *) = (void *)GetProcAddress(g, "D3DKMTOpenAdapterFromLuid");
    ask = (void *)GetProcAddress(g, "D3DKMTQueryAdapterInfo"); setvbuf(stdout, NULL, _IONBF, 0);
    if (!ask || !shut) { printf("no such function\n"); return 0; }
    if (list) { LONG st; e.count = 16; e.adapters = all; st = list(&e); printf("list: %08lx, %s\n", st, e.count ? "some" : "none"); }
    for (i = 0; i < e.count; i++) {
        adapter = all[i].adapter; printf("adapter %u: %lu sources\n", i, all[i].sources);
        show("version", 13, &here, 4); show("kind", 15, &here, 4); show("driver changed", 11, &here, 4);
        c.adapter = adapter; if (i + 1 < e.count) shut(&c);
    }
    { open_dc o; memset(&o, 0, sizeof o); o.dc = GetDC(NULL); printf("from the screen: %08lx\n", from_dc(&o)); if (o.adapter) { open_luid l; l.luid = o.luid; l.adapter = 0; adapter = o.adapter; show("screen", 13, &here, 4);
      printf("from its number: %08lx\n", from_luid(&l)); adapter = l.adapter; show("number", 13, &here, 4); } }
    show("bigger", 13, &here, 8); show("bigger", 13, &here, 64); show("smaller", 13, &here, 3); show("smaller", 13, &here, 0); show("nowhere", 13, NULL, 4); show("nowhere", 13, NULL, 0);
    show("bigger", 15, &here, 8); show("smaller", 15, &here, 2); show("no such type", 999, &here, 4); show("no such type", 9999, &here, 4);
    for (i = 0; i < 80; i++) if (i != 0 && i != 48) { char s[8]; sprintf(s, "%s", "each"); show(s, i, &here, 64); }
    adapter = 0; show("no adapter", 13, &here, 4); adapter = 0x12345678; show("no such adapter", 13, &here, 4);
    printf("nothing given: %08lx\n", ask(NULL));
    if (list) {
        LONG st; one_adapter two[16]; ULONG n; UINT same;
        LONG (WINAPI *old)(enum_adapters *) = (void *)GetProcAddress(g, "D3DKMTEnumAdapters"); enum_adapters o;
        e.count = 0; e.adapters = NULL; st = list(&e); n = e.count; printf("how many: %08lx, %s\n", st, n ? "some" : "none");
        e.count = 77; e.adapters = NULL; st = list(&e); printf("how many, a number given: %08lx, %s\n", st, e.count == n ? "the same" : e.count == 77 ? "left alone" : "another");
        memset(two, 0xcc, sizeof two); e.count = 0; e.adapters = two; st = list(&e); printf("no room: %08lx, %s, %s\n", st, e.count == n ? "says how many" : e.count ? "another" : "none", two[0].adapter == 0xcccccccc ? "nothing written" : "written");
        memset(two, 0xcc, sizeof two); e.count = n; e.adapters = two; st = list(&e); printf("just enough: %08lx, %s, %s\n", st, e.count && e.count <= n ? "no more than said" : "another", two[0].adapter && two[0].adapter != 0xcccccccc ? "opened" : "not opened");
        same = two[0].adapter; e.count = 16; e.adapters = two; st = list(&e); printf("again: %s\n", two[0].adapter == same ? "the same handle" : "a new handle");
        printf("nothing given: %08lx\n", list(NULL));
        if (old) { memset(&o, 0xcc, sizeof o); st = old(&o); printf("the old one: %08lx, %s, %s\n", st, o.count && o.count <= n ? "no more" : "more", o.count && o.adapters[0].luid.LowPart == two[0].luid.LowPart ? "the same first" : "another first"); printf("the old one, nothing given: %08lx\n", old(NULL)); }
    }
    {
        open_dc o; HDC dc = GetDC(NULL), mem = CreateCompatibleDC(dc), info = CreateICA("DISPLAY", NULL, NULL, NULL), named = CreateDCA("\\\\.\\DISPLAY1", NULL, NULL, NULL); HWND w = CreateWindowA("static", "", WS_POPUP, 0, 0, 9, 9, 0, 0, 0, 0); unsigned k;
        struct { const char *what; HDC dc; } each[] = { { "the screen", dc }, { "memory", mem }, { "information", info }, { "by name", named }, { "a window", GetDC(w) }, { "nothing", NULL }, { "a wrong one", (HDC)(ULONG_PTR)0x1234 } };
        for (k = 0; k < sizeof each / sizeof *each; k++) { memset(&o, 0xcc, sizeof o); o.dc = each[k].dc; { LONG st = from_dc(&o); printf("from %s: %08lx, %s, source %x\n", each[k].what, st, o.adapter == 0xcccccccc ? "left alone" : o.adapter ? "opened" : "zero", o.source); } }
    }
    return 0;
}
