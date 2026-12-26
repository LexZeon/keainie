/* 程序把自己的呈现器接到 EVR 渲染器上（文档「How to Write an EVR Presenter」、「IMFVideoRenderer::InitializeRenderer」、「IEVRFilterConfig」、
   「IMFTopologyServiceLookup::LookupService」）：每一步答什么、渲染器反过来问呈现器什么。播放器自带的呈现器都这样接 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d9.h>
#include <dxva2api.h>
#include <dshow.h>
#include <mfidl.h>
#include <mfapi.h>
#include <mferror.h>
#include <evr.h>
#include <evr9.h>
#include <stdio.h>
DEFINE_GUID(FILTER_EVR, 0xfa10746c, 0x9b63, 0x4b6c, 0xbc, 0x49, 0xfc, 0x30, 0x0e, 0xa5, 0xf2, 0x56);
static IDirect3DDeviceManager9 *manager;
static int willing; /* 呈现器肯不肯交出设备管理器 */
static IMFVideoPresenter p1; static IMFTopologyServiceLookupClient p2; static IMFVideoDeviceID p3; static IMFGetService p4;
static const char *service(REFGUID g) { return IsEqualGUID(g, &MR_VIDEO_RENDER_SERVICE) ? "render" : IsEqualGUID(g, &MR_VIDEO_MIXER_SERVICE) ? "mixer" : IsEqualGUID(g, &MR_VIDEO_ACCELERATION_SERVICE) ? "acceleration" : "other"; }
static HRESULT STDMETHODCALLTYPE ask(void *t, REFIID r, void **o)
{
    (void)t; *o = NULL;
    if (IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IMFVideoPresenter) || IsEqualGUID(r, &IID_IMFClockStateSink)) *o = &p1;
    else if (IsEqualGUID(r, &IID_IMFTopologyServiceLookupClient)) *o = &p2;
    else if (IsEqualGUID(r, &IID_IMFVideoDeviceID)) *o = &p3;
    else if (IsEqualGUID(r, &IID_IMFGetService)) *o = &p4;
    return *o ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE hold(void *t) { (void)t; return 2; }
