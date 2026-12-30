// SPDX-License-Identifier: MIT
// 依据 Learn 的 RoGetActivationFactory 和 Windows.UI.Xaml 四个 Helper。
// 用公开接口表独立写出 ABI（见 docs/research/questions-for-windows.md 的 XAML 补问），不依赖底座的头文件。
// 不建窗口。加 ask 另问未打包桌面进程的工厂和文档没写清的边界，不计分。
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdio.h>
#include <stdint.h>

static const IID duration = {0xbc88093e,0x3547,0x4ec0,{0xb5,0x19,0xff,0xa8,0xf9,0xc4,0x83,0x8c}};
static const IID thickness = {0xc0991a7c,0x070c,0x4da6,{0x87,0x84,0x01,0xca,0x80,0x0e,0xb7,0x3a}};
static const IID corner = {0xf4a1f659,0xd4d4,0x451f,{0xa3,0x87,0xd6,0xbf,0x4b,0x24,0x51,0xd4}};
static const IID point = {0x015aca75,0x76d8,0x4b7e,{0x8a,0x33,0x7d,0x79,0x20,0x46,0x91,0xee}};

typedef struct { INT64 ticks; INT32 type; } Duration;
typedef struct { double left, top, right, bottom; } Thickness;
typedef struct { double tl, tr, br, bl; } Radius;
typedef struct { float x, y; } Point;
typedef struct { INT64 ticks; } Span;

struct durations {
    IInspectableVtbl base;
    HRESULT (WINAPI *automatic)(void *, Duration *);
    HRESULT (WINAPI *forever)(void *, Duration *);
    HRESULT (WINAPI *compare)(void *, Duration, Duration, INT32 *);
    HRESULT (WINAPI *from)(void *, Span, Duration *);
    HRESULT (WINAPI *has)(void *, Duration, boolean *);
    HRESULT (WINAPI *add)(void *, Duration, Duration, Duration *);
    HRESULT (WINAPI *equals)(void *, Duration, Duration, boolean *);
    HRESULT (WINAPI *subtract)(void *, Duration, Duration, Duration *);
};
struct lengths {
    IInspectableVtbl base;
    HRESULT (WINAPI *four)(void *, double, double, double, double, Thickness *);
    HRESULT (WINAPI *one)(void *, double, Thickness *);
};
struct radii {
    IInspectableVtbl base;
    HRESULT (WINAPI *four)(void *, double, double, double, double, Radius *);
    HRESULT (WINAPI *one)(void *, double, Radius *);
};
struct points {
    IInspectableVtbl base;
    HRESULT (WINAPI *xy)(void *, float, float, Point *);
};

static int checks, failures;
#define CHECK(expr) do { ++checks; if (!(expr)) { ++failures; printf("错 %d %s\n", __LINE__, #expr); } } while (0)

static HRESULT get(const WCHAR *name, REFIID iid, void **out)
{
    HSTRING id = NULL;
    HRESULT hr = WindowsCreateString(name, wcslen(name), &id);
    if (SUCCEEDED(hr)) hr = RoGetActivationFactory(id, iid, out);
    WindowsDeleteString(id);
    return hr;
}

// Learn IInspectable 的 GetRuntimeClassName、GetTrustLevel、GetIids 和 IAgileObject。
// 旧题核对类名和静态接口。另记实际返回值和每个 IID，不从查询成功推断会列出它。
static void inspect(IInspectable *s, const WCHAR *name, REFIID iid)
{
    HSTRING actual = NULL;
    TrustLevel trust;
    IUnknown *agile = NULL;
    IID *ids = NULL;
    ULONG count = 0;
    int found = 0, usable = 1;
    HRESULT hr = IInspectable_GetRuntimeClassName(s,&actual);
    printf("答 %ls 类名=%08lx",name,hr);
    if (SUCCEEDED(hr)) printf("/%ls",WindowsGetStringRawBuffer(actual,NULL));
    putchar('\n');
    CHECK(hr == S_OK && !wcscmp(name,WindowsGetStringRawBuffer(actual,NULL)));
    if (SUCCEEDED(hr)) WindowsDeleteString(actual);

    hr = IInspectable_GetTrustLevel(s,&trust);
    printf("答 %ls 信任=%08lx",name,hr);
    if (SUCCEEDED(hr)) printf("/%d",(int)trust);
    hr = IInspectable_QueryInterface(s,&IID_IAgileObject,(void **)&agile);
    printf(" IAgileObject=%08lx\n",hr);
    if (SUCCEEDED(hr) && agile) IUnknown_Release(agile);

    hr = IInspectable_GetIids(s,&count,&ids);
    printf("答 %ls GetIids=%08lx",name,hr);
    if (SUCCEEDED(hr)) printf("/%lu",count);
    putchar('\n');
    CHECK(hr == S_OK && ids && count);
    for (ULONG i = 0; SUCCEEDED(hr) && ids && i < count; ++i) {
        WCHAR text[40] = {0};
        IUnknown *p = NULL;
        HRESULT query = IInspectable_QueryInterface(s,&ids[i],(void **)&p);
        StringFromGUID2(&ids[i],text,ARRAYSIZE(text));
        printf("答 IID/%lu %ls 查询=%08lx\n",i,text,query);
        if (IsEqualIID(iid,&ids[i])) found = 1;
        if (query != S_OK || !p) usable = 0;
        if (SUCCEEDED(query) && p) IUnknown_Release(p);
    }
    if (SUCCEEDED(hr)) CoTaskMemFree(ids);
    CHECK(found && usable);
}

