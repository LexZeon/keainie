// SPDX-License-Identifier: MIT
// 微软 Learn「RoGetActivationFactory」、Windows.UI.Xaml 四个 Helper。
// 只按 Windows SDK 的公开 WinRT 接口号、槽序和参数另写调用端，不用底座的头文件。
// x86_64-w64-mingw32-gcc -O1 -static xamlvalues.c -o xamlvalues.exe -lruntimeobject -luuid
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdio.h>
#include <stdint.h>

static const IID duration_id = {0xbc88093e,0x3547,0x4ec0,{0xb5,0x19,0xff,0xa8,0xf9,0xc4,0x83,0x8c}};
static const IID thickness_id = {0xc0991a7c,0x070c,0x4da6,{0x87,0x84,0x01,0xca,0x80,0x0e,0xb7,0x3a}};
static const IID corner_id = {0xf4a1f659,0xd4d4,0x451f,{0xa3,0x87,0xd6,0xbf,0x4b,0x24,0x51,0xd4}};
static const IID point_id = {0x015aca75,0x76d8,0x4b7e,{0x8a,0x33,0x7d,0x79,0x20,0x46,0x91,0xee}};

typedef struct { INT64 ticks; INT32 type; } duration;
typedef struct { double a,b,c,d; } four;
typedef struct { float x,y; } point;
typedef HRESULT (WINAPI *binary)(void *, duration, duration, duration *);
struct times {
    IInspectableVtbl base;
    HRESULT (WINAPI *automatic)(void *, duration *);
    HRESULT (WINAPI *forever)(void *, duration *);
    HRESULT (WINAPI *compare)(void *, duration, duration, INT32 *);
    HRESULT (WINAPI *from)(void *, INT64, duration *);
    HRESULT (WINAPI *has)(void *, duration, boolean *);
    binary add;
    HRESULT (WINAPI *equals)(void *, duration, duration, boolean *);
    binary subtract;
};
struct lengths {
    IInspectableVtbl base;
    HRESULT (WINAPI *each)(void *, double, double, double, double, four *);
    HRESULT (WINAPI *all)(void *, double, four *);
};
struct points {
    IInspectableVtbl base;
    HRESULT (WINAPI *xy)(void *, float, float, point *);
};

static unsigned failed;
#define CHECK(expr) do { if (!(expr)) { printf("错 %d %s\n", __LINE__, #expr); ++failed; } } while (0)

/* Learn「Rules for Implementing QueryInterface」：从静态接口转到工厂再转回，
 * 两个入口取的 IUnknown 必须是同一个，别的类的静态接口要拒绝。 */
static IInspectable *get(const WCHAR *name, REFIID iid)
{
    HSTRING s = NULL;
    IInspectable *statics = NULL, *again = NULL;
    IActivationFactory *factory = NULL;
    IUnknown *a = NULL, *b = NULL;
    void *wrong = NULL;
    HRESULT hr = WindowsCreateString(name, (UINT32)wcslen(name), &s);
    if (SUCCEEDED(hr)) hr = RoGetActivationFactory(s, iid, (void **)&statics);
    WindowsDeleteString(s);
    printf("答 %ls\t%08lx %d\n", name, hr, !!statics);
    CHECK(hr == S_OK && statics);
    if (!statics) return NULL;
    CHECK(IInspectable_QueryInterface(statics, &IID_IActivationFactory, (void **)&factory) == S_OK && factory);
    if (factory) {
        CHECK(IActivationFactory_QueryInterface(factory, iid, (void **)&again) == S_OK && again);
        CHECK(IActivationFactory_QueryInterface(factory, &IID_IUnknown, (void **)&a) == S_OK && a);
        CHECK(IInspectable_QueryInterface(statics, &IID_IUnknown, (void **)&b) == S_OK && b == a);
        CHECK(IActivationFactory_QueryInterface(factory, iid == &point_id ? &duration_id : &point_id,
                                                &wrong) == E_NOINTERFACE && !wrong);
        if (wrong) IUnknown_Release((IUnknown *)wrong);
        if (a) IUnknown_Release(a);
        if (b) IUnknown_Release(b);
        if (again) IInspectable_Release(again);
        IActivationFactory_Release(factory);
    }
    return statics;
}

static void edge(const char *name, HRESULT hr, duration d)
{
    printf("答 边界/%s\t%08lx", name, hr);
    if (SUCCEEDED(hr)) printf(" %d %lld", d.type, d.ticks);
    puts("");
}

