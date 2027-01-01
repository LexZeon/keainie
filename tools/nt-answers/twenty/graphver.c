/* 过滤器图的版本号（IGraphVersion）什么时候涨，遍历到一半图变了怎么答，滤镜标志，拿掉滤镜但留着接线 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dshow.h>
#include <stdio.h>
static DWORD mainthread; static int loud, late, holding; static HANDLE inside, go; static IFilterGraph *graph; static IMediaEventSink *sink;
struct filter { IBaseFilter f; IPin p; const char *name; PIN_DIRECTION dir; FILTER_STATE state; IPin *peer; IFilterGraph *graph; int refuse; } A, B;
static struct filter *F(IBaseFilter *t) { return CONTAINING_RECORD(t, struct filter, f); }
static struct filter *P(IPin *t) { return CONTAINING_RECORD(t, struct filter, p); }
static AM_MEDIA_TYPE mt; static VIDEOINFOHEADER vih;
#define LOG(who, ...) do { if (loud) { printf("  %s %s ", GetCurrentThreadId() == mainthread ? "here " : "there", (who)->name); printf(__VA_ARGS__); printf("\n"); } } while (0)
static ULONG STDMETHODCALLTYPE hold(void *t) { (void)t; return 2; }
struct en { IEnumPins e; struct filter *o; int pos; LONG ref; };
struct et { IEnumMediaTypes e; int pos; LONG ref; };
static HRESULT STDMETHODCALLTYPE e_ask(void *t, REFIID r, void **o) { (void)r; *o = t; ((struct en *)t)->ref++; return S_OK; }
static ULONG STDMETHODCALLTYPE e_add(void *t) { return ++((struct en *)t)->ref; }
static ULONG STDMETHODCALLTYPE e_rel(void *t) { (void)t; return 1; }
static HRESULT STDMETHODCALLTYPE e_next(IEnumPins *t, ULONG n, IPin **p, ULONG *got) { struct en *e = (struct en *)t; ULONG k = 0; if (n && !e->pos) { *p = &e->o->p; e->pos = 1; k = 1; } if (got) *got = k; return k == n ? S_OK : S_FALSE; }
static HRESULT STDMETHODCALLTYPE e_skip(IEnumPins *t, ULONG n) { (void)t; (void)n; return S_FALSE; }
static HRESULT STDMETHODCALLTYPE e_reset(IEnumPins *t) { ((struct en *)t)->pos = 0; return S_OK; }
static HRESULT STDMETHODCALLTYPE e_clone(IEnumPins *t, IEnumPins **o) { (void)t; *o = NULL; return E_NOTIMPL; }
static IEnumPinsVtbl ve = {(void *)e_ask, (void *)e_add, (void *)e_rel, e_next, e_skip, e_reset, e_clone};
static HRESULT STDMETHODCALLTYPE t_next(IEnumMediaTypes *t, ULONG n, AM_MEDIA_TYPE **p, ULONG *got)
{
    struct et *e = (struct et *)t; ULONG k = 0;
    if (n && !e->pos) { AM_MEDIA_TYPE *m = CoTaskMemAlloc(sizeof *m); *m = mt; m->pbFormat = CoTaskMemAlloc(mt.cbFormat); memcpy(m->pbFormat, mt.pbFormat, mt.cbFormat); *p = m; e->pos = 1; k = 1; }
    if (got) *got = k;
    return k == n ? S_OK : S_FALSE;
}
static IEnumMediaTypesVtbl vt = {(void *)e_ask, (void *)e_add, (void *)e_rel, t_next, (void *)e_skip, (void *)e_reset, (void *)e_clone};
static HRESULT STDMETHODCALLTYPE p_ask(IPin *t, REFIID r, void **o) { *o = IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IPin) ? t : NULL; return *o ? S_OK : E_NOINTERFACE; }
static void copy(AM_MEDIA_TYPE *m) { *m = mt; m->pbFormat = CoTaskMemAlloc(mt.cbFormat); memcpy(m->pbFormat, mt.pbFormat, mt.cbFormat); }
static HRESULT STDMETHODCALLTYPE p_connect(IPin *t, IPin *p, const AM_MEDIA_TYPE *m)
{
    struct filter *f = P(t); HRESULT h; LOG(f, "connect type %d", m != NULL); if (holding) { holding = 0; SetEvent(inside); WaitForSingleObject(go, 3000); }
    if (f->peer) return VFW_E_ALREADY_CONNECTED;
    f->peer = p; h = IPin_ReceiveConnection(p, t, m ? m : &mt); if (FAILED(h)) f->peer = NULL;
    return h;
}
static HRESULT STDMETHODCALLTYPE p_receive(IPin *t, IPin *p, const AM_MEDIA_TYPE *m)
{
    struct filter *f = P(t); (void)m; LOG(f, "receive");
    if (f->peer) return VFW_E_ALREADY_CONNECTED;
    if (f->refuse) return VFW_E_TYPE_NOT_ACCEPTED;
    f->peer = p;
    if (late) { late = 0; printf("  told while connecting: %08lx\n", (unsigned long)IMediaEventSink_Notify(sink, EC_DISPLAY_CHANGED, (LONG_PTR)&f->p, 0)); }
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE p_disconnect(IPin *t) { struct filter *f = P(t); LOG(f, "disconnect%s", f->peer ? "" : " nothing"); if (!f->peer) return S_FALSE; f->peer = NULL; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_to(IPin *t, IPin **p) { *p = P(t)->peer; return *p ? S_OK : VFW_E_NOT_CONNECTED; }
static HRESULT STDMETHODCALLTYPE p_type(IPin *t, AM_MEDIA_TYPE *m) { if (!P(t)->peer) { memset(m, 0, sizeof *m); return VFW_E_NOT_CONNECTED; } copy(m); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_info(IPin *t, PIN_INFO *i) { i->pFilter = &P(t)->f; i->dir = P(t)->dir; lstrcpyW(i->achName, L"pin"); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_dir(IPin *t, PIN_DIRECTION *d) { *d = P(t)->dir; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_id(IPin *t, LPWSTR *d) { (void)t; *d = CoTaskMemAlloc(8); lstrcpyW(*d, L"pin"); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_accept(IPin *t, const AM_MEDIA_TYPE *m) { (void)m; LOG(P(t), "accepts?"); return S_OK; }
static HRESULT STDMETHODCALLTYPE p_enum(IPin *t, IEnumMediaTypes **o) { struct et *e = calloc(1, sizeof *e); (void)t; e->e.lpVtbl = &vt; *o = &e->e; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_inner(IPin *t, IPin **p, ULONG *n) { (void)t; (void)p; (void)n; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE p_flow(IPin *t) { (void)t; return S_OK; }
static HRESULT STDMETHODCALLTYPE p_new(IPin *t, REFERENCE_TIME a, REFERENCE_TIME b, double c) { (void)t; (void)a; (void)b; (void)c; return S_OK; }
static IPinVtbl vp = {p_ask, (void *)hold, (void *)hold, p_connect, p_receive, p_disconnect, p_to, p_type, p_info, p_dir, p_id, p_accept, p_enum, p_inner, p_flow, p_flow, p_flow, p_new};
static HRESULT STDMETHODCALLTYPE f_ask(IBaseFilter *t, REFIID r, void **o) { *o = IsEqualGUID(r, &IID_IUnknown) || IsEqualGUID(r, &IID_IPersist) || IsEqualGUID(r, &IID_IMediaFilter) || IsEqualGUID(r, &IID_IBaseFilter) ? t : NULL; return *o ? S_OK : E_NOINTERFACE; }
static HRESULT STDMETHODCALLTYPE f_class(IBaseFilter *t, CLSID *c) { (void)t; *c = IID_IUnknown; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_stop(IBaseFilter *t) { LOG(F(t), "stop"); F(t)->state = State_Stopped; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_pause(IBaseFilter *t) { LOG(F(t), "pause"); F(t)->state = State_Paused; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_run(IBaseFilter *t, REFERENCE_TIME a) { (void)a; LOG(F(t), "run"); F(t)->state = State_Running; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_state(IBaseFilter *t, DWORD w, FILTER_STATE *s) { (void)w; *s = F(t)->state; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_clock(IBaseFilter *t, IReferenceClock *c) { (void)t; (void)c; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_getclock(IBaseFilter *t, IReferenceClock **c) { (void)t; *c = NULL; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_pins(IBaseFilter *t, IEnumPins **o) { struct en *e = calloc(1, sizeof *e); e->e.lpVtbl = &ve; e->o = F(t); *o = &e->e; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_find(IBaseFilter *t, LPCWSTR n, IPin **p) { (void)n; *p = &F(t)->p; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_info(IBaseFilter *t, FILTER_INFO *i) { lstrcpyW(i->achName, F(t) == &A ? L"A" : L"B"); i->pGraph = F(t)->graph; if (i->pGraph) IFilterGraph_AddRef(i->pGraph); return S_OK; }
static HRESULT STDMETHODCALLTYPE f_join(IBaseFilter *t, IFilterGraph *g, LPCWSTR n) { (void)n; F(t)->graph = g; return S_OK; }
static HRESULT STDMETHODCALLTYPE f_vendor(IBaseFilter *t, LPWSTR *w) { (void)t; *w = NULL; return E_NOTIMPL; }
static IBaseFilterVtbl vf = {f_ask, (void *)hold, (void *)hold, f_class, f_stop, f_pause, f_run, f_state, f_clock, f_getclock, f_pins, f_find, f_info, f_join, f_vendor};
static IGraphBuilder *gb; static IGraphVersion *gv; static IGraphConfig *gc; static IMediaControl *mc; static IFilterGraph2 *g2; static struct filter C; static LONG was;
static void v(const char *what, HRESULT h) { LONG n = -1; IGraphVersion_QueryVersion(gv, &n); printf("%s %08lx, version +%ld\n", what, (unsigned long)h, n - was); was = n; }
static void walk(const char *what, IEnumFilters *e) { IBaseFilter *f[4] = {0}; ULONG n = 9; HRESULT h = IEnumFilters_Next(e, 1, f, &n); printf("  %s: next %08lx %lu %s", what, (unsigned long)h, n, f[0] ? F(f[0])->name : "-"); printf(", skip %08lx", (unsigned long)IEnumFilters_Skip(e, 1)); printf(", reset %08lx", (unsigned long)IEnumFilters_Reset(e)); f[0] = 0; n = 9; h = IEnumFilters_Next(e, 4, f, &n); printf(", again %08lx %lu %s%s%s\n", (unsigned long)h, n, f[0] ? F(f[0])->name : "", f[1] ? F(f[1])->name : "", f[2] ? F(f[2])->name : ""); }
int main(void)
{
    IEnumFilters *e, *k; DWORD fl = 77; ULONG n; IBaseFilter *f;
    setvbuf(stdout, NULL, _IONBF, 0); mainthread = GetCurrentThreadId(); CoInitializeEx(NULL, COINIT_MULTITHREADED);
    A.f.lpVtbl = B.f.lpVtbl = C.f.lpVtbl = &vf; A.p.lpVtbl = B.p.lpVtbl = C.p.lpVtbl = &vp; A.name = "A"; B.name = "B"; C.name = "C"; A.dir = PINDIR_OUTPUT; B.dir = C.dir = PINDIR_INPUT;
    vih.bmiHeader.biSize = 40; vih.bmiHeader.biWidth = vih.bmiHeader.biHeight = 64; vih.bmiHeader.biPlanes = 1; vih.bmiHeader.biBitCount = 32; vih.bmiHeader.biSizeImage = 16384;
    mt.majortype = MEDIATYPE_Video; mt.subtype = MEDIASUBTYPE_RGB32; mt.bFixedSizeSamples = TRUE; mt.lSampleSize = 16384; mt.formattype = FORMAT_VideoInfo; mt.cbFormat = sizeof vih; mt.pbFormat = (BYTE *)&vih;
    CoCreateInstance(&CLSID_FilterGraph, NULL, CLSCTX_INPROC_SERVER, &IID_IGraphBuilder, (void **)&gb); if (!gb) return 1;
    graph = (IFilterGraph *)gb; IGraphBuilder_QueryInterface(gb, &IID_IGraphConfig, (void **)&gc); IGraphBuilder_QueryInterface(gb, &IID_IGraphVersion, (void **)&gv); IGraphBuilder_QueryInterface(gb, &IID_IMediaControl, (void **)&mc); IGraphBuilder_QueryInterface(gb, &IID_IFilterGraph2, (void **)&g2);
    IGraphVersion_QueryVersion(gv, &was);
    v("nothing", 0); v("no place", IGraphVersion_QueryVersion(gv, NULL));
    v("add A", IFilterGraph_AddFilter(graph, &A.f, L"A")); v("add B", IFilterGraph_AddFilter(graph, &B.f, L"B")); v("add C", IFilterGraph_AddFilter(graph, &C.f, L"C"));
    IFilterGraph_EnumFilters(graph, &e); IEnumFilters_Next(e, 1, &f, &n); v("enum", 0);
    v("connect", IFilterGraph_ConnectDirect(graph, &A.p, &B.p, NULL)); IEnumFilters_Clone(e, &k); walk("old", e); walk("clone of old", k);
    v("connect again", IFilterGraph_ConnectDirect(graph, &A.p, &B.p, NULL));
    v("disconnect A", IFilterGraph_Disconnect(graph, &A.p)); v("disconnect B", IFilterGraph_Disconnect(graph, &B.p)); walk("after", e); v("disconnect nothing", IFilterGraph_Disconnect(graph, &B.p));
    B.refuse = 1; v("refused", IFilterGraph_ConnectDirect(graph, &A.p, &B.p, NULL)); B.refuse = 0;
    v("connect", IFilterGraph_ConnectDirect(graph, &A.p, &B.p, NULL)); v("reconnect", IFilterGraph_Reconnect(graph, &B.p)); Sleep(300); v("later", 0); v("reconnect ex", IFilterGraph2_ReconnectEx(g2, &A.p, &mt)); Sleep(300); v("later", 0); v("reconnect alone", IFilterGraph_Reconnect(graph, &C.p));
    v("pause", IMediaControl_Pause(mc)); v("run", IMediaControl_Run(mc)); v("stop", IMediaControl_Stop(mc)); v("clock", IFilterGraph_SetDefaultSyncSource(graph));
    v("flags", IGraphConfig_GetFilterFlags(gc, &B.f, &fl)); printf("  are %lu\n", fl); v("flags nowhere", IGraphConfig_GetFilterFlags(gc, &B.f, NULL) == E_POINTER ? E_POINTER : 1);
    v("flags 1", IGraphConfig_SetFilterFlags(gc, &B.f, 1)); IGraphConfig_GetFilterFlags(gc, &B.f, &fl); printf("  are %lu\n", fl);
    v("flags 2", IGraphConfig_SetFilterFlags(gc, &B.f, 2)); IGraphConfig_GetFilterFlags(gc, &B.f, &fl); printf("  are %lu\n", fl);
    v("flags 0", IGraphConfig_SetFilterFlags(gc, &B.f, 0)); IGraphConfig_GetFilterFlags(gc, &B.f, &fl); printf("  are %lu\n", fl);
    loud = 1; v("remove B keep", IGraphConfig_RemoveFilterEx(gc, &B.f, 1)); loud = 0; printf("  %s, B in graph %d\n", A.peer == &B.p && B.peer == &A.p ? "connected" : "apart", B.graph != NULL);
    fl = 77; v("flags of a stranger", IGraphConfig_GetFilterFlags(gc, &B.f, &fl)); printf("  are %lu\n", fl); v("flags to a stranger", IGraphConfig_SetFilterFlags(gc, &B.f, 1)); v("remove a stranger", IFilterGraph_RemoveFilter(graph, &B.f)); v("remove ex a stranger", IGraphConfig_RemoveFilterEx(gc, &B.f, 0));
    v("add B", IFilterGraph_AddFilter(graph, &B.f, L"B")); v("remove flags 2", IGraphConfig_RemoveFilterEx(gc, &B.f, 2)); printf("  %s, B in graph %d\n", A.peer && B.peer ? "connected" : "apart", B.graph != NULL);
    loud = 1; v("remove B", IGraphConfig_RemoveFilterEx(gc, &B.f, 0)); loud = 0; printf("  %s, B in graph %d\n", A.peer || B.peer ? "connected" : "apart", B.graph != NULL);
    v("add B", IFilterGraph_AddFilter(graph, &B.f, L"B")); v("connect", IFilterGraph_ConnectDirect(graph, &A.p, &B.p, NULL)); loud = 1; v("remove A", IFilterGraph_RemoveFilter(graph, &A.f)); loud = 0;
    v("remove A again", IFilterGraph_RemoveFilter(graph, &A.f)); walk("end", e);
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
