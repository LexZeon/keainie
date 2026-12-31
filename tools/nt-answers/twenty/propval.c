/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* Windows.Foundation.PropertyValue：每一种盒子自己报什么名字、有哪些接口、数字之间怎么换算、数组取出来是不是另一份。
 * 出处：微软文档 IPropertyValue、IPropertyValueStatics、IReference<T>、IReferenceArray<T>。 */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <winstring.h>
#include <roapi.h>
#include <inspectable.h>

typedef struct { float a, b; } pair;
typedef struct { float a, b, c, d; } four;
typedef struct value value;
typedef struct maker maker;
#define GET(name, type) HRESULT (WINAPI *name)(value *, type *);
#define GETS(name, type) HRESULT (WINAPI *name)(value *, UINT32 *, type **);
#define HEAD(self) \
    HRESULT (WINAPI *QueryInterface)(self *, const GUID *, void **); \
    ULONG (WINAPI *AddRef)(self *); \
    ULONG (WINAPI *Release)(self *); \
    HRESULT (WINAPI *GetIids)(self *, ULONG *, IID **); \
    HRESULT (WINAPI *GetRuntimeClassName)(self *, HSTRING *); \
    HRESULT (WINAPI *GetTrustLevel)(self *, TrustLevel *);
#define FIRST(X) X(u8, BYTE) X(i16, INT16) X(u16, UINT16) X(i32, INT32) X(u32, UINT32) X(i64, INT64) X(u64, UINT64) \
    X(f32, float) X(f64, double) X(c16, WCHAR) X(boolean_, BYTE) X(string, HSTRING)
#define LAST(X) X(guid, GUID) X(date, INT64) X(span, INT64) X(point, pair) X(size, pair) X(rect, four)
struct value
{
    struct
    {
        HEAD(value)
        HRESULT (WINAPI *get_Type)(value *, INT32 *);
        HRESULT (WINAPI *get_IsNumericScalar)(value *, BYTE *);
        FIRST(GET) LAST(GET)
        struct { FIRST(GETS) GETS(object, IUnknown *) LAST(GETS) } all;
    } const *v;
};
/* DateTime、TimeSpan 是装着一个 INT64 的结构：按值传时和 INT64 一样 */
#define MAKE(name, type) HRESULT (WINAPI *name)(maker *, type, value **);
#define MAKES(name, type) HRESULT (WINAPI *name)(maker *, UINT32, type *, value **);
struct maker
{
    struct
    {
        HEAD(maker)
        HRESULT (WINAPI *empty)(maker *, value **);
        FIRST(MAKE) MAKE(object, IUnknown *) LAST(MAKE)
        struct { FIRST(MAKES) MAKES(object, IUnknown *) LAST(MAKES) } all;
    } const *v;
};

