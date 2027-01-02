/* SPDX-License-Identifier: MIT
 * Reading aloud into memory: Windows.Media.SpeechSynthesis and SAPI.  Nothing is played.
 * Voice names differ from computer to computer, so only their shape is printed. */
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <math.h>
#include <roapi.h>
#ifdef __MINGW32__
#define ____FIReference_1_boolean_INTERFACE_DEFINED__ /* the same as the one of BYTE there */
#endif
#include <winstring.h>
#include <sapi.h>
#include <sperror.h>
#include <windows.foundation.h>
#include <windows.storage.streams.h>
#include <windows.media.speechsynthesis.h>
#ifdef __MINGW32__
extern "C" const GUID SPDFID_WaveFormatEx = { 0xc31adbae, 0x527f, 0x4ff5, { 0xa2, 0x30, 0xf6, 0x2b, 0xb6, 0x1f, 0xf7, 0x0c } };
#endif
using namespace ABI::Windows::Foundation; using namespace ABI::Windows::Foundation::Collections;
using namespace ABI::Windows::Media::SpeechSynthesis; using namespace ABI::Windows::Storage::Streams;
template<class T> static HRESULT ask(IUnknown *u, T **out) { *out = 0; return u ? u->QueryInterface(__uuidof(T), (void **)out) : E_POINTER; }
struct Text { HSTRING h; HSTRING_HEADER at; Text(const WCHAR *s) { h = 0; if (s && *s) WindowsCreateStringReference(s, lstrlenW(s), &at, &h); } };
static const WCHAR *raw(HSTRING h) { return WindowsGetStringRawBuffer(h, 0); }
static HRESULT finish(IUnknown *op, int *state) { IAsyncInfo *i; AsyncStatus s = Started; HRESULT e = E_FAIL; if (ask(op, &i)) return E_NOINTERFACE; for (int n = 0; n < 2000; n++) { i->get_Status(&s); if (s != Started) break; Sleep(10); } i->get_ErrorCode(&e); *state = (int)s; i->Release(); return e; }
static ISpeechSynthesizer *speaker(void) { IInspectable *o = 0; ISpeechSynthesizer *s = 0; HRESULT hr = RoActivateInstance(Text(L"Windows.Media.SpeechSynthesis.SpeechSynthesizer").h, &o); if (hr) { printf("activate %08lx\n", hr); return 0; } ask(o, &s); o->Release(); return s; }

