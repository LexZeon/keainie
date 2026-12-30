// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 Automatic Stream Routing、Recovering from an Invalid-Device Error。
// 只用内存里的端点和缓冲，不能链接 CoreAudio、AudioToolbox 或授权实现。
#include <time.h>
#include <sys/resource.h>
#undef TRACE
#undef WARN
#undef FIXME
#undef ERR_
#define TRACE(...) ((void)0)
#define WARN(...) ((void)0)
#define FIXME(...) ((void)0)
#define ERR_(x) TRACE
/* Apple AudioObjectGetPropertyData：出错和成功读到 kAudioObjectUnknown 分开测。
 * 设备表为空或仅有一只尚未就绪的设备，字符串操作也不接系统。 */
static int snapshot;
static OSStatus fake_size(AudioObjectID id, const AudioObjectPropertyAddress *addr, UInt32 *bytes)
{
    if (addr->mSelector != kAudioHardwarePropertyDevices) return kAudioHardwareBadDeviceError;
    *bytes = snapshot == 3 ? sizeof(AudioDeviceID) : 0;
    return noErr;
}
static OSStatus fake_data(AudioObjectID id, const AudioObjectPropertyAddress *addr, void *data)
{
    if (!snapshot) return kAudioHardwareBadDeviceError;
    *(AudioDeviceID *)data = snapshot == 2 ? 1 : kAudioObjectUnknown;
    return noErr;
}
#define AudioObjectGetPropertyDataSize(id,a,n,p,b) fake_size(id,a,b)
#define AudioObjectGetPropertyData(id,a,n,p,b,d) fake_data(id,a,d)
#define CFStringGetLength(s) 0
#define CFStringGetBytes(s,r,e,l,x,b,n,u) ((void)0)
#define CFStringGetCharacters(...) ((void)0)
#define CFRelease(...) ((void)0)
#undef WINE_DECLARE_DEBUG_CHANNEL
#define WINE_DECLARE_DEBUG_CHANNEL(x)
#define CoreAudio_get_capture_authorization_status() AUTHORIZED
#define CoreAudio_request_capture_authorization() DENIED
#define AudioUnitSetProperty(...) 0
#define AudioUnitInitialize(...) 0
#define AudioUnitUninitialize(...) ((void)0)
#define AudioOutputUnitStart(...) 0
#define AudioOutputUnitStop(...) ((void)0)
#define AudioComponentInstanceDispose(...) ((void)0)
#define AudioConverterDispose(...) ((void)0)
#define AudioConverterFillComplexBuffer(...) (-1)
#define AudioUnitRender(...) (-1)
#define NtAllocateVirtualMemory(p,b,z,s,t,f) ((*(b) = malloc(*(s))) == NULL)
#define NtFreeVirtualMemory(p,b,s,f) free(*(b))
#define NtWaitForSingleObject(...) ((void)0)
#define NtClose(...) ((void)0)
#define NtSetEvent(...) ((void)0)
static AudioObjectPropertyListenerProc listener;
static int listeners;
static OSStatus listen_mock(AudioObjectID object, const AudioObjectPropertyAddress *a,
                            AudioObjectPropertyListenerProc proc, void *ctx)
{
    if (object != kAudioObjectSystemObject || a->mScope != kAudioObjectPropertyScopeGlobal) return -1;
    if (a->mSelector == kAudioHardwarePropertyDevices) listeners |= 1;
    if (a->mSelector == kAudioHardwarePropertyDefaultInputDevice) listeners |= 2;
    if (a->mSelector == kAudioHardwarePropertyDefaultOutputDevice) listeners |= 4;
    listener = proc;
    return noErr;
}
#define AudioObjectAddPropertyListener listen_mock
#define AudioObjectRemovePropertyListener(...) 0
static AudioDeviceID dev_id_from_device(const char *uid) { return *uid - '0'; }
static AudioDeviceID refuse;
static AudioComponentInstance get_audiounit(EDataFlow flow, AudioDeviceID id)
{
    return id == refuse ? NULL : (AudioComponentInstance)(uintptr_t)id;
}
static HRESULT ca_setup_audiounit(EDataFlow flow, AudioComponentInstance unit,
        const WAVEFORMATEX *fmt, AudioStreamBasicDescription *desc, AudioConverterRef *converter)
{
    desc->mFormatID = kAudioFormatLinearPCM;
    desc->mSampleRate = (uintptr_t)unit == 1 ? 48000 : 44100;
    if (flow == eCapture) *converter = (AudioConverterRef)unit;
    return S_OK;
}
/* 驱动 */
#define CHECK(x) do { if (!(x)) { fprintf(stderr,"失败 %d %s\n",__LINE__,#x); return 1; } } while(0)
static WAVEFORMATEX fmt = {WAVE_FORMAT_PCM,2,48000,192000,4,16,0};
static char uid[] = "1";
static UINT32 channels;
static stream_handle handle;
static int narrow;

