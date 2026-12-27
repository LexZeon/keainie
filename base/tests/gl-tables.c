// SPDX-License-Identifier: LGPL-2.1-or-later
// 0071、WGL_ARB_make_current_read。把借来的 Unix 半边和两张假表放在一起，
// 在没有显卡的机器上也能查句柄选表、线程切表和两边缓存的扩展跳板。
#include "unix_wgl.c"

static struct opengl_funcs tables[2];
static struct context contexts[2];
static struct opengl_drawable drawable;
static HGLRC handles[2];

static BOOL current(HDC dc, struct wgl_context *ctx) { return TRUE; }
static BOOL both(HDC dc, HDC read, struct wgl_context *ctx) { return TRUE; }
static GLuint first(void) { return 11; }
static GLuint second(void) { return 22; }
static PROC find_first(const char *name) { return !strcmp(name,"glCreateProgram") ? (PROC)first : NULL; }
static PROC find_second(const char *name) { return !strcmp(name,"glCreateProgram") ? (PROC)second : NULL; }

// 0092：探测表只有 WGL。第一次直接调用、带封装的调用、共享前都应先换表。
static int created;
static BOOL reset(struct wgl_context *ctx,HDC dc,struct wgl_context *share,const int *attrs)
{
    if (!dc) return TRUE;
    created++;
    ctx->internal_context = tables + 1;
    ctx->draw = ctx->read = &drawable;
    return TRUE;
}

static GLboolean texture(GLuint name) { return name==42; }
static const GLubyte *version(GLenum name) { return (const GLubyte *)"4.5"; }
static BOOL interval(int i) { return TRUE; }

static int probes(TEB *teb)
{
    dc_table = tables;
    tables[0].p_wgl_context_reset = tables[1].p_wgl_context_reset = reset;
    tables[1].p_glIsTexture = texture;
    tables[1].p_glGetString = version;
    keainie_probe.p_wglMakeCurrent = current;
    keainie_probe.p_wglMakeContextCurrentARB = both;
    keainie_probe.p_wgl_context_reset = reset;
    keainie_probe.p_wglSwapIntervalEXT = interval;
    for (int i=0;i<5;i++) {
        struct context *ctx=calloc(1,sizeof(*ctx));
        if (!ctx) return 10;
        ctx->hdc=ULongToHandle(1);
        ctx->base.internal_context=&keainie_probe;
        ctx->share=(HGLRC)-1;
        ctx->major_version=4;
        HGLRC h=alloc_handle(HANDLE_CONTEXT,context_table(tables,ctx),ctx);
        if (!h || !wrap_wglMakeContextCurrentARB(teb,ctx->hdc,ctx->hdc,h)) return 11;
        if (wrap_wglGetProcAddress(teb,"wglSwapIntervalEXT")== (void *)-1 ||
            teb->glTable!=&keainie_probe || created!=(i ? i-1 : 0)) return 12;
        if (i==1) {
            struct glIsTexture_params a={.teb=teb,.texture=42};
            if (__wine_unix_call_funcs[unix_glIsTexture](&a) || !a.ret) return 13;
        } else if (i==2) {
            struct glGetString_params a={.teb=teb,.name=GL_VERSION};
            if (__wine_unix_call_funcs[unix_glGetString](&a) || !a.ret || strcmp((const char *)a.ret,"4.5")) return 14;
        } else if (i==3) {
            if (wrap_wglGetProcAddress(teb,"glCreateProgram")== (void *)-1) return 15;
        } else if (i==4) {
            if (!wrap_wglShareLists(teb,handles[1],h)) return 16;
        }
        if (i && (teb->glTable!=tables+1 || created!=i)) return 17;
        if (!wrap_wglDeleteContext(teb,h) || created!=i) return 18;
    }
    puts("仅查 WGL 没建宿主，直调、封装、查 GL 地址、共享各建一次");
    return 0;
}

int main(void)
{
    TEB a = {0}, b = {0};
    a.ClientId.UniqueThread = ULongToHandle(1);
    b.ClientId.UniqueThread = ULongToHandle(2);
    thread_attach(&a);
    thread_attach(&b);
    for (int i = 0; i < 2; ++i)
    {
        struct context *ctx = contexts + i;
        ctx->share = (HGLRC)-1;
        ctx->base.draw = ctx->base.read = &drawable;
        ctx->major_version = 3;
        tables[i].p_wglMakeCurrent = current;
        tables[i].p_wglMakeContextCurrentARB = both;
        tables[i].p_wglGetProcAddress = i ? find_second : find_first;
        ctx->base.internal_context = tables + i;
        handles[i] = alloc_handle(HANDLE_CONTEXT, context_table(tables, ctx), ctx);
        if (!handles[i] || !wrap_wglMakeCurrent(&a, 0, handles[i])) return 1;
        if (a.glTable != tables + i) return 2;
        if (!i && wrap_wglGetProcAddress(&a, "glCreateProgram") == (void *)-1) return 3;
    }
    if (!tables[1].p_glCreateProgram || tables[1].p_glCreateProgram() != 22) return 4;
    if (!wrap_wglMakeContextCurrentARB(&a, 0, 0, handles[0])) return 5;
    if (!wrap_wglMakeCurrent(&b, 0, handles[1])) return 6;
    if (((struct opengl_funcs *)a.glTable)->p_glCreateProgram() != 11 ||
        ((struct opengl_funcs *)b.glTable)->p_glCreateProgram() != 22) return 7;
    if (!wrap_wglMakeCurrent(&a, 0, 0) || a.glTable != &null_opengl_funcs || b.glTable != tables + 1) return 8;
    puts("两张表、两个 TEB、两种绑定和缓存的扩展入口都对");
    return probes(&a);
}