static const GUID IID_Maker = {0x629bdbc8,0xd932,0x4ff4,{0x96,0xb9,0x8d,0x96,0xc5,0xc1,0xe8,0x58}};
static const GUID IID_Value = {0x4bd682dd,0x7554,0x40e9,{0x9a,0x9b,0x82,0x65,0x4e,0xde,0x7e,0x62}};
static const GUID IID_Agile = {0x94ea2b94,0xe9cc,0x49e0,{0xc0,0xff,0xee,0x64,0xca,0x8f,0x5b,0x90}};
static const GUID IID_NoMarshal_ = {0xecc8691b,0xc1db,0x4dc0,{0x85,0x5e,0x65,0xf6,0xc5,0x51,0xaf,0x49}};
static const GUID IID_Marshal_ = {3,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const GUID IID_Stringable = {0x96369f54,0x8eb6,0x48f0,{0xab,0xce,0xc1,0xb2,0x11,0xe6,0x27,0xc3}};
static const GUID IID_WeakSource = {0x38,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const GUID IID_Inspectable_ = {0xaf86e2e0,0xb12d,0x4c6a,{0x9c,0x5a,0xd7,0xaa,0x65,0x10,0x1e,0x90}};
static const GUID IID_Unknown_ = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const GUID IID_Factory = {0x35,0,0,{0xc0,0,0,0,0,0,0,0x46}};

static maker *m;
static IUnknown *something;

static HSTRING text(const WCHAR *s) { HSTRING h = NULL; WindowsCreateString(s, wcslen(s), &h); return h; }
static const char *said(const GUID *g)
{
    static char b[64];
    sprintf(b, "%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x", (unsigned long)g->Data1, g->Data2, g->Data3,
            g->Data4[0], g->Data4[1], g->Data4[2], g->Data4[3], g->Data4[4], g->Data4[5], g->Data4[6], g->Data4[7]);
    return b;
}
static int has(void *p, const GUID *g)
{
    IUnknown *u = p, *o = NULL;
    HRESULT hr = u->lpVtbl->QueryInterface(u, g, (void **)&o);
    if (SUCCEEDED(hr) && o) o->lpVtbl->Release(o);
    return hr == S_OK ? 1 : hr == E_NOINTERFACE ? 0 : 2;
}

static void who(const char *name, value *p)
{
    HSTRING h = (HSTRING)(ULONG_PTR)0;
    IID *ids = NULL;
    ULONG n = 77, i;
    TrustLevel level = 77;
    INT32 type = -1;
    BYTE number = 77;
    HRESULT hr = p->v->GetRuntimeClassName(p, &h);
    printf("%s: is %08lx \"%ls\"\n", name, (unsigned long)hr, WindowsGetStringRawBuffer(h, NULL));
    WindowsDeleteString(h);
    hr = p->v->GetIids(p, &n, &ids);
    printf("%s: %08lx interfaces %lu\n", name, (unsigned long)hr, n);
    for (i = 0; SUCCEEDED(hr) && ids && i < n; i++) printf("%s: interface %lu %s\n", name, i, said(&ids[i]));
    if (SUCCEEDED(hr)) CoTaskMemFree(ids);
    hr = p->v->GetTrustLevel(p, &level);
    printf("%s: trust %08lx %d", name, (unsigned long)hr, level);
    hr = p->v->get_Type(p, &type);
    printf(", type %08lx %d", (unsigned long)hr, type);
    hr = p->v->get_IsNumericScalar(p, &number);
    printf(", number %08lx %d\n", (unsigned long)hr, number);
    printf("%s: agile %d marshal %d not marshal %d stringable %d weak %d value %d inspectable %d\n", name, has(p, &IID_Agile),
           has(p, &IID_Marshal_), has(p, &IID_NoMarshal_), has(p, &IID_Stringable), has(p, &IID_WeakSource), has(p, &IID_Value),
           has(p, &IID_Inspectable_));
}

static void show_string(HSTRING h) { printf(" \"%ls\"", WindowsGetStringRawBuffer(h, NULL)); }
#define P_u8(x) printf(" %u", x)
#define P_i16(x) printf(" %d", x)
#define P_u16(x) printf(" %u", x)
#define P_i32(x) printf(" %d", x)
#define P_u32(x) printf(" %u", x)
#define P_i64(x) printf(" %I64d", (INT64)(x))
#define P_u64(x) printf(" %I64u", (UINT64)(x))
#define P_f32(x) printf(" %.9g", (double)(x))
#define P_f64(x) printf(" %.17g", (double)(x))
#define P_c16(x) printf(" U+%04x", x)
#define P_boolean_(x) printf(" %d", x)
#define P_string(x) show_string(x)
#define P_guid(x) printf(" %s", said(&(x)))
#define P_date P_i64
#define P_span P_i64
#define P_point(x) printf(" %g,%g", (x).a, (x).b)
#define P_size P_point
#define P_rect(x) printf(" %g,%g,%g,%g", (x).a, (x).b, (x).c, (x).d)

static void ask(const char *name, value *p)
{
#define ONE(n, type) { type x; HRESULT hr; memset(&x, 0, sizeof(x)); hr = p->v->n(p, &x); \
        printf("%s as " #n " %08lx", name, (unsigned long)hr); if (SUCCEEDED(hr)) P_##n(x); printf("\n"); }
    FIRST(ONE) LAST(ONE)
}
static void ask_all(const char *name, value *p)
{
#define MANY(n, type) { type *x = (type *)(ULONG_PTR)0; UINT32 c = 77, i; HRESULT hr = p->v->all.n(p, &c, &x); \
        printf("%s as many " #n " %08lx count %u%s", name, (unsigned long)hr, c, x ? "" : " nowhere"); \
        if (SUCCEEDED(hr) && x) { for (i = 0; i < c; i++) P_##n(x[i]); CoTaskMemFree(x); } printf("\n"); }
    FIRST(MANY) LAST(MANY)
}

#define TRY(n, type, label, given) { value *p = NULL; type x = given; HRESULT hr = m->v->n(m, x, &p); \
        printf("make " #n " %s %08lx %d\n", label, (unsigned long)hr, p != NULL); if (p) { ask(#n " " label, p); p->v->Release(p); } }
#define TRYS(n, type, label, count, ...) { value *p = NULL; type x[] = __VA_ARGS__; HRESULT hr = m->v->all.n(m, count, x, &p); \
        printf("make many " #n " %s %08lx %d\n", label, (unsigned long)hr, p != NULL); \
        if (p) { ask_all("many " #n " " label, p); p->v->Release(p); } }
#define NAME(n, type) { value *p = NULL; type x; memset(&x, 0, sizeof(x)); m->v->n(m, x, &p); if (p) { who(#n, p); p->v->Release(p); } }
#define NAMES(n, type) { value *p = NULL; type x; memset(&x, 0, sizeof(x)); m->v->all.n(m, 1, &x, &p); \
        if (p) { who("many " #n, p); p->v->Release(p); } }

static void names(void)
{
    value *p = NULL;
    HRESULT hr;
    FIRST(NAME) LAST(NAME)
    FIRST(NAMES) LAST(NAMES)
    hr = m->v->empty(m, &p);
    printf("empty %08lx %d\n", (unsigned long)hr, p != NULL);
    if (p) { who("empty", p); p->v->Release(p); }
    p = NULL;
    hr = m->v->object(m, something, &p);
    printf("object %08lx, the same one %d\n", (unsigned long)hr, (IUnknown *)p == something);
    if (p) p->v->Release(p);
    p = (value *)(ULONG_PTR)4;
    hr = m->v->object(m, NULL, &p);
    printf("no object %08lx %d\n", (unsigned long)hr, p == NULL ? 0 : p == (value *)(ULONG_PTR)4 ? 4 : 1);
    p = NULL;
    hr = m->v->all.object(m, 1, &something, &p);
    printf("many object %08lx %d\n", (unsigned long)hr, p != NULL);
    if (p)
    {
        IUnknown **x = NULL;
        UINT32 c = 77;
        who("many object", p);
        hr = p->v->all.object(p, &c, &x);
        printf("many object back %08lx %u, the same one %d\n", (unsigned long)hr, c, x && x[0] == something);
        if (x) { if (x[0]) x[0]->lpVtbl->Release(x[0]); CoTaskMemFree(x); }
        p->v->Release(p);
    }
}

static void numbers(void)
{
    TRY(u8, BYTE, "7", 7) TRY(u8, BYTE, "200", 200) TRY(i16, INT16, "-5", -5) TRY(i16, INT16, "300", 300)
    TRY(u16, UINT16, "65535", 65535) TRY(i32, INT32, "7", 7) TRY(i32, INT32, "70000", 70000) TRY(i32, INT32, "-1", -1)
    TRY(u32, UINT32, "4000000000", 4000000000u) TRY(i64, INT64, "5", 5) TRY(i64, INT64, "-2^40", -((INT64)1 << 40))
    TRY(u64, UINT64, "2^63+5", ((UINT64)1 << 63) + 5) TRY(f32, float, "1.5", 1.5f) TRY(f32, float, "-3.7", -3.7f)
    TRY(f32, float, "1e30", 1e30f) TRY(f64, double, "0.5", 0.5) TRY(f64, double, "2.5", 2.5) TRY(f64, double, "1e300", 1e300)
    TRY(f64, double, "16777217", 16777217.0) TRY(f64, double, "255.5", 255.5) TRY(f64, double, "-0.4", -0.4)
    TRY(f64, double, "nan", NAN) TRY(f64, double, "0.1", 0.1)
}
static void words(void)
{
    static const WCHAR *const given[] = { L"12", L"abc", L" 12", L"1.5", L"true", L"True", L"FALSE", L"1", L"-3", L"0x10", L"",
        L"3000000000", L"1e3", L"A", L"{01020304-0506-0708-090a-0b0c0d0e0f10}", L"01020304-0506-0708-090a-0b0c0d0e0f10",
        L"1,234", L"+5", L"12 " };
    unsigned i;
    GUID g = {0x01020304,0x0506,0x0708,{9,10,11,12,13,14,15,16}};
    pair two = {1.5f, 2.5f};
    four box = {1, 2, 3, 4};
    for (i = 0; i < ARRAYSIZE(given); i++)
    {
        char label[80];
        value *p = NULL;
        HSTRING h = text(given[i]);
        HRESULT hr = m->v->string(m, h, &p);
        sprintf(label, "string \"%ls\"", given[i]);
        printf("make %s %08lx %d\n", label, (unsigned long)hr, p != NULL);
        WindowsDeleteString(h);
        if (p) { ask(label, p); p->v->Release(p); }
    }
    TRY(c16, WCHAR, "A", 'A') TRY(c16, WCHAR, "7", '7') TRY(boolean_, BYTE, "0", 0) TRY(boolean_, BYTE, "1", 1)
    TRY(boolean_, BYTE, "2", 2) TRY(guid, GUID, "one", g) TRY(date, INT64, "5", 5) TRY(span, INT64, "6", 6)
    TRY(point, pair, "one", two) TRY(size, pair, "one", two) TRY(rect, four, "one", box)
    { value *p = NULL; m->v->empty(m, &p); if (p) { ask("empty", p); p->v->Release(p); } }
}
static void lists(void)
{
    HSTRING three[3];
    value *p = NULL;
    HRESULT hr;
    INT32 *one = NULL, *two = NULL, given[2] = {5, 6};
    UINT32 c = 0;
    three[0] = text(L"1"); three[1] = NULL; three[2] = text(L"x");
    TRYS(u8, BYTE, "1 2", 2, {1, 2}) TRYS(i32, INT32, "1 2", 2, {1, 2}) TRYS(i32, INT32, "1 300 -1", 3, {1, 300, -1})
    TRYS(f64, double, "0.5 1e300", 2, {0.5, 1e300}) TRYS(c16, WCHAR, "A", 1, {'A'}) TRYS(boolean_, BYTE, "1 0", 2, {1, 0})
    TRYS(string, HSTRING, "1 (none) x", 3, {three[0], three[1], three[2]}) TRYS(string, HSTRING, "1", 1, {three[0]})
    TRYS(point, pair, "one", 1, {{1.5f, 2.5f}}) TRYS(u8, BYTE, "none of", 0, {9})
    TRYS(string, HSTRING, "none of", 0, {NULL})
    hr = m->v->all.i32(m, 0, NULL, &p);
    printf("none from nowhere %08lx %d\n", (unsigned long)hr, p != NULL);
    if (p) { ask_all("none from nowhere", p); p->v->Release(p); }
    p = NULL;
    hr = m->v->all.i32(m, 2, given, &p);
    if (p)
    {
        given[0] = 9;
        hr = p->v->all.i32(p, &c, &one);
        printf("a copy %08lx %u %d", (unsigned long)hr, c, one ? one[0] : -1);
        if (one) one[1] = 8;
        hr = p->v->all.i32(p, &c, &two);
        printf(", again %08lx %d, another place %d\n", (unsigned long)hr, two ? two[1] : -1, one != two);
        if (one) CoTaskMemFree(one);
        if (two && two != one) CoTaskMemFree(two);
        ask("many i32 5 6", p);
        p->v->Release(p);
    }
    TRY(u8, BYTE, "0", 0)
    p = NULL;
    m->v->i32(m, 7, &p);
    if (p) { ask_all("i32 7", p); p->v->Release(p); }
}
static void factory(void)
{
    HSTRING h = NULL;
    IID *ids = NULL;
    ULONG n = 77, i;
    TrustLevel level = 77;
    IActivationFactory *f = NULL;
    IInspectable *o = NULL;
    HRESULT hr = m->v->GetRuntimeClassName(m, &h);
    printf("factory is %08lx \"%ls\"\n", (unsigned long)hr, WindowsGetStringRawBuffer(h, NULL));
    WindowsDeleteString(h);
    hr = m->v->GetIids(m, &n, &ids);
    printf("factory %08lx interfaces %lu\n", (unsigned long)hr, n);
    for (i = 0; SUCCEEDED(hr) && ids && i < n; i++) printf("factory interface %lu %s\n", i, said(&ids[i]));
    if (SUCCEEDED(hr)) CoTaskMemFree(ids);
    hr = m->v->GetTrustLevel(m, &level);
    printf("factory trust %08lx %d, agile %d marshal %d not marshal %d weak %d\n", (unsigned long)hr, level, has(m, &IID_Agile),
           has(m, &IID_Marshal_), has(m, &IID_NoMarshal_), has(m, &IID_WeakSource));
    hr = m->v->QueryInterface(m, &IID_Factory, (void **)&f);
    printf("factory of it %08lx\n", (unsigned long)hr);
    if (f)
    {
        hr = f->lpVtbl->ActivateInstance(f, &o);
        printf("made by it %08lx %d\n", (unsigned long)hr, o != NULL);
        f->lpVtbl->Release(f);
    }
}

typedef struct weak weak;
struct weak { struct { HRESULT (WINAPI *QueryInterface)(weak *, const GUID *, void **); ULONG (WINAPI *AddRef)(weak *);
    ULONG (WINAPI *Release)(weak *); HRESULT (WINAPI *Resolve)(weak *, const GUID *, IUnknown **); } const *v; };
typedef struct source source;
struct source { struct { HRESULT (WINAPI *QueryInterface)(source *, const GUID *, void **); ULONG (WINAPI *AddRef)(source *);
    ULONG (WINAPI *Release)(source *); HRESULT (WINAPI *GetWeakReference)(source *, weak **); } const *v; };
typedef struct reference reference;
struct reference { struct { HEAD(reference) void *get_Value; } const *v; };
static const GUID IID_ReferenceInt = {0x548cefbd,0xbc8a,0x5fa0,{0x8d,0xf2,0x95,0x74,0x40,0xfc,0x8b,0xf4}};
static const GUID IID_ReferenceString = {0xfd416dfb,0x2a07,0x52eb,{0xaa,0xe3,0xdf,0xce,0x14,0x11,0x6c,0x05}};
static const GUID IID_ReferenceStrings = {0x0385688e,0xe3c7,0x5c5e,{0xa3,0x89,0x55,0x24,0xed,0xe3,0x49,0xf1}};

#define NUMBER(n, type, label, given) { value *p = NULL; type x = given; BYTE b = 77; m->v->n(m, x, &p); \
        if (p) { HRESULT hr = p->v->get_IsNumericScalar(p, &b); printf(#n " %s a number %08lx %d\n", label, (unsigned long)hr, b); p->v->Release(p); } }
static void more(void)
{
    GUID g[2] = {{0x01020304,0x0506,0x0708,{9,10,11,12,13,14,15,16}}, {0xabcdef01,0x2345,0x6789,{0xab,0xcd,0xef,1,2,3,4,5}}};
    static const WCHAR *const shapes[] = { L"ABCDEF01-2345-6789-ABCD-EF0102030405", L"abcdef0123456789abcdef0102030405",
        L"(abcdef01-2345-6789-abcd-ef0102030405)", L" abcdef01-2345-6789-abcd-ef0102030405", L"{abcdef01-2345-6789-abcd-ef0102030405",
        L"abcdef01-2345-6789-abcd-ef0102030405}", L"abcdef01-2345-6789-abcd-ef010203040", L"abcdef01-2345-6789-abcd-ef01020304055",
        L"{abcdef01-2345-6789-abcd-ef0102030405} ", L"{abcdef0g-2345-6789-abcd-ef0102030405}" };
    HSTRING s[2], h;
    value *p = NULL;
    source *from = NULL;
    weak *w = NULL, *w2 = NULL;
    reference *r = NULL;
    IUnknown *u = NULL, *u2 = NULL;
    HRESULT hr;
    INT32 i = 0x55555555;
    BYTE b = 0x55;
    unsigned k;
    NUMBER(i32, INT32, "7", 7) NUMBER(f64, double, "2.5", 2.5) NUMBER(c16, WCHAR, "A", 'A') NUMBER(boolean_, BYTE, "1", 1)
    NUMBER(u8, BYTE, "7", 7) NUMBER(guid, GUID, "one", g[0])
    TRY(i32, INT32, "16777217", 16777217) TRY(i64, INT64, "2^53+1", ((INT64)1 << 53) + 1) TRY(i64, INT64, "least", INT64_MIN)
    TRY(i64, INT64, "most", INT64_MAX) TRY(u64, UINT64, "most", UINT64_MAX) TRY(u32, UINT32, "most", UINT32_MAX)
    TRY(f32, float, "nan", NAN) TRY(f32, float, "inf", INFINITY) TRY(f64, double, "inf", INFINITY) TRY(f64, double, "-0", -0.0)
    TRY(f64, double, "2^63", 9223372036854775808.0) TRY(f64, double, "2^64", 18446744073709551616.0) TRY(f64, double, "-1", -1.0)
    TRY(f64, double, "-2^63", -9223372036854775808.0) TRY(f32, float, "16777216", 16777216.0f) TRY(f64, double, "tiny", 1e-310)
    for (k = 0; k < ARRAYSIZE(shapes); k++)
    {
        GUID back;
        memset(&back, 0x55, sizeof(back));
        h = text(shapes[k]);
        p = NULL;
        m->v->string(m, h, &p);
        WindowsDeleteString(h);
        hr = p->v->guid(p, &back);
        printf("\"%ls\" as a guid %08lx %s\n", shapes[k], (unsigned long)hr, said(&back));
        p->v->Release(p);
    }
    s[0] = text(L"{01020304-0506-0708-090a-0b0c0d0e0f10}"); s[1] = text(L"abcdef01-2345-6789-abcd-ef0102030405");
    p = NULL; m->v->all.string(m, 2, s, &p); if (p) { ask_all("two guids in words", p); p->v->Release(p); }
    s[1] = text(L"x");
    p = NULL; m->v->all.string(m, 2, s, &p); if (p) { ask_all("one guid in words", p); p->v->Release(p); }
    p = NULL; m->v->all.guid(m, 2, g, &p); if (p) { ask_all("two guids", p); p->v->Release(p); }

    p = NULL;
    m->v->i32(m, 300, &p);
    hr = p->v->u8(p, &b);
    printf("too much %08lx left %x\n", (unsigned long)hr, b);
    b = 0x55;
    hr = p->v->boolean_(p, &b);
    printf("another kind %08lx left %x\n", (unsigned long)hr, b);
    h = (HSTRING)(ULONG_PTR)4;
    hr = p->v->string(p, &h);
    printf("not a string %08lx left %d\n", (unsigned long)hr, (int)(ULONG_PTR)h);
    hr = p->v->QueryInterface(p, &IID_ReferenceInt, (void **)&r);
    if (r)
    {
        HRESULT (WINAPI *get)(reference *, INT32 *) = r->v->get_Value;
        hr = get(r, &i);
        printf("the reference says %08lx %d\n", (unsigned long)hr, i);
        r->v->QueryInterface(r, &IID_Unknown_, (void **)&u);
        p->v->QueryInterface(p, &IID_Unknown_, (void **)&u2);
        printf("one identity %d, the value itself %d\n", u == u2, (void *)u == (void *)p);
        u->lpVtbl->Release(u); u2->lpVtbl->Release(u2); u = u2 = NULL;
        printf("reference count down to %lu\n", r->v->Release(r));
    }
    hr = p->v->QueryInterface(p, &IID_ReferenceString, (void **)&r);
    printf("another reference %08lx\n", (unsigned long)hr);
    hr = p->v->QueryInterface(p, &IID_WeakSource, (void **)&from);
    printf("weak source %08lx\n", (unsigned long)hr);
    if (from)
    {
        hr = from->v->GetWeakReference(from, &w);
        from->v->GetWeakReference(from, &w2);
        printf("weak %08lx, the same one twice %d, says yes to itself %d\n", (unsigned long)hr, w == w2,
               has(w, &(GUID){0x37,0,0,{0xc0,0,0,0,0,0,0,0x46}}));
        if (w2) w2->v->Release(w2);
        from->v->Release(from);
        hr = w->v->Resolve(w, &IID_Value, &u);
        printf("still there %08lx %d\n", (unsigned long)hr, (void *)u == (void *)p);
        if (u) u->lpVtbl->Release(u);
        u = (IUnknown *)(ULONG_PTR)4;
        hr = w->v->Resolve(w, &IID_ReferenceString, &u);
        printf("not that one %08lx %d\n", (unsigned long)hr, (int)(ULONG_PTR)u);
        printf("the last one %lu\n", p->v->Release(p));
        u = (IUnknown *)(ULONG_PTR)4;
        hr = w->v->Resolve(w, &IID_Value, &u);
        printf("gone %08lx %d\n", (unsigned long)hr, (int)(ULONG_PTR)u);
        printf("weak down to %lu\n", w->v->Release(w));
    }
    p = NULL;
    s[1] = text(L"two");
    m->v->all.string(m, 2, s, &p);
    r = NULL;
    p->v->QueryInterface(p, &IID_ReferenceStrings, (void **)&r);
    if (r)
    {
        HRESULT (WINAPI *get)(reference *, UINT32 *, HSTRING **) = r->v->get_Value;
        HSTRING *x = NULL;
        UINT32 c = 77;
        hr = get(r, &c, &x);
        printf("the words %08lx %u", (unsigned long)hr, c);
        for (k = 0; x && k < c; k++) { show_string(x[k]); WindowsDeleteString(x[k]); }
        printf("\n");
        CoTaskMemFree(x);
        r->v->Release(r);
    }
    printf("words down to %lu\n", p->v->Release(p));
}

int main(int argc, char **argv)
{
    HSTRING name;
    HRESULT hr = RoInitialize(RO_INIT_MULTITHREADED);
    const char *part = argc > 1 ? argv[1] : "names";
    if (FAILED(hr)) { printf("no start %08lx\n", (unsigned long)hr); return 1; }
    name = text(L"Windows.Foundation.PropertyValue");
    hr = RoGetActivationFactory(name, &IID_Maker, (void **)&m);
    printf("factory %08lx\n", (unsigned long)hr);
    if (FAILED(hr)) return 1;
    m->v->QueryInterface(m, &IID_Inspectable_, (void **)&something);
    if (!strcmp(part, "names")) { factory(); names(); }
    if (!strcmp(part, "numbers")) numbers();
    if (!strcmp(part, "words")) words();
    if (!strcmp(part, "lists")) lists();
    if (!strcmp(part, "more")) more();
    return 0;
}