static stream_handle open_stream(EDataFlow flow, DWORD flags)
{
    if (narrow)
    {
        struct {
            UINT name, device, flow, share, flags;
            REFERENCE_TIME duration, period;
            UINT fmt, result, channels, handle;
        } p = {0,PtrToUlong(uid),flow,0,flags,1000000,100000,PtrToUlong(&fmt),0,
               PtrToUlong(&channels),PtrToUlong(&handle)};
        unix_wow64_create_stream(&p);
        if (p.result) return 0;
    }
    else
    {
        struct create_stream_params p = {NULL,uid,flow,0,flags,1000000,100000,&fmt,0,&channels,&handle};
        unix_create_stream(&p);
        if (p.result) return 0;
    }
    return handle;
}

static void close_stream(stream_handle h)
{
    struct release_stream_params p = {h};
    if (narrow) unix_wow64_release_stream(&p);
    else unix_release_stream(&p);
}

static void change(EDataFlow flow, int count, int which)
{
#ifdef CA_FOLLOW_DEFAULT
    struct {struct endpoint ends[2]; char names[4];} list = {{{0,16},{0,18}}, "1\0002"};
    struct route_params p = {(UINT_PTR)&list, count, flow, which, 0};
    unix_route_streams(&p);
#endif
}

static int check_snapshot(EDataFlow flow)
{
    struct get_endpoint_ids_params p = {.flow = flow};
    for (snapshot = 0; snapshot <= 3; ++snapshot)
    {
        unix_get_endpoint_ids(&p);
        if (snapshot == 1) CHECK(p.result == S_OK && !p.num && p.default_idx == UINT_MAX);
        else CHECK(p.result == S_FALSE);
    }
    return 0;
}

static int check_flow(EDataFlow flow)
{
    UINT32 pad;
    stream_handle fixed = open_stream(flow,AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM);
    stream_handle automatic = open_stream(flow,1);
    stream_handle voice = open_stream(flow,2);
    struct get_current_padding_params p = {fixed,0,&pad};
    struct coreaudio_stream *s = handle_get_stream(automatic);
    CHECK(fixed && automatic && voice);
    s->held_frames = 17;
    s->playing = TRUE;
    change(flow,2,1);
    CHECK(s->dev_id == 2 && s->playing && s->held_frames == 17);
    CHECK(handle_get_stream(fixed)->dev_id == 1);
    CHECK(handle_get_stream(voice)->dev_id == 1 && !handle_get_stream(voice)->playing);
    if (flow == eCapture) CHECK(s->cap_bufsize_frames == 4410);
    change(flow,0,-1);
    unix_get_current_padding(&p);
    CHECK(p.result == AUDCLNT_E_DEVICE_INVALIDATED);
    CHECK(!s->unit);
    change(flow,1,0);
    CHECK(s->dev_id == 1 && s->unit && s->held_frames == 17);
    unix_get_current_padding(&p);
    CHECK(p.result == AUDCLNT_E_DEVICE_INVALIDATED);
    close_stream(voice);
    close_stream(automatic);
    close_stream(fixed);
    return 0;
}

static double cpu(void)
{
    struct rusage u;
    getrusage(RUSAGE_SELF,&u);
    return u.ru_utime.tv_sec + u.ru_stime.tv_sec + (u.ru_utime.tv_usec + u.ru_stime.tv_usec)*1e-6;
}

#ifdef CA_FOLLOW_DEFAULT
static int check_notifications(void);
static void *switch_many(void *arg)
{
    int i;
    for (i = 0; i < 10000; ++i) change(eRender,2,i & 1);
    return NULL;
}

