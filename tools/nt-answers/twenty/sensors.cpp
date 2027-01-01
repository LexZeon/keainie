// SPDX-License-Identifier: LGPL-2.1-or-later
// 没有传感器的电脑上，Windows.Devices.Sensors 每个类答什么：拿默认的、照编号拿、设备筛选串；
// 段 trace：AsyncCausalityTracer（记录异步操作来龙去脉的那个类）
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <roapi.h>
#include <winstring.h>
#include <inspectable.h>

#ifdef __GNUC__
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void *_ZTVN10__cxxabiv121__vmi_class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
static HSTRING str(const WCHAR *w) { HSTRING h = 0; WindowsCreateString(w, lstrlenW(w), &h); return h; }
static void show(HSTRING h) { UINT32 n; const WCHAR *w = WindowsGetStringRawBuffer(h, &n); printf("\"%ls\"", w); WindowsDeleteString(h); }
static GUID guid(const char *s)
{
    WCHAR w[64]; wsprintfW(w, L"{%hs}", s); GUID g; IIDFromString(w, &g); return g;
}
typedef HRESULT (WINAPI *F0)(void *, void **);
typedef HRESULT (WINAPI *F1)(void *, int, void **);
typedef HRESULT (WINAPI *F2)(void *, int, int, void **);
typedef HRESULT (WINAPI *FS)(void *, HSTRING, void **);
typedef HRESULT (WINAPI *FSS)(void *, HSTRING, HSTRING, void **);
typedef HRESULT (WINAPI *FG)(void *, GUID, void **);
static const GUID IID_Info = {0x00000036, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static const GUID IID_Any = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}}, IID_Agile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};