static IInspectable *statics(const WCHAR *name, REFIID iid)
{
    IInspectable *s = NULL;
    IActivationFactory *factory = NULL;
    IUnknown *a = NULL, *b = NULL;
    void *other = NULL;
    HRESULT factory_hr = get(name, &IID_IActivationFactory, (void **)&factory);
    HRESULT hr = get(name, iid, (void **)&s);
    printf("答 %ls 工厂=%08lx 静态=%08lx\n", name, factory_hr, hr);
    CHECK(factory_hr == S_OK && factory);
    CHECK(hr == S_OK && s);
    if (factory) IActivationFactory_Release(factory);
    if (!s) return NULL;
    inspect(s,name,iid);

    // Learn「Rules for Implementing QueryInterface」：从同一对象两个接口回到同一 IUnknown。
    factory = NULL;
    CHECK(IInspectable_QueryInterface(s, &IID_IActivationFactory, (void **)&factory) == S_OK && factory);
    if (factory) {
        CHECK(IActivationFactory_QueryInterface(factory, &IID_IUnknown, (void **)&a) == S_OK && a);
        CHECK(IInspectable_QueryInterface(s, &IID_IUnknown, (void **)&b) == S_OK && a == b);
        if (a) IUnknown_Release(a);
        if (b) IUnknown_Release(b);
        CHECK(IActivationFactory_QueryInterface(factory, IsEqualIID(iid,&point) ? &corner : &point,
                                               &other) == E_NOINTERFACE && !other);
        if (other) IUnknown_Release((IUnknown *)other);
        IActivationFactory_Release(factory);
    }
    return s;
}

static void edges(IInspectable *s, const struct durations *v)
{
    const Duration values[] = {{0,0}, {0,1}, {3,1}, {0,2}, {INT64_MAX,1}};
    Duration out = {0};
    HRESULT hr = v->from(s, (Span){-1}, &out);
    printf("答 负值 %08lx %d/%lld\n", hr, out.type, out.ticks);
    for (unsigned i = 0; i < ARRAYSIZE(values); ++i) {
        for (unsigned j = 0; j < ARRAYSIZE(values); ++j) {
            Duration x = values[i], y = values[j], sum = {0}, diff = {0};
            INT32 cmp = 0;
            HRESULT c = v->compare(s,x,y,&cmp);
            HRESULT a = v->add(s,x,y,&sum);
            HRESULT d = v->subtract(s,x,y,&diff);
            printf("答 %u/%u 比=%08lx/%d 加=%08lx/%d/%lld 减=%08lx/%d/%lld\n",
                   i,j,c,cmp,a,sum.type,sum.ticks,d,diff.type,diff.ticks);
        }
    }
}

