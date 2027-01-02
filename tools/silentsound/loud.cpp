/* SPDX-License-Identifier: MIT
 * SAPI on a sound device: that speaking takes the time it takes, and that what is told comes when it is heard.  Needs a
 * device; tools/silentsound has one that nobody hears. */
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <sapi.h>
#include <sperror.h>
static DWORD t0; static ISpVoice *v;
static DWORD since(void) { return GetTickCount() - t0; }
static void listen(const char *what, DWORD most)
{
    SPEVENT e; ULONG g; DWORD from = since(); BOOL end = FALSE; printf("%s:", what);
    while (!end && since() - from < most) { v->WaitForNotifyEvent(50); while (v->GetEvents(1, &e, &g) == S_OK && g) { DWORD at = since(); printf(" %d@%lu", e.eEventId, at / 100); if (e.eEventId == SPEI_WORD_BOUNDARY) { SPVOICESTATUS s; v->GetStatus(&s, 0); printf(s.ulInputWordPos == e.lParam ? "" : "(status elsewhere)"); } if (e.eEventId == SPEI_END_INPUT_STREAM) end = TRUE; if (e.elParamType == SPET_LPARAM_IS_TOKEN) ((IUnknown *)e.lParam)->Release(); else if (e.elParamType == SPET_LPARAM_IS_STRING) CoTaskMemFree((void *)e.lParam); } }
    printf("\n");
}
int main(void)
{
    HRESULT hr; SPVOICESTATUS s; ISpObjectToken *t = 0; LPWSTR id = 0; ULONG n = 0;
    CoInitializeEx(0, COINIT_MULTITHREADED); hr = CoCreateInstance(CLSID_SpVoice, 0, CLSCTX_ALL, __uuidof(ISpVoice), (void **)&v); printf("devices %u voice %08lx\n", waveOutGetNumDevs(), hr);
    ULONGLONG all = SPFEI_ALL_TTS_EVENTS; v->SetInterest(all, all); v->SetNotifyWin32Event(); hr = v->SetOutput(0, TRUE); printf("output %08lx\n", hr); hr = v->GetOutputObjectToken(&t); printf("token %08lx %d\n", hr, t != 0); if (t && !t->GetId(&id)) printf("%ls\n", id);
    t0 = GetTickCount(); hr = v->Speak(L"Hello there my friend. How <bookmark mark='5'/> are you today?", SPF_ASYNC | SPF_IS_XML, 0); printf("speak %08lx\n", hr); listen("plain", 20000); hr = v->WaitUntilDone(5000); printf("done %08lx after %lu\n", hr, since() / 100);
    t0 = GetTickCount(); hr = v->Speak(L"Hello there my friend. How are you today?", 0, 0); printf("sync %08lx took %lu\n", hr, since() / 100); listen("sync", 100);
    t0 = GetTickCount(); v->Speak(L"Hello there my friend. How are you today?", SPF_ASYNC, 0); Sleep(1000); v->Pause(); printf("paused at %lu\n", since() / 100); listen("paused", 1500); v->GetStatus(&s, 0); printf("running %lu\n", s.dwRunningState); v->Resume(); listen("resumed", 20000);
    t0 = GetTickCount(); v->Speak(L"Hello there my friend. How are you today?", SPF_ASYNC, 0); Sleep(1000); hr = v->Speak(0, SPF_PURGEBEFORESPEAK, 0); printf("thrown away %08lx at %lu\n", hr, since() / 100); listen("purged", 1000); hr = v->WaitUntilDone(1000); printf("done %08lx\n", hr);
    t0 = GetTickCount(); v->Speak(L"One two three. Four five six. Seven eight nine. Ten eleven twelve.", SPF_ASYNC, 0); Sleep(900); hr = v->Skip(L"SENTENCE", 2, &n); printf("skip %08lx %lu at %lu\n", hr, n, since() / 100); listen("skipped", 20000);
    t0 = GetTickCount(); v->Speak(L"One.", SPF_ASYNC, 0); v->Speak(L"Two.", SPF_ASYNC, 0); listen("first", 20000); listen("second", 20000);
    v->Release(); printf("gone\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
