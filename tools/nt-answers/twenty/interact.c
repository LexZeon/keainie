/* 手势识别（ninput.dll，文档「Interaction Context」）：喂自己编的指针数据，看认成什么、什么时候认、带什么数。
 * 一段一个参数。指针数据全是编的，不动真鼠标 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef void *CTX;
struct manip { float dx, dy, ds, de, dr, cx, cy, cs, ce, cr, vx, vy, ve, va; int rails; };
struct out { int id; UINT flags; int type; float x, y; union { struct manip m; UINT count; UINT cross; } a; };
struct out2 { int id; UINT flags; int type; UINT contacts, now; float x, y; union { struct manip m; struct { UINT contacts, count; } tap; UINT cross; } a; };
struct cfg { int id; UINT flags; };
struct slide { int threshold; float distance; };
#define ALL(F) F(CreateInteractionContext, (CTX *)) F(DestroyInteractionContext, (CTX)) F(RegisterOutputCallbackInteractionContext, (CTX, void *, void *)) \
 F(RegisterOutputCallbackInteractionContext2, (CTX, void *, void *)) F(SetInteractionConfigurationInteractionContext, (CTX, UINT, struct cfg *)) F(GetInteractionConfigurationInteractionContext, (CTX, UINT, struct cfg *)) \
 F(SetPropertyInteractionContext, (CTX, int, UINT)) F(GetPropertyInteractionContext, (CTX, int, UINT *)) F(SetInertiaParameterInteractionContext, (CTX, int, float)) F(GetInertiaParameterInteractionContext, (CTX, int, float *)) \
 F(SetCrossSlideParametersInteractionContext, (CTX, UINT, struct slide *)) F(GetCrossSlideParameterInteractionContext, (CTX, int, float *)) F(SetMouseWheelParameterInteractionContext, (CTX, int, float)) F(GetMouseWheelParameterInteractionContext, (CTX, int, float *)) \
 F(SetTapParameterInteractionContext, (CTX, int, float)) F(GetTapParameterInteractionContext, (CTX, int, float *)) F(SetHoldParameterInteractionContext, (CTX, int, float)) F(GetHoldParameterInteractionContext, (CTX, int, float *)) \
 F(SetTranslationParameterInteractionContext, (CTX, int, float)) F(GetTranslationParameterInteractionContext, (CTX, int, float *)) F(ProcessPointerFramesInteractionContext, (CTX, UINT, UINT, const POINTER_INFO *)) \
 F(BufferPointerPacketsInteractionContext, (CTX, UINT, const POINTER_INFO *)) F(ProcessBufferedPacketsInteractionContext, (CTX)) F(ProcessInertiaInteractionContext, (CTX)) F(StopInteractionContext, (CTX)) \
 F(ResetInteractionContext, (CTX)) F(SetPivotInteractionContext, (CTX, float, float, float)) F(AddPointerInteractionContext, (CTX, UINT)) F(RemovePointerInteractionContext, (CTX, UINT)) F(GetStateInteractionContext, (CTX, const POINTER_INFO *, int *))
#define F(n, a) static HRESULT (WINAPI *n##_) a;
ALL(F)
#undef F
static DWORD base; static UINT64 qpc, freq; static CTX ctx; static int units = 1;
static const char *names[] = {"none", "manipulation", "tap", "secondary", "hold", "drag", "slide"};
static float z(float f) { return f > -0.0005f && f < 0.0005f ? 0 : f; }
static void CALLBACK said(void *data, const struct out *o)
{
    printf("  %s flags %x type %d at %.2f,%.2f", o->id >= 0 && o->id < 7 ? names[o->id] : "?", o->flags, o->type, z(o->x), z(o->y));
    if (data != (void *)0x77) printf(" DATA");
    if (o->id == 1) { const struct manip *m = &o->a.m; printf(" delta %.2f,%.2f %.3f %.2f %.3f sum %.2f,%.2f %.3f %.2f %.3f speed %.3f,%.3f %.3f %.4f rails %d", z(m->dx), z(m->dy), m->ds, z(m->de), z(m->dr), z(m->cx), z(m->cy), m->cs, z(m->ce), z(m->cr), z(m->vx), z(m->vy), z(m->ve), z(m->va), m->rails); }
    else if (o->id == 2) printf(" count %u", o->a.count);
    else if (o->id == 6) printf(" cross %x", o->a.cross);
    printf("\n");
}
static const char *state(void) { int s = -1; HRESULT hr = GetStateInteractionContext_(ctx, 0, &s); static char b[40]; snprintf(b, 40, "%lx/%d", hr, s); return b; }
static void point(POINTER_INFO *p, int type, int id, float x, float y, UINT flags, int ms)
{
    memset(p, 0, sizeof(*p)); p->pointerType = type; p->pointerId = id; p->frameId = ms + 1; p->pointerFlags = flags; p->sourceDevice = INVALID_HANDLE_VALUE;
    p->ptPixelLocation.x = p->ptPixelLocationRaw.x = (int)x; p->ptPixelLocation.y = p->ptPixelLocationRaw.y = (int)y;
    p->ptHimetricLocation.x = p->ptHimetricLocationRaw.x = (int)(x * 2540 / 96 + .5f); p->ptHimetricLocation.y = p->ptHimetricLocationRaw.y = (int)(y * 2540 / 96 + .5f);
    p->dwTime = base + ms; p->historyCount = 1; p->PerformanceCount = qpc + ms * freq / 1000;
}
#define HOVER 0x22002
#define DOWN 0x12016
#define MOVE 0x22016
#define UP 0x42002
#define RDOWN 0x12026
#define RMOVE 0x22026
#define MDOWN 0x12046
static void one(int type, float x, float y, UINT flags, int ms)
{
    POINTER_INFO p; HRESULT hr; point(&p, type, 1, x, y, flags, ms);
    if (flags & 0x10000) p.ButtonChangeType = flags & 0x20 ? 3 : flags & 0x40 ? 5 : 1; if (flags & 0x40000) p.ButtonChangeType = 2; p.dwKeyStates = flags & 0x10 ? 1 : flags & 0x20 ? 2 : flags & 0x40 ? 16 : 0;
    hr = ProcessPointerFramesInteractionContext_(ctx, 1, 1, &p);
    if (hr) printf("  answered %lx\n", hr);
}
static void two(float x1, float y1, float x2, float y2, UINT f1, UINT f2, int ms)
{
    POINTER_INFO p[2]; HRESULT hr; point(&p[0], PT_TOUCH, 1, x1, y1, f1, ms); point(&p[1], PT_TOUCH, 2, x2, y2, f2 & ~0x2000, ms);
    hr = ProcessPointerFramesInteractionContext_(ctx, 1, 2, p); if (hr) printf("  answered %lx\n", hr);
}
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; do { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } while ((int)(end - GetTickCount()) > 0); }
static void begin(const char *what, UINT manipulation, UINT tap, UINT secondary, UINT hold, UINT drag, UINT cross)
{
    struct cfg c[6] = {{1, manipulation}, {2, tap}, {3, secondary}, {4, hold}, {5, drag}, {6, cross}}; HRESULT hr; LARGE_INTEGER l;
    if (ctx) DestroyInteractionContext_(ctx);
    ctx = 0; hr = CreateInteractionContext_(&ctx); if (hr) printf("create %lx\n", hr);
    SetPropertyInteractionContext_(ctx, 1, units); SetPropertyInteractionContext_(ctx, 3, 0); SetPropertyInteractionContext_(ctx, 2, 0);
    hr = SetInteractionConfigurationInteractionContext_(ctx, 6, c); if (hr) printf("config %lx\n", hr);
    RegisterOutputCallbackInteractionContext_(ctx, said, (void *)0x77);
    QueryPerformanceFrequency(&l); freq = l.QuadPart; QueryPerformanceCounter(&l); qpc = l.QuadPart; base = GetTickCount();
    printf("- %s\n", what);
}
#define TRY(...) do { HRESULT hr_ = __VA_ARGS__; printf("%s = %lx\n", #__VA_ARGS__, hr_); } while (0)
static void api(void)
{
    CTX c = 0; UINT v; float f; int i, k, s; struct cfg g[8]; struct slide cs[5]; POINTER_INFO p; UINT bad[] = {0, 1, 2, 3, 0xffffffff};
    printf("exports"); 
#define F(n, a) printf(" %d", n##_ != 0);
    ALL(F)
#undef F
    printf("\n");
    TRY(CreateInteractionContext_(0)); TRY(CreateInteractionContext_(&c)); TRY(DestroyInteractionContext_(0)); TRY(GetPropertyInteractionContext_(0, 1, &v)); TRY(GetPropertyInteractionContext_(c, 1, 0)); TRY(SetPropertyInteractionContext_(0, 1, 1));
    for (i = 0; i < 5; ++i) { v = 77; s = GetPropertyInteractionContext_(c, i, &v); printf("property %d: %x %u;", i, s, v); for (k = 0; k < 5; ++k) printf(" %lx", SetPropertyInteractionContext_(c, i, bad[k])); v = 77; GetPropertyInteractionContext_(c, i, &v); printf(" now %u\n", v); }
    TRY(SetInteractionConfigurationInteractionContext_(0, 1, g)); TRY(SetInteractionConfigurationInteractionContext_(c, 0, g)); TRY(SetInteractionConfigurationInteractionContext_(c, 1, 0)); TRY(GetInteractionConfigurationInteractionContext_(0, 1, g)); TRY(GetInteractionConfigurationInteractionContext_(c, 0, g)); TRY(GetInteractionConfigurationInteractionContext_(c, 1, 0));
    for (i = 0; i < 8; ++i) { g[0].id = i; g[0].flags = 0x77777; s = GetInteractionConfigurationInteractionContext_(c, 1, g); printf("default %d: %x %x\n", i, s, g[0].flags); }
    for (i = 0; i < 8; ++i) for (k = 0; k < 16; ++k) { g[0].id = i; g[0].flags = 1u << k; s = SetInteractionConfigurationInteractionContext_(c, 1, g); g[0].flags = 0x77777; GetInteractionConfigurationInteractionContext_(c, 1, g); printf("%s%x/%x", k ? " " : i ? "\nset: " : "set: ", s, g[0].flags); }
    printf("\n"); for (i = 1; i < 7; ++i) { g[0].id = i; g[0].flags = 0xffffffff; s = SetInteractionConfigurationInteractionContext_(c, 1, g); g[0].flags = 0; GetInteractionConfigurationInteractionContext_(c, 1, g); printf("all of %d: %x %x\n", i, s, g[0].flags); }
    g[0].id = 2; g[0].flags = 1; g[1].id = 9; g[1].flags = 1; s = SetInteractionConfigurationInteractionContext_(c, 2, g); g[0].flags = 0x77; GetInteractionConfigurationInteractionContext_(c, 1, g); printf("second bad: %x %x\n", s, g[0].flags);
    for (i = 0; i < 6; ++i) { g[i].id = i + 1; g[i].flags = 0; } TRY(SetInteractionConfigurationInteractionContext_(c, 6, g)); g[6].id = 1; g[6].flags = 0; g[7] = g[6]; TRY(SetInteractionConfigurationInteractionContext_(c, 8, g));
#define PARAM(S, G, n) for (i = -1; i < n; ++i) { float tries[] = {0, -1, .5f, 1, 3, 1e6f, 1e30f}; f = -77; s = G(c, i, &f); printf(#G " %d: %x %g;", i, s, f); for (k = 0; k < 7; ++k) { s = S(c, i, tries[k]); f = -77; G(c, i, &f); printf(" %x/%g", s, f); } printf("\n"); }
    PARAM(SetInertiaParameterInteractionContext_, GetInertiaParameterInteractionContext_, 8)
    PARAM(SetMouseWheelParameterInteractionContext_, GetMouseWheelParameterInteractionContext_, 8)
    if (SetTapParameterInteractionContext_) { PARAM(SetTapParameterInteractionContext_, GetTapParameterInteractionContext_, 3) PARAM(SetHoldParameterInteractionContext_, GetHoldParameterInteractionContext_, 5) PARAM(SetTranslationParameterInteractionContext_, GetTranslationParameterInteractionContext_, 3) }
    for (i = 0; i < 4; ++i) { f = -77; s = GetCrossSlideParameterInteractionContext_(c, i, &f); printf("slide %d: %x %g;", i, s, f); cs[0].threshold = i; cs[0].distance = 5; s = SetCrossSlideParametersInteractionContext_(c, 1, cs); f = -77; GetCrossSlideParameterInteractionContext_(c, i, &f); printf(" %x/%g\n", s, f); }
    for (i = 0; i < 4; ++i) { cs[i].threshold = i; cs[i].distance = 10.f * (i + 1); } TRY(SetCrossSlideParametersInteractionContext_(c, 4, cs)); cs[2].distance = 5; TRY(SetCrossSlideParametersInteractionContext_(c, 4, cs)); TRY(SetCrossSlideParametersInteractionContext_(c, 0, cs)); TRY(SetCrossSlideParametersInteractionContext_(c, 1, 0));
    s = 77; TRY(GetStateInteractionContext_(c, 0, &s)); printf("state %d\n", s); TRY(GetStateInteractionContext_(c, 0, 0)); TRY(GetStateInteractionContext_(0, 0, &s));
    TRY(ProcessPointerFramesInteractionContext_(c, 0, 0, 0)); TRY(ProcessPointerFramesInteractionContext_(c, 1, 0, &p)); TRY(ProcessPointerFramesInteractionContext_(c, 1, 1, 0)); TRY(ProcessPointerFramesInteractionContext_(0, 1, 1, &p));
    TRY(BufferPointerPacketsInteractionContext_(c, 0, &p)); TRY(BufferPointerPacketsInteractionContext_(c, 1, 0)); TRY(BufferPointerPacketsInteractionContext_(0, 1, &p)); TRY(ProcessBufferedPacketsInteractionContext_(c)); TRY(ProcessBufferedPacketsInteractionContext_(0));
    TRY(ProcessInertiaInteractionContext_(c)); TRY(StopInteractionContext_(c)); TRY(ResetInteractionContext_(c)); TRY(ProcessInertiaInteractionContext_(0)); TRY(StopInteractionContext_(0)); TRY(ResetInteractionContext_(0));
    TRY(SetPivotInteractionContext_(c, 1, 2, 3)); TRY(SetPivotInteractionContext_(c, 1, 2, 0)); TRY(SetPivotInteractionContext_(c, 1, 2, -1)); TRY(SetPivotInteractionContext_(0, 1, 2, 3));
    TRY(AddPointerInteractionContext_(c, 0)); TRY(AddPointerInteractionContext_(c, 1)); TRY(AddPointerInteractionContext_(c, 1)); TRY(RemovePointerInteractionContext_(c, 1)); TRY(RemovePointerInteractionContext_(c, 1)); TRY(RemovePointerInteractionContext_(c, 5)); TRY(AddPointerInteractionContext_(0, 1));
    TRY(RegisterOutputCallbackInteractionContext_(c, 0, 0)); TRY(RegisterOutputCallbackInteractionContext_(0, said, 0)); TRY(DestroyInteractionContext_(c));
}
static void click(int type, float x, float y, UINT down, int ms, int held) { one(type, x, y, down, ms); one(type, x, y, UP, ms + held); }
static void taps(int type)
{
    int i, n; char b[60];
    begin("tap", 0, 1, 0, 0, 0, 0); printf("state %s\n", state()); one(type, 100, 100, HOVER, 0); printf("over %s\n", state()); one(type, 100, 100, DOWN, 10); printf("down %s\n", state()); one(type, 100, 100, UP, 60); printf("up %s\n", state());
    begin("double", 0, 3, 0, 0, 0, 0); click(type, 100, 100, DOWN, 0, 50); printf("once %s\n", state()); one(type, 100, 100, DOWN, 200); printf("down %s\n", state()); one(type, 100, 100, UP, 250); printf("twice %s\n", state()); click(type, 100, 100, DOWN, 350, 50); printf("three %s\n", state()); click(type, 100, 100, DOWN, 500, 50); printf("four %s\n", state());
    for (i = 0; i < 5; ++i) { int g[] = {100, 300, 495, 505, 700}; sprintf(b, "gap %d", g[i]); begin(b, 0, 3, 0, 0, 0, 0); click(type, 100, 100, DOWN, 0, 20); click(type, 100, 100, DOWN, g[i], 20); }
    for (i = 0; i < 5; ++i) { int g[] = {1, 2, 4, 10, 30}; sprintf(b, "apart %d", g[i]); begin(b, 0, 3, 0, 0, 0, 0); click(type, 100, 100, DOWN, 0, 20); click(type, 100 + g[i], 100, DOWN, 150, 20); }
    for (i = 0; i < 5; ++i) { int g[] = {200, 600, 799, 1500, 5000}; sprintf(b, "held %d", g[i]); begin(b, 0, 3, 1, 1, 0, 0); click(type, 100, 100, DOWN, 0, g[i]); printf("%s\n", state()); }
    for (n = 1; n < 40; n = n < 6 ? n + 1 : n * 3 / 2) { sprintf(b, "moved %d", n); begin(b, 0, 1, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 100 + n, 100, MOVE, 20); one(type, 100, 100, MOVE, 30); one(type, 100, 100, UP, 50); }
    begin("lifted elsewhere", 0, 1, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 103, 100, UP, 40);
    begin("right", 0, 3, 1, 1, 1, 0); one(type, 100, 100, RDOWN, 0); printf("down %s\n", state()); one(type, 101, 100, RMOVE, 20); one(type, 100, 100, UP, 40); printf("up %s\n", state()); click(type, 100, 100, RDOWN, 200, 30);
    begin("right with tap only", 0, 3, 0, 0, 0, 0); click(type, 100, 100, RDOWN, 0, 40);
    begin("middle", 0, 3, 1, 1, 1, 0); click(type, 100, 100, MDOWN, 0, 40);
    begin("left then right", 0, 3, 1, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 100, 100, 0x22036, 20); one(type, 100, 100, 0x22026, 40); one(type, 100, 100, UP, 60);
    begin("canceled", 0, 3, 1, 0, 1, 0); one(type, 100, 100, DOWN, 0); one(type, 100, 100, UP | 0x8000, 40);
    begin("lost", 0, 3, 1, 0, 1, 0); one(type, 100, 100, DOWN, 0); one(type, 100, 100, 0x200000 | 0x20002, 40); one(type, 100, 100, UP, 60);
    begin("stopped", 0, 3, 1, 0, 1, 0); one(type, 100, 100, DOWN, 0); printf("stop %lx %s\n", StopInteractionContext_(ctx), state()); one(type, 100, 100, UP, 40);
    begin("reset", 0, 3, 1, 0, 1, 0); one(type, 100, 100, DOWN, 0); printf("reset %lx %s\n", ResetInteractionContext_(ctx), state()); one(type, 100, 100, UP, 40);
    begin("filtered", 0, 3, 1, 0, 1, 0); SetPropertyInteractionContext_(ctx, 3, 1); click(type, 100, 100, DOWN, 0, 40); printf("add %lx\n", AddPointerInteractionContext_(ctx, 1)); click(type, 100, 100, DOWN, 1000, 40); printf("%s\n", state());
    begin("buffered", 0, 3, 1, 0, 1, 0); { POINTER_INFO p[2]; point(&p[0], type, 1, 100, 100, DOWN, 0); point(&p[1], type, 1, 100, 100, UP, 40); printf("buffer %lx\n", BufferPointerPacketsInteractionContext_(ctx, 1, p)); printf("process %lx %s\n", ProcessBufferedPacketsInteractionContext_(ctx), state()); printf("buffer %lx\n", BufferPointerPacketsInteractionContext_(ctx, 1, p + 1)); printf("%s\n", state()); printf("process %lx %s\n", ProcessBufferedPacketsInteractionContext_(ctx), state()); }
    begin("himetric", 0, 3, 1, 0, 1, 0); SetPropertyInteractionContext_(ctx, 1, 0); click(type, 100, 100, DOWN, 0, 40);
    begin("nothing on", 0, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); printf("down %s\n", state()); one(type, 100, 100, UP, 40); printf("up %s\n", state());
}
static void holds(int type)
{
    begin("hold", 0, 3, 1, 3, 0, 0); one(type, 100, 100, DOWN, 0); printf("300\n"); pump(300); printf("%s\n", state()); printf("1300\n"); pump(1000); printf("%s\n", state()); one(type, 100, 100, MOVE, 1300); one(type, 100, 100, UP, 1350); printf("%s\n", state());
    begin("hold then move", 0, 3, 1, 3, 0, 0); one(type, 100, 100, DOWN, 0); pump(1300); one(type, 101, 100, MOVE, 1300); printf("one\n"); one(type, 140, 100, MOVE, 1310); one(type, 140, 100, UP, 1350);
    begin("hold without the mouse", 0, 3, 1, 1, 0, 0); one(type, 100, 100, DOWN, 0); pump(1300); one(type, 100, 100, UP, 1350);
    begin("hold only", 0, 0, 0, 3, 0, 0); one(type, 100, 100, DOWN, 0); pump(1300); one(type, 100, 100, UP, 1350);
    begin("moved before", 0, 0, 0, 3, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 130, 100, MOVE, 30); pump(1300); one(type, 130, 100, UP, 1350);
    begin("no pump, late move", 0, 3, 1, 3, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 100, 100, MOVE, 1300); one(type, 100, 100, UP, 1350);
}
static void pull(int type, UINT down, UINT move, int step, int n) { int i; one(type, 100, 100, down, 0); for (i = 1; i <= n; ++i) one(type, 100 + step * i, 100, move, i * 10); one(type, 100 + step * n, 100, UP, n * 10 + 10); }
static void drags(int type)
{
    begin("drag", 0, 1, 1, 1, 1, 0); pull(type, DOWN, MOVE, 1, 12); printf("%s\n", state());
    begin("drag down", 0, 1, 1, 1, 1, 0); one(type, 100, 100, DOWN, 0); one(type, 100, 103, MOVE, 10); one(type, 100, 106, MOVE, 20); one(type, 100, 120, MOVE, 30); printf("%s\n", state()); one(type, 100, 121, UP, 40);
    begin("drag right button", 0, 1, 1, 1, 1, 0); pull(type, RDOWN, RMOVE, 3, 4);
    begin("drag stopped", 0, 1, 1, 1, 1, 0); one(type, 100, 100, DOWN, 0); one(type, 120, 100, MOVE, 10); one(type, 130, 100, MOVE, 20); printf("stop %lx %s\n", StopInteractionContext_(ctx), state()); one(type, 140, 100, MOVE, 30); one(type, 140, 100, UP, 40);
    begin("drag reset", 0, 1, 1, 1, 1, 0); one(type, 100, 100, DOWN, 0); one(type, 120, 100, MOVE, 10); printf("reset %lx %s\n", ResetInteractionContext_(ctx), state()); one(type, 140, 100, MOVE, 30); one(type, 140, 100, UP, 40);
    begin("drag and manipulation", 0x7, 1, 1, 1, 1, 0); pull(type, DOWN, MOVE, 5, 5);
}
static void pans(int type)
{
    int i;
    begin("pan", 0x7, 1, 1, 1, 0, 0); one(type, 100, 100, DOWN, 0); for (i = 1; i <= 12; ++i) one(type, 100 + i, 100 + i / 2, MOVE, i * 10); printf("%s\n", state()); one(type, 112, 106, UP, 130); printf("%s\n", state());
    begin("pan exact", 0x407, 1, 1, 1, 0, 0); one(type, 100, 100, DOWN, 0); for (i = 1; i <= 4; ++i) one(type, 100 + i * 2, 100, MOVE, i * 10); one(type, 108, 100, UP, 50);
    begin("pan x only", 0x3, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 120, 120, MOVE, 10); one(type, 140, 130, MOVE, 20); one(type, 140, 130, UP, 30);
    begin("pan y only, across", 0x5, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 120, 100, MOVE, 10); one(type, 140, 101, MOVE, 20); one(type, 140, 101, UP, 30);
    begin("rails", 0x307, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); for (i = 1; i <= 6; ++i) one(type, 100 + i * 10, 100 + i, MOVE, i * 10); one(type, 200, 200, MOVE, 80); one(type, 200, 200, UP, 90);
    begin("no manipulation bit", 0x6, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 150, 100, MOVE, 10); one(type, 150, 100, UP, 20);
    begin("only the bit", 0x1, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 150, 100, MOVE, 10); one(type, 150, 100, UP, 20);
    begin("speed", 0x7, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); for (i = 1; i <= 10; ++i) one(type, 100 + i * i, 100, MOVE, i * 10); one(type, 200, 100, UP, 110);
    begin("speed, waits", 0x7, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 150, 100, MOVE, 10); one(type, 200, 100, MOVE, 20); one(type, 200, 100, MOVE, 200); one(type, 200, 100, UP, 400);
    begin("stopped", 0x7, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 150, 100, MOVE, 10); printf("stop %lx %s\n", StopInteractionContext_(ctx), state()); one(type, 160, 100, MOVE, 20); one(type, 160, 100, UP, 30);
    begin("canceled", 0x7, 0, 0, 0, 0, 0); one(type, 100, 100, DOWN, 0); one(type, 150, 100, MOVE, 10); one(type, 160, 100, UP | 0x8000, 20);
    begin("himetric", 0x7, 0, 0, 0, 0, 0); SetPropertyInteractionContext_(ctx, 1, 0); one(type, 100, 100, DOWN, 0); one(type, 150, 100, MOVE, 10); one(type, 150, 100, UP, 20);
}
static struct out last; static int many;
static void CALLBACK quiet(void *data, const struct out *o) { last = *o; many++; }
static void inertia(int type)
{
    int k; float d[] = {0, 0.001f, 0.01f};
    for (k = 0; k < 5; ++k)
    {
        int i; UINT64 t0; LARGE_INTEGER l; char b[40]; sprintf(b, "inertia %d", k);
        begin(b, 0x27, 0, 0, 0, 0, 0); if (k == 1 || k == 2) printf("set %lx\n", SetInertiaParameterInteractionContext_(ctx, 1, d[k])); if (k == 3) printf("set %lx\n", SetInertiaParameterInteractionContext_(ctx, 2, 300));
        QueryPerformanceCounter(&l); qpc = l.QuadPart - 60 * freq / 1000; base = GetTickCount() - 60;
        one(type, 100, 100, DOWN, 0); for (i = 1; i <= 5; ++i) one(type, 100 + i * 20, 100, MOVE, i * 10); printf("up\n"); one(type, 200, 100, UP, 60); printf("%s\n", state());
        if (k == 4) { printf("stop %lx %s\n", StopInteractionContext_(ctx), state()); continue; }
        RegisterOutputCallbackInteractionContext_(ctx, quiet, 0); many = 0; QueryPerformanceCounter(&l); t0 = l.QuadPart;
        for (i = 0; i < 600 && !(last.flags & 2); ++i) { Sleep(10); ProcessInertiaInteractionContext_(ctx); if (i == 9) printf("after 100 flags %x moving %d\n", last.flags, last.a.m.vx > 0); }
        QueryPerformanceCounter(&l); printf("ended flags %x sum %.0f,%.0f speed %.2f in %d00 ms %s\n", last.flags, last.a.m.cx, last.a.m.cy, last.a.m.vx, (int)((l.QuadPart - t0) * 10 / freq), state()); last.flags = 0;
    }
}
static void pinch(void)
{
    int i;
    begin("pinch", 0x1f, 1, 1, 1, 0, 0); two(100, 100, 200, 100, DOWN, DOWN, 0); printf("%s\n", state()); for (i = 1; i <= 5; ++i) two(100 - i * 10, 100, 200 + i * 10, 100, MOVE, MOVE, i * 10); two(50, 100, 250, 100, UP, MOVE, 60); two(50, 100, 250, 100, UP, UP, 70);
    begin("turn", 0x1f, 0, 0, 0, 0, 0); two(100, 100, 200, 100, DOWN, DOWN, 0); two(101, 91, 199, 109, MOVE, MOVE, 10); two(110, 70, 190, 130, MOVE, MOVE, 20); two(150, 50, 150, 150, MOVE, MOVE, 30); two(150, 50, 150, 150, UP, UP, 40);
    begin("turn not asked", 0x17, 0, 0, 0, 0, 0); two(100, 100, 200, 100, DOWN, DOWN, 0); two(150, 50, 150, 150, MOVE, MOVE, 30); two(150, 50, 150, 150, UP, UP, 40);
    begin("second joins", 0x1f, 0, 0, 0, 0, 0); one(PT_TOUCH, 100, 100, DOWN, 0); one(PT_TOUCH, 130, 100, MOVE, 10); two(130, 100, 230, 100, MOVE, DOWN, 20); two(120, 100, 240, 100, MOVE, MOVE, 30); two(110, 100, 250, 100, MOVE, UP, 40); one(PT_TOUCH, 100, 100, MOVE, 50); one(PT_TOUCH, 100, 100, UP, 60);
    begin("two finger tap", 0, 3, 1, 1, 0, 0); two(100, 100, 200, 100, DOWN, DOWN, 0); two(100, 100, 200, 100, UP, UP, 50);
}
static void wheel1(const char *what, UINT config, UINT flag, int delta, UINT keys, int times, int set)
{
    POINTER_INFO p; int i; begin(what, config, 0, 0, 0, 0, 0);
    if (set) { int k; for (k = 1; k <= 6; ++k) if (set & 1 << k) printf("set %d %lx\n", k, SetMouseWheelParameterInteractionContext_(ctx, k, k == 3 ? 2.0f : k == 4 ? 0.5f : 10.0f * k)); }
    for (i = 0; i < times; ++i) { HRESULT hr; point(&p, PT_MOUSE, 1, 100, 100, flag | 0x2002, i * 30); p.InputData = delta; p.dwKeyStates = keys; hr = ProcessPointerFramesInteractionContext_(ctx, 1, 1, &p); if (hr) printf("  answered %lx\n", hr); }
    printf("%s\n", state());
}
static void wheels(void)
{
    wheel1("wheel", 0x7, 0x80000, 120, 0, 2, 0); wheel1("wheel back", 0x7, 0x80000, -120, 0, 1, 0); wheel1("wheel small", 0x7, 0x80000, 30, 0, 2, 0); wheel1("wheel across", 0x7, 0x100000, 120, 0, 2, 0);
    wheel1("wheel shift", 0x7, 0x80000, 120, 4, 1, 0); wheel1("wheel control", 0x1f, 0x80000, 120, 8, 2, 0); wheel1("wheel control shift", 0x1f, 0x80000, 120, 12, 2, 0); wheel1("wheel control, pan only", 0x7, 0x80000, 120, 8, 1, 0);
    wheel1("wheel set", 0x1f, 0x80000, 120, 0, 1, 0x7e); wheel1("wheel set control", 0x1f, 0x80000, 120, 8, 1, 0x7e); wheel1("wheel set both", 0x1f, 0x80000, 120, 12, 1, 0x7e); wheel1("wheel set across", 0x1f, 0x100000, 120, 0, 1, 0x7e);
    wheel1("wheel x only", 0x3, 0x80000, 120, 0, 1, 0); wheel1("wheel y only, across", 0x5, 0x100000, 120, 0, 1, 0); wheel1("wheel inertia", 0xff, 0x80000, 120, 0, 1, 0); wheel1("wheel as WinUI", 0x923, 0x80000, -120, 0, 2, 0x66); wheel1("wheel as WinUI y", 0xb07, 0x80000, -120, 0, 2, 0x66); wheel1("wheel nothing on", 0, 0x80000, 120, 0, 1, 0);
    { UINT lines = 3, one_ = 7, page = 0xffffffff; SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, &lines, 0); printf("lines %u\n", lines); if (SystemParametersInfoW(SPI_SETWHEELSCROLLLINES, one_, 0, 0)) wheel1("seven lines", 0x7, 0x80000, 120, 0, 1, 0); if (SystemParametersInfoW(SPI_SETWHEELSCROLLLINES, page, 0, 0)) { wheel1("a page", 0x7, 0x80000, 120, 0, 1, 0); wheel1("a page, set", 0x7, 0x80000, 120, 0, 1, 0x7e); } SystemParametersInfoW(SPI_SETWHEELSCROLLLINES, lines, 0, 0); }
}
static void slides(void)
{
    struct slide s[4] = {{0, 20}, {1, 60}, {2, 90}, {3, 120}}; int i;
    begin("slide", 0, 1, 0, 1, 0, 0x1d); printf("set %lx\n", SetCrossSlideParametersInteractionContext_(ctx, 4, s)); one(PT_TOUCH, 100, 100, DOWN, 0); for (i = 1; i <= 14; ++i) one(PT_TOUCH, 100, 100 + i * 10, MOVE, i * 10); one(PT_TOUCH, 100, 240, UP, 150);
    begin("slide across", 0, 1, 0, 1, 0, 0x1f); SetCrossSlideParametersInteractionContext_(ctx, 4, s); one(PT_TOUCH, 100, 100, DOWN, 0); for (i = 1; i <= 4; ++i) one(PT_TOUCH, 100 + i * 10, 100, MOVE, i * 10); one(PT_TOUCH, 140, 100, UP, 50);
    begin("slide wrong way", 0, 1, 0, 1, 0, 0x1d); SetCrossSlideParametersInteractionContext_(ctx, 4, s); one(PT_TOUCH, 100, 100, DOWN, 0); for (i = 1; i <= 4; ++i) one(PT_TOUCH, 100 + i * 10, 100, MOVE, i * 10); one(PT_TOUCH, 140, 100, UP, 50);
    begin("slide and pan", 0x3, 1, 0, 1, 0, 0x1d); SetCrossSlideParametersInteractionContext_(ctx, 4, s); one(PT_TOUCH, 100, 100, DOWN, 0); for (i = 1; i <= 4; ++i) one(PT_TOUCH, 100, 100 + i * 10, MOVE, i * 10); one(PT_TOUCH, 100, 140, UP, 50);
}
static void hold2(void)
{
    int i, k; char b[60]; int types[] = {PT_MOUSE, PT_TOUCH, PT_PEN}; UINT sets[][3] = {{3,1,3},{1,0,3},{0,1,3},{0,0,2},{3,1,2},{3,1,1}};
    for (k = 0; k < 3; ++k) for (i = 0; i < 9; ++i) { int t[] = {300, 480, 520, 700, 780, 820, 980, 1020, 1100}; sprintf(b, "type %d late %d", types[k], t[i]); begin(b, 0, 3, 1, 3, 0, 0); one(types[k], 100, 100, DOWN, 0); one(types[k], 100, 100, MOVE, t[i]); one(types[k], 100, 100, UP, t[i] + 20); }
    for (k = 0; k < 3; ++k) for (i = 0; i < 6; ++i) { sprintf(b, "type %d set %u %u %u", types[k], sets[i][0], sets[i][1], sets[i][2]); begin(b, 0, sets[i][0], sets[i][1], sets[i][2], 0, 0); one(types[k], 100, 100, DOWN, 0); one(types[k], 100, 100, MOVE, 1500); one(types[k], 100, 100, UP, 1550); }
    begin("steps", 0, 3, 1, 3, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); for (i = 1; i < 14; ++i) { printf("%d\n", i * 100); one(PT_MOUSE, 100, 100, MOVE, i * 100); } one(PT_MOUSE, 100, 100, UP, 1400);
    for (i = 1; i < 14; ++i) { sprintf(b, "pen moved %d", i); begin(b, 0, 1, 0, 0, 0, 0); one(PT_PEN, 100, 100, DOWN, 0); one(PT_PEN, 100 + i, 100, MOVE, 20); one(PT_PEN, 100, 100, UP, 50); }
}
static LONGLONG since; static UINT run_;
static void CALLBACK track(void *data, const struct out *o) { LARGE_INTEGER l; const struct manip *m = &o->a.m; QueryPerformanceCounter(&l); last = *o; printf("  %u: %.1f flags %x at %.2f,%.2f sum %.3f,%.3f %.4f %.3f %.4f speed %.4f,%.4f %.4f %.5f\n", run_, (l.QuadPart - since) * 1000. / freq, o->flags, o->x, o->y, z(m->cx), z(m->cy), m->cs, z(m->ce), z(m->cr), z(m->vx), z(m->vy), z(m->ve), z(m->va)); }
static void run(int ms) { LARGE_INTEGER l; do { Sleep(12); ProcessInertiaInteractionContext_(ctx); run_++; QueryPerformanceCounter(&l); } while ((l.QuadPart - since) * 1000 / freq < ms && !(last.flags & 2)); }
static void notch(int delta, UINT keys) { POINTER_INFO p; LARGE_INTEGER l; point(&p, PT_MOUSE, 1, 100, 100, 0x82002, 0); QueryPerformanceCounter(&l); p.PerformanceCount = l.QuadPart; p.dwTime = GetTickCount(); p.InputData = delta; p.dwKeyStates = keys; ProcessPointerFramesInteractionContext_(ctx, 1, 1, &p); }
static void winertia(void)
{
    int k; LARGE_INTEGER l;
    for (k = 0; k < 10; ++k)
    {
        char b[40]; sprintf(b, "case %d", k); begin(b, k == 6 ? 0xff : k == 7 ? 0xff : 0x27, 0, 0, 0, 0, 0); RegisterOutputCallbackInteractionContext_(ctx, track, 0); last.flags = 0; run_ = 0;
        if (k == 4) SetMouseWheelParameterInteractionContext_(ctx, 2, 100); if (k == 8) SetInertiaParameterInteractionContext_(ctx, 1, 0.001f); if (k == 9) SetInertiaParameterInteractionContext_(ctx, 2, 300);
        QueryPerformanceCounter(&l); since = l.QuadPart; notch(k == 1 ? -120 : k == 2 ? 360 : k == 3 ? 30 : 120, k == 6 ? 8 : k == 7 ? 12 : 0);
        if (k == 5) { run(50); printf("  again\n"); notch(120, 0); run(100); printf("  again\n"); notch(120, 0); }
        run(3000); printf("%s\n", state());
    }
    begin("wheel then other way", 0x27, 0, 0, 0, 0, 0); RegisterOutputCallbackInteractionContext_(ctx, track, 0); last.flags = 0; run_ = 0; QueryPerformanceCounter(&l); since = l.QuadPart; notch(120, 0); run(50); printf("  again\n"); notch(-120, 0); run(3000);
}
static void flick(int step, int gap, UINT config) { int i; LARGE_INTEGER l; last.flags = 0; run_ = 0; QueryPerformanceCounter(&l); since = l.QuadPart; qpc = l.QuadPart - 6 * gap * freq / 1000; base = GetTickCount() - 6 * gap; one(PT_MOUSE, 100, 100, DOWN, 0); for (i = 1; i <= 5; ++i) one(PT_MOUSE, 100 + i * step, 100, MOVE, i * gap); one(PT_MOUSE, 100 + 5 * step, 100, UP, 6 * gap); }
static void pinertia(void)
{
    int k; char b[60];
    begin("pan", 0x27, 0, 0, 0, 0, 0); RegisterOutputCallbackInteractionContext_(ctx, track, 0); flick(20, 10, 0); run(3000); printf("%s\n", state());
    for (k = 1; k < 9; ++k) { int g[] = {0, 10, 20, 25, 30, 40, 50, 80, 100}; sprintf(b, "slow 1 in %d", g[k]); begin(b, 0x27, 0, 0, 0, 0, 0); SetInteractionConfigurationInteractionContext_(ctx, 1, &(struct cfg){1, 0x427}); flick(1, g[k], 0x427); printf("%s\n", state()); }
    begin("touched again", 0x27, 1, 0, 0, 0, 0); flick(20, 10, 0); Sleep(50); printf("down\n"); { LARGE_INTEGER l; QueryPerformanceCounter(&l); qpc = l.QuadPart; base = GetTickCount(); } RegisterOutputCallbackInteractionContext_(ctx, track, 0); one(PT_MOUSE, 300, 100, DOWN, 0); printf("%s\n", state()); one(PT_MOUSE, 300, 100, UP, 20); printf("%s\n", state());
    begin("reset while", 0x27, 1, 0, 0, 0, 0); flick(20, 10, 0); printf("reset %lx %s\n", ResetInteractionContext_(ctx), state()); printf("process %lx\n", ProcessInertiaInteractionContext_(ctx));
}
static void CALLBACK said2(void *data, const struct out2 *o) { printf("  %s flags %x type %d contacts %u/%u at %.2f,%.2f", o->id >= 0 && o->id < 7 ? names[o->id] : "?", o->flags, o->type, o->contacts, o->now, o->x, o->y); if (o->id == 1) printf(" sum %.2f,%.2f speed %.3f", o->a.m.cx, o->a.m.cy, o->a.m.vx); if (o->id == 2) printf(" contacts %u count %u", o->a.tap.contacts, o->a.tap.count); printf("\n"); }
static void more(void)
{
    int i, k; char b[60]; POINTER_INFO p[6]; static const int ends[][2] = {{0,0}};
    begin("up elsewhere", 0x7, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 120, 100, MOVE, 10); one(PT_MOUSE, 140, 100, UP, 20);
    begin("up at once elsewhere", 0x7, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 140, 100, UP, 20);
    begin("drag at once elsewhere", 0, 1, 0, 0, 1, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 140, 100, UP, 20);
    begin("same place", 0x7, 0, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 100, 100, MOVE, 10); one(PT_MOUSE, 100, 100, UP, 20);
    begin("same place, tap", 0x7, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 100, 100, MOVE, 10); one(PT_MOUSE, 100, 100, UP, 20);
    begin("secondary only", 0x7, 0, 1, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 102, 100, MOVE, 10); one(PT_MOUSE, 110, 100, MOVE, 20); one(PT_MOUSE, 110, 100, UP, 30);
    begin("hold only", 0x7, 0, 0, 3, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 102, 100, MOVE, 10); one(PT_MOUSE, 110, 100, MOVE, 20); one(PT_MOUSE, 110, 100, UP, 30);
    begin("drag with nothing", 0, 0, 0, 0, 1, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 101, 100, MOVE, 10); one(PT_MOUSE, 105, 100, MOVE, 20); one(PT_MOUSE, 105, 100, MOVE, 30); one(PT_MOUSE, 105, 100, UP, 40);
    begin("history", 0x407, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); for (i = 0; i < 4; ++i) point(&p[i], PT_MOUSE, 1, 110 + 10 * (3 - i), 100, MOVE, 10 * (4 - i)); printf("answered %lx\n", ProcessPointerFramesInteractionContext_(ctx, 4, 1, p)); one(PT_MOUSE, 140, 100, UP, 60);
    begin("buffer history", 0x407, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); for (i = 0; i < 4; ++i) point(&p[i], PT_MOUSE, 1, 110 + 10 * (3 - i), 100, MOVE, 10 * (4 - i)); printf("answered %lx\n", BufferPointerPacketsInteractionContext_(ctx, 4, p)); printf("process\n"); ProcessBufferedPacketsInteractionContext_(ctx); one(PT_MOUSE, 140, 100, UP, 60);
    begin("buffer oldest first", 0x407, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); for (i = 0; i < 4; ++i) point(&p[i], PT_MOUSE, 1, 110 + 10 * i, 100, MOVE, 10 + 10 * i); printf("answered %lx\n", BufferPointerPacketsInteractionContext_(ctx, 4, p)); ProcessBufferedPacketsInteractionContext_(ctx); one(PT_MOUSE, 140, 100, UP, 60);
    begin("hover only", 0x7, 1, 1, 3, 1, 0); one(PT_MOUSE, 100, 100, HOVER, 0); one(PT_MOUSE, 140, 100, HOVER, 10); printf("%s\n", state());
    begin("move without down", 0x7, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, MOVE, 0); printf("%s\n", state()); one(PT_MOUSE, 120, 100, MOVE, 10); one(PT_MOUSE, 120, 100, UP, 20);
    begin("up without down", 0x7, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, UP, 0); printf("%s\n", state());
    begin("two downs", 0x7, 3, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); one(PT_MOUSE, 120, 100, DOWN, 10); one(PT_MOUSE, 120, 100, UP, 20); printf("%s\n", state());
    begin("reset then up then click", 0, 3, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); ResetInteractionContext_(ctx); one(PT_MOUSE, 100, 100, UP, 20); printf("%s\n", state()); click(PT_MOUSE, 100, 100, DOWN, 100, 20); printf("%s\n", state());
    begin("stop then up then click", 0, 3, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); StopInteractionContext_(ctx); one(PT_MOUSE, 100, 100, UP, 20); printf("%s\n", state()); click(PT_MOUSE, 100, 100, DOWN, 100, 20); printf("%s\n", state());
    begin("config while down", 0, 1, 0, 0, 0, 0); one(PT_MOUSE, 100, 100, DOWN, 0); printf("config %lx\n", SetInteractionConfigurationInteractionContext_(ctx, 1, &(struct cfg){2, 0})); one(PT_MOUSE, 100, 100, UP, 20);
    begin("double, tap in between moved", 0, 3, 0, 0, 1, 0); click(PT_MOUSE, 100, 100, DOWN, 0, 20); one(PT_MOUSE, 100, 100, DOWN, 100); one(PT_MOUSE, 130, 100, MOVE, 110); one(PT_MOUSE, 130, 100, UP, 120); click(PT_MOUSE, 100, 100, DOWN, 200, 20);
    begin("right between", 0, 3, 1, 0, 0, 0); click(PT_MOUSE, 100, 100, DOWN, 0, 20); click(PT_MOUSE, 100, 100, RDOWN, 100, 20); click(PT_MOUSE, 100, 100, DOWN, 200, 20);
    begin("waiting state", 0, 3, 0, 0, 0, 0); click(PT_MOUSE, 100, 100, DOWN, 0, 20); printf("%s\n", state()); { int s = -1; HRESULT hr; point(&p[0], PT_MOUSE, 1, 100, 100, DOWN, 300); hr = GetStateInteractionContext_(ctx, &p[0], &s); printf("near %lx/%d", hr, s); point(&p[0], PT_MOUSE, 1, 100, 100, DOWN, 700); s = -1; hr = GetStateInteractionContext_(ctx, &p[0], &s); printf(" late %lx/%d", hr, s); point(&p[0], PT_MOUSE, 1, 160, 100, DOWN, 300); s = -1; hr = GetStateInteractionContext_(ctx, &p[0], &s); printf(" far %lx/%d\n", hr, s); } one(PT_MOUSE, 100, 100, HOVER, 700); printf("%s\n", state());
    begin("second kind of callback", 0x7, 1, 0, 0, 0, 0); RegisterOutputCallbackInteractionContext_(ctx, 0, 0); printf("register %lx\n", RegisterOutputCallbackInteractionContext2_(ctx, said2, 0)); click(PT_MOUSE, 100, 100, DOWN, 0, 20); one(PT_MOUSE, 100, 100, DOWN, 100); one(PT_MOUSE, 120, 100, MOVE, 110); one(PT_MOUSE, 120, 100, UP, 120);
    begin("both callbacks", 0, 1, 0, 0, 0, 0); printf("register %lx\n", RegisterOutputCallbackInteractionContext2_(ctx, said2, 0)); click(PT_MOUSE, 100, 100, DOWN, 0, 20); printf("register %lx\n", RegisterOutputCallbackInteractionContext_(ctx, said, (void *)0x77)); click(PT_MOUSE, 100, 100, DOWN, 1000, 20);
    for (k = 0; k < 10; ++k) { static const float sl[] = {0, .1f, .2f, .3f, .4f, .5f, .7f, 1, 2, 8}; sprintf(b, "rails slope %.1f", sl[k]); begin(b, 0x707, 0, 0, 0, 0, 0); one(PT_MOUSE, 1000, 1000, DOWN, 0); for (i = 1; i <= 8; ++i) one(PT_MOUSE, 1000 + (sl[k] > 1 ? i * 4 / sl[k] : i * 4), 1000 + (sl[k] > 1 ? i * 4 : i * 4 * sl[k]), MOVE, i * 10); one(PT_MOUSE, 1040, 1040, MOVE, 90); one(PT_MOUSE, 1040, 1040, UP, 100); }
    (void)ends;
}
/* 没名字的 2500（这一甩总共走多少）、2505（两个时刻之间走多少）：系统自己的滚动库在惯性一开头的回叫里叫它们 */
struct change { float x, y, scale, grow, turn; };
static HRESULT (WINAPI *p2500)(CTX, void *, void *, void *, void *); static HRESULT (WINAPI *p2505)(CTX, UINT64, UINT64, UINT64, UINT64, void *); static int stage, calls_;
static void dump(HRESULT hr, const BYTE *b, int n)
{
    int i, end = 0; for (i = 0; i < n; ++i) if (b[i] != 0xcc) end = i + 1;
    printf(" %lx %d:", hr, end); for (i = 0; i < end; i += 4) { float f; UINT u; memcpy(&f, b + i, 4); memcpy(&u, b + i, 4); if (u == 0xcccccccc) printf(" -"); else if (u && (u < 0x30000000 || u > 0xc8000000)) printf(" #%x", u); else printf(" %.5f", z(f)); }
}
static void total(const char *what)
{
    BYTE a[96], b[96], c[96]; HRESULT hr; memset(a, 0xcc, 96); memset(b, 0xcc, 96); memset(c, 0xcc, 96);
    hr = p2500(ctx, a, NULL, NULL, NULL); printf("  %s: total", what); dump(hr, a, 96); printf("\n");
    if (stage < 2) return;
    hr = p2500(ctx, a, b, NULL, NULL); printf("   third"); dump(hr, b, 96); printf("\n"); memset(b, 0xcc, 96); hr = p2500(ctx, a, NULL, b, NULL); printf("   fourth"); dump(hr, b, 96); printf("\n"); hr = p2500(ctx, a, NULL, NULL, c); printf("   fifth"); dump(hr, c, 96); printf("\n");
}
static void between(UINT64 f, UINT64 a, UINT64 b, UINT64 c)
{
    BYTE o[96]; HRESULT hr; memset(o, 0xcc, 96); hr = p2505(ctx, f, a, b, c, o); printf("  f %I64u %I64d %I64d %I64d:", f, a, b, c); dump(hr, o, 96); printf("\n");
}
static void many_(void)
{
    static const int t[] = {0, 1, 7, 24, 50, 100, 125, 200, 249, 250, 251, 300, 600, 1000, 3000}; int i;
    printf(" from the start\n"); for (i = 0; i < 15; ++i) between(1000, 0, 0, t[i]);
    printf(" from 7\n"); for (i = 0; i < 15; ++i) between(1000, 0, 7, t[i]);
    printf(" start later\n"); between(1000, 5000, 5000, 5100); between(1000, 5000, 5007, 5024); between(1000, 5000, 4000, 5100); between(1000, 5000, 5100, 5000); between(1000, 5100, 5000, 5050); between(1000, 5000, 5100, 5050);
    printf(" ticks\n"); between(10000000, 0, 0, 1000000); between(1, 0, 0, 1); between(100, 0, 0, 10); between(0, 0, 0, 100); between(3, 0, 0, 1);
    printf(" twice\n"); between(1000, 0, 50, 100); between(1000, 0, 50, 100); between(1000, 0, 0, 100);
}
static void CALLBACK track2(void *data, const struct out *o)
{
    const struct manip *m = &o->a.m; last = *o; calls_++;
    if (o->flags != 8) printf(" flags %x sum %.3f,%.3f %.4f %.3f %.4f speed %.4f,%.4f %.4f %.5f\n", o->flags, z(m->cx), z(m->cy), m->cs, z(m->ce), z(m->cr), z(m->vx), z(m->vy), z(m->ve), z(m->va));
    if (o->flags == 9 && stage) { total("begin"); if (stage != 3) many_(); }
    if (o->flags == 8 && stage == 3 && calls_ == 6) { total("middle"); between(1000, 0, 0, 100); between(1000, 0, 0, 250); }
    if (o->flags == 10 && stage) total("end");
}
static void again2(const char *what, UINT config, int delta, UINT keys, int how)
{
    LARGE_INTEGER l; begin(what, config, 0, 0, 0, 0, 0); if (how & 4) SetPropertyInteractionContext_(ctx, 1, 0); if (how & 8) SetMouseWheelParameterInteractionContext_(ctx, 2, 100); if (how & 16) SetInertiaParameterInteractionContext_(ctx, 1, 0.001f);
    RegisterOutputCallbackInteractionContext_(ctx, track2, 0); last.flags = 0; run_ = 0; stage = how & 3; calls_ = 0;
    QueryPerformanceCounter(&l); since = l.QuadPart; notch(delta, keys); if (stage == 2) { total("outside"); between(1000, 0, 0, 100); } run(600); printf("%s\n", state()); if (stage == 2) { total("after"); between(1000, 0, 0, 100); }
}
static void settings(const char *what)
{
    int i; float f; HRESULT hr; printf("  %s:", what);
    for (i = 1; i < 7; ++i) { f = -1; hr = GetInertiaParameterInteractionContext_(ctx, i, &f); if (hr) printf(" %lx", hr); else printf(" %.6g", f); } printf(" |");
    for (i = 1; i < 7; ++i) { f = -1; hr = GetMouseWheelParameterInteractionContext_(ctx, i, &f); if (hr) printf(" %lx", hr); else printf(" %.6g", f); } printf(" |");
    for (i = 0; i < 2; ++i) { f = -1; hr = GetTapParameterInteractionContext_(ctx, i, &f); if (hr) printf(" %lx", hr); else printf(" %.6g", f); } printf(" |");
    for (i = 0; i < 2; ++i) { f = -1; hr = GetTranslationParameterInteractionContext_(ctx, i, &f); if (hr) printf(" %lx", hr); else printf(" %.6g", f); } printf(" |");
    for (i = 0; i < 4; ++i) { f = -1; hr = GetHoldParameterInteractionContext_(ctx, i, &f); if (hr) printf(" %lx", hr); else printf(" %.6g", f); } printf(" |");
    for (i = 0; i < 4; ++i) { f = -1; hr = GetCrossSlideParameterInteractionContext_(ctx, i, &f); if (hr) printf(" %lx", hr); else printf(" %.6g", f); } printf("\n");
}
static void changed(void)
{
    int i; for (i = 1; i < 7; ++i) { SetInertiaParameterInteractionContext_(ctx, i, i + 0.5f); SetMouseWheelParameterInteractionContext_(ctx, i, i + 2.5f); }
    for (i = 0; i < 2; ++i) { SetTapParameterInteractionContext_(ctx, i, 0); SetTranslationParameterInteractionContext_(ctx, i, 0); } for (i = 0; i < 4; ++i) SetHoldParameterInteractionContext_(ctx, i, 0.25f);
}
static void unitwise(void)
{
    begin("units", 0xff, 1, 1, 1, 0, 1); settings("fresh"); SetPropertyInteractionContext_(ctx, 1, 0); settings("himetric"); changed(); settings("set"); SetPropertyInteractionContext_(ctx, 1, 0); settings("himetric again"); changed(); SetPropertyInteractionContext_(ctx, 1, 1); settings("pixels"); changed(); settings("set"); SetPropertyInteractionContext_(ctx, 1, 1); settings("pixels again"); changed(); SetPropertyInteractionContext_(ctx, 1, 0); settings("himetric"); ResetInteractionContext_(ctx); settings("reset");
}
static LONG CALLBACK broke(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == 0xc0000005) { printf(" broke: %s %p\n", e->ExceptionRecord->ExceptionInformation[0] ? "write" : "read", (void *)e->ExceptionRecord->ExceptionInformation[1]); fflush(stdout); ExitProcess(3); } return 0; }
static void ords(int n)
{
    AddVectoredExceptionHandler(1, broke);
    HMODULE m = GetModuleHandleA("ninput.dll"); BYTE *b = (BYTE *)m; IMAGE_NT_HEADERS *h = (void *)(b + ((IMAGE_DOS_HEADER *)b)->e_lfanew); IMAGE_EXPORT_DIRECTORY *e = (void *)(b + h->OptionalHeader.DataDirectory[0].VirtualAddress);
    DWORD i, j, *f = (void *)(b + e->AddressOfFunctions); WORD *o = (void *)(b + e->AddressOfNameOrdinals); int step; struct change c;
    printf("no name:"); for (i = 0; i < e->NumberOfFunctions; ++i) { for (j = 0; j < e->NumberOfNames && o[j] != i; ++j); if (f[i] && j == e->NumberOfNames) printf(" %lu", i + e->Base); } printf("\n");
    p2500 = (void *)GetProcAddress(m, (char *)2500); p2505 = (void *)GetProcAddress(m, (char *)2505); if (!p2500 || !p2505) { printf("missing\n"); return; }
    begin("bad", 0x27, 0, 0, 0, 0, 0); printf("null out %lx\n", p2500(ctx, NULL, NULL, NULL, NULL)); printf("idle %lx\n", p2500(ctx, &c, NULL, NULL, NULL)); printf("null out %lx\n", p2505(ctx, 1000, 0, 0, 100, NULL)); printf("idle %lx\n", p2505(ctx, 1000, 0, 0, 100, &c)); printf("null context %lx\n", p2500(NULL, &c, NULL, NULL, NULL)); printf("null context %lx\n", p2505(NULL, 1000, 0, 0, 100, &c));
    if (n == 1) again2("himetric", 0x27, 120, 0, 5); if (n == 2) again2("himetric, third", 0x27, 120, 0, 6); if (n == 3) again2("wheel", 0x27, 120, 0, 1); if (n == 4) again2("three back", 0x27, -360, 0, 5); if (n == 5) again2("grow", 0xff, 120, 8, 5); if (n == 6) again2("turn", 0xff, 120, 12, 5); if (n == 7) { again2("sideways", 0x27, 120, 0, 13); again2("slower", 0x27, 120, 0, 21); } if (n == 8) again2("middle", 0x27, 120, 0, 7);
    if (n == 11) unitwise();
    if (n == 10) for (step = 0; step < 8; ++step) { char w[60]; int unit = step & 1, k = step / 2; float g = 0, d; begin("", 0x27, 0, 0, 0, 0, 0); SetPropertyInteractionContext_(ctx, 1, unit); GetInertiaParameterInteractionContext_(ctx, 1, &g); sprintf(w, "unit %d case %d slows %.6f", unit, k, g); printf("%s\n", w); if (k == 1) SetInertiaParameterInteractionContext_(ctx, 1, 0.01f); if (k == 2) SetInertiaParameterInteractionContext_(ctx, 2, 1000); if (k == 3) { SetPropertyInteractionContext_(ctx, 1, !unit); SetInertiaParameterInteractionContext_(ctx, 1, 0.01f); SetPropertyInteractionContext_(ctx, 1, unit); } GetInertiaParameterInteractionContext_(ctx, 1, &d); printf("now %.6f\n", d); stage = 3; calls_ = 0; RegisterOutputCallbackInteractionContext_(ctx, track2, 0); flick(10, 5, 0x27); run(300); StopInteractionContext_(ctx); }
    if (n == 9) for (step = 0; step < 2; ++step) { char w[40]; sprintf(w, "flick %d", step); stage = step == 1 ? 3 : 1; calls_ = 0; begin(w, 0x27, 0, 0, 0, 0, 0); SetPropertyInteractionContext_(ctx, 1, 0); RegisterOutputCallbackInteractionContext_(ctx, track2, 0); flick(10, 5, 0x27); run(3500); printf("%s\n", state()); }
}
int main(int argc, char **argv)
{
    HMODULE m = LoadLibraryA("ninput.dll"); const char *w = argc > 1 ? argv[1] : "api";
    setvbuf(stdout, 0, _IONBF, 0);
#define F(n, a) n##_ = (void *)GetProcAddress(m, #n);
    ALL(F)
#undef F
    if (!strcmp(w, "api")) api(); if (!strcmp(w, "taps")) taps(PT_MOUSE); if (!strcmp(w, "tapt")) taps(PT_TOUCH); if (!strcmp(w, "holds")) { holds(PT_MOUSE); holds(PT_TOUCH); } if (!strcmp(w, "drags")) { drags(PT_MOUSE); drags(PT_TOUCH); }
    if (!strcmp(w, "pans")) pans(PT_MOUSE); if (!strcmp(w, "pant")) pans(PT_TOUCH); if (!strcmp(w, "inertia")) { inertia(PT_TOUCH); inertia(PT_MOUSE); } if (!strcmp(w, "pinch")) pinch(); if (!strcmp(w, "wheels")) wheels(); if (!strcmp(w, "slides")) slides(); if (!strcmp(w, "hold2")) hold2(); if (!strcmp(w, "winertia")) winertia(); if (!strcmp(w, "pinertia")) pinertia(); if (!strcmp(w, "more")) more(); if (!strncmp(w, "ords", 4)) ords(atoi(w + 4));
    return 0;
}