static HRESULT STDMETHODCALLTYPE ok2(IMFVideoPresenter *t, MFTIME a) { (void)t; (void)a; return S_OK; }
static HRESULT STDMETHODCALLTYPE ok3(IMFVideoPresenter *t, MFTIME a, LONGLONG b) { (void)t; (void)a; (void)b; return S_OK; }
static HRESULT STDMETHODCALLTYPE rate(IMFVideoPresenter *t, MFTIME a, float b) { (void)t; (void)a; (void)b; return S_OK; }
static HRESULT STDMETHODCALLTYPE message(IMFVideoPresenter *t, MFVP_MESSAGE_TYPE m, ULONG_PTR a) { (void)t; (void)a; printf("  message %d\n", m); return S_OK; }
static HRESULT STDMETHODCALLTYPE type(IMFVideoPresenter *t, IMFVideoMediaType **m) { (void)t; *m = NULL; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE device(IMFVideoDeviceID *t, IID *id) { (void)t; printf("  which device\n"); *id = IID_IDirect3DDevice9; return S_OK; }
static HRESULT STDMETHODCALLTYPE give(IMFGetService *t, REFGUID s, REFIID r, void **o)
{
    (void)t; *o = NULL; printf("  asked %s %s\n", service(s), IsEqualGUID(r, &IID_IDirect3DDeviceManager9) ? "manager" : "other");
    if (willing && manager) return IDirect3DDeviceManager9_QueryInterface(manager, r, o);
    return MF_E_UNSUPPORTED_SERVICE;
}
static void look(IMFTopologyServiceLookup *l, const char *name, REFGUID s, REFIID r)
{
    IUnknown *o = NULL; DWORD n = 1; HRESULT h = IMFTopologyServiceLookup_LookupService(l, MF_SERVICE_LOOKUP_GLOBAL, 0, s, r, (void **)&o, &n);
    printf("  look %s %s: %08lx object %d count %lu\n", service(s), name, (unsigned long)h, o != NULL, (unsigned long)n); if (o) IUnknown_Release(o);
}
static IMFTopologyServiceLookup *kept;
static HRESULT STDMETHODCALLTYPE start(IMFTopologyServiceLookupClient *t, IMFTopologyServiceLookup *l)
{
    (void)t; printf("  start\n"); kept = l;
    look(l, "transform", &MR_VIDEO_MIXER_SERVICE, &IID_IMFTransform); look(l, "sink", &MR_VIDEO_RENDER_SERVICE, &IID_IMediaEventSink); look(l, "clock", &MR_VIDEO_RENDER_SERVICE, &IID_IMFClock);
    look(l, "presenter", &MR_VIDEO_RENDER_SERVICE, &IID_IMFVideoPresenter); look(l, "transform", &MR_VIDEO_ACCELERATION_SERVICE, &IID_IMFTransform);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE stop(IMFTopologyServiceLookupClient *t) { (void)t; printf("  stop\n"); return S_OK; }
static IMFVideoPresenterVtbl v1 = {(void *)ask, (void *)hold, (void *)hold, ok3, ok2, ok2, ok2, rate, message, type};
static IMFTopologyServiceLookupClientVtbl v2 = {(void *)ask, (void *)hold, (void *)hold, start, stop};
static IMFVideoDeviceIDVtbl v3 = {(void *)ask, (void *)hold, (void *)hold, device};
static IMFGetServiceVtbl v4 = {(void *)ask, (void *)hold, (void *)hold, give};
static int pins(IBaseFilter *f) { IEnumPins *e; IPin *p; int n = 0; if (IBaseFilter_EnumPins(f, &e)) return -1; while (IEnumPins_Next(e, 1, &p, NULL) == S_OK) { n++; IPin_Release(p); } IEnumPins_Release(e); return n; }
#define SAY(what, h) printf("%s %08lx\n", what, (unsigned long)(h))
int main(void)
{
    static const DWORD counts[] = {0, 3, 16, 1}; UINT token = 0; HRESULT h; IBaseFilter *f = NULL; IEVRFilterConfig *c = NULL; IMFGetService *g = NULL; IMFVideoRenderer *r = NULL, *r2 = NULL; IUnknown *o; DWORD n; size_t i;
    IDirect3D9Ex *d = NULL; IDirect3DDevice9Ex *v = NULL; D3DPRESENT_PARAMETERS p; HWND w = CreateWindowA("Static", "a", WS_OVERLAPPEDWINDOW, 0, 0, 200, 200, 0, 0, 0, 0);
    setvbuf(stdout, NULL, _IONBF, 0);
    p1.lpVtbl = &v1; p2.lpVtbl = &v2; p3.lpVtbl = &v3; p4.lpVtbl = &v4;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    memset(&p, 0, sizeof p); p.Windowed = TRUE; p.hDeviceWindow = w; p.SwapEffect = D3DSWAPEFFECT_COPY; p.BackBufferCount = 1; p.BackBufferWidth = p.BackBufferHeight = 64;
    SAY("manager", DXVA2CreateDirect3DDeviceManager9(&token, &manager));
    if (!Direct3DCreate9Ex(D3D_SDK_VERSION, &d) && !IDirect3D9Ex_CreateDeviceEx(d, 0, D3DDEVTYPE_HAL, w, D3DCREATE_HARDWARE_VERTEXPROCESSING | D3DCREATE_MULTITHREADED, &p, NULL, &v)) SAY("reset", IDirect3DDeviceManager9_ResetDevice(manager, (IDirect3DDevice9 *)v, token));
    SAY("filter", CoCreateInstance(&FILTER_EVR, NULL, CLSCTX_INPROC_SERVER, &IID_IBaseFilter, (void **)&f)); if (!f) return 0;
    IBaseFilter_QueryInterface(f, &IID_IEVRFilterConfig, (void **)&c); IBaseFilter_QueryInterface(f, &IID_IMFGetService, (void **)&g);
    if (!c || !g) return 0;
    n = 99; h = IEVRFilterConfig_GetNumberOfStreams(c, &n); printf("streams %08lx %lu pins %d\n", (unsigned long)h, (unsigned long)n, pins(f));
    for (i = 0; i < sizeof counts / sizeof counts[0]; i++) {
        IBaseFilter *f2 = NULL; IEVRFilterConfig *c2 = NULL; int j;
        if (CoCreateInstance(&FILTER_EVR, NULL, CLSCTX_INPROC_SERVER, &IID_IBaseFilter, (void **)&f2) || IBaseFilter_QueryInterface(f2, &IID_IEVRFilterConfig, (void **)&c2)) continue;
        for (j = 0; j < 2; j++) { h = IEVRFilterConfig_SetNumberOfStreams(c2, counts[i] + j); n = 99; IEVRFilterConfig_GetNumberOfStreams(c2, &n); printf("set %lu: %08lx now %lu pins %d\n", (unsigned long)counts[i] + j, (unsigned long)h, (unsigned long)n, pins(f2)); }
        IEVRFilterConfig_Release(c2); IBaseFilter_Release(f2);
    }
    printf("null %08lx\n", (unsigned long)IEVRFilterConfig_GetNumberOfStreams(c, NULL));
    IEVRFilterConfig_SetNumberOfStreams(c, 3);
    { IPin *q; IEnumPins *e; PIN_INFO in; IBaseFilter_EnumPins(f, &e); while (IEnumPins_Next(e, 1, &q, NULL) == S_OK) { WCHAR *id = NULL; memset(&in, 0, sizeof in); IPin_QueryPinInfo(q, &in); IPin_QueryId(q, &id); printf("pin %ls id %ls dir %d\n", in.achName, id ? id : L"-", in.dir); if (in.pFilter) IBaseFilter_Release(in.pFilter); IPin_Release(q); } }
    h = IMFGetService_GetService(g, &MR_VIDEO_RENDER_SERVICE, &IID_IMFVideoRenderer, (void **)&r); printf("renderer %08lx %d\n", (unsigned long)h, r != NULL);
    h = IBaseFilter_QueryInterface(f, &IID_IMFVideoRenderer, (void **)&r2); printf("same way %08lx same %d\n", (unsigned long)h, r == r2);
    o = NULL; h = IMFGetService_GetService(g, &MR_VIDEO_MIXER_SERVICE, &IID_IMFTransform, (void **)&o); printf("mixer before %08lx %d\n", (unsigned long)h, o != NULL);
    if (!r) r = r2; if (!r) return 0;
    for (willing = 0; willing < 2; willing++) { printf("initialize %d\n", willing); h = IMFVideoRenderer_InitializeRenderer(r, NULL, &p1); SAY("initialized", h); }
    printf("again\n"); h = IMFVideoRenderer_InitializeRenderer(r, NULL, NULL); SAY("default", h); h = IMFVideoRenderer_InitializeRenderer(r, NULL, &p1); SAY("mine", h);
    o = NULL; h = IMFGetService_GetService(g, &MR_VIDEO_RENDER_SERVICE, &IID_IMFVideoDisplayControl, (void **)&o); printf("display %08lx %d\n", (unsigned long)h, o != NULL);
    o = NULL; h = IMFGetService_GetService(g, &MR_VIDEO_MIXER_SERVICE, &IID_IMFTransform, (void **)&o); printf("mixer %08lx %d\n", (unsigned long)h, o != NULL);
    o = NULL; h = IMFGetService_GetService(g, &MR_VIDEO_MIXER_SERVICE, &IID_IMFVideoMixerControl, (void **)&o); printf("mixer control %08lx %d\n", (unsigned long)h, o != NULL);
    printf("streams after %08lx\n", (unsigned long)IEVRFilterConfig_SetNumberOfStreams(c, 2));
    return 0;
}
