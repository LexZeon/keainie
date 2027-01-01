/* 文档「recapis.h」「rectypes.h」「InkApplicationGesture」：系统自带的手势识别库登记在哪、导出什么、怎么答、认得哪些笔画。
 * 结构和函数照公开文档写；名字、厂商这些字只记长度。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <math.h>

typedef struct { LONG nLogicalMin, nLogicalMax; int Units; FLOAT fResolution; } PROPERTY_METRICS;
typedef struct { GUID guid; PROPERTY_METRICS PropertyMetrics; } PACKET_PROPERTY;
typedef struct { ULONG cbPacketSize, cPacketProperties; PACKET_PROPERTY *pPacketProperties; ULONG cButtons; GUID *pguidButtons; } PACKET_DESCRIPTION;
enum { PROPERTY_UNITS_CENTIMETERS = 2 };
typedef struct { DWORD flags; WCHAR vendor[32], name[64]; WORD langs[64]; } Attrs;
typedef struct { GUID id; USHORT size; BYTE *value; } Prop;
typedef struct { ULONG count; Prop **props; } Props;
typedef struct { int score; WORD type; BYTE *data; ULONG next, strokes; Props props; } Element;
typedef struct { ULONG key; Props props; ULONG strokes; ULONG *stroke; ULONG elements; Element *element; } Column;
typedef struct { ULONG columns; Column *column; ULONG prop_count; GUID *prop_ids; ULONG best_count; ULONG *best_columns, *best_indexes; } Lattice;
typedef struct { WCHAR low; USHORT count; } Range;
typedef void *H;

static HMODULE lib;
static HRESULT (WINAPI *pCreateRecognizer)(CLSID *, H *), (WINAPI *pDestroyRecognizer)(H), (WINAPI *pGetRecoAttributes)(H, Attrs *),
    (WINAPI *pCreateContext)(H, H *), (WINAPI *pDestroyContext)(H), (WINAPI *pResetContext)(H), (WINAPI *pAddStroke)(H, const PACKET_DESCRIPTION *, ULONG, const BYTE *, const XFORM *),
    (WINAPI *pEndInkInput)(H), (WINAPI *pProcess)(H, BOOL *), (WINAPI *pGetLatticePtr)(H, Lattice **), (WINAPI *pSetEnabledUnicodeRanges)(H, ULONG, Range *),
    (WINAPI *pGetEnabledUnicodeRanges)(H, ULONG *, Range *), (WINAPI *pGetUnicodeRanges)(H, ULONG *, Range *), (WINAPI *pGetPreferredPacketDescription)(H, PACKET_DESCRIPTION *),
    (WINAPI *pGetResultPropertyList)(H, ULONG *, GUID *), (WINAPI *pCloneContext)(H, H *), (WINAPI *pAdviseInkChange)(H, BOOL);

static const GUID px = {0x598a6a8f, 0x52c0, 0x4ba0, {0x93, 0xaf, 0xaf, 0x35, 0x74, 0x11, 0xa5, 0x61}};
static const GUID py = {0xb53f9f75, 0x04e0, 0x4498, {0xa7, 0xee, 0xc3, 0x0d, 0xbb, 0x5a, 0x90, 0x11}};

static void guid(const GUID *g) { printf("{%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x}", g->Data1, g->Data2, g->Data3, g->Data4[0], g->Data4[1], g->Data4[2], g->Data4[3], g->Data4[4], g->Data4[5], g->Data4[6], g->Data4[7]); }

static BOOL load(int say) {
    WCHAR path[MAX_PATH] = L"", full[MAX_PATH];
    DWORD size = sizeof path, type = 0;
    HKEY k;
    LSTATUS s = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\TPG\\System Recognizers\\{BED9A940-7D48-48E3-9A68-F4887A5A1B2E}", 0, KEY_READ, &k);
    if (say) printf("登记 %ld\n", s);
    if (s) return FALSE;
    if (say) for (DWORD i = 0;; i++) {
        WCHAR name[100]; BYTE data[600]; DWORD n = 100, d = sizeof data;
        if (RegEnumValueW(k, i, name, &n, NULL, &type, data, &d)) break;
        printf("值 %ls 类型%lu", name, type);
        if (type == REG_DWORD) printf(" %lx", *(DWORD *)data);
        printf("\n");
    }
    s = RegQueryValueExW(k, L"Recognizer dll", NULL, &type, (BYTE *)path, &size); RegCloseKey(k);
    ExpandEnvironmentStringsW(path, full, MAX_PATH);
    if (say) printf("库 %ld 类型%lu %ls\n", s, type, wcsrchr(full, '\\') ? wcsrchr(full, '\\') + 1 : full);
    lib = LoadLibraryW(full);
    if (say) printf("装 %d\n", lib != NULL);
    return lib != NULL;
}

static void link_all(int say) {
    static const char *const names[] = {"CreateRecognizer", "DestroyRecognizer", "GetRecoAttributes", "CreateContext", "DestroyContext", "ResetContext", "AddStroke", "EndInkInput", "Process", "GetLatticePtr",
        "SetEnabledUnicodeRanges", "GetEnabledUnicodeRanges", "GetUnicodeRanges", "GetPreferredPacketDescription", "GetResultPropertyList", "CloneContext", "AdviseInkChange",
        "GetBestResultString", "SetGuide", "GetGuide", "SetFlags", "SetFactoid", "SetTextContext", "SetWordList", "MakeWordList", "DestroyWordList", "AddWordsToWordList", "IsStringSupported", "SetCACMode",
        "GetLeftSeparator", "GetRightSeparator", "GetContextPropertyList", "GetContextPropertyValue", "SetContextPropertyValue", "GetContextPreferenceFlags", "DestroyAlternate", "GetAllRecognizers", "LoadCachedAttributes",
        "DllRegisterServer", "DllUnregisterServer", "DllGetClassObject", "DllCanUnloadNow"};
    void **const to[] = {(void **)&pCreateRecognizer, (void **)&pDestroyRecognizer, (void **)&pGetRecoAttributes, (void **)&pCreateContext, (void **)&pDestroyContext, (void **)&pResetContext, (void **)&pAddStroke,
        (void **)&pEndInkInput, (void **)&pProcess, (void **)&pGetLatticePtr, (void **)&pSetEnabledUnicodeRanges, (void **)&pGetEnabledUnicodeRanges, (void **)&pGetUnicodeRanges, (void **)&pGetPreferredPacketDescription,
        (void **)&pGetResultPropertyList, (void **)&pCloneContext, (void **)&pAdviseInkChange};
    for (int i = 0; i < (int)ARRAYSIZE(names); i++) {
        void *f = (void *)GetProcAddress(lib, names[i]);
        if (i < (int)ARRAYSIZE(to)) *to[i] = f;
        if (say) printf("导出 %s %d\n", names[i], f != NULL);
    }
}

/* 一笔：几个拐点连成折线，每段十来个点；单位是 0.01 毫米 */
typedef struct { const char *name; int n; int at[24]; int kind; } Shape; /* kind 1 圆（at：圆心、半径、起角、转多少度） */
static const Shape shapes[] = {
    {"点", 1, {1000, 1000}}, {"小抖", 3, {1000, 1000, 1010, 1005, 1003, 1008}},
    {"右", 2, {1000, 1000, 4000, 1000}}, {"左", 2, {4000, 1000, 1000, 1000}}, {"上", 2, {1000, 4000, 1000, 1000}}, {"下", 2, {1000, 1000, 1000, 4000}},
    {"右短", 2, {1000, 1000, 1500, 1000}}, {"右很短", 2, {1000, 1000, 1150, 1000}}, {"右斜10", 2, {1000, 1000, 4000, 1530}}, {"右斜25", 2, {1000, 1000, 4000, 2400}}, {"斜45", 2, {1000, 1000, 4000, 4000}},
    {"右左", 3, {1000, 1000, 4000, 1000, 1000, 1050}}, {"左右", 3, {4000, 1000, 1000, 1000, 4000, 1050}}, {"上下", 3, {1000, 4000, 1000, 1000, 1050, 4000}}, {"下上", 3, {1000, 1000, 1000, 4000, 1050, 1000}},
    {"下右", 3, {1000, 1000, 1000, 3000, 3000, 3000}}, {"下左", 3, {3000, 1000, 3000, 3000, 1000, 3000}}, {"上右", 3, {1000, 3000, 1000, 1000, 3000, 1000}}, {"上左", 3, {3000, 3000, 3000, 1000, 1000, 1000}},
    {"右下", 3, {1000, 1000, 3000, 1000, 3000, 3000}}, {"右上", 3, {1000, 3000, 3000, 3000, 3000, 1000}}, {"左下", 3, {3000, 1000, 1000, 1000, 1000, 3000}}, {"左上", 3, {3000, 3000, 1000, 3000, 1000, 1000}},
    {"下右长", 3, {1000, 1000, 1000, 2000, 5000, 2000}}, {"上右长", 3, {1000, 2000, 1000, 1000, 5000, 1000}}, {"下左长", 3, {5000, 1000, 5000, 2000, 1000, 2000}}, {"上左长", 3, {5000, 2000, 5000, 1000, 1000, 1000}},
    {"尖上", 3, {1000, 3000, 2000, 1000, 3000, 3000}}, {"尖下", 3, {1000, 1000, 2000, 3000, 3000, 1000}}, {"尖左", 3, {3000, 1000, 1000, 2000, 3000, 3000}}, {"尖右", 3, {1000, 1000, 3000, 2000, 1000, 3000}},
    {"勾", 3, {1000, 2000, 1600, 3000, 3400, 500}}, {"方", 5, {1000, 1000, 1000, 3000, 3000, 3000, 3000, 1000, 1000, 1000}}, {"三角", 4, {2000, 1000, 1000, 3000, 3000, 3000, 2000, 1000}},
    {"涂", 7, {1000, 1000, 4000, 1150, 1000, 1300, 4000, 1450, 1000, 1600, 4000, 1750, 1000, 1900}}, {"星", 6, {2000, 1000, 2600, 3000, 1000, 1750, 3000, 1750, 1400, 3000, 2000, 1000}},
    {"圆", 0, {2000, 2000, 1000, -90, -360}, 1}, {"圆顺", 0, {2000, 2000, 1000, -90, 360}, 1}, {"圆两圈", 0, {2000, 2000, 1000, -90, -720}, 1}, {"半圆左", 0, {2000, 2000, 1000, 0, -180}, 1}, {"半圆右", 0, {2000, 2000, 1000, 180, 180}, 1},
};

