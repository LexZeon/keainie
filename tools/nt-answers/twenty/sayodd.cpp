/* SPDX-License-Identifier: MIT
 * SAPI: markup that is broken or odd, pausing twice, and what is left when everything is thrown away. */
#include <initguid.h>
#include <cguid.h>
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <sapi.h>
#include <sperror.h>
#ifdef __MINGW32__
extern "C" const GUID SPDFID_WaveFormatEx = { 0xc31adbae, 0x527f, 0x4ff5, { 0xa2, 0x30, 0xf6, 0x2b, 0xb6, 0x1f, 0xf7, 0x0c } };
#endif
#define UNK(o) ((IUnknown *)(o))
static ISpVoice *voice_to(IStream **mem, int interest)
{
    ISpVoice *v = 0; ISpStream *st; WAVEFORMATEX f = { WAVE_FORMAT_PCM, 1, 22050, 44100, 2, 16, 0 }; CoCreateInstance(CLSID_SpVoice, 0, CLSCTX_ALL, __uuidof(ISpVoice), (void **)&v); CreateStreamOnHGlobal(0, TRUE, mem);
    CoCreateInstance(CLSID_SpStream, 0, CLSCTX_ALL, __uuidof(ISpStream), (void **)&st); st->SetBaseStream(*mem, SPDFID_WaveFormatEx, &f); v->SetOutput(st, FALSE); if (interest) { ULONGLONG all = SPFEI(SPEI_START_INPUT_STREAM) | SPFEI(SPEI_END_INPUT_STREAM) | SPFEI(SPEI_VOICE_CHANGE) | SPFEI(SPEI_TTS_BOOKMARK) | SPFEI(SPEI_WORD_BOUNDARY) | SPFEI(SPEI_SENTENCE_BOUNDARY); v->SetInterest(all, all); } return v;
}
static double written(IStream *m) { LARGE_INTEGER z = { { 0 } }; ULARGE_INTEGER a; static ULONGLONG last; static IStream *of; if (of != m) { of = m; last = 0; } m->Seek(z, STREAM_SEEK_END, &a); double s = (a.QuadPart - last) / 44100.0; last = a.QuadPart; return s; }
static void events(ISpVoice *v)
{
    SPEVENT e; ULONG g; while (v->GetEvents(1, &e, &g) == S_OK && g) { printf("   event %d type %d stream %lu", e.eEventId, e.elParamType, e.ulStreamNum); if (e.eEventId == SPEI_WORD_BOUNDARY || e.eEventId == SPEI_SENTENCE_BOUNDARY) printf(" at %d long %d", (int)e.lParam, (int)e.wParam); if (e.eEventId == SPEI_TTS_BOOKMARK) printf(" %ls %d", (WCHAR *)e.lParam, (int)e.wParam); printf("\n"); }
}
static void broken(void)
{
    static const WCHAR *const c[] = { L"<rate speed='5'>Hello there.", L"Hello there.</rate>", L"<b>Hello</c> there.", L"<rate speed='5'><volume level='50'>Hello</rate> there.</volume>", L"Hello </b> there.", L"<rate speed=5>Hello there.</rate>", L"<rate>Hello there.</rate>",
        L"<rate speed='fast'>Hello there.</rate>", L"<rate absspeed='50'>Hello there.</rate>", L"<RATE SPEED='5'>Hello there.</RATE>", L"<rate speed='5'>Hello there.</RATE>", L"<!-- no --> Hello there.", L"<?xml version='1.0'?> Hello there.", L"Hello &amp there.", L"Hello &nbsp; there.",
        L"Hello & there.", L"Hello &#65; there.", L"Hello &#x42; there.", L"2 < 3 there.", L"Hello < there.", L"Hello <", L"<", L"<>Hello there.", L"<rate speed='5'/", L"<b a='1>2'>Hello</b> there.", L"<silence/>Hello there.", L"<silence msec='-5'/>Hello there.", L"<silence msec='70000'/>Hello there.",
        L"<bookmark/>Hello there.", L"<bookmark mark=''/>Hello there.", L"<volume level='200'>Hello there.</volume>", L"<volume>Hello there.</volume>", L"<pitch>Hello there.</pitch>", L"<pitch absmiddle='5'>Hello there.</pitch>", L"<emph/>Hello there.", L"<spell/>Hello there.",
        L"<pron sym='h eh 1 l ow'/> there.", L"<pron sym='h eh 1 l ow'>Hello</pron> there.", L"<pron sym='zz qq'/> there.", L"<pron/> there.", L"<partofsp part='nonsense'>Hello</partofsp> there.", L"<partofsp>Hello</partofsp> there.", L"<context id='nonsense'>Hello</context> there.", L"<context>Hello</context> there.",
        L"<lang langid='409'>Hello</lang> there.", L"<lang langid='zz'>Hello</lang> there.", L"<lang>Hello</lang> there.", L"<voice>Hello</voice> there.", L"<voice required='Gender=Female' optional='x=y'>Hello</voice> there.", L"<voice optional='Gender=None'>Hello</voice> there.", L"<section>Hello</section> there.", L"<p>Hello</p> there.", L"Hello\r\n\r\nthere.", L"   ", L"<sapi></sapi>", L"<sapi>Hello there.", L"x<sapi>Hello</sapi> there.", L"<![CDATA[Hello]]> there.", L"Hello ]]> there.", L"Hello \x1 there." };
    IStream *m; ISpVoice *v = voice_to(&m, 1); for (int i = 0; i < ARRAYSIZE(c); i++) { ULONG no = 9; HRESULT hr = v->Speak(c[i], SPF_IS_XML, &no); double s = written(m); printf("%d: %08lx %s\n", i, hr, !s ? "nothing" : "something"); events(v); }
}
/* without saying it is markup */
static void plain(void)
{
    static const struct { const WCHAR *t; DWORD f; } c[] = { { L"<b>Hello</c> there.", 0 }, { L" \r\n<rate speed='5'>Hello there.</rate>", 0 }, { L"<rate speed='5'>Hello there.", 0 }, { L"< Hello there.", 0 }, { L"<speak>Hello there.</speak>", 0 }, { L"<speak version='1.0'>Hello there.</speak>", SPF_IS_XML }, { L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis'>Hello there.</speak>", SPF_IS_XML },
        { L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>Hello <b>there</speak>", SPF_IS_XML }, { L"<rate speed='5'>Hello there.</rate>", SPF_IS_XML | SPF_PARSE_SSML }, { L"<rate speed='5'>Hello there.</rate>", SPF_PARSE_SAPI }, { L"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>Hello there.</speak>", SPF_IS_XML | SPF_PARSE_SAPI }, { L"Hello there.", SPF_PARSE_SSML }, { L"Hello there.", SPF_IS_XML }, { L"Hello there.", SPF_IS_XML | SPF_PARSE_SSML }, { L"Hello there.", 0x400 }, { L"Hello there.", SPF_IS_XML | SPF_IS_NOT_XML }, { L"Hello there.", SPF_PARSE_SSML | SPF_PARSE_SAPI } };
    IStream *m; ISpVoice *v = voice_to(&m, 1); for (int i = 0; i < ARRAYSIZE(c); i++) { ULONG no = 9; HRESULT hr = v->Speak(c[i].t, c[i].f, &no); double s = written(m); printf("%d: %08lx %s\n", i, hr, !s ? "nothing" : "something"); events(v); }
}
static void status(ISpVoice *v, const char *when) { SPVOICESTATUS s; LPWSTR b = 0; HRESULT hr = v->GetStatus(&s, &b); printf("%s: %08lx running %lu current %lu queued %lu last %08lx word %lu+%lu sentence %lu+%lu mark [%ls] %ld\n", when, hr, s.dwRunningState, s.ulCurrentStream, s.ulLastStreamQueued, s.hrLastResult, s.ulInputWordPos, s.ulInputWordLen, s.ulInputSentPos, s.ulInputSentLen, b ? b : L"(none)", s.lBookmarkId); CoTaskMemFree(b); }
static void purge(void)
{
    IStream *m; ISpVoice *v = voice_to(&m, 1); HRESULT hr; ULONG no = 9; HANDLE done; status(v, "before");
    printf("nothing, purge %08lx", v->Speak(0, SPF_PURGEBEFORESPEAK, &no)); printf(" %lu\n", no); printf("empty, purge %08lx", v->Speak(L"", SPF_PURGEBEFORESPEAK, &no)); printf(" %lu\n", no); events(v);
    printf("nothing %08lx\n", v->Speak(0, 0, &no)); no = 9; printf("empty %08lx", v->Speak(L"", 0, &no)); printf(" %lu\n", no); events(v); status(v, "after empty");
    printf("pause %08lx %08lx\n", v->Pause(), v->Pause()); no = 9; printf("speak %08lx", v->Speak(L"One <bookmark mark='7x'/> two.", SPF_ASYNC | SPF_IS_XML, &no)); printf(" %lu\n", no); no = 9; printf("speak %08lx", v->Speak(L"Three.", SPF_ASYNC, &no)); printf(" %lu\n", no); Sleep(300); status(v, "paused twice"); events(v);
    hr = v->Resume(); printf("resume %08lx", hr); hr = v->WaitUntilDone(700); printf(" wait %08lx\n", hr); status(v, "resumed once"); hr = v->Resume(); printf("resume %08lx", hr); hr = v->WaitUntilDone(20000); printf(" wait %08lx\n", hr); status(v, "resumed twice"); events(v);
    v->Pause(); v->Speak(L"Four.", SPF_ASYNC, &no); v->Speak(L"Five.", SPF_ASYNC, &no); v->Speak(L"Six.", SPF_ASYNC, &no); Sleep(200); no = 9; printf("purge while paused %08lx", v->Speak(0, SPF_ASYNC | SPF_PURGEBEFORESPEAK, 0)); printf(" wait %08lx\n", v->WaitUntilDone(1000)); status(v, "thrown away"); events(v);
    no = 9; printf("speak %08lx", v->Speak(L"Seven.", SPF_ASYNC | SPF_PURGEBEFORESPEAK, &no)); printf(" %lu wait %08lx\n", no, v->WaitUntilDone(500)); status(v, "still paused"); hr = v->Resume(); printf("resume %08lx", hr); hr = v->WaitUntilDone(20000); printf(" wait %08lx\n", hr); status(v, "done"); events(v);
    done = v->SpeakCompleteEvent(); printf("complete %d\n", done && WaitForSingleObject(done, 0) == 0); v->Release(); (void)hr;
}
static LONG WINAPI fell(EXCEPTION_POINTERS *p) { printf("fell %08lx\n", p->ExceptionRecord->ExceptionCode); fflush(stdout); TerminateProcess(GetCurrentProcess(), 3); return 0; }
static DWORD WINAPI late(void *) { Sleep(70000); printf("too late\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 4); return 0; }
int main(int argc, char **argv)
{
    const char *s = argc > 1 ? argv[1] : ""; SetUnhandledExceptionFilter(fell); CreateThread(0, 0, late, 0, 0, 0); CoInitializeEx(0, COINIT_MULTITHREADED);
    if (!strcmp(s, "broken")) broken(); else if (!strcmp(s, "plain")) plain(); else if (!strcmp(s, "purge")) purge(); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
