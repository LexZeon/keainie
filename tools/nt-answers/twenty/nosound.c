/* 没有发声的设备时 XAudio2 每一步答什么（文档「IXAudio2::CreateMasteringVoice」「CreateSourceVoice」） */
#define COBJMACROS
#define _WIN32_WINNT 0x0A00
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <xaudio2.h>
#include <mmdeviceapi.h>
typedef HRESULT (WINAPI *create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);
static void ask(const char *name)
{
    IXAudio2 *x = 0, *other = 0; IXAudio2MasteringVoice *m; IXAudio2SourceVoice *s; IXAudio2SubmixVoice *sub; HRESULT hr; HMODULE lib = LoadLibraryA(name);
    create_fn create = lib ? (create_fn)GetProcAddress(lib, "XAudio2Create") : 0; XAUDIO2_PERFORMANCE_DATA data;
    WAVEFORMATEX f = { WAVE_FORMAT_PCM, 2, 44100, 176400, 4, 16, 0 };
    if (!create) { printf("%s no\n", name); return; }
    hr = create(&x, 0, XAUDIO2_DEFAULT_PROCESSOR); printf("%s create %lx %d\n", name, hr, !!x); if (!x) return;
    m = (void *)0x1234; hr = IXAudio2_CreateMasteringVoice(x, &m, 0, 0, 0, 0, 0, AudioCategory_GameEffects); printf("master default %lx %s\n", hr, !m ? "null" : m == (void *)0x1234 ? "same" : "one");
    m = (void *)0x1234; hr = IXAudio2_CreateMasteringVoice(x, &m, 2, 44100, 0, 0, 0, AudioCategory_GameEffects); printf("master 2x44100 %lx %s\n", hr, !m ? "null" : m == (void *)0x1234 ? "same" : "one");
    m = (void *)0x1234; hr = IXAudio2_CreateMasteringVoice(x, &m, 0, 0, 0, L"nothing", 0, AudioCategory_GameEffects); printf("master named %lx %s\n", hr, !m ? "null" : m == (void *)0x1234 ? "same" : "one");
    s = (void *)0x1234; hr = IXAudio2_CreateSourceVoice(x, &s, &f, 0, 2.0f, 0, 0, 0); printf("source %lx %s\n", hr, !s ? "null" : s == (void *)0x1234 ? "same" : "one");
    sub = (void *)0x1234; hr = IXAudio2_CreateSubmixVoice(x, &sub, 2, 44100, 0, 0, 0, 0); printf("submix %lx %s\n", hr, !sub ? "null" : sub == (void *)0x1234 ? "same" : "one");
    if (sub && sub != (void *)0x1234) {
        XAUDIO2_SEND_DESCRIPTOR d = { 0, (IXAudio2Voice *)sub }; XAUDIO2_VOICE_SENDS sends = { 1, &d };
        s = (void *)0x1234; hr = IXAudio2_CreateSourceVoice(x, &s, &f, 0, 2.0f, 0, &sends, 0); printf("source to submix %lx %s\n", hr, !s ? "null" : s == (void *)0x1234 ? "same" : "one");
    }
    hr = IXAudio2_StartEngine(x); printf("start %lx\n", hr); IXAudio2_StopEngine(x);
    memset(&data, 0x11, sizeof data); IXAudio2_GetPerformanceData(x, &data); printf("voices %u %u\n", data.ActiveSourceVoiceCount, data.TotalSourceVoiceCount);
    printf("commit %lx\n", IXAudio2_CommitChanges(x, 0));
    fflush(stdout);
}
int main(int n, char **v)
{
    IMMDeviceEnumerator *e; IMMDevice *d = 0; HRESULT hr; (void)n;
    CoInitializeEx(0, COINIT_MULTITHREADED);
    if (!strcmp(v[1], "device")) {
        hr = CoCreateInstance(&CLSID_MMDeviceEnumerator, 0, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&e); printf("enumerator %lx\n", hr);
        if (hr) return 0;
        hr = IMMDeviceEnumerator_GetDefaultAudioEndpoint(e, eRender, eConsole, &d); printf("default %lx %d\n", hr, !!d);
    } else ask(v[1]);
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