static int draw(const Shape *s, LONG *out, int dx, int dy) {
    int n = 0;
    if (s->kind == 1) {
        int steps = abs(s->at[4]) / 6;
        for (int i = 0; i <= steps; i++) {
            double a = (s->at[3] + (double)s->at[4] * i / steps) * 3.14159265358979 / 180;
            out[n++] = s->at[0] + (LONG)(s->at[2] * cos(a)) + dx; out[n++] = s->at[1] + (LONG)(s->at[2] * sin(a)) + dy;
        }
        return n / 2;
    }
    if (s->kind == 2) { /* 往右走、绕着圈的线：起点、半径、总长、几个圈（负的往下绕） */
        int loops = abs(s->at[4]), steps = 40 * (loops + 1);
        for (int i = 0; i <= steps; i++) {
            double t = (double)i / steps, a = 2 * 3.14159265358979 * ((loops + 1) * t - 0.5);
            out[n++] = s->at[0] + (LONG)(s->at[3] * t + s->at[2] * 1.3 * sin(a)) + dx; out[n++] = s->at[1] + (LONG)((s->at[4] < 0 ? -1 : 1) * s->at[2] * cos(a)) + dy;
        }
        return n / 2;
    }
    out[n++] = s->at[0] + dx; out[n++] = s->at[1] + dy;
    for (int i = 1; i < s->n; i++) for (int k = 1; k <= 20; k++) {
        out[n++] = s->at[2 * i - 2] + (s->at[2 * i] - s->at[2 * i - 2]) * k / 20 + dx; out[n++] = s->at[2 * i - 1] + (s->at[2 * i + 1] - s->at[2 * i - 1]) * k / 20 + dy;
    }
    return n / 2;
}