static void name(IInspectable *i) { HSTRING h = 0; HRESULT hr = i->GetRuntimeClassName(&h); printf(" class %08lx ", hr); show(h); }
static void object(HRESULT hr, void *const &place) { void *p = place; printf("%08lx %s", hr, p == (void *)7 ? "untouched" : p ? "object" : "null"); if (p && p != (void *)7) { name((IInspectable *)p); ((IUnknown *)p)->Release(); } printf("\n"); }
static void async(HRESULT hr, void *const &place)
{
    void *p = place;   // 取值要在叫完以后
    printf("%08lx %s", hr, p == (void *)7 ? "untouched" : p ? "operation" : "null"); if (!p || p == (void *)7) { printf("\n"); return; }
    name((IInspectable *)p); IUnknown *info = 0; int status = -1; HRESULT code = 0;
    if (SUCCEEDED(((IUnknown *)p)->QueryInterface(IID_Info, (void **)&info)))
    {
        void **v = *(void ***)info; for (int i = 0; i < 300; i++) { ((HRESULT (WINAPI *)(void *, int *))v[7])(info, &status); if (status) break; Sleep(10); }
        ((HRESULT (WINAPI *)(void *, HRESULT *))v[8])(info, &code); info->Release();
    }
    void *out = (void *)7; hr = ((F0)(*(void ***)p)[8])(p, &out); printf(" status %d code %08lx results ", status, code); object(hr, out); ((IUnknown *)p)->Release();
}
struct Face { const char *cls, *iid, *kinds; };
// D 默认的；d、e 多带一两个整数；S 筛选串；s、t 多带一两个整数；g 带一个号；A 异步拿默认的；F 异步照编号；f 照编号；P 两个编号；- 不叫
static const Face faces[] = {
    {"Accelerometer", "a5e28b74-5a87-4a2d-becc-0f906ea061dd", "D"}, {"Accelerometer", "c4c4842f-d86b-4685-b2d7-3396f798d57b", "d"}, {"Accelerometer", "9de218cf-455d-4cf3-8200-70e1410340f8", "Fs"},
    {"ActivitySensor", "a71e0e9d-ee8b-45d1-b25b-08cc0df92ab6", "ASF"}, {"Altimeter", "9eb4d7c3-e5ac-47ce-8eef-d3718168c01f", "D"},
    {"Barometer", "286b270a-02e3-4f86-84fc-fdd892b5940f", "D"}, {"Barometer", "8fc6b1e7-95ff-44ac-878e-d65c8308c34c", "FS"},
    {"Compass", "9abc97df-56ec-4c25-b54d-40a68bb5b269", "D"}, {"Compass", "0ace0ead-3baa-4990-9ce4-be0913754ed2", "SF"},
    {"Custom.CustomSensor", "992052cf-f422-4c7d-836b-e7dc74a7124b", "gF"},
    {"Gyrometer", "83b6e7c9-e49d-4b39-86e6-cd554be4c5c1", "D"}, {"Gyrometer", "ef83f7a1-d700-4204-9613-79c6b161df4e", "SF"},
    {"HingeAngleSensor", "b7b63910-fbb1-4123-89ce-4ea34eb0dfca", "SAPF"},
    {"HumanPresenceSensor", "2ae89842-dba9-56b2-9f27-eac69d621004", "SFA"}, {"HumanPresenceSensor", "5de35843-d260-5a87-995e-ace91326e1c4", "fD"},
    {"Inclinometer", "f22ec551-9c30-453a-8b49-3c3eeb33cb61", "D"}, {"Inclinometer", "043f9775-6a1e-499c-86e0-638c1a864b00", "D"}, {"Inclinometer", "bd9a4280-b91a-4829-9392-abc0b6bdf2b4", "d"}, {"Inclinometer", "e8ba96f9-6e85-4a83-aed0-d7cdcc9856c8", "sF"},
    {"LightSensor", "45db8c84-c3a8-471e-9a53-6457fad87c0e", "D"}, {"LightSensor", "0ec0a650-ddc6-40ab-ace3-ec3359d42c51", "SF"},
    {"Magnetometer", "853c64cc-0698-4dda-a6df-9cb9cc4ab40a", "D"}, {"Magnetometer", "2c0819f0-ffc6-4f89-a06f-18fa10792933", "SF"},
    {"OrientationSensor", "10ef8712-fb4c-428a-898b-2765e409e669", "D"}, {"OrientationSensor", "59da0d0b-d40a-4c71-9276-8a272a0a6619", "D"}, {"OrientationSensor", "d82ce920-2777-40ff-9f59-d654b085f12f", "de"}, {"OrientationSensor", "a67feb55-2c85-4b28-a0fe-58c4b20495f5", "stF"},
    {"Pedometer", "82980a2f-4083-4dfb-b411-938ea0f4b946", "FAS"}, {"ProximitySensor", "29186649-6269-4e57-a5ad-82be80813392", "Sf"},
    {"SimpleOrientationSensor", "72ed066f-70aa-40c6-9b1b-3433f7459b4e", "D"}, {"SimpleOrientationSensor", "848f9c7f-b138-4e11-8910-a2a2a3b56d83", "SF"},
};
static void factories()
{
    const char *last = "";
    for (auto &f : faces)
    {
        if (!strcmp(last, f.cls)) continue;
        last = f.cls; WCHAR w[128]; wsprintfW(w, L"Windows.Devices.Sensors.%hs", f.cls); HSTRING h = str(w); IInspectable *p = 0;
        HRESULT hr = RoGetActivationFactory(h, IID_Any, (void **)&p); printf("%s factory %08lx", f.cls, hr);
        if (p) { void *o = (void *)7; name(p); HRESULT made = ((F0)(*(void ***)p)[6])(p, &o); printf(" (slot 6 %s)", made ? "fails" : "works"); (void)o; IUnknown *q = 0; printf(" agile %08lx", p->QueryInterface(IID_Agile, (void **)&q)); if (q) q->Release(); p->Release(); }
        printf("\n"); IInspectable *o = 0; printf("  activate %08lx\n", RoActivateInstance(h, &o)); WindowsDeleteString(h);
    }
}
static void calls(bool wrong)
{
    for (auto &f : faces)
    {
        WCHAR w[128]; wsprintfW(w, L"Windows.Devices.Sensors.%hs", f.cls); HSTRING h = str(w); void *p = 0;
        HRESULT hr = RoGetActivationFactory(h, guid(f.iid), &p); WindowsDeleteString(h); printf("%s %.8s %08lx\n", f.cls, f.iid, hr); if (!p) continue;
        void **v = *(void ***)p;
        for (int i = 0; f.kinds[i]; i++)
        {
            void *out = (void *)7, *fn = v[6 + i]; char k = f.kinds[i]; printf("  %c ", k);
            if (wrong)
            {
                HSTRING odd = str(L"\\\\?\\nothing"), none = 0;
                switch (k)
                {
                case 'D': case 'A': case 'S': printf("-\n"); break;
                case 'd': for (int n : {-1, 2, 99}) { if (!strcmp(f.cls, "OrientationSensor")) continue; /* Windows itself falls over */ out = (void *)7; printf("%d ", n); object(((F1)fn)(p, n, &out), out); } break;
                case 's': for (int n : {-1, 2, 99}) { out = (void *)7; printf("%d ", n); HRESULT r = ((F1)fn)(p, n, &out); printf("%08lx ", r); if (SUCCEEDED(r)) show((HSTRING)out); printf("\n"); } break;
                case 'F': printf("odd "); async(((FS)fn)(p, odd, &out), out); break;
                case 'f': printf("odd "); object(((FS)fn)(p, odd, &out), out); break;
                case 'P': printf("odd "); async(((FSS)fn)(p, odd, none, &out), out); break;
                default: printf("-\n");
                }
                WindowsDeleteString(odd); continue;
            }
            switch (k)
            {
            case 'D': object(((F0)fn)(p, &out), out); break;
            case 'd': for (int n : {0, 1}) { out = (void *)7; printf("%d ", n); object(((F1)fn)(p, n, &out), out); } break;
            case 'e': object(((F2)fn)(p, 0, 0, &out), out); break;
            case 'S': { HRESULT r = ((F0)fn)(p, &out); printf("%08lx ", r); if (SUCCEEDED(r)) show((HSTRING)out); printf("\n"); break; }
            case 's': for (int n : {0, 1}) { out = (void *)7; printf("%d ", n); HRESULT r = ((F1)fn)(p, n, &out); printf("%08lx ", r); if (SUCCEEDED(r)) show((HSTRING)out); printf("\n"); } break;
            case 't': { HRESULT r = ((F2)fn)(p, 0, 0, &out); printf("%08lx ", r); if (SUCCEEDED(r)) show((HSTRING)out); printf("\n"); break; }
            case 'g': { HRESULT r = ((FG)fn)(p, guid("12345678-1234-1234-1234-123456789abc"), &out); printf("%08lx ", r); if (SUCCEEDED(r)) show((HSTRING)out); printf("\n"); break; }
            case 'A': async(((F0)fn)(p, &out), out); break;
            case 'F': printf("empty "); async(((FS)fn)(p, 0, &out), out); break;
            case 'f': printf("empty "); object(((FS)fn)(p, 0, &out), out); break;
            case 'P': printf("empty "); async(((FSS)fn)(p, 0, 0, &out), out); break;
            }
        }
        ((IUnknown *)p)->Release();
    }
}
struct Status : IUnknown   // TracingStatusChanged 的接收者
{
    LONG refs = 1, called = 0;
    HRESULT WINAPI QueryInterface(REFIID i, void **o) { bool yes = i == IID_IUnknown || i == IID_Agile || (i.Data1 != 3 && i.Data1 != 0x94ea2b94 && i.Data1 != 0x1c733a30 && i.Data1 != 0x38 && i.Data1 != 0xecc8691b && i.Data1 != 0x18 && i.Data1 != 0x19 && i.Data1 != 0x1b); *o = yes ? this : 0; if (yes) AddRef(); return yes ? S_OK : E_NOINTERFACE; }
    ULONG WINAPI AddRef() { return InterlockedIncrement(&refs); }
    ULONG WINAPI Release() { return InterlockedDecrement(&refs); }
    virtual HRESULT WINAPI Invoke(void *, void *args)
    {
        BYTE on = 9; int level = -1; void **v = *(void ***)args; HRESULT a = ((HRESULT (WINAPI *)(void *, BYTE *))v[6])(args, &on), b = ((HRESULT (WINAPI *)(void *, int *))v[7])(args, &level);
        printf("  told enabled %08lx %d level %08lx %d\n", a, on, b, level); called++; return S_OK;
    }
};
static Status heard;
static void trace()
{
    HSTRING h = str(L"Windows.Foundation.Diagnostics.AsyncCausalityTracer"); IInspectable *i = 0; void *p = 0;
    HRESULT hr = RoGetActivationFactory(h, IID_Any, (void **)&i); printf("factory %08lx", hr); if (i) { name(i); i->Release(); } printf("\n");
    hr = RoGetActivationFactory(h, guid("50850b26-267e-451b-a890-ab6a370245ee"), &p); printf("statics %08lx\n", hr); WindowsDeleteString(h); if (!p) return;
    void **v = *(void ***)p; GUID id = guid("12345678-1234-1234-1234-123456789abc"); HSTRING op = str(L"thing");
    auto create = (HRESULT (WINAPI *)(void *, int, int, GUID, UINT64, HSTRING, UINT64))v[6]; auto done = (HRESULT (WINAPI *)(void *, int, int, GUID, UINT64, int))v[7];
    auto relate = (HRESULT (WINAPI *)(void *, int, int, GUID, UINT64, int))v[8]; auto start = (HRESULT (WINAPI *)(void *, int, int, GUID, UINT64, int))v[9]; auto stop = (HRESULT (WINAPI *)(void *, int, int, int))v[10];
    for (int level : {-1, 0, 1, 2, 3}) for (int source : {-1, 0, 1, 2, 3})
        printf("level %d source %d: %08lx %08lx %08lx %08lx %08lx\n", level, source, create(p, level, source, id, 5, op, 0), done(p, level, source, id, 5, 1), relate(p, level, source, id, 5, 0), start(p, level, source, id, 5, 0), stop(p, level, source, 0));
    printf("no name %08lx\n", create(p, 0, 0, id, 5, 0, 0));
    for (int n : {-1, 0, 1, 2, 3, 4, 5}) printf("value %d: %08lx %08lx %08lx %08lx\n", n, done(p, 0, 0, id, 5, n), relate(p, 0, 0, id, 5, n), start(p, 0, 0, id, 5, n), stop(p, 0, 0, n));
    auto add = (HRESULT (WINAPI *)(void *, void *, INT64 *))v[11]; auto drop = (HRESULT (WINAPI *)(void *, INT64))v[12];
    INT64 token = 7, other = 7; hr = add(p, &heard, &token); printf("add %08lx token %d refs %ld\n", hr, token && token != 7, heard.refs); Sleep(300); printf("called %ld\n", heard.called);
    hr = add(p, 0, &other); printf("add nobody %08lx token %d\n", hr, !!other); printf("remove %08lx again %08lx zero %08lx\n", drop(p, token), drop(p, token), drop(p, 0)); printf("refs %ld\n", heard.refs);
    WindowsDeleteString(op); ((IUnknown *)p)->Release();
}
int main(int argc, char **argv)
{
    const char *k = argc > 1 ? argv[1] : "calls"; setvbuf(stdout, NULL, _IONBF, 0); printf("init %08lx\n", RoInitialize(RO_INIT_MULTITHREADED));
    if (!strcmp(k, "calls")) calls(false); else if (!strcmp(k, "wrong")) calls(true); else if (!strcmp(k, "factories")) factories(); else trace();
    printf("end\n"); TerminateProcess(GetCurrentProcess(), 0);
}
