/* 自由线程封送（CoCreateFreeThreadedMarshaler，combase）：它自己答哪些接口、给外面套着时怎么答、各种去处答哪个类、多大、写了什么。
 * 照公开文档「CoCreateFreeThreadedMarshaler」「IAgileObject」「IMarshal」写的考题；答案是真 Windows 的。
 * SPDX-License-Identifier: MIT */
#define COBJMACROS
#include <windows.h>
#include <objbase.h>
#include <stdio.h>
#include <string.h>

static const struct { const char *name; GUID id; } kinds[] = {
    { "IUnknown", { 0, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "IMarshal", { 3, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "IMarshal2", { 0x1cf, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "IAgileObject", { 0x94ea2b94, 0xe9cc, 0x49e0, { 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90 } } },
    { "INoMarshal", { 0xecc8691b, 0xc1db, 0x4dc0, { 0x85, 0x5e, 0x65, 0xf6, 0xc5, 0x51, 0xaf, 0x49 } } },
    { "IInspectable", { 0xaf86e2e0, 0xb12d, 0x4c6a, { 0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90 } } },
    { "IWeakReferenceSource", { 0x38, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "IStdMarshalInfo", { 0x18, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "IClassFactory", { 1, 0, 0, { 0xc0, 0, 0, 0, 0, 0, 0, 0x46 } } },
    { "ISequentialStream", { 0x0c733a30, 0x2a1c, 0x11ce, { 0xad, 0xe5, 0, 0xaa, 0, 0x44, 0x77, 0x3d } } },
};
#define KINDS (sizeof kinds / sizeof kinds[0])

/* 套在外面的：对 IMarshal 转给里头的，别的只认自己，记下被问了什么 */
struct outer { IUnknownVtbl *vt; LONG refs; IUnknown *inner; int asked; };
static HRESULT WINAPI oq(IUnknown *u, REFIID id, void **out)
{
    struct outer *o = (struct outer *)u; o->asked++;
    if (IsEqualGUID(id, &kinds[0].id)) { *out = u; o->refs++; return S_OK; }
    if (IsEqualGUID(id, &kinds[1].id) && o->inner) return IUnknown_QueryInterface(o->inner, id, out);
    *out = NULL; return E_NOINTERFACE;
}
static ULONG WINAPI oa(IUnknown *u) { return ++((struct outer *)u)->refs; }
static ULONG WINAPI or(IUnknown *u) { return --((struct outer *)u)->refs; }
static IUnknownVtbl ovt = { oq, oa, or };

static const char *cls(const GUID *g)
{
    static char s[64];
    if (g->Data1 == 0x33a && g->Data4[7] == 0x46) return "InProcFreeMarshaler";
    if (g->Data1 == 0x17 && g->Data4[7] == 0x46) return "StdMarshal";
    if (g->Data1 == 0x1111) return "untouched";
    snprintf(s, sizeof s, "%08lx-%04x-%04x-%02x%02x", (long)g->Data1, g->Data2, g->Data3, g->Data4[0], g->Data4[1]);
    return s;
}

static ULONG count(IUnknown *u) { IUnknown_AddRef(u); return IUnknown_Release(u); }

static void ask(const char *who, IUnknown *u)
{
    unsigned i;
    for (i = 0; i < KINDS; i++) {
        void *p = (void *)(ULONG_PTR)0x55; ULONG before = count(u); HRESULT hr = IUnknown_QueryInterface(u, &kinds[i].id, &p);
        printf("%s asked for %s: %08lx %s, refs %lu -> %lu\n", who, kinds[i].name, (long)hr, !p ? "null" : p == (void *)(ULONG_PTR)0x55 ? "untouched" : p == (void *)u ? "itself" : "another", before, count(u));
        if (hr == S_OK) IUnknown_Release((IUnknown *)p);
    }
}

static void places(const char *who, IMarshal *m, IUnknown *thing)
{
    static const DWORD flags[] = { 0, 1, 2, 4 }; DWORD ctx; unsigned f;
    for (ctx = 0; ctx < 6; ctx++) for (f = 0; f < 4; f++) {
        GUID g = { 0x1111 }; DWORD size = 0x7777; HRESULT a = IMarshal_GetUnmarshalClass(m, &kinds[0].id, thing, ctx, NULL, flags[f], &g), b;
        printf("%s to %lu with %lu: class %08lx %s", who, ctx, flags[f], (long)a, cls(&g));
        if (ctx == 3 || ctx == 4) { b = IMarshal_GetMarshalSizeMax(m, &kinds[0].id, thing, ctx, NULL, flags[f], &size); printf(", size %08lx %lu", (long)b, size); }
        printf("\n");
    }
}

static void across(const char *who, IMarshal *m, IUnknown *thing, REFIID id, DWORD flags)
{
    IStream *s = NULL; HRESULT hr; LARGE_INTEGER zero = { { 0 } }; ULARGE_INTEGER end; void *p = NULL; HGLOBAL h; ULONG before = count(thing); DWORD *d; unsigned i;
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    hr = IMarshal_MarshalInterface(m, s, id, thing, MSHCTX_INPROC, NULL, flags);
    end.QuadPart = 0; IStream_Seek(s, zero, STREAM_SEEK_CUR, &end);
    printf("%s with %lu: wrote %08lx %lu bytes, refs %lu -> %lu", who, flags, (long)hr, (long)end.QuadPart, before, count(thing));
    if (hr == S_OK && GetHGlobalFromStream(s, &h) == S_OK && (d = GlobalLock(h))) {
        printf(", first word %lx, the pointer at", d[0]);
        for (i = 0; i + sizeof(void *) <= end.QuadPart; i += 4) if (!memcmp((char *)d + i, &thing, sizeof thing)) printf(" %u", i);
        GlobalUnlock(h);
    }
    printf("\n");
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    hr = IMarshal_UnmarshalInterface(m, s, id, &p);
    printf("  read %08lx %s, refs %lu\n", (long)hr, p == (void *)thing ? "the same" : p ? "another" : "null", count(thing));
    if (hr == S_OK) IUnknown_Release((IUnknown *)p);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    if (flags) { hr = IMarshal_ReleaseMarshalData(m, s); printf("  let go %08lx, refs %lu\n", (long)hr, count(thing)); }
    IStream_Release(s);
}

int main(void)
{
    IUnknown *u = NULL, *i2 = NULL; IMarshal *m = NULL; HRESULT hr; struct outer o = { &ovt, 1, NULL, 0 }; void *p; int k;
    setvbuf(stdout, NULL, _IONBF, 0);
    for (k = 0; k < 2; k++) {
        /* 没初始化 COM 也能建 */
        if (k) printf("CoInitializeEx %08lx\n", (long)CoInitializeEx(NULL, COINIT_APARTMENTTHREADED));
        hr = CoCreateFreeThreadedMarshaler(NULL, &u); printf("alone: %08lx %s refs %lu\n", (long)hr, u ? "made" : "null", u ? count(u) : 0);
        if (!u) continue;
        ask("alone", u);
        hr = IUnknown_QueryInterface(u, &kinds[1].id, (void **)&m);
        if (hr == S_OK) { ask("its marshal", (IUnknown *)m); places("alone", m, u); if (k) { across("alone", m, u, &kinds[0].id, 0); across("alone", m, u, &kinds[1].id, 0); } printf("disconnect %08lx\n", (long)IMarshal_DisconnectObject(m, 0)); IMarshal_Release(m); }
        printf("gone at %lu\n", IUnknown_Release(u)); u = NULL;
    }
    hr = CoCreateFreeThreadedMarshaler((IUnknown *)&o, &i2); o.inner = i2;
    printf("inside: %08lx, the outer has %ld refs, asked %d\n", (long)hr, o.refs, o.asked);
    ask("inside", i2);
    hr = IUnknown_QueryInterface(i2, &kinds[1].id, (void **)&m); printf("marshal %08lx, the outer has %ld refs, the inner %lu\n", (long)hr, o.refs, count(i2));
    o.asked = 0; ask("its marshal", (IUnknown *)m); printf("the outer was asked %d times\n", o.asked);
    places("inside", m, (IUnknown *)&o);
    across("inside", m, (IUnknown *)&o, &kinds[0].id, 0); across("inside", m, (IUnknown *)&o, &kinds[0].id, 1); across("inside", m, (IUnknown *)&o, &kinds[0].id, 2);
    across("inside, a kind it has not", m, (IUnknown *)&o, &kinds[5].id, 0);
    IMarshal_Release(m); printf("the outer has %ld refs\n", o.refs); printf("the inner is gone at %lu\n", IUnknown_Release(i2));
    p = NULL; hr = CoGetObjectContext(&kinds[3].id, &p); printf("the context as IAgileObject %08lx\n", (long)hr); if (hr == S_OK) IUnknown_Release((IUnknown *)p);
    printf("no place for it %08lx\n", (long)CoCreateFreeThreadedMarshaler(NULL, NULL));
    return 0;
}