static PACKET_PROPERTY both[2];
static PACKET_DESCRIPTION desc = {8, 2, both, 0, NULL};

static HRESULT stroke(H c, const Shape *s, int dx, int dy) {
    LONG pts[1000];
    int n = draw(s, pts, dx, dy);
    return pAddStroke(c, &desc, n * 8, (BYTE *)pts, NULL);
}

static int hot, top;

static void lattice(H c, int all) {
    Lattice *l = NULL;
    HRESULT hr = pGetLatticePtr(c, &l);
    printf(" 格 %lx", hr);
    if (hr || !l) return;
    if (all) { printf(" 列%lu 属性%lu 最好%lu", l->columns, l->prop_count, l->best_count); for (ULONG i = 0; i < l->prop_count; i++) { printf(" "); guid(&l->prop_ids[i]); }
        for (ULONG i = 0; i < l->best_count; i++) printf(" 第%lu列第%lu个", l->best_columns[i], l->best_indexes[i]); }
    for (ULONG c = 0; c < l->columns; c++) {
        Column *k = &l->column[c];
        if (all) { printf("\n  列 键%lu 属性%lu 笔%lu", k->key, k->props.count, k->strokes); for (ULONG i = 0; i < k->strokes; i++) printf(" %lu", k->stroke[i]); printf(" 元素%lu", k->elements); }
        for (ULONG e = 0; e < k->elements && e < (top ? 1u : 10u); e++) {
            Element *x = &k->element[e];
            if (all) printf("\n   ");
            printf(" %04x", x->type == 1 ? (WCHAR)(ULONG_PTR)x->data : x->data ? *(WCHAR *)x->data : 0);
            if (all) printf(" 有分%d 类型%u 下一列%lu 笔%lu 属性%lu", x->score != 0, x->type, x->next, x->strokes, x->props.count);
            for (ULONG i = 0; i < x->props.count; i++) { Prop *q = x->props.props[i]; if (all) { printf(" "); guid(&q->id); printf("=%u字节", q->size); } if (q->size == 4 && !all) printf("/%ld", *(LONG *)q->value); if (q->size == 8 && hot) printf("@%ld,%ld", ((LONG *)q->value)[0], ((LONG *)q->value)[1]); }
        }
    }
}

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "basics";
    H r = NULL, c = NULL;
    HRESULT hr;
    int say = !strcmp(what, "basics");
    both[0].guid = px; both[1].guid = py;
    for (int i = 0; i < 2; i++) { both[i].PropertyMetrics.nLogicalMin = -2147483647 - 1; both[i].PropertyMetrics.nLogicalMax = 2147483647; both[i].PropertyMetrics.Units = PROPERTY_UNITS_CENTIMETERS; both[i].PropertyMetrics.fResolution = 1000; }
    if (!load(say)) { printf("没有手势识别库\n"); return 0; }
    link_all(say);
    static const CLSID own = {0xbed9a940, 0x7d48, 0x48e3, {0x9a, 0x68, 0xf4, 0x88, 0x7a, 0x5a, 0x1b, 0x2e}};
    CLSID id = own;
    if (say) {
        CLSID other = {1, 2, 3, {4}};
        hr = pCreateRecognizer(NULL, &r); printf("建 没给编号 %lx %d", hr, r != NULL);
        hr = pCreateRecognizer(&id, NULL); printf(" 没给放哪 %lx", hr);
        hr = pCreateRecognizer(&other, &r); printf(" 别的编号 %lx %d\n", hr, r != NULL); r = NULL;
    }
    hr = strcmp(what, "nulls") ? pCreateRecognizer(&id, &r) : S_OK;
    if (say) printf("建 %lx %d\n", hr, r != NULL);
    hr = pCreateContext(r, &c);
    if (say) printf("上下文 %lx %d\n", hr, c != NULL);
    static const Range every = {0xf000, 256};
    static const Range lines = {0xf058, 4};
    fflush(stdout);
    if (!strcmp(what, "shapes") || !strcmp(what, "small") || !strcmp(what, "big") || !strcmp(what, "two") || !strcmp(what, "length") || !strcmp(what, "angle") || !strcmp(what, "hot")) pSetEnabledUnicodeRanges(c, 1, (Range *)&every);
    top = !strcmp(what, "shapes") || !strcmp(what, "small") || !strcmp(what, "big") || !strcmp(what, "more") || !strcmp(what, "two") || !strcmp(what, "hot");
    if (!strcmp(what, "more")) pSetEnabledUnicodeRanges(c, 1, (Range *)&every);
    if (!strcmp(what, "basics") || !strcmp(what, "nulls")) {
        Attrs a; ULONG n = 0; Range rs[80]; GUID ids[20]; PACKET_DESCRIPTION d = {0};
        memset(&a, 0xcc, sizeof a);
        hr = pGetRecoAttributes(r, &a); if (hr) printf("自报 %lx\n", hr); else { printf("自报 %lx 标志%lx 有厂商%d 有名字%d 语言", hr, a.flags, a.vendor[0] != 0, a.name[0] != 0);
        for (int i = 0; i < 4; i++) printf(" %x", a.langs[i]);
        printf(" 末%x\n", a.langs[63]); } fflush(stdout);
        if (pGetUnicodeRanges) { hr = pGetUnicodeRanges(r, &n, NULL); printf("认得的字 %lx %lu", hr, n); if (n <= 80) { hr = pGetUnicodeRanges(r, &n, rs); printf(" %lx", hr); for (ULONG i = 0; i < n; i++) printf(" %04x+%u", rs[i].low, rs[i].count); } n = 1; hr = pGetUnicodeRanges(r, &n, rs); printf(" 给小了 %lx %lu\n", hr, n); fflush(stdout); }
        if (pGetEnabledUnicodeRanges) { n = 0; hr = pGetEnabledUnicodeRanges(c, &n, NULL); printf("开着的字 %lx %lu", hr, n); if (n <= 80) { hr = pGetEnabledUnicodeRanges(c, &n, rs); printf(" %lx", hr); for (ULONG i = 0; i < n; i++) printf(" %04x+%u", rs[i].low, rs[i].count); } printf("\n"); fflush(stdout); }
        if (pGetResultPropertyList) { n = 0; hr = pGetResultPropertyList(r, &n, NULL); printf("结果属性 %lx %lu", hr, n); if (n <= 20) { hr = pGetResultPropertyList(r, &n, ids); printf(" %lx", hr); for (ULONG i = 0; i < n; i++) { printf(" "); guid(&ids[i]); } } printf("\n"); fflush(stdout); }
        if (pGetPreferredPacketDescription) { hr = pGetPreferredPacketDescription(r, &d); printf("包 %lx 大小%lu 属性%lu 键%lu", hr, d.cbPacketSize, d.cPacketProperties, d.cButtons);
            d.pPacketProperties = calloc(d.cPacketProperties + 1, sizeof(PACKET_PROPERTY)); d.pguidButtons = calloc(d.cButtons + 1, sizeof(GUID)); hr = pGetPreferredPacketDescription(r, &d); printf(" %lx", hr);
            for (ULONG i = 0; i < d.cPacketProperties; i++) { printf(" "); guid(&d.pPacketProperties[i].guid); printf(" %ld..%ld 单位%d 每单位%g", d.pPacketProperties[i].PropertyMetrics.nLogicalMin, d.pPacketProperties[i].PropertyMetrics.nLogicalMax, d.pPacketProperties[i].PropertyMetrics.Units, d.pPacketProperties[i].PropertyMetrics.fResolution); } printf("\n"); fflush(stdout); }
        printf("没画 "); BOOL part = FALSE; hr = pProcess(c, &part); printf("处理 %lx %d", hr, part); lattice(c, 1); printf("\n"); fflush(stdout);
        printf("右 加 %lx", stroke(c, &shapes[2], 0, 0)); part = FALSE; hr = pProcess(c, &part); printf(" 处理 %lx %d", hr, part); lattice(c, 1); printf("\n"); fflush(stdout);
        hr = pProcess(c, &part); printf("再处理 %lx", hr); lattice(c, 0); printf("\n");
        printf("再加一笔 %lx", stroke(c, &shapes[5], 0, 0)); lattice(c, 0); hr = pProcess(c, &part); printf(" 处理 %lx", hr); lattice(c, 1); printf("\n"); fflush(stdout);
        hr = pResetContext(c); printf("重置 %lx", hr); lattice(c, 0); printf("\n"); fflush(stdout);
        if (pEndInkInput) { printf("收尾 %lx", pEndInkInput(c)); printf(" 收尾后加 %lx\n", stroke(c, &shapes[2], 0, 0)); fflush(stdout); pResetContext(c); }
        printf("空的一笔 %lx", pAddStroke(c, &desc, 0, (BYTE *)&desc, NULL)); printf(" 不整的一笔 %lx", pAddStroke(c, &desc, 12, (BYTE *)&shapes, NULL)); PACKET_DESCRIPTION one = {4, 1, both, 0, NULL}; printf(" 少了纵向 %lx", pAddStroke(c, &one, 8, (BYTE *)&shapes, NULL)); LONG p[4] = {1000, 1000, 4000, 1000}; printf(" 不说格式 %lx\n", pAddStroke(c, NULL, 16, (BYTE *)p, NULL)); fflush(stdout);
        pResetContext(c);
        if (pCloneContext) { H k = NULL; hr = pCloneContext(c, &k); printf("抄一份 %lx %d", hr, k != NULL); if (k) printf(" 放 %lx", pDestroyContext(k)); printf("\n"); fflush(stdout); }
        if (pAdviseInkChange) { printf("变了 %lx %lx\n", pAdviseInkChange(c, TRUE), pAdviseInkChange(c, FALSE)); fflush(stdout); }
        printf("放上下文 %lx", pDestroyContext(c)); printf(" 放识别器 %lx\n", pDestroyRecognizer(r)); fflush(stdout);
    } else if (!strcmp(what, "shapes") || !strcmp(what, "small") || !strcmp(what, "big")) {
        XFORM z = {1, 0, 0, 1, 0, 0};
        if (*what == 's' && what[1] == 'm') z.eM11 = z.eM22 = 0.3f;
        if (*what == 'b') z.eM11 = z.eM22 = 3;
        for (int i = 0; i < (int)ARRAYSIZE(shapes); i++) {
            LONG pts[1000]; BOOL part = FALSE; int n = draw(&shapes[i], pts, 0, 0);
            for (int k = 0; k < 2 * n; k++) pts[k] = (LONG)(pts[k] * z.eM11);
            pResetContext(c); pAddStroke(c, &desc, n * 8, (BYTE *)pts, NULL); hr = pProcess(c, &part);
            printf("%s\t%lx", shapes[i].name, hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
    } else if (!strcmp(what, "hot")) {
        hot = 1;
        for (int i = 0; i < (int)ARRAYSIZE(shapes); i++) {
            BOOL part = FALSE; pResetContext(c); stroke(c, &shapes[i], 0, 0); hr = pProcess(c, &part);
            printf("%s\t%lx", shapes[i].name, hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
    } else if (!strcmp(what, "more")) {
        static const Shape more[] = {
            {"下右1.5", 3, {1000, 1000, 1000, 3000, 4000, 3000}}, {"下右2", 3, {1000, 1000, 1000, 3000, 5000, 3000}}, {"下右2.5", 3, {1000, 1000, 1000, 3000, 6000, 3000}}, {"下右3", 3, {1000, 1000, 1000, 3000, 7000, 3000}},
            {"下长右", 3, {1000, 1000, 1000, 7000, 3000, 7000}}, {"右长下", 3, {1000, 1000, 7000, 1000, 7000, 3000}},
            {"下右歪10", 3, {1000, 1000, 1350, 3000, 3350, 3350}}, {"下右歪25", 3, {1000, 1000, 1900, 3000, 3900, 3900}},
            {"方顺", 5, {1000, 1000, 3000, 1000, 3000, 3000, 1000, 3000, 1000, 1000}}, {"长方", 5, {1000, 1000, 1000, 2000, 4000, 2000, 4000, 1000, 1000, 1000}}, {"方没合", 5, {1000, 1000, 1000, 3000, 3000, 3000, 3000, 1000, 1500, 1000}}, {"菱", 5, {2000, 1000, 1000, 2000, 2000, 3000, 3000, 2000, 2000, 1000}},
            {"三角顺", 4, {2000, 1000, 3000, 3000, 1000, 3000, 2000, 1000}}, {"三角左下起", 4, {1000, 3000, 2000, 1000, 3000, 3000, 1000, 3000}}, {"三角倒", 4, {1000, 1000, 2000, 3000, 3000, 1000, 1000, 1000}},
            {"圆左起", 0, {2000, 2000, 1000, 180, -360}, 1}, {"圆下起", 0, {2000, 2000, 1000, 90, -360}, 1}, {"圆缺30", 0, {2000, 2000, 1000, -90, -330}, 1}, {"圆缺60", 0, {2000, 2000, 1000, -90, -300}, 1}, {"圆多30", 0, {2000, 2000, 1000, -90, -390}, 1},
            {"圆两圈顺", 0, {2000, 2000, 1000, -90, 720}, 1}, {"半圆下左", 0, {2000, 2000, 1000, 180, -180}, 1}, {"半圆下右", 0, {2000, 2000, 1000, 0, 180}, 1}, {"四分圆", 0, {2000, 2000, 1000, 0, -90}, 1}, {"大半圆", 0, {2000, 2000, 1000, 0, -220}, 1},
            {"勾等长", 3, {1000, 1000, 2000, 2000, 3000, 1000}}, {"勾1.5", 3, {1000, 2000, 1700, 3000, 2800, 1500}}, {"勾反", 3, {4000, 500, 2200, 3000, 1600, 2000}},
            {"尖上窄", 3, {1000, 3000, 1400, 1000, 1800, 3000}}, {"尖上宽", 3, {1000, 2000, 3000, 1000, 5000, 2000}}, {"尖上反", 3, {3000, 3000, 2000, 1000, 1000, 3000}}, {"尖右反", 3, {1000, 3000, 3000, 2000, 1000, 1000}},
            {"涂四", 5, {1000, 1000, 4000, 1150, 1000, 1300, 4000, 1450, 1000, 1600}}, {"涂五", 6, {1000, 1000, 4000, 1150, 1000, 1300, 4000, 1450, 1000, 1600, 4000, 1750}}, {"涂三", 4, {1000, 1000, 4000, 1150, 1000, 1300, 4000, 1450}}, {"涂竖", 7, {1000, 1000, 1150, 4000, 1300, 1000, 1450, 4000, 1600, 1000, 1750, 4000, 1900, 1000}},
            {"箭右", 5, {1000, 2000, 4000, 2000, 3300, 1400, 4000, 2000, 3300, 2600}}, {"箭左", 5, {4000, 2000, 1000, 2000, 1700, 1400, 1000, 2000, 1700, 2600}}, {"箭上", 5, {2000, 4000, 2000, 1000, 1400, 1700, 2000, 1000, 2600, 1700}}, {"箭下", 5, {2000, 1000, 2000, 4000, 1400, 3300, 2000, 4000, 2600, 3300}},
            {"圈线", 0, {1000, 2000, 600, 4000, 1}, 2}, {"圈线两个", 0, {1000, 2000, 600, 4000, 2}, 2}, {"圈线反", 0, {1000, 2000, 600, 4000, -1}, 2}, {"波", 9, {1000, 2000, 1500, 1500, 2000, 2000, 2500, 2500, 3000, 2000, 3500, 1500, 4000, 2000, 4500, 2500, 5000, 2000}},
            {"之", 4, {1000, 1000, 3000, 1000, 1000, 3000, 3000, 3000}}, {"弓", 5, {1000, 1000, 2000, 1000, 2000, 2000, 3000, 2000, 3000, 3000}},
        };
        for (int i = 0; i < (int)ARRAYSIZE(more); i++) {
            BOOL part = FALSE; pResetContext(c); stroke(c, &more[i], 0, 0); hr = pProcess(c, &part);
            printf("%s\t%lx", more[i].name, hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
        static const Shape lines2[] = {{"竿", 2, {1000, 2000, 4000, 2000}}, {"头", 3, {3300, 1400, 4000, 2000, 3300, 2600}}, {"竖", 2, {2000, 1000, 2000, 4000}}, {"点", 1, {2000, 4800}}, {"点偏", 1, {2800, 4800}}, {"点远", 1, {2000, 9000}}, {"点", 1, {1000, 1000}}};
        static const int pair[][4] = {{0, 1, 0, 0}, {1, 0, 0, 0}, {2, 3, 0, 0}, {2, 4, 0, 0}, {2, 5, 0, 0}, {3, 2, 0, 0}, {6, 6, 100, 0}, {6, 6, 200, 0}, {6, 6, 300, 0}, {6, 6, 500, 0}, {6, 6, 700, 0}};
        for (int i = 0; i < (int)ARRAYSIZE(pair); i++) {
            BOOL part = FALSE; pResetContext(c); stroke(c, &lines2[pair[i][0]], 0, 0); stroke(c, &lines2[pair[i][1]], pair[i][2], pair[i][3]); hr = pProcess(c, &part);
            printf("%s和%s 隔%d\t%lx", lines2[pair[i][0]].name, lines2[pair[i][1]].name, pair[i][2], hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
        top = 0; pResetContext(c); stroke(c, &lines2[6], 0, 0); stroke(c, &lines2[6], 0, 0); BOOL part = TRUE; hr = pProcess(c, &part); printf("双击 %lx %d", hr, part); lattice(c, 1); printf("\n");
        pResetContext(c); stroke(c, &lines2[6], 0, 0); stroke(c, &lines2[6], 0, 0); stroke(c, &lines2[6], 0, 0); hr = pProcess(c, &part); printf("三击 %lx", hr); lattice(c, 0); printf("\n");
        hr = pSetEnabledUnicodeRanges(c, 0, (Range *)&every); printf("零段 %lx", hr); ULONG n = 0; hr = pGetEnabledUnicodeRanges(c, &n, NULL); printf(" 得 %lx %lu\n", hr, n); fflush(stdout);
    } else if (!strcmp(what, "rest")) {
        static HRESULT (WINAPI *setguide)(H, const int *, ULONG), (WINAPI *getguide)(H, int *, ULONG *), (WINAPI *flags)(H, DWORD), (WINAPI *factoid)(H, ULONG, const WCHAR *), (WINAPI *text)(H, ULONG, const WCHAR *, ULONG, const WCHAR *),
            (WINAPI *supported)(H, ULONG, const WCHAR *), (WINAPI *best)(H, ULONG *, WCHAR *), (WINAPI *cac)(H, int), (WINAPI *plist)(H, ULONG *, GUID *), (WINAPI *pget)(H, const GUID *, ULONG *, BYTE *), (WINAPI *pset)(H, const GUID *, ULONG, BYTE *);
        int guide[9] = {0}, box[9] = {0, 0, 100, 100, 0, 0, 1, 1, 0}; ULONG n = 7; WCHAR out[8] = {1, 1, 1, 1, 1, 1, 1, 1}; BOOL part = FALSE; BYTE value[8] = {0};
        pSetEnabledUnicodeRanges(c, 1, (Range *)&every);
        setguide = (void *)GetProcAddress(lib, "SetGuide"); getguide = (void *)GetProcAddress(lib, "GetGuide"); flags = (void *)GetProcAddress(lib, "SetFlags"); factoid = (void *)GetProcAddress(lib, "SetFactoid"); text = (void *)GetProcAddress(lib, "SetTextContext");
        supported = (void *)GetProcAddress(lib, "IsStringSupported"); best = (void *)GetProcAddress(lib, "GetBestResultString"); cac = (void *)GetProcAddress(lib, "SetCACMode"); plist = (void *)GetProcAddress(lib, "GetContextPropertyList"); pget = (void *)GetProcAddress(lib, "GetContextPropertyValue"); pset = (void *)GetProcAddress(lib, "SetContextPropertyValue");
#define SAY(...) do { printf(__VA_ARGS__); fflush(stdout); } while (0)
        SAY("导引 读 %lx", getguide(c, guide, &n)); SAY(" 序%lu", n); SAY(" 设空 %lx", setguide(c, NULL, 0)); SAY(" 设框 %lx", setguide(c, box, 0)); SAY(" 再读 %lx\n", getguide(c, guide, &n));
        for (DWORD f = 0; f < 128; f = f ? f * 2 : 1) SAY("旗%lu %lx ", f, flags(c, f));
        SAY("\n提示 %lx", factoid(c, 3, L"URL")); SAY(" 空 %lx", factoid(c, 0, NULL)); SAY(" 上下文 %lx", text(c, 1, L"a", 1, L"b")); SAY(" 空 %lx\n", text(c, 0, NULL, 0, NULL));
        SAY("认字 右 %lx", supported(c, 1, L"\xf05b")); SAY(" 右左 %lx", supported(c, 2, L"\xf05b\xf05a")); SAY(" 没有的 %lx", supported(c, 1, L"\xf05c")); SAY(" 没手势 %lx", supported(c, 1, L"\xf000")); SAY(" A %lx", supported(c, 1, L"A")); SAY(" 空 %lx", supported(c, 0, NULL)); SAY(" 空针 %lx\n", supported(c, 1, NULL));
        n = 7; SAY("最好 没画 %lx", best(c, &n, out)); SAY(" %lu", n); stroke(c, &shapes[2], 0, 0); pProcess(c, &part); n = 7; SAY(" 问长 %lx", best(c, &n, NULL)); SAY(" %lu", n); n = 7; SAY(" 读 %lx", best(c, &n, out)); SAY(" %lu %x %x", n, out[0], out[1]); n = 0; SAY(" 给零 %lx", best(c, &n, out)); SAY(" %lu\n", n);
        for (int m = -1; m < 4; m++) SAY("补全%d %lx ", m, cac(c, m));
        n = 7; SAY("\n属性 %lx", plist(c, &n, NULL)); SAY(" %lu", n); n = 8; SAY(" 读 %lx", pget(c, &px, &n, value)); SAY(" %lu", n); SAY(" 设 %lx\n", pset(c, &px, 8, value));
        SAY("空句柄 %lx", getguide(NULL, guide, &n)); SAY(" %lx", setguide(NULL, NULL, 0)); SAY(" %lx", flags(NULL, 0)); SAY(" %lx", factoid(NULL, 0, NULL)); SAY(" %lx", text(NULL, 0, NULL, 0, NULL)); SAY(" %lx", supported(NULL, 1, L"A")); SAY(" %lx", best(NULL, &n, out)); SAY(" %lx", cac(NULL, 0)); SAY(" %lx", plist(NULL, &n, NULL)); SAY(" %lx", pget(NULL, &px, &n, value)); SAY(" %lx", pset(NULL, &px, 8, value)); SAY(" %lx\n", pSetEnabledUnicodeRanges(NULL, 1, (Range *)&every));
    } else if (!strcmp(what, "length")) {
        static const int lens[] = {0, 10, 20, 30, 50, 70, 100, 130, 160, 200, 250, 300, 400, 500, 700, 1000, 2000, 5000, 10000, 20000};
        for (int way = 0; way < 2; way++) for (int i = 0; i < (int)ARRAYSIZE(lens); i++) {
            Shape one = {"线", 2, {1000, 1000, 1000 + (way ? 0 : lens[i]), 1000 + (way ? lens[i] : 0)}, 0}; BOOL part = FALSE;
            pResetContext(c); stroke(c, &one, 0, 0); hr = pProcess(c, &part); printf("%s长%d\t%lx", way ? "竖" : "横", lens[i], hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
    } else if (!strcmp(what, "angle") || !strcmp(what, "angle4")) {
        if (what[5]) pSetEnabledUnicodeRanges(c, 1, (Range *)&lines);
        for (int a = 0; a <= 90; a += 5) {
            Shape one = {"斜", 2, {1000, 1000, 1000 + (int)(3000 * cos(a * 3.14159265358979 / 180)), 1000 + (int)(3000 * sin(a * 3.14159265358979 / 180))}, 0}; BOOL part = FALSE;
            pResetContext(c); stroke(c, &one, 0, 0); hr = pProcess(c, &part); printf("斜%d\t%lx", a, hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
    } else if (!strcmp(what, "ranges")) {
        static const Range sets[][3] = {{{0xf000, 1}}, {{0xf05b, 1}}, {{0xf05a, 1}}, {{0xf000, 1}, {0xf05b, 1}}, {{0xf000, 256}}, {{0xf05b, 1}, {0xf05a, 1}}, {{0xf0f0, 2}}, {{0x41, 26}}, {{0xf05a, 2}, {0xf05b, 3}}, {{0xf0ff, 4}}};
        static const int counts[] = {1, 1, 1, 2, 1, 2, 1, 1, 2, 1};
        static const int draws[] = {2, 3, 36, 0};
        for (int i = 0; i < (int)ARRAYSIZE(counts); i++) {
            Range got[80]; ULONG n = 80;
            hr = pSetEnabledUnicodeRanges(c, counts[i], (Range *)sets[i]); printf("开 %04x+%u 等%d段 %lx", sets[i][0].low, sets[i][0].count, counts[i], hr);
            if (pGetEnabledUnicodeRanges) { hr = pGetEnabledUnicodeRanges(c, &n, got); printf(" 得 %lx", hr); for (ULONG k = 0; k < n && k < 80 && !hr; k++) printf(" %04x+%u", got[k].low, got[k].count); }
            for (int k = 0; k < 4; k++) { BOOL part = FALSE; pResetContext(c); stroke(c, &shapes[draws[k]], 0, 0); hr = pProcess(c, &part); printf(" | %s %lx", shapes[draws[k]].name, hr); lattice(c, 0); }
            printf("\n"); fflush(stdout);
        }
        hr = pSetEnabledUnicodeRanges(c, 0, NULL); printf("开空 %lx", hr); BOOL part = FALSE; pResetContext(c); stroke(c, &shapes[2], 0, 0); hr = pProcess(c, &part); printf(" 右 %lx", hr); lattice(c, 0); printf("\n"); fflush(stdout);
    } else if (!strcmp(what, "two")) {
        static const int pairs[][4] = {{0, 0, 0, 0}, {0, 0, 50, 0}, {0, 0, 1000, 0}, {2, 2, 0, 500}, {2, 5, 0, 0}, {36, 36, 0, 0}, {36, 0, 1000, 0}, {5, 0, 0, 3500}, {2, 31, 0, 0}};
        for (int i = 0; i < (int)ARRAYSIZE(pairs); i++) {
            BOOL part = FALSE; pResetContext(c); stroke(c, &shapes[pairs[i][0]], 0, 0); stroke(c, &shapes[pairs[i][1]], pairs[i][2], pairs[i][3]); hr = pProcess(c, &part);
            printf("%s和%s 隔%d,%d\t%lx", shapes[pairs[i][0]].name, shapes[pairs[i][1]].name, pairs[i][2], pairs[i][3], hr); lattice(c, 0); printf("\n"); fflush(stdout);
        }
    }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
