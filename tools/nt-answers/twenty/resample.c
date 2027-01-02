// 音频重采样那个系统组件（公开文档「Audio Resampler DSP」）：两种用法（IMFTransform、IMediaObject）怎么答、转出来多少、什么数
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <math.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mferror.h>
#include <mftransform.h>
#include <mediaobj.h>
#include <propsys.h>
#include <mmreg.h>
#include <ks.h>
#include <ksmedia.h>
DEFINE_GUID(CLSID_Resampler, 0xf447b69e, 0x1884, 0x4a7e, 0x80, 0x55, 0x34, 0x6f, 0x74, 0xd6, 0xed, 0xb3);
DEFINE_GUID(IID_Props, 0xe7e9984f, 0xf09f, 0x4da4, 0x90, 0x3f, 0x6e, 0x2e, 0x0e, 0xfe, 0x56, 0xb5);
DEFINE_GUID(IID_MO, 0xd8ad0f58, 0x5494, 0x4102, 0x97, 0xc5, 0xec, 0x79, 0x8e, 0x59, 0xbc, 0xf4);
DEFINE_GUID(FORMAT_Wave, 0x05589f81, 0xc356, 0x11ce, 0xbf, 0x01, 0x00, 0xaa, 0x00, 0x55, 0x59, 0x5a);
typedef struct { struct { HRESULT (WINAPI *q)(void *, REFIID, void **); ULONG (WINAPI *a)(void *); ULONG (WINAPI *r)(void *); HRESULT (WINAPI *length)(void *, LONG); HRESULT (WINAPI *matrix)(void *, float *); } *v; } Props;