static void voice(const char *what, IVoiceInformation *v)
{
    HSTRING name = 0, id = 0, lang = 0, about = 0; VoiceGender g = (VoiceGender)9; HRESULT a, b, c, d, e;
    if (!v) { printf("%s: none\n", what); return; }
    a = v->get_DisplayName(&name); b = v->get_Id(&id); c = v->get_Language(&lang); d = v->get_Description(&about); e = v->get_Gender(&g);
    printf("%s: %lx %lx %lx %lx %lx, name %d, id under the one core voices %d, language with a region %d, description starts with the name %d and is longer %d, gender known %d\n", what, a, b, c, d, e,
           lstrlenW(raw(name)) > 0, wcsstr(raw(id), L"\\Voices\\Tokens\\") != 0, wcschr(raw(lang), '-') != 0, !wcsncmp(raw(about), raw(name), lstrlenW(raw(name))), lstrlenW(raw(about)) > lstrlenW(raw(name)), g == VoiceGender_Male || g == VoiceGender_Female);
}
static void winrt(void)
{
    IInstalledVoicesStatic *all = 0; IVectorView<VoiceInformation *> *list = 0; IVoiceInformation *v = 0, *w = 0; UINT32 n = 0; ISpeechSynthesizer *s; HSTRING a, b, c; HRESULT hr;
    hr = RoGetActivationFactory(Text(L"Windows.Media.SpeechSynthesis.SpeechSynthesizer").h, __uuidof(IInstalledVoicesStatic), (void **)&all); printf("installed voices %lx\n", hr); if (hr) return;
    hr = all->get_AllVoices(&list); if (list) list->get_Size(&n); printf("all voices %lx, some %d\n", hr, n > 0);
    for (UINT32 i = 0; i < n && i < 1; i++) { list->GetAt(i, &v); voice("first", v); }
    hr = list->GetAt(n, &w); printf("past the end %08lx %d\n", hr, w != 0);
    v = 0; hr = all->get_DefaultVoice(&v); printf("default %lx\n", hr); voice("default", v);
    if (!(s = speaker())) return;
    w = 0; hr = s->get_Voice(&w); printf("voice of a new one %lx\n", hr); voice("voice", w);
    if (v && w) { v->get_Id(&a); w->get_Id(&b); INT32 r = 9; WindowsCompareStringOrdinal(a, b, &r); printf("it is the default %d, same object %d\n", r == 0, v == w); }
    hr = s->put_Voice(0); printf("no voice %08lx\n", hr); list->GetAt(n - 1, &v); hr = s->put_Voice(v); printf("last voice %lx\n", hr); w = 0; s->get_Voice(&w); w->get_Id(&b); v->get_Id(&c); { INT32 r = 9; WindowsCompareStringOrdinal(c, b, &r); printf("it is the last %d\n", r == 0); }
    IClosable *close; printf("closable %lx", ask(s, &close)); if (close) { hr = close->Close(); printf(" close %lx", hr); w = 0; hr = s->get_Voice(&w); printf(" then voice %08lx %d\n", hr, w != 0); IAsyncOperation<SpeechSynthesisStream *> *op = 0; hr = s->SynthesizeTextToStreamAsync(Text(L"a").h, &op); printf("speak after close %08lx %d\n", hr, op != 0); }
}
static void options(void)
{
    ISpeechSynthesizer *s = speaker(); ISpeechSynthesizer2 *s2; ISpeechSynthesizerOptions *o = 0; ISpeechSynthesizerOptions2 *o2; ISpeechSynthesizerOptions3 *o3; boolean w = 9, t = 9; DOUBLE v = -1, r = -1, p = -1; HRESULT hr; if (!s) return;
    printf("second interface %lx\n", ask(s, &s2)); if (!s2) return; hr = s2->get_Options(&o); printf("options %lx\n", hr); if (!o) return;
    o->get_IncludeWordBoundaryMetadata(&w); o->get_IncludeSentenceBoundaryMetadata(&t); printf("word marks %d sentence marks %d\n", w, t); ISpeechSynthesizerOptions *again = 0; s2->get_Options(&again); printf("same options object %d\n", again == o);
    printf("volume and so on %lx\n", ask(o, &o2)); if (o2) { o2->get_AudioVolume(&v); o2->get_SpeakingRate(&r); o2->get_AudioPitch(&p); printf("volume %g rate %g pitch %g\n", v, r, p);
        static const double vol[] = { 0, 0.5, 1, 1.01, -0.1 }, rate[] = { 0.5, 6, 0.49, 6.1, 2 }, pitch[] = { 0, 2, -0.1, 2.1, 1.5 };
        for (int i = 0; i < 5; i++) { HRESULT a = o2->put_AudioVolume(vol[i]), b = o2->put_SpeakingRate(rate[i]), c = o2->put_AudioPitch(pitch[i]); o2->get_AudioVolume(&v); o2->get_SpeakingRate(&r); o2->get_AudioPitch(&p); printf("put %g %08lx %g, %g %08lx %g, %g %08lx %g\n", vol[i], a, v, rate[i], b, r, pitch[i], c, p); } }
    printf("silence %lx\n", ask(o, &o3)); if (o3) { SpeechAppendedSilence a = (SpeechAppendedSilence)9; SpeechPunctuationSilence b = (SpeechPunctuationSilence)9; o3->get_AppendedSilence(&a); o3->get_PunctuationSilence(&b); printf("appended %d punctuation %d\n", a, b); }
}
static int near_to(double a, double b) { return fabs(a - b) <= b * 0.35; }
static double stream(const char *what, IUnknown *op, int quiet)
{
    IAsyncOperation<SpeechSynthesisStream *> *o = (IAsyncOperation<SpeechSynthesisStream *> *)op; ISpeechSynthesisStream *st = 0; int state = 9; HRESULT hr; if (!o) return 0;
    hr = finish(o, &state); printf("%s: state %d error %08lx\n", what, state, hr); hr = o->GetResults(&st); if (!st) { printf("   no stream %08lx\n", hr); return 0; }
    IRandomAccessStream *ra; IContentTypeProvider *ct; HSTRING type = 0; UINT64 size = 0, at = 9; boolean rd = 9, wr = 9; ask(st, &ra); ask(st, &ct); ct->get_ContentType(&type); ra->get_Size(&size); ra->get_Position(&at); ra->get_CanRead(&rd); ra->get_CanWrite(&wr);
    if (!quiet) printf("   type %ls, at %d, read %d write %d\n", raw(type), (int)at, rd, wr);
    IBufferFactory *bf; IBuffer *b = 0, *got = 0; RoGetActivationFactory(Text(L"Windows.Storage.Streams.Buffer").h, __uuidof(IBufferFactory), (void **)&bf); bf->Create((UINT32)size, &b); IInputStream *in; ask(st, &in); IAsyncOperationWithProgress<IBuffer *, UINT32> *rop = 0; in->ReadAsync(b, (UINT32)size, InputStreamOptions_None, &rop); finish(rop, &state); rop->GetResults(&got);
    IUnknown *by = 0; static const GUID iid = { 0x905a0fef, 0xbc53, 0x11df, { 0x8c, 0x49, 0, 0x1e, 0x4f, 0xc6, 0x86, 0xda } }; BYTE *d = 0; UINT32 len = 0; got->QueryInterface(iid, (void **)&by); (*(HRESULT (STDMETHODCALLTYPE ***)(void *, BYTE **))by)[3](by, &d); got->get_Length(&len);
    DWORD rate = *(DWORD *)(d + 24), bytes = *(DWORD *)(d + 28); DWORD at2 = 12, dl = 0; while (at2 + 8 <= len && memcmp(d + at2, "data", 4)) at2 += 8 + *(DWORD *)(d + at2 + 4); if (at2 + 8 <= len) dl = *(DWORD *)(d + at2 + 4);
    if (!quiet) printf("   %.4s %.4s, riff size is the rest %d, format tag %d channels %d rate %lu bits %d, format chunk %lu, data at %lu, is the rest %d\n", d, d + 8, *(DWORD *)(d + 4) == len - 8, *(WORD *)(d + 20), *(WORD *)(d + 22), rate, *(WORD *)(d + 34), *(DWORD *)(d + 16), at2, dl == len - at2 - 8);
    IVectorView<ABI::Windows::Media::IMediaMarker *> *marks = 0; UINT32 nm = 0; hr = st->get_Markers(&marks); if (marks) marks->get_Size(&nm); printf("   markers %lx %u\n", hr, nm);
    for (UINT32 i = 0; i < nm && i < 8; i++) { ABI::Windows::Media::IMediaMarker *m = 0; HSTRING k = 0, x = 0; TimeSpan t = { -1 }; marks->GetAt(i, &m); m->get_MediaMarkerType(&k); m->get_Text(&x); m->get_Time(&t); printf("      [%ls] [%ls] in time %d\n", raw(k), raw(x), t.Duration >= 0 && t.Duration / 1e7 <= dl / (double)bytes); }
    return bytes ? dl / (double)bytes : 0;
}
static void speak(void)
{
    ISpeechSynthesizer *s = speaker(); ISpeechSynthesizer2 *s2; ISpeechSynthesizerOptions *o; ISpeechSynthesizerOptions2 *o2; IAsyncOperation<SpeechSynthesisStream *> *op; HRESULT hr; double one, two; if (!s) return; ask(s, &s2); s2->get_Options(&o); ask(o, &o2);
    op = 0; hr = s->SynthesizeTextToStreamAsync(Text(L"Hello there, this is a test.").h, &op); printf("text %08lx\n", hr); one = stream("text", op, 0); printf("   about two seconds %d\n", one > 1 && one < 5);
    op = 0; hr = s->SynthesizeTextToStreamAsync(0, &op); printf("no text %08lx\n", hr); if (!hr) stream("no text", op, 0);
    op = 0; hr = s->SynthesizeTextToStreamAsync(Text(L"   ").h, &op); printf("spaces %08lx\n", hr); if (!hr) stream("spaces", op, 1);
    o2->put_SpeakingRate(2); op = 0; s->SynthesizeTextToStreamAsync(Text(L"Hello there, this is a test.").h, &op); two = stream("twice as fast", op, 1); printf("   about half %d\n", near_to(two, one / 2)); o2->put_SpeakingRate(1);
    o->put_IncludeWordBoundaryMetadata(1); op = 0; s->SynthesizeTextToStreamAsync(Text(L"One two. Three four.").h, &op); stream("word marks", op, 1);
    o->put_IncludeWordBoundaryMetadata(0); o->put_IncludeSentenceBoundaryMetadata(1); op = 0; s->SynthesizeTextToStreamAsync(Text(L"One two. Three four.").h, &op); stream("sentence marks", op, 1);
}
static void ssml(void)
{
    ISpeechSynthesizer *s = speaker(); IAsyncOperation<SpeechSynthesisStream *> *op; HRESULT hr; if (!s) return;
    static const WCHAR *t[] = { L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>Hello there, this is a test.</speak>",
        L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>Hello <mark name='here'/> there. <break time='1000ms'/> End.</speak>",
        L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><prosody rate='fast' pitch='high'>Quick.</prosody></speak>",
        L"not xml", L"<speak>no version</speak>", L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>open", L"" };
    for (int i = 0; i < 7; i++) { char name[20]; op = 0; hr = s->SynthesizeSsmlToStreamAsync(Text(t[i]).h, &op); printf("ssml %d %08lx\n", i, hr); sprintf(name, "ssml %d", i); if (!hr) stream(name, op, 1); }
}
static void sapi(void)
{
    ISpObjectTokenCategory *cat; IEnumSpObjectTokens *list = 0; ISpObjectToken *t = 0; ULONG n = 0; WCHAR *x = 0; HRESULT hr; ISpVoice *v;
    hr = CoCreateInstance(CLSID_SpObjectTokenCategory, 0, CLSCTX_ALL, __uuidof(ISpObjectTokenCategory), (void **)&cat); printf("category %lx\n", hr); hr = cat->SetId(SPCAT_VOICES, FALSE); hr = cat->EnumTokens(0, 0, &list); if (list) list->GetCount(&n); printf("voices %lx, some %d\n", hr, n > 0);
    hr = cat->GetDefaultTokenId(&x); printf("default token %lx, a voice %d\n", hr, x && wcsstr(x, L"\\Voices\\Tokens\\") != 0);
    for (ULONG i = 0; i < n && i < 1; i++)
    {
        ISpDataKey *k = 0; list->Next(1, &t, 0); x = 0; t->GetId(&x); printf("id in the machine's %d\n", x && !wcsncmp(x, L"HKEY_LOCAL_MACHINE\\", 19)); x = 0; hr = t->GetStringValue(0, &x); printf("plain value %lx %d\n", hr, x && *x); x = 0; hr = t->GetStringValue(L"CLSID", &x); printf("CLSID %lx %d\n", hr, x && *x == '{');
        hr = t->OpenKey(L"Attributes", &k); printf("attributes %lx\n", hr); static const WCHAR *a[] = { L"Name", L"Gender", L"Age", L"Language", L"Vendor", L"Version" }; for (int j = 0; j < 6 && k; j++) { x = 0; hr = k->GetStringValue(a[j], &x); printf("   %ls %lx %d\n", a[j], hr, x && *x); }
        WCHAR lang[20] = L""; hr = k->GetStringValue(L"Language", &x); lstrcpynW(lang, x ? x : L"", 20); printf("   the language is a number in hex %d\n", wcstoul(lang, 0, 16) != 0);
    }
    hr = cat->EnumTokens(L"Language=999", 0, &list); n = 9; if (list) list->GetCount(&n); printf("none speaks that: %lx %lu\n", hr, n);
    hr = CoCreateInstance(CLSID_SpVoice, 0, CLSCTX_ALL, __uuidof(ISpVoice), (void **)&v); printf("voice %lx\n", hr); USHORT vol = 0; long rate = 99; v->GetVolume(&vol); v->GetRate(&rate); printf("volume %u rate %ld\n", vol, rate); printf("volume 101 %08lx, rate 11 %08lx", v->SetVolume(101), v->SetRate(11)); v->GetRate(&rate); printf(" now %ld\n", rate); v->SetRate(0);
    t = 0; hr = v->GetVoice(&t); printf("its voice %lx %d\n", hr, t != 0);
    IStream *mem; ISpStream *st; WAVEFORMATEX f = { WAVE_FORMAT_PCM, 1, 22050, 44100, 2, 16, 0 }; CreateStreamOnHGlobal(0, TRUE, &mem); CoCreateInstance(CLSID_SpStream, 0, CLSCTX_ALL, __uuidof(ISpStream), (void **)&st); hr = st->SetBaseStream(mem, SPDFID_WaveFormatEx, &f); printf("stream %lx\n", hr); hr = v->SetOutput(st, FALSE); printf("output %lx\n", hr);
    ULONGLONG all = SPFEI(SPEI_START_INPUT_STREAM) | SPFEI(SPEI_END_INPUT_STREAM) | SPFEI(SPEI_WORD_BOUNDARY) | SPFEI(SPEI_SENTENCE_BOUNDARY) | SPFEI(SPEI_TTS_BOOKMARK); v->SetInterest(all, all);
    static const WCHAR *say[] = { L"Hello there, this is a test.", L"<sapi>One <bookmark mark='7'/> two.</sapi>", L"" }; static const DWORD how[] = { SPF_DEFAULT, SPF_IS_XML, SPF_DEFAULT };
    for (int i = 0; i < 3; i++)
    {
        LARGE_INTEGER z = { { 0 } }; ULARGE_INTEGER a, b; ULONG no = 9; mem->Seek(z, STREAM_SEEK_END, &a); hr = v->Speak(say[i], how[i], &no); mem->Seek(z, STREAM_SEEK_END, &b); double sec = (b.QuadPart - a.QuadPart) / 44100.0; printf("speak %d: %08lx, wrote some %d, sensible %d\n", i, hr, sec > 0, sec > 0.3 && sec < 6); 
        SPEVENT e; ULONG g; while (v->GetEvents(1, &e, &g) == S_OK && g) { printf("   event %d", e.eEventId); if (e.eEventId == SPEI_WORD_BOUNDARY || e.eEventId == SPEI_SENTENCE_BOUNDARY) printf(" at %d long %d", (int)e.lParam, (int)e.wParam); if (e.eEventId == SPEI_TTS_BOOKMARK) printf(" %ls %d", (WCHAR *)e.lParam, (int)e.wParam); printf("\n"); }
        SPVOICESTATUS vs; v->GetStatus(&vs, 0); printf("   status: running %lu, last %08lx\n", vs.dwRunningState, vs.hrLastResult);
    }
    hr = v->Speak(L"Later.", SPF_ASYNC, 0); printf("later %08lx", hr); hr = v->WaitUntilDone(20000); printf(" done %lx\n", hr); hr = v->Speak(0, SPF_PURGEBEFORESPEAK, 0); printf("purge %08lx\n", hr);
}
int main(int argc, char **argv)
{
    static const struct { const char *n; void (*f)(void); } t[] = { { "winrt", winrt }, { "options", options }, { "speak", speak }, { "ssml", ssml }, { "sapi", sapi } };
    setvbuf(stdout, 0, _IONBF, 0); RoInitialize(RO_INIT_MULTITHREADED); for (int i = 0; i < 5; i++) if (argc > 1 && !strcmp(argv[1], t[i].n)) t[i].f();
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