static void times_test(int edges)
{
    IInspectable *s = get(L"Windows.UI.Xaml.DurationHelper", &duration_id);
    duration a = {0}, f = {0}, x = {0}, y = {0}, z = {0}, d = {0};
    boolean yes = 0;
    INT32 cmp = 0;
    const INT64 ticks = 0x100000002LL;
    if (!s) return;
    const struct times *v = (const struct times *)s->lpVtbl;
    CHECK(v->automatic(s,&a) == S_OK && a.type == 0);
    CHECK(v->forever(s,&f) == S_OK && f.type == 2);
    CHECK(v->from(s,ticks,&x) == S_OK && x.type == 1 && x.ticks == ticks);
    CHECK(v->from(s,3,&y) == S_OK && y.type == 1 && y.ticks == 3);
    CHECK(v->from(s,0,&z) == S_OK && z.type == 1 && !z.ticks);
    CHECK(v->has(s,z,&yes) == S_OK && yes);
    CHECK(v->has(s,a,&yes) == S_OK && !yes);
    CHECK(v->has(s,f,&yes) == S_OK && !yes);
    CHECK(v->compare(s,a,x,&cmp) == S_OK && cmp == -1);
    CHECK(v->compare(s,f,a,&cmp) == S_OK && cmp == 1);
    CHECK(v->compare(s,x,y,&cmp) == S_OK && cmp > 0);
    CHECK(v->compare(s,y,x,&cmp) == S_OK && cmp < 0);
    CHECK(v->compare(s,x,x,&cmp) == S_OK && !cmp);
    CHECK(v->equals(s,f,f,&yes) == S_OK && yes);
    CHECK(v->equals(s,a,z,&yes) == S_OK && !yes);
    CHECK(v->equals(s,x,y,&yes) == S_OK && !yes);
    CHECK(v->add(s,x,y,&d) == S_OK && d.type == 1 && d.ticks == ticks + 3);
    CHECK(v->subtract(s,d,y,&d) == S_OK && d.type == 1 && d.ticks == ticks);
    CHECK(v->equals(s,x,d,&yes) == S_OK && yes);
    CHECK(v->subtract(s,x,x,&d) == S_OK && d.type == 1 && !d.ticks);
    printf("答 时长\t%d %d %lld %lld\n", a.type, f.type, x.ticks, d.ticks);
    if (edges) {
        duration max = {INT64_MAX,1};
        HRESULT hr;
#define ASK(name,call) do { hr = (call); edge(name,hr,d); } while (0)
        ASK("负时长", v->from(s,-1,&d));
        ASK("差为负", v->subtract(s,y,x,&d));
        ASK("相加溢出", v->add(s,max,y,&d));
        ASK("自动加有限", v->add(s,a,x,&d));
        ASK("永久加有限", v->add(s,f,x,&d));
        ASK("永久减永久", v->subtract(s,f,f,&d));
        ASK("有限减自动", v->subtract(s,x,a,&d));
        hr = v->compare(s,f,x,&cmp);
        printf("答 边界/永久比有限\t%08lx %d\n", hr, SUCCEEDED(hr) ? cmp : 0);
    }
    IInspectable_Release(s);
}

static void lengths_test(const WCHAR *name, REFIID iid)
{
    IInspectable *s = get(name,iid);
    four v = {0};
    if (!s) return;
    const struct lengths *m = (const struct lengths *)s->lpVtbl;
    CHECK(m->each(s,1.25,2.5,3.75,4,&v) == S_OK && v.a == 1.25 && v.b == 2.5 && v.c == 3.75 && v.d == 4);
    CHECK(m->all(s,7.5,&v) == S_OK && v.a == 7.5 && v.b == 7.5 && v.c == 7.5 && v.d == 7.5);
    IInspectable_Release(s);
}

int main(int argc, char **argv)
{
    HRESULT hr = RoInitialize(RO_INIT_SINGLETHREADED);
    if (FAILED(hr)) { printf("RoInitialize %08lx\n", hr); return 1; }
    times_test(argc == 2 && !strcmp(argv[1],"--edges"));
    lengths_test(L"Windows.UI.Xaml.ThicknessHelper",&thickness_id);
    lengths_test(L"Windows.UI.Xaml.CornerRadiusHelper",&corner_id);
    IInspectable *s = get(L"Windows.UI.Xaml.PointHelper",&point_id);
    if (s) {
        point p = {0};
        const struct points *m = (const struct points *)s->lpVtbl;
        CHECK(m->xy(s,-3.5f,9.25f,&p) == S_OK && p.x == -3.5f && p.y == 9.25f);
        IInspectable_Release(s);
    }
    RoUninitialize();
    printf("答 错误\t%u\nEND\n",failed);
    return failed != 0;
}