static int stress(void)
{
    int i;
    pthread_t worker;
    stream_handle h = open_stream(eRender,CA_FOLLOW_DEFAULT);
    struct coreaudio_stream *s = handle_get_stream(h);
    BYTE *data;
    struct get_render_buffer_params get = {h,480,0,&data};
    struct release_render_buffer_params put = {h,480,0,0};
    CHECK(h);
    CHECK(!unix_listen(NULL) && listener && listeners == 7);
    listener(kAudioObjectSystemObject,1,&(AudioObjectPropertyAddress){kAudioHardwarePropertyDevices,0,0},NULL);
    listener(kAudioObjectSystemObject,1,&(AudioObjectPropertyAddress){kAudioHardwarePropertyDevices,0,0},NULL);
    CHECK(pending && !unix_wait(NULL) && !pending);
    CHECK(dispatch_semaphore_wait(changes, DISPATCH_TIME_NOW) != 0);
    unix_get_render_buffer(&get);
    CHECK(!get.result);
    CHECK(!pthread_create(&worker,NULL,switch_many,NULL));
    for (i = 0; i < 10000; ++i)
    {
        stream_handle other = open_stream(eRender,CA_FOLLOW_DEFAULT);
        CHECK(other);
        close_stream(other);
    }
    pthread_join(worker,NULL);
    CHECK(data == s->local_buffer && !s->playing);
    memset(data,0,1920);
    unix_release_render_buffer(&put);
    CHECK(!put.result && s->held_frames == 480 && s->dev_id == 2);
    close_stream(h);
    CHECK(!streams);
    puts("监听合并、借出缓冲、并发切换与开关流各 10000 次通过");
    return 0;
}

static int check_gain(void)
{
    float per_channel[] = {1,1};
    stream_handle h = open_stream(eRender,CA_FOLLOW_DEFAULT);
    struct set_volumes_params v = {h,0.5,per_channel,per_channel};
    struct coreaudio_stream *s = handle_get_stream(h);
    short frame[] = {1000,-1000}, out[2];
    AudioBufferList data = {1,{{2,sizeof(out),out}}};
    CHECK(h);
    unix_set_volumes(&v);
    memcpy(s->local_buffer,frame,sizeof(frame));
    s->playing = TRUE;
    s->held_frames = 1;
    change(eRender,2,1);
    ca_render_cb(s,NULL,NULL,0,1,&data);
    CHECK(out[0] == 500 && out[1] == -500);
    close_stream(h);
    return 0;
}
#endif

int main(int argc, char **argv)
{
    narrow = argc > 1 && atoi(argv[1]) == 32;
    if (narrow) CHECK((uintptr_t)&handle < 0xffffffff && (uintptr_t)uid < 0xffffffff);
    if (argc == 2) return 0;
    if (argc > 2 && !strcmp(argv[2],"bench"))
    {
        int i;
        BYTE buffer[1920];
        AudioBufferList data = {1,{{2,sizeof(buffer),buffer}}};
        struct coreaudio_stream *s;
        double start, elapsed = 0;
        for (i=0;i<20000;i++) {
            start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
            CHECK(open_stream(eRender,1));
            elapsed += clock_gettime_nsec_np(CLOCK_UPTIME_RAW)-start;
            close_stream(handle);
        }
        CHECK(open_stream(eRender,1));
        s = handle_get_stream(handle);
        s->playing = TRUE;
        start = cpu();
        for (i=0;i<1000000;i++) {
            static UINT ptr32;
            BYTE *ptr;
            struct get_render_buffer_params get = {handle,480,0,&ptr};
            struct { stream_handle h; UINT frames, result, ptr; } get32 = {handle,480,0,PtrToUlong(&ptr32)};
            struct release_render_buffer_params put = {handle,480,AUDCLNT_BUFFERFLAGS_SILENT,0};
            if (narrow) unix_wow64_get_render_buffer(&get32);
            else unix_get_render_buffer(&get);
            unix_release_render_buffer(&put);
            CHECK(!get.result && !get32.result && !put.result);
            ca_render_cb(s,NULL,NULL,0,480,&data);
            __asm__ volatile("" : : "r"(buffer) : "memory");
        }
        printf("%d open=%.0f ns cpu=%.6f%%\n",narrow?32:64,elapsed/20000,(cpu()-start)/10000*100);
        close_stream(handle);
        return 0;
    }
    CHECK(!check_snapshot(eRender));
    CHECK(!check_snapshot(eCapture));
    CHECK(!check_flow(eRender));
    CHECK(!check_flow(eCapture));
#ifdef CA_FOLLOW_DEFAULT
    CHECK(!stress());
    CHECK(!check_gain());
    CHECK(!check_notifications());
#endif
    printf("%d 输入输出通过\n",narrow?32:64);
    return 0;
}