typedef struct { int is_float, bits, channels, rate; } F;
static const char *fname(F f) { static char t[4][40]; static int n; n = (n + 1) % 4; sprintf(t[n], "%s%d x%d %d", f.is_float ? "f" : "i", f.bits, f.channels, f.rate); return t[n]; }
static IMFMediaType *mf(F f) { IMFMediaType *t; MFCreateMediaType(&t); int b = f.bits / 8 * f.channels; IMFMediaType_SetGUID(t, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio); IMFMediaType_SetGUID(t, &MF_MT_SUBTYPE, f.is_float ? &MFAudioFormat_Float : &MFAudioFormat_PCM); IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_NUM_CHANNELS, f.channels); IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_SAMPLES_PER_SECOND, f.rate); IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_BLOCK_ALIGNMENT, b); IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, b * f.rate); IMFMediaType_SetUINT32(t, &MF_MT_AUDIO_BITS_PER_SAMPLE, f.bits); IMFMediaType_SetUINT32(t, &MF_MT_ALL_SAMPLES_INDEPENDENT, 1); return t; }
static WAVEFORMATEX wave(F f) { WAVEFORMATEX w = { f.is_float ? WAVE_FORMAT_IEEE_FLOAT : WAVE_FORMAT_PCM, f.channels, f.rate, f.rate * f.channels * f.bits / 8, f.channels * f.bits / 8, f.bits, 0 }; return w; }
static IMFTransform *make(void) { IMFTransform *t = 0; HRESULT hr = CoCreateInstance(&CLSID_Resampler, 0, CLSCTX_INPROC_SERVER, &IID_IMFTransform, (void **)&t); if (hr) printf("no transform %08lx\n", hr); return t; }
static HRESULT set(IMFTransform *t, F in, F out) { IMFMediaType *a = mf(in), *b = mf(out); HRESULT hr = IMFTransform_SetInputType(t, 0, a, 0); if (!hr) hr = IMFTransform_SetOutputType(t, 0, b, 0); IMFMediaType_Release(a); IMFMediaType_Release(b); return hr; }
static IMFSample *sample(const void *data, DWORD len, DWORD room) { IMFSample *s; IMFMediaBuffer *b; BYTE *p; MFCreateSample(&s); MFCreateMemoryBuffer(room, &b); if (data) { IMFMediaBuffer_Lock(b, &p, 0, 0); memcpy(p, data, len); IMFMediaBuffer_Unlock(b); IMFMediaBuffer_SetCurrentLength(b, len); } IMFSample_AddBuffer(s, b); IMFMediaBuffer_Release(b); return s; }
static HRESULT give(IMFTransform *t, const void *data, DWORD len, LONGLONG at, LONGLONG lasts) { IMFSample *s = sample(data, len, len); if (at >= 0) IMFSample_SetSampleTime(s, at); if (lasts >= 0) IMFSample_SetSampleDuration(s, lasts); HRESULT hr = IMFTransform_ProcessInput(t, 0, s, 0); IMFSample_Release(s); return hr; }
static HRESULT take(IMFTransform *t, void *data, DWORD *len, DWORD room, DWORD *status, LONGLONG *at, LONGLONG *lasts)
{
    MFT_OUTPUT_DATA_BUFFER o = { 0 }; DWORD st = 0xdead; IMFMediaBuffer *b; BYTE *p; o.pSample = sample(0, 0, room); HRESULT hr = IMFTransform_ProcessOutput(t, 0, 1, &o, &st); *len = 0; *status = o.dwStatus; *at = *lasts = -1;
    if (!hr) { IMFSample_GetTotalLength(o.pSample, len); IMFSample_GetSampleTime(o.pSample, at); IMFSample_GetSampleDuration(o.pSample, lasts); IMFSample_ConvertToContiguousBuffer(o.pSample, &b); IMFMediaBuffer_Lock(b, &p, 0, 0); if (data) memcpy(data, p, *len); IMFMediaBuffer_Unlock(b); IMFMediaBuffer_Release(b); }
    if (o.pSample) IMFSample_Release(o.pSample);
    return hr;
}
static void types(void)
{
    IMFTransform *t = make(); IMFMediaType *m; DWORD a = 9, b = 9, c = 9, d = 9; HRESULT hr = IMFTransform_GetStreamLimits(t, &a, &b, &c, &d); printf("limits %08lx %lu %lu %lu %lu\n", hr, a, b, c, d);
    hr = IMFTransform_GetStreamIDs(t, 1, &a, 1, &b); printf("ids %08lx\n", hr); IMFAttributes *at = 0; hr = IMFTransform_GetAttributes(t, &at); printf("attributes %08lx\n", hr);
    static const F list[] = { { 0, 8, 2, 44100 }, { 0, 16, 1, 8000 }, { 0, 16, 2, 44100 }, { 0, 24, 2, 48000 }, { 0, 32, 2, 48000 }, { 1, 32, 2, 48000 }, { 1, 64, 2, 48000 }, { 1, 16, 2, 48000 }, { 0, 12, 2, 48000 }, { 0, 20, 2, 48000 }, { 0, 16, 0, 48000 }, { 0, 16, 2, 0 }, { 0, 16, 3, 48000 }, { 1, 32, 4, 48000 }, { 1, 32, 5, 48000 }, { 1, 32, 6, 48000 }, { 1, 32, 7, 48000 }, { 1, 32, 8, 48000 }, { 1, 32, 9, 48000 }, { 1, 32, 16, 48000 }, { 0, 16, 2, 4000 }, { 0, 16, 2, 7999 }, { 0, 16, 2, 96000 }, { 0, 16, 2, 192000 }, { 0, 16, 2, 192001 }, { 0, 16, 2, 384000 }, { 0, 16, 2, 1000 }, { 0, 16, 2, 100 }, { 0, 16, 2, 1000000 } };
    for (unsigned i = 0; i < ARRAYSIZE(list); i++)
    {
        IMFTransform *u = make(); m = mf(list[i]); HRESULT test = IMFTransform_SetInputType(u, 0, m, MFT_SET_TYPE_TEST_ONLY); hr = IMFTransform_SetInputType(u, 0, m, 0); IMFMediaType *o = mf((F){ 0, 16, 2, 48000 }); HRESULT h2 = IMFTransform_SetOutputType(u, 0, o, 0); IMFTransform_Release(u);
        u = make(); IMFTransform_SetInputType(u, 0, o, 0); HRESULT h3 = IMFTransform_SetOutputType(u, 0, m, MFT_SET_TYPE_TEST_ONLY), h4 = IMFTransform_SetOutputType(u, 0, m, 0); IMFTransform_Release(u); IMFMediaType_Release(o); IMFMediaType_Release(m);
        printf("%s: in test %08lx set %08lx then out %08lx; as out test %08lx set %08lx\n", fname(list[i]), test, hr, h2, h3, h4);
    }
    static const GUID *const keys[] = { &MF_MT_MAJOR_TYPE, &MF_MT_SUBTYPE, &MF_MT_AUDIO_NUM_CHANNELS, &MF_MT_AUDIO_SAMPLES_PER_SECOND, &MF_MT_AUDIO_BLOCK_ALIGNMENT, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, &MF_MT_AUDIO_BITS_PER_SAMPLE, &MF_MT_ALL_SAMPLES_INDEPENDENT };
    static const char *const names[] = { "major", "subtype", "channels", "rate", "block", "average", "bits", "independent" };
    for (unsigned i = 0; i < ARRAYSIZE(keys); i++) { m = mf((F){ 1, 32, 2, 22050 }); IMFMediaType_DeleteItem(m, keys[i]); printf("without %s in %08lx", names[i], IMFTransform_SetInputType(t, 0, m, 0)); IMFMediaType_Release(m); m = mf((F){ 1, 32, 2, 22050 }); IMFTransform_SetInputType(t, 0, m, 0); IMFMediaType_DeleteItem(m, keys[i]); printf(" out %08lx\n", IMFTransform_SetOutputType(t, 0, m, 0)); IMFMediaType_Release(m); }
    printf("none in %08lx", IMFTransform_SetInputType(t, 0, 0, 0)); hr = IMFTransform_GetInputCurrentType(t, 0, &m); printf(" now %08lx out %08lx", hr, IMFTransform_SetOutputType(t, 0, 0, 0)); printf(" stream 1 in %08lx out %08lx\n", IMFTransform_GetInputCurrentType(t, 1, &m), IMFTransform_GetOutputCurrentType(t, 1, &m));
    set(t, (F){ 1, 32, 2, 22050 }, (F){ 0, 16, 2, 44100 }); MFT_INPUT_STREAM_INFO ii; MFT_OUTPUT_STREAM_INFO oi; IMFTransform_GetInputStreamInfo(t, 0, &ii); IMFTransform_GetOutputStreamInfo(t, 0, &oi); printf("in info flags %lx size %lu look %lu align %lu latency %d; out info flags %lx size %lu align %lu\n", ii.dwFlags, ii.cbSize, ii.cbMaxLookahead, ii.cbAlignment, (int)ii.hnsMaxLatency, oi.dwFlags, oi.cbSize, oi.cbAlignment);
    for (int k = 0; k < 2; k++) { hr = k ? IMFTransform_GetOutputCurrentType(t, 0, &m) : IMFTransform_GetInputCurrentType(t, 0, &m); UINT32 n = 0, mask = 0, pre = 0, ind = 0; IMFMediaType_GetCount(m, &n); IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_CHANNEL_MASK, &mask); IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_PREFER_WAVEFORMATEX, &pre); IMFMediaType_GetUINT32(m, &MF_MT_ALL_SAMPLES_INDEPENDENT, &ind); printf("current %d %08lx items %u mask %x prefer %u independent %u\n", k, hr, n, mask, pre, ind); IMFMediaType_Release(m); }
    DWORD f = 7; hr = IMFTransform_GetInputStatus(t, 0, &f); printf("in status %08lx %lx", hr, f); f = 7; hr = IMFTransform_GetOutputStatus(t, &f); printf(" out status %08lx %lx\n", hr, f);
    for (int k = 0; k < 9; k++) { static const DWORD msg[] = { 0, 1, 2, 3, 4, 0x10000000, 0x10000001, 0x10000002, 0x10000003 }; printf("message %lx %08lx\n", msg[k], IMFTransform_ProcessMessage(t, msg[k], 0)); }
    m = mf((F){ 1, 32, 2, 22050 }); IMFTransform_SetInputType(t, 0, m, 0); IMFMediaType_Release(m); hr = IMFTransform_GetOutputCurrentType(t, 0, &m); printf("new input, output now %08lx\n", hr); IMFTransform_Release(t);
}
static float ramp(int i) { return (float)(0.5 * sin(i * 0.05)); }
static void flow(void)
{
    static const struct { F in, out; int chunk; } list[] = { { { 1, 32, 2, 44100 }, { 1, 32, 2, 48000 }, 441 }, { { 1, 32, 2, 48000 }, { 1, 32, 2, 44100 }, 480 }, { { 1, 32, 1, 8000 }, { 1, 32, 1, 48000 }, 80 }, { { 1, 32, 2, 48000 }, { 1, 32, 2, 48000 }, 480 }, { { 0, 16, 2, 22050 }, { 0, 16, 2, 44100 }, 1000 }, { { 1, 32, 1, 96000 }, { 1, 32, 1, 8000 }, 960 }, { { 1, 32, 2, 44100 }, { 0, 16, 2, 48000 }, 7 } };
    for (unsigned i = 0; i < ARRAYSIZE(list); i++)
    {
        IMFTransform *t = make(); HRESULT hr = set(t, list[i].in, list[i].out); int c = list[i].in.channels; static BYTE data[1 << 16], got[1 << 18]; DWORD len, st; LONGLONG at, lasts; long long total = 0; int n = 0; printf("%s -> %s, %d a time: %08lx\n ", fname(list[i].in), fname(list[i].out), list[i].chunk, hr);
        IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0); IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        for (int k = 0; k < 8; k++)
        {
            for (int j = 0; j < list[i].chunk * c; j++) if (list[i].in.is_float) ((float *)data)[j] = ramp(n + j / c); else ((short *)data)[j] = (short)(ramp(n + j / c) * 32767);
            hr = give(t, data, list[i].chunk * c * list[i].in.bits / 8, n * 10000000ll / list[i].in.rate, list[i].chunk * 10000000ll / list[i].in.rate); n += list[i].chunk; if (hr) printf(" in %08lx", hr);
            while (!(hr = take(t, got, &len, sizeof(got), &st, &at, &lasts))) { int frames = len / (list[i].out.bits / 8 * list[i].out.channels); total += frames; printf(" %d(%lx,%lld,%lld)", frames, st, at, lasts); if (!len) break; }
            if (hr != MF_E_TRANSFORM_NEED_MORE_INPUT) printf(" %08lx", hr);
        }
        hr = IMFTransform_ProcessMessage(t, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0); HRESULT h2 = IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_DRAIN, 0); printf("\n  drain %08lx %08lx", hr, h2);
        while (!(hr = take(t, got, &len, sizeof(got), &st, &at, &lasts))) { int frames = len / (list[i].out.bits / 8 * list[i].out.channels); total += frames; printf(" %d(%lx,%lld,%lld)", frames, st, at, lasts); if (!len) break; }
        printf(" then %08lx total %lld\n", hr, total); IMFTransform_Release(t);
    }
    // 输出的地方小：一次给不完
    IMFTransform *t = make(); static float in[4410 * 2]; DWORD len, st; LONGLONG at, lasts; HRESULT hr; set(t, (F){ 1, 32, 2, 44100 }, (F){ 1, 32, 2, 48000 }); printf("nothing yet %08lx", take(t, 0, &len, 800, &st, &at, &lasts)); printf(" in %08lx", give(t, in, sizeof(in), 0, 1000000)); printf(" again %08lx", give(t, in, sizeof(in), 1000000, 1000000)); printf(" small");
    for (int k = 0; k < 12 && !(hr = take(t, 0, &len, 804, &st, &at, &lasts)); k++) printf(" %lu(%lx,%lld,%lld)", len, st, at, lasts);
    DWORD f = 9; IMFTransform_GetInputStatus(t, 0, &f); printf(" in status %lx", f); printf(" flush %08lx", IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_FLUSH, 0)); printf(" after %08lx", take(t, 0, &len, 800, &st, &at, &lasts)); printf(" room for none %08lx", give(t, in, 3200, 0, 0)); hr = take(t, 0, &len, 4, &st, &at, &lasts); printf(" %08lx %lx\n", hr, st);
    MFT_OUTPUT_DATA_BUFFER o = { 0 }; hr = IMFTransform_ProcessOutput(t, 0, 1, &o, &st); printf("no sample %08lx %lx %lx", hr, o.dwStatus, st); hr = IMFTransform_ProcessOutput(t, 0, 0, &o, &st); printf(" none %08lx", hr); printf(" odd bytes %08lx", give(t, in, 3201, 0, 0)); printf(" empty %08lx\n", give(t, in, 0, 0, 0)); IMFTransform_Release(t);
}
static int run(IMFTransform *t, const void *in, DWORD len, void *out, DWORD room) { DWORD n, st; LONGLONG a, b; BYTE *p = out; HRESULT hr = give(t, in, len, 0, 0); if (hr) return -1; IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_DRAIN, 0); while (!(hr = take(t, p, &n, room, &st, &a, &b)) && n) { p += n; room -= n; } return (int)(p - (BYTE *)out); }
static void numbers(void)
{
    static const float in[] = { 0, 1, -1, 1.5f, -1.5f, 0.5f, -0.5f, 0.25f, 1 / 32768.f, 1.4f / 32768, 1.5f / 32768, 1.6f / 32768, 2.5f / 32768, -1.4f / 32768, -1.5f / 32768, -1.6f / 32768, -2.5f / 32768, 0.4f / 32768, 0.5f / 32768, 0.6f / 32768, 32767.f / 32768, 0.999999f };
    static const int bits[] = { 8, 16, 24, 32 }; BYTE got[4096];
    for (int b = 0; b < 4; b++) { IMFTransform *t = make(); HRESULT hr = set(t, (F){ 1, 32, 1, 48000 }, (F){ 0, bits[b], 1, 48000 }); int n = run(t, in, sizeof(in), got, sizeof(got)) / (bits[b] / 8); printf("float to %d: %08lx %d:", bits[b], hr, n); for (int i = 0; i < n; i++) { int v = bits[b] == 8 ? got[i] : bits[b] == 16 ? ((short *)got)[i] : bits[b] == 24 ? (got[i * 3] | got[i * 3 + 1] << 8 | (signed char)got[i * 3 + 2] << 16) : ((int *)got)[i]; printf(" %d", v); } printf("\n"); IMFTransform_Release(t); }
    static const int vals[] = { 0, 1, -1, 100, -100, 32767, -32768, 12345 };
    for (int b = 0; b < 4; b++) { BYTE src[64]; for (int i = 0; i < 8; i++) { int v = vals[i]; if (bits[b] == 8) src[i] = (v >> 8) + 128; if (bits[b] == 16) ((short *)src)[i] = v; if (bits[b] == 24) { v <<= 8; src[i * 3] = v; src[i * 3 + 1] = v >> 8; src[i * 3 + 2] = v >> 16; } if (bits[b] == 32) ((int *)src)[i] = v << 16; }
        IMFTransform *t = make(); HRESULT hr = set(t, (F){ 0, bits[b], 1, 48000 }, (F){ 1, 32, 1, 48000 }); int n = run(t, src, 8 * bits[b] / 8, got, sizeof(got)) / 4; printf("%d to float: %08lx %d:", bits[b], hr, n); for (int i = 0; i < n; i++) printf(" %.9g", ((float *)got)[i]); printf("\n"); IMFTransform_Release(t); }
}
static void mix(void)
{
    static const int ch[] = { 1, 2, 3, 4, 5, 6, 7, 8 };
    for (int a = 0; a < 8; a++) for (int b = 0; b < 8; b++) { if (a == b || (a > 1 && b > 1 && a != 5 && a != 7 && b != 5)) continue; IMFTransform *t = make(); HRESULT hr = set(t, (F){ 1, 32, ch[a], 48000 }, (F){ 1, 32, ch[b], 48000 }); printf("%d to %d: %08lx", ch[a], ch[b], hr); if (!hr) { float in[8][8] = { { 0 } }, out[64] = { 0 }; (void)in; float src[64] = { 0 }; for (int i = 0; i < ch[a]; i++) src[i * ch[a] + i] = 0.5f; int n = run(t, src, ch[a] * ch[a] * 4, out, sizeof(out)) / 4; printf(" %d:", n); for (int i = 0; i < ch[a] && i * ch[b] < n; i++) { printf(" |"); for (int k = 0; k < ch[b]; k++) printf(" %.4f", out[i * ch[b] + k] * 2); } } printf("\n"); IMFTransform_Release(t); }
}
static void props(void)
{
    IMFTransform *t = make(); Props *p = 0; HRESULT hr = IMFTransform_QueryInterface(t, &IID_Props, (void **)&p); printf("props %08lx\n", hr); if (p) { static const LONG n[] = { -1, 0, 1, 2, 30, 59, 60, 61, 100 }; for (int i = 0; i < 9; i++) printf("half %ld %08lx\n", n[i], p->v->length(p, n[i])); set(t, (F){ 1, 32, 2, 44100 }, (F){ 1, 32, 2, 48000 }); printf("half when set %08lx\n", p->v->length(p, 30)); float m[4] = { 1, 0, 0, 1 }; printf("matrix %08lx\n", p->v->matrix(p, m)); p->v->r(p); }
    IPropertyStore *s = 0; hr = IMFTransform_QueryInterface(t, &IID_IPropertyStore, (void **)&s); DWORD n = 77; printf("store %08lx", hr); hr = IPropertyStore_GetCount(s, &n); printf(" count %08lx %lu\n", hr, n); for (DWORD i = 0; i < n && i < 20; i++) { PROPERTYKEY k = { { 0 } }; hr = IPropertyStore_GetAt(s, i, &k); WCHAR g[40]; StringFromGUID2(&k.fmtid, g, 40); PROPVARIANT v; PropVariantInit(&v); HRESULT h2 = IPropertyStore_GetValue(s, &k, &v); printf(" %lu %08lx %ls %lu: %08lx vt %u %ld\n", i, hr, g, k.pid, h2, v.vt, v.vt & VT_ARRAY ? 0 : v.lVal); } IPropertyStore_Release(s); IMFTransform_Release(t);
}
static double level(const float *x, int n, double w) { double s = 0, c = 0; for (int i = 0; i < n; i++) { double h = 0.5 - 0.5 * cos(2 * 3.14159265358979 * i / n); s += x[i] * h * sin(w * i); c += x[i] * h * cos(w * i); } return 4 * sqrt(s * s + c * c) / n; }
static void tones(void)
{
    static const int r[][2] = { { 44100, 48000 }, { 48000, 44100 }, { 8000, 48000 }, { 96000, 48000 }, { 22050, 44100 } }, hz[] = { 100, 1000, 3500, 8000, 15000, 18000, 20000, 21000, 21500, 23000, 30000 }; static float in[20000], out[200000];
    for (int q = 0; q < 2; q++) for (int i = 0; i < 5; i++) { printf("%d to %d, %s:", r[i][0], r[i][1], q ? "best" : "as it comes"); for (int k = 0; k < 11; k++) { if (hz[k] >= r[i][0] / 2) continue; for (int j = 0; j < 20000; j++) in[j] = (float)(0.5 * sin(2 * 3.14159265358979 * hz[k] * j / r[i][0])); IMFTransform *t = make(); if (q) { Props *p; IMFTransform_QueryInterface(t, &IID_Props, (void **)&p); p->v->length(p, 60); p->v->r(p); } set(t, (F){ 1, 32, 1, r[i][0] }, (F){ 1, 32, 1, r[i][1] }); int n = run(t, in, sizeof(in), out, sizeof(out)) / 4; double f = hz[k]; if (f > r[i][1] / 2) f = r[i][1] - f; double v = n > 2048 ? level(out + 500, n - 1000, 2 * 3.14159265358979 * f / r[i][1]) * 2 : 0; printf(" %d=%s", hz[k], v > 0.89 ? "flat" : v > 0.05 ? "less" : "gone"); IMFTransform_Release(t); } printf("\n"); }
}
static int count(IMFTransform *t, int room) { DWORD len, st; LONGLONG a, b; int n = 0; while (!take(t, 0, &len, room, &st, &a, &b) && len) n += len; return n; }
static void more(void)
{
    static float in[48000]; for (int i = 0; i < 48000; i++) in[i] = ramp(i); IMFTransform *t; DWORD len, st; LONGLONG at, lasts; HRESULT hr;
    // 滤波器多长，头一批少给多少
    static const int l[] = { 1, 2, 3, 5, 10, 20, 29, 30, 31, 45, 59, 60, 61, 100, 200, 7 }, r[][2] = { { 8000, 48000 }, { 48000, 8000 }, { 44100, 48000 } };
    for (int k = 0; k < 3; k++) { printf("%d to %d:", r[k][0], r[k][1]); for (int i = 0; i < 16; i++) { t = make(); Props *p; IMFTransform_QueryInterface(t, &IID_Props, (void **)&p); p->v->length(p, l[i]); p->v->r(p); set(t, (F){ 1, 32, 1, r[k][0] }, (F){ 1, 32, 1, r[k][1] }); give(t, in, 8000, 0, 0); int a = count(t, 100000); IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_DRAIN, 0); int b = count(t, 100000); printf(" %d=%d+%d", l[i], a / 4, b / 4); IMFTransform_Release(t); } printf("\n"); }
    t = make(); { Props *p; IMFTransform_QueryInterface(t, &IID_Props, (void **)&p); set(t, (F){ 1, 32, 1, 8000 }, (F){ 1, 32, 1, 48000 }); p->v->length(p, 10); give(t, in, 8000, 0, 0); printf("told after the types %d", count(t, 100000) / 4); p->v->r(p); } IMFTransform_Release(t);
    // 没有时间的、时间跳了的、收尾以后接着给的
    t = make(); set(t, (F){ 1, 32, 1, 8000 }, (F){ 1, 32, 1, 48000 }); hr = give(t, in, 3200, -1, -1); hr = take(t, 0, &len, 100000, &st, &at, &lasts); printf("\nno time %08lx %lu %lx %lld %lld", hr, len, st, at, lasts); give(t, in, 3200, 5000000, -1); hr = take(t, 0, &len, 100000, &st, &at, &lasts); printf("; then half a second %lu %lld %lld", len, at, lasts);
    IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_DRAIN, 0); hr = take(t, 0, &len, 100000, &st, &at, &lasts); printf("\ndrained %08lx %lu %lld %lld", hr, len, at, lasts); hr = give(t, in, 3200, 7000000, -1); printf("; on %08lx", hr); hr = take(t, 0, &len, 100000, &st, &at, &lasts); printf(" %08lx %lu %lld %lld", hr, len, at, lasts); IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_FLUSH, 0); hr = give(t, in, 3200, 9000000, -1); hr = take(t, 0, &len, 100000, &st, &at, &lasts); printf("; flushed %08lx %lu %lld %lld\n", hr, len, at, lasts); IMFTransform_Release(t);
    t = make(); set(t, (F){ 1, 32, 2, 48000 }, (F){ 0, 16, 2, 48000 }); hr = give(t, in, 3201, 0, 0); printf("odd %08lx got %d", hr, count(t, 100000)); hr = give(t, in, 0, 0, 0); printf("; empty %08lx got %d", hr, count(t, 100000)); hr = give(t, in, 4, 0, 0); printf("; half a frame %08lx got %d", hr, count(t, 100000)); hr = give(t, in, 3200, 0, 0); hr = take(t, 0, &len, 3, &st, &at, &lasts); printf("; no room %08lx %lu %lx", hr, len, st); hr = take(t, 0, &len, 7, &st, &at, &lasts); printf("; seven %08lx %lu %lx", hr, len, st); hr = take(t, 0, &len, 100000, &st, &at, &lasts); printf("; rest %08lx %lu %lx\n", hr, len, st); IMFTransform_Release(t);
    static const F f[] = { { 1, 32, 1, 48000 }, { 1, 32, 2, 48000 }, { 1, 32, 6, 48000 }, { 0, 8, 1, 8000 }, { 0, 16, 1, 8000 }, { 0, 16, 2, 8000 }, { 0, 16, 3, 8000 }, { 0, 16, 4, 8000 }, { 0, 16, 5, 8000 }, { 0, 16, 7, 8000 }, { 0, 16, 8, 8000 }, { 0, 16, 9, 8000 }, { 0, 24, 1, 8000 }, { 0, 24, 2, 8000 }, { 0, 32, 2, 8000 } };
    for (int i = 0; i < 15; i++) { t = make(); IMFMediaType *m = mf(f[i]); IMFTransform_SetInputType(t, 0, m, 0); IMFMediaType_Release(m); IMFTransform_GetInputCurrentType(t, 0, &m); UINT32 n = 0, mask = 0, pre = 0, v = 0; IMFMediaType_GetCount(m, &n); IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_CHANNEL_MASK, &mask); IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_PREFER_WAVEFORMATEX, &pre); IMFMediaType_GetUINT32(m, &MF_MT_AUDIO_VALID_BITS_PER_SAMPLE, &v); printf("%s: items %u mask %x prefer %u valid %u\n", fname(f[i]), n, mask, pre, v); IMFTransform_Release(t); }
    for (int k = 0; k < 2; k++) for (int c = 1; c < 9; c++) { F a = { 1, 32, c, 48000 }, b = { 1, 32, 2, 48000 }; t = make(); IMFMediaType *m = mf(a), *o = mf(b); if (k) IMFMediaType_SetUINT32(m, &MF_MT_AUDIO_CHANNEL_MASK, 0x3 << (c - 1)); hr = IMFTransform_SetInputType(t, 0, m, 0); HRESULT h2 = IMFTransform_SetOutputType(t, 0, o, 0); float src[64] = { 0 }, out[64]; for (int i = 0; i < c; i++) src[i * c + i] = 0.5f; int n = hr || h2 ? 0 : run(t, src, c * c * 4, out, sizeof(out)) / 4; printf("%s %d: %08lx %08lx", k ? "odd mask" : "plain", c, hr, h2); for (int i = 0; i < n; i++) printf(" %.3f", out[i] * 2); printf("\n"); IMFTransform_Release(t); }
}
static void rest(void)
{
    HRESULT hr;
    static const int p[][2] = { { 3, 4 }, { 3, 5 }, { 4, 3 }, { 4, 5 }, { 4, 8 }, { 5, 3 }, { 5, 4 }, { 5, 7 }, { 7, 3 }, { 7, 4 }, { 7, 5 }, { 7, 8 }, { 9, 2 }, { 2, 9 }, { 9, 9 }, { 1, 9 } };
    for (int k = 0; k < 16; k++) { int a = p[k][0], b = p[k][1]; IMFTransform *t = make(); hr = set(t, (F){ 1, 32, a, 48000 }, (F){ 1, 32, b, 48000 }); printf("%d to %d: %08lx", a, b, hr); if (!hr) { float src[100] = { 0 }, out[100] = { 0 }; for (int i = 0; i < a; i++) src[i * a + i] = 0.5f; int n = run(t, src, a * a * 4, out, sizeof(out)) / 4; for (int i = 0; i < a && i * b < n; i++) { printf(" |"); for (int c = 0; c < b; c++) printf(" %.3f", out[i * b + c] * 2); } } printf("\n"); IMFTransform_Release(t); }
    IMFTransform *t = make(); Props *q; IMFTransform_QueryInterface(t, &IID_Props, (void **)&q); float m[4] = { 0.25f, 0.5f, 0.75f, 1 }, src[4] = { 0.5f, 0, 0, 0.5f }, out[4] = { 0 }; printf("own matrix before %08lx", q->v->matrix(q, m)); set(t, (F){ 1, 32, 2, 48000 }, (F){ 1, 32, 2, 48000 }); run(t, src, 16, out, 16); printf(" %.3f %.3f %.3f %.3f", out[0] * 2, out[1] * 2, out[2] * 2, out[3] * 2); printf(" after %08lx", q->v->matrix(q, m)); IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_FLUSH, 0); run(t, src, 16, out, 16); printf(" %.3f %.3f %.3f %.3f", out[0] * 2, out[1] * 2, out[2] * 2, out[3] * 2); set(t, (F){ 1, 32, 2, 48000 }, (F){ 1, 32, 2, 48000 }); run(t, src, 16, out, 16); printf(" set again %.3f %.3f %.3f %.3f\n", out[0] * 2, out[1] * 2, out[2] * 2, out[3] * 2); IMFTransform_Release(t);
    t = make(); IMFTransform_QueryInterface(t, &IID_Props, (void **)&q); set(t, (F){ 1, 32, 2, 48000 }, (F){ 1, 32, 1, 48000 }); hr = q->v->matrix(q, m); run(t, src, 16, out, 16); printf("to one %08lx %.3f %.3f\n", hr, out[0] * 2, out[1] * 2); IMFTransform_Release(t);
    t = make(); hr = set(t, (F){ 1, 32, 2, 48000 }, (F){ 1, 32, 9, 48000 }); DWORD len, st; LONGLONG at, lasts; printf("two to nine %08lx in %08lx", hr, give(t, src, 16, 0, 0)); hr = take(t, 0, &len, 1000, &st, &at, &lasts); printf(" out %08lx %lu\n", hr, len); IMFTransform_Release(t);
}
static const GUID AMF = { 0xaf1adc73, 0xa210, 0x4b05, { 0x96, 0x6e, 0x54, 0x91, 0xcf, 0xf4, 0x8b, 0x1d } };
// 自己给的混音表：浮点的、存成分贝的（文档说两种行列相反）；别的两个属性怎么改、改了顶什么用
static void own(void)
{
    static const F three = { 1, 32, 3, 48000 }, two = { 1, 32, 2, 48000 }; static float in[24000]; float m[6] = { 0.1f, 0.2f, 0.3f, 0.4f, 0.5f, 0.6f }, src[9] = { 0.5f, 0, 0, 0, 0.5f, 0, 0, 0, 0.5f }, out[9]; for (int i = 0; i < 24000; i++) in[i] = ramp(i);
    PROPERTYKEY q = { AMF, 1 }, x = { AMF, 2 }, w = { AMF, 3 }, odd = { AMF, 4 }; HRESULT hr;
    for (int k = 0; k < 5; k++)
    {
        IMFTransform *t = make(); Props *p; IPropertyStore *s; IMFTransform_QueryInterface(t, &IID_Props, (void **)&p); IMFTransform_QueryInterface(t, &IID_IPropertyStore, (void **)&s); PROPVARIANT v = { 0 }; SAFEARRAY *a = SafeArrayCreateVector(VT_I4, 0, 6); for (LONG i = 0; i < 6; i++) { LONG n = (LONG)floor(65536 * 20 * log10(m[i]) + 0.5); SafeArrayPutElement(a, &i, &n); } v.vt = VT_ARRAY | VT_I4; v.parray = a;
        if (k != 3) set(t, three, two); hr = k == 0 ? p->v->matrix(p, m) : k == 4 ? 0 : IPropertyStore_SetValue(s, &x, &v); if (k == 2 || k == 3) set(t, three, two); memset(out, 0, sizeof(out)); run(t, src, 36, out, sizeof(out)); printf("%s: %08lx", ((const char *[]){ "floats", "decibels", "decibels, then the types", "decibels before the types", "none" })[k], hr); for (int i = 0; i < 6; i++) printf(" %.3f", out[i] * 2);
        PROPVARIANT g = { 0 }; hr = IPropertyStore_GetValue(s, &x, &g); printf(" now %08lx vt %u", hr, g.vt); printf("\n"); IMFTransform_Release(t);
    }
    IMFTransform *t = make(); IPropertyStore *s; IMFTransform_QueryInterface(t, &IID_IPropertyStore, (void **)&s); PROPVARIANT v = { 0 }, g = { 0 }; DWORD n = 0; PROPERTYKEY key;
    hr = IPropertyStore_GetAt(s, 3, &key); printf("key 3 %08lx", hr); hr = IPropertyStore_GetValue(s, &odd, &g); printf(" odd %08lx vt %u", hr, g.vt); v.vt = VT_I4; v.lVal = 10; hr = IPropertyStore_SetValue(s, &odd, &v); printf(" set %08lx", hr); hr = IPropertyStore_Commit(s); printf(" commit %08lx\n", hr);
    for (int k = 0; k < 9; k++) { static const LONG l[] = { 10, 0, 60, 61, -1 }; memset(&v, 0, sizeof(v)); v.vt = VT_I4; if (k < 5) v.lVal = l[k]; else if (k == 5) { v.vt = VT_UI4; v.ulVal = 20; } else if (k == 6) { v.vt = VT_R4; v.fltVal = 20; } else if (k == 7) v.vt = VT_EMPTY; else { v.vt = VT_I2; v.iVal = 12; } hr = IPropertyStore_SetValue(s, &q, &v); printf("quality %d vt %u: %08lx", k < 5 ? (int)l[k] : 20, v.vt, hr); hr = IPropertyStore_GetValue(s, &q, &g); printf(" now %08lx %u %ld\n", hr, g.vt, g.lVal); }
    v.vt = VT_I4; v.lVal = 10; IPropertyStore_SetValue(s, &q, &v); set(t, (F){ 1, 32, 1, 8000 }, (F){ 1, 32, 1, 48000 }); give(t, in, 8000, 0, 0); DWORD len, st; LONGLONG at, lasts; take(t, 0, &len, 200000, &st, &at, &lasts); printf("as good as 10: %lu\n", len / 4);
    Props *p; IMFTransform_QueryInterface(t, &IID_Props, (void **)&p); p->v->length(p, 45); IPropertyStore_GetValue(s, &q, &g); printf("told the other way %ld\n", g.lVal); IMFTransform_Release(t); (void)n;
    for (int k = 0; k < 7; k++)
    {
        static const float f[] = { 0, 0.25f, 0.5f, 0.9f, 1, 2, -1 }; t = make(); IMFTransform_QueryInterface(t, &IID_IPropertyStore, (void **)&s); v.vt = VT_R4; v.fltVal = f[k]; hr = IPropertyStore_SetValue(s, &w, &v); IPropertyStore_GetValue(s, &w, &g); printf("width %.2f: %08lx %u %.2f", f[k], hr, g.vt, g.fltVal);
        static const int r[][2] = { { 48000, 44100 }, { 44100, 48000 }, { 48000, 8000 } }; for (int j = 0; j < 3; j++) { set(t, (F){ 1, 32, 1, r[j][0] }, (F){ 1, 32, 1, r[j][1] }); give(t, in, 48000, 0, 0); take(t, 0, &len, 400000, &st, &at, &lasts); printf(" %lu", len / 4); IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_FLUSH, 0); }
        set(t, (F){ 1, 32, 1, 48000 }, (F){ 1, 32, 1, 44100 }); static float tone[24000], got[24000]; for (int h = 0; h < 4; h++) { static const int hz[] = { 2000, 5000, 10000, 15000 }; for (int i = 0; i < 12000; i++) tone[i] = (float)(0.5 * sin(i * 6.283185307179586 * hz[h] / 48000)); give(t, tone, 48000, 0, 0); take(t, got, &len, sizeof(got), &st, &at, &lasts); double e = 0; for (int i = 2000; i < 9000; i++) e += got[i] * got[i]; printf(" %d:%.2f", hz[h], sqrt(e / 7000 * 2) * 2); IMFTransform_ProcessMessage(t, MFT_MESSAGE_COMMAND_FLUSH, 0); } printf("\n"); IMFTransform_Release(t);
    }
}
// 谁会自己找到它：按「声音效果」那一类找能把 A 变成 B 的组件
static void found(void)
{
    static const GUID cat[] = { { 0x11064c48, 0x3648, 0x4ed0, { 0x93, 0x2e, 0x05, 0xce, 0x8a, 0xc8, 0x11, 0xb7 } } }; MFT_REGISTER_TYPE_INFO a = { MFMediaType_Audio, MFAudioFormat_Float }, b = { MFMediaType_Audio, MFAudioFormat_PCM };
    for (int k = 0; k < 4; k++) { IMFActivate **l = 0; UINT32 n = 0; HRESULT hr = MFTEnumEx(cat[0], k == 3 ? 0x3f : 0, k & 1 ? &a : 0, k & 2 ? &b : 0, &l, &n); printf("%d: %08lx some %d", k, hr, n > 0); for (UINT32 i = 0; i < n; i++) { GUID g = { 0 }; WCHAR name[100] = L""; UINT32 len = 0; IMFActivate_GetGUID(l[i], &MFT_TRANSFORM_CLSID_Attribute, &g); IMFActivate_GetString(l[i], &MFT_FRIENDLY_NAME_Attribute, name, 100, &len); if (IsEqualGUID(&g, &CLSID_Resampler)) { IMFTransform *t = 0; hr = IMFActivate_ActivateObject(l[i], &IID_IMFTransform, (void **)&t); printf(" resampler '%ls' %08lx %d", name, hr, !!t); } } printf("\n"); }
}
typedef struct { IMediaBuffer i; BYTE *p; DWORD len, max; } B;
static HRESULT WINAPI bq(IMediaBuffer *i, REFIID r, void **o) { *o = i; return S_OK; } static ULONG WINAPI ba(IMediaBuffer *i) { return 2; } static ULONG WINAPI br(IMediaBuffer *i) { return 1; }
static HRESULT WINAPI bs(IMediaBuffer *i, DWORD n) { ((B *)i)->len = n; return S_OK; } static HRESULT WINAPI bm(IMediaBuffer *i, DWORD *n) { *n = ((B *)i)->max; return S_OK; } static HRESULT WINAPI bg(IMediaBuffer *i, BYTE **p, DWORD *n) { if (p) *p = ((B *)i)->p; if (n) *n = ((B *)i)->len; return S_OK; }
static IMediaBufferVtbl bv = { bq, ba, br, bs, bm, bg };
static HRESULT dset(IMediaObject *o, int out, F f, DWORD flags) { WAVEFORMATEX w = wave(f); DMO_MEDIA_TYPE t = { MFMediaType_Audio, f.is_float ? MFAudioFormat_Float : MFAudioFormat_PCM, TRUE, FALSE, w.nBlockAlign, FORMAT_Wave, 0, sizeof(w), (BYTE *)&w }; return out ? IMediaObject_SetOutputType(o, 0, &t, flags) : IMediaObject_SetInputType(o, 0, &t, flags); }
static void dmo(void)
{
    IMediaObject *o = 0; HRESULT hr = CoCreateInstance(&CLSID_Resampler, 0, CLSCTX_INPROC_SERVER, &IID_MO, (void **)&o); DWORD a = 9, b = 9, c = 9; printf("made %08lx", hr); hr = IMediaObject_GetStreamCount(o, &a, &b); printf(" streams %08lx %lu %lu", hr, a, b); hr = IMediaObject_GetInputStreamInfo(o, 0, &a); printf(" in info %08lx %lx", hr, a); hr = IMediaObject_GetInputStreamInfo(o, 1, &a); printf(" %08lx", hr); hr = IMediaObject_GetOutputStreamInfo(o, 0, &a); printf(" out info %08lx %lx\n", hr, a);
    for (int k = 0; k < 2; k++) for (DWORD i = 0; i < 6; i++) { DMO_MEDIA_TYPE t; memset(&t, 0, sizeof(t)); hr = k ? IMediaObject_GetOutputType(o, 0, i, &t) : IMediaObject_GetInputType(o, 0, i, &t); printf("%s %lu %08lx tag %lx fixed %d temporal %d size %lu wave %d has %lu\n", k ? "out" : "in", i, hr, t.subtype.Data1, t.bFixedSizeSamples, t.bTemporalCompression, t.lSampleSize, IsEqualGUID(&t.formattype, &FORMAT_Wave), t.cbFormat); if (t.cbFormat >= 18) { WAVEFORMATEX *w = (void *)t.pbFormat; printf("   %x %d %lu %lu %d %d %d\n", w->wFormatTag, w->nChannels, w->nSamplesPerSec, w->nAvgBytesPerSec, w->nBlockAlign, w->wBitsPerSample, w->cbSize); } if (!hr) CoTaskMemFree(t.pbFormat); if (hr) break; }
    DMO_MEDIA_TYPE cur; printf("current %08lx %08lx", IMediaObject_GetInputCurrentType(o, 0, &cur), IMediaObject_GetOutputCurrentType(o, 0, &cur)); hr = IMediaObject_GetInputSizeInfo(o, 0, &a, &b, &c); printf(" size %08lx", hr); hr = IMediaObject_GetOutputSizeInfo(o, 0, &a, &b); printf(" %08lx\n", hr);
    F in = { 0, 16, 2, 44100 }, out = { 1, 32, 2, 48000 }; printf("out first %08lx", dset(o, 1, out, 0)); printf(" test in %08lx", dset(o, 0, in, DMO_SET_TYPEF_TEST_ONLY)); printf(" in %08lx", dset(o, 0, in, 0)); printf(" out test %08lx", dset(o, 1, out, 1)); printf(" out %08lx", dset(o, 1, out, 0)); printf(" bad %08lx", dset(o, 0, (F){ 0, 12, 2, 44100 }, 1)); printf(" none %08lx\n", IMediaObject_SetInputType(o, 0, 0, 0));
    hr = IMediaObject_GetInputSizeInfo(o, 0, &a, &b, &c); printf("in size %08lx %lu %lu %lu", hr, a, b, c); hr = IMediaObject_GetOutputSizeInfo(o, 0, &a, &b); printf(" out %08lx %lu %lu", hr, a, b); REFERENCE_TIME rt = 7; hr = IMediaObject_GetInputMaxLatency(o, 0, &rt); printf(" latency %08lx %d set %08lx", hr, (int)rt, IMediaObject_SetInputMaxLatency(o, 0, 0)); printf(" resources %08lx %08lx flush %08lx\n", IMediaObject_AllocateStreamingResources(o), IMediaObject_FreeStreamingResources(o), IMediaObject_Flush(o));
    static short data[4410 * 2]; static float got[20000]; for (int i = 0; i < 4410; i++) data[i * 2] = data[i * 2 + 1] = (short)(ramp(i) * 32767); B ib = { { &bv }, (BYTE *)data, sizeof(data), sizeof(data) }, ob = { { &bv }, (BYTE *)got, 0, sizeof(got) };
    DMO_OUTPUT_DATA_BUFFER d = { &ob.i, 0, 0, 0 }; DWORD st = 9; hr = IMediaObject_GetInputStatus(o, 0, &a); printf("status %08lx %lx", hr, a); hr = IMediaObject_ProcessOutput(o, 0, 1, &d, &st); printf(" early %08lx %lx %lu", hr, d.dwStatus, ob.len); hr = IMediaObject_ProcessInput(o, 0, &ib.i, DMO_INPUT_DATA_BUFFERF_SYNCPOINT | DMO_INPUT_DATA_BUFFERF_TIME, 1234, 0); printf(" in %08lx", hr); hr = IMediaObject_GetInputStatus(o, 0, &a); printf(" status %08lx %lx", hr, a); hr = IMediaObject_ProcessInput(o, 0, &ib.i, 0, 0, 0); printf(" again %08lx\n", hr);
    for (int k = 0; k < 5; k++) { ob.len = 0; ob.max = 8000; d.dwStatus = 0xff; d.rtTimestamp = -5; d.rtTimelength = -5; hr = IMediaObject_ProcessOutput(o, 0, 1, &d, &st); printf("out %08lx %lx %lu time %d %d\n", hr, d.dwStatus, ob.len, (int)d.rtTimestamp, (int)d.rtTimelength); if (hr) break; }
    printf("discontinuity %08lx", IMediaObject_Discontinuity(o, 0)); hr = IMediaObject_GetInputStatus(o, 0, &a); printf(" status %08lx %lx\n", hr, a); for (int k = 0; k < 3; k++) { ob.len = 0; d.dwStatus = 0xff; hr = IMediaObject_ProcessOutput(o, 0, 1, &d, &st); printf("rest %08lx %lx %lu\n", hr, d.dwStatus, ob.len); if (hr) break; }
    d.pBuffer = 0; hr = IMediaObject_ProcessOutput(o, 1, 1, &d, &st); printf("thrown away %08lx %lx", hr, d.dwStatus); printf(" lock %08lx", IMediaObject_Lock(o, 1)); printf(" %08lx", IMediaObject_Lock(o, 0)); printf(" clear %08lx", IMediaObject_SetInputType(o, 0, 0, DMO_SET_TYPEF_CLEAR)); printf(" now %08lx\n", IMediaObject_GetOutputCurrentType(o, 0, &cur));
}
int main(int argc, char **argv)
{
    const char *g = argc > 1 ? argv[1] : "types"; setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, 0); MFStartup(MF_VERSION, MFSTARTUP_LITE);
    if (!strcmp(g, "types")) types(); if (!strcmp(g, "flow")) flow(); if (!strcmp(g, "numbers")) numbers(); if (!strcmp(g, "mix")) mix(); if (!strcmp(g, "props")) props(); if (!strcmp(g, "tones")) tones(); if (!strcmp(g, "dmo")) dmo(); if (!strcmp(g, "more")) more(); if (!strcmp(g, "rest")) rest(); if (!strcmp(g, "own")) own(); if (!strcmp(g, "found")) found();
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
