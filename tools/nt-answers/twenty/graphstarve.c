/* 渲染器说「供不上帧」（EC_STARVATION）和别的几种缺省由图自己处理的事件：图怎么做、转不转给程序 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dshow.h>
#include <stdio.h>
static DWORD mainthread; static int loud, late; static IFilterGraph *graph; static IMediaEventSink *sink;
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
    struct filter *f = P(t); HRESULT h; LOG(f, "connect type %d", m != NULL);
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
static IMediaEvent *ev; static IMediaControl *mc; static IGraphBuilder *gb; static int slow;
static const struct { const char *name; LONG code; } codes[] = {{"complete", EC_COMPLETE}, {"user abort", EC_USERABORT}, {"error abort", EC_ERRORABORT}, {"time", EC_TIME}, {"repaint", EC_REPAINT}, {"stream stopped", EC_STREAM_ERROR_STOPPED}, {"still playing", EC_STREAM_ERROR_STILLPLAYING}, {"error still playing", EC_ERROR_STILLPLAYING},
    {"palette", EC_PALETTE_CHANGED}, {"size", EC_VIDEO_SIZE_CHANGED}, {"quality", EC_QUALITY_CHANGE}, {"clock", EC_CLOCK_CHANGED}, {"paused", EC_PAUSED}, {"opening", EC_OPENING_FILE}, {"buffering", EC_BUFFERING_DATA}, {"full screen lost", EC_FULLSCREEN_LOST}, {"need restart", EC_NEED_RESTART},
    {"starvation", EC_STARVATION}, {"segment started", EC_SEGMENT_STARTED}, {"end of segment", EC_END_OF_SEGMENT}, {"length", EC_LENGTH_CHANGED}, {"step", EC_STEP_COMPLETE}, {"device lost", EC_DEVICE_LOST}, {"sample needed", EC_SAMPLE_NEEDED}, {"latency", EC_SAMPLE_LATENCY}, {"processing", EC_PROCESSING_LATENCY}, {"scrub", EC_SCRUB_TIME}, {"timecode", EC_TIMECODE_AVAILABLE}, {"unused", 0x70}, {"ours", EC_USER}};
static void settle(const char *what)
{
    DWORD until = GetTickCount() + 200; MSG m; LONG code; LONG_PTR a, b; OAFilterState st = 9;
    while ((int)(until - GetTickCount()) > 0) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); }
    while (IMediaEvent_GetEvent(ev, &code, &a, &b, 0) == S_OK) { printf("  %s: event %lx, %ld %ld\n", what, code, (long)a, (long)b); IMediaEvent_FreeEventParams(ev, code, a, b); }
    { HRESULT h = IMediaControl_GetState(mc, 0, &st); printf("  %s: graph %08lx %ld, A %d B %d\n", what, (unsigned long)h, st, A.state, B.state); }
}
int main(void)
{
    int i, phase; HRESULT h;
    setvbuf(stdout, NULL, _IONBF, 0); mainthread = GetCurrentThreadId(); CoInitializeEx(NULL, COINIT_APARTMENTTHREADED); (void)slow;
    A.f.lpVtbl = B.f.lpVtbl = &vf; A.p.lpVtbl = B.p.lpVtbl = &vp; A.name = "A"; B.name = "B"; A.dir = PINDIR_OUTPUT; B.dir = PINDIR_INPUT;
    vih.bmiHeader.biSize = 40; vih.bmiHeader.biWidth = vih.bmiHeader.biHeight = 64; vih.bmiHeader.biPlanes = 1; vih.bmiHeader.biBitCount = 32; vih.bmiHeader.biSizeImage = 16384;
    mt.majortype = MEDIATYPE_Video; mt.subtype = MEDIASUBTYPE_RGB32; mt.bFixedSizeSamples = TRUE; mt.lSampleSize = 16384; mt.formattype = FORMAT_VideoInfo; mt.cbFormat = sizeof vih; mt.pbFormat = (BYTE *)&vih;
    CoCreateInstance(&CLSID_FilterGraph, NULL, CLSCTX_INPROC_SERVER, &IID_IGraphBuilder, (void **)&gb); if (!gb) return 1; graph = (IFilterGraph *)gb;
    IGraphBuilder_QueryInterface(gb, &IID_IMediaEventSink, (void **)&sink); IGraphBuilder_QueryInterface(gb, &IID_IMediaEvent, (void **)&ev); IGraphBuilder_QueryInterface(gb, &IID_IMediaControl, (void **)&mc);
    IGraphBuilder_AddFilter(gb, &A.f, L"A"); IGraphBuilder_AddFilter(gb, &B.f, L"B"); IGraphBuilder_ConnectDirect(gb, &A.p, &B.p, NULL);
    for (phase = 0; phase < 3; phase++)
    {
        printf("starving while %s\n", phase == 0 ? "stopped" : phase == 1 ? "paused" : "running");
        if (phase == 1) IMediaControl_Pause(mc);
        if (phase == 2) IMediaControl_Run(mc);
        settle("before"); loud = 1;
        h = IMediaEventSink_Notify(sink, EC_STARVATION, 0, 0); printf("  told %08lx\n", (unsigned long)h); settle("after");
        if (phase == 2) { for (i = 0; i < 5; i++) IMediaEventSink_Notify(sink, EC_STARVATION, 0, 0); printf("  told five times\n"); settle("after"); }
        loud = 0;
    }
    h = IMediaEvent_CancelDefaultHandling(ev, EC_STARVATION); printf("ours to handle %08lx\n", (unsigned long)h); loud = 1; IMediaEventSink_Notify(sink, EC_STARVATION, 3, 4); settle("after"); loud = 0; h = IMediaEvent_RestoreDefaultHandling(ev, EC_STARVATION); printf("back %08lx\n", (unsigned long)h);
    IMediaControl_Stop(mc); settle("stopped");
    for (i = 0; i < (int)(sizeof codes / sizeof *codes); i++)
    {
        LONG code; LONG_PTR a, b; int got = 0; HRESULT c, r;
        if (codes[i].code == EC_COMPLETE || codes[i].code == EC_STARVATION) { c = IMediaEvent_CancelDefaultHandling(ev, codes[i].code); r = IMediaEvent_RestoreDefaultHandling(ev, codes[i].code); printf("%s: cancel %08lx restore %08lx\n", codes[i].name, (unsigned long)c, (unsigned long)r); continue; }
        h = IMediaEventSink_Notify(sink, codes[i].code, 0, 0); Sleep(30); { MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
        while (IMediaEvent_GetEvent(ev, &code, &a, &b, 0) == S_OK) { if (code == codes[i].code) got++; IMediaEvent_FreeEventParams(ev, code, a, b); }
        c = IMediaEvent_CancelDefaultHandling(ev, codes[i].code); r = IMediaEvent_RestoreDefaultHandling(ev, codes[i].code);
        printf("%s: told %08lx, reaches us %d, cancel %08lx restore %08lx\n", codes[i].name, (unsigned long)h, got, (unsigned long)c, (unsigned long)r);
    }
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