static void times(int ask)
{
    IInspectable *s = statics(L"Windows.UI.Xaml.DurationHelper", &duration);
    if (!s) return;
    const struct durations *v = (const void *)s->lpVtbl;
    const INT64 ticks = 0x100000001LL;
    Duration a = {0,1}, f = {0}, x = {0}, y = {0}, z = {0};
    boolean flag = 2;
    INT32 cmp = 7;
    CHECK(v->automatic(s,&a) == S_OK && a.type == 0);
    CHECK(v->forever(s,&f) == S_OK && f.type == 2);
    CHECK(v->from(s,(Span){ticks},&x) == S_OK && x.type == 1 && x.ticks == ticks);
    CHECK(v->from(s,(Span){0},&y) == S_OK && y.type == 1 && y.ticks == 0);
    CHECK(v->has(s,a,&flag) == S_OK && !flag);
    CHECK(v->has(s,y,&flag) == S_OK && flag);
    CHECK(v->has(s,f,&flag) == S_OK && !flag);
    CHECK(v->equals(s,x,x,&flag) == S_OK && flag);
    CHECK(v->equals(s,x,y,&flag) == S_OK && !flag);
    CHECK(v->equals(s,a,a,&flag) == S_OK && flag);
    CHECK(v->equals(s,a,y,&flag) == S_OK && !flag);
    CHECK(v->equals(s,f,f,&flag) == S_OK && flag);
    CHECK(v->equals(s,a,f,&flag) == S_OK && !flag);
    CHECK(v->compare(s,x,x,&cmp) == S_OK && cmp == 0);
    CHECK(v->compare(s,x,y,&cmp) == S_OK && cmp > 0);
    CHECK(v->compare(s,y,x,&cmp) == S_OK && cmp < 0);
    CHECK(v->add(s,x,x,&z) == S_OK && z.type == 1 && z.ticks == 2*ticks);
    CHECK(v->subtract(s,z,x,&y) == S_OK && y.type == 1 && y.ticks == ticks);
    if (ask) edges(s,v);
    IInspectable_Release(s);
}

static void geometry(void)
{
    IInspectable *s = statics(L"Windows.UI.Xaml.ThicknessHelper", &thickness);
    if (s) {
        const struct lengths *v = (const void *)s->lpVtbl;
        Thickness t = {0};
        CHECK(v->four(s,1,2.5,3,4,&t) == S_OK && t.left == 1 && t.top == 2.5 && t.right == 3 && t.bottom == 4);
        CHECK(v->one(s,5,&t) == S_OK && t.left == 5 && t.top == 5 && t.right == 5 && t.bottom == 5);
        IInspectable_Release(s);
    }
    s = statics(L"Windows.UI.Xaml.CornerRadiusHelper", &corner);
    if (s) {
        const struct radii *v = (const void *)s->lpVtbl;
        Radius r = {0};
        CHECK(v->four(s,1,2,3,4.5,&r) == S_OK && r.tl == 1 && r.tr == 2 && r.br == 3 && r.bl == 4.5);
        CHECK(v->one(s,6,&r) == S_OK && r.tl == 6 && r.tr == 6 && r.br == 6 && r.bl == 6);
        IInspectable_Release(s);
    }
    s = statics(L"Windows.UI.Xaml.PointHelper", &point);
    if (s) {
        const struct points *v = (const void *)s->lpVtbl;
        Point p = {0};
        CHECK(v->xy(s,-3.25f,4.5f,&p) == S_OK && p.x == -3.25f && p.y == 4.5f);
        IInspectable_Release(s);
    }
}

static void roster(void)
{
    static const WCHAR *names[] = {
        L"Hosting.WindowsXamlManager", L"Hosting.DesktopWindowXamlSource", L"Controls.TextBlock",
        L"Controls.Grid", L"Application", L"ResourceDictionary", L"Markup.XamlReader",
        L"GridLengthHelper", L"SizeHelper", L"Media.Animation.KeyTimeHelper"
    };
    for (unsigned i = 0; i < ARRAYSIZE(names); ++i) {
        WCHAR name[128];
        IActivationFactory *f = NULL;
        swprintf(name,ARRAYSIZE(name),L"Windows.UI.Xaml.%ls",names[i]);
        HRESULT hr = get(name,&IID_IActivationFactory,(void **)&f);
        printf("答 %ls 工厂=%08lx %d\n", name,hr,!!f);
        if (f) IActivationFactory_Release(f);
    }
}

int main(int argc, char **argv)
{
    int ask = argc > 1 && !strcmp(argv[1],"ask");
    int mta = argc > 1 && !strcmp(argv[1],"mta");
    HRESULT hr = RoInitialize(mta ? RO_INIT_MULTITHREADED : RO_INIT_SINGLETHREADED);
    CHECK(SUCCEEDED(hr));
    if (SUCCEEDED(hr)) {
        times(ask);
        geometry();
        if (ask) roster();
        RoUninitialize();
    }
    printf("答 XAML %s %d/%d\nEND\n",mta ? "MTA" : "STA",checks-failures,checks);
    return failures != 0;
}
