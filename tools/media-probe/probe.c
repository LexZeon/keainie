/* SPDX-License-Identifier: MIT
 * 音视频解码探针：用 Media Foundation 的 IMFSourceReader 打开一个媒体文件，把视频解成 RGB32、音频解成 PCM，
 * 数解出来的帧数和音频采样数。游戏的过场动画（UE4/UE5、Unity 等）在 Windows 上就是这么放的；Wine 里靠 winegstreamer。
 * 用法：media-probe.exe <文件> [最少视频帧数]
 * 输出 key=value 行，最后一行 RESULT ok / RESULT fail。 */
#define COBJMACROS
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mferror.h>
#include <stdio.h>
#include <stdlib.h>

static int set_output(IMFSourceReader *r, DWORD stream, const GUID *major, const GUID *sub) {
    IMFMediaType *t = NULL;
    if (FAILED(MFCreateMediaType(&t))) return 0;
    IMFMediaType_SetGUID(t, &MF_MT_MAJOR_TYPE, major);
    IMFMediaType_SetGUID(t, &MF_MT_SUBTYPE, sub);
    HRESULT hr = IMFSourceReader_SetCurrentMediaType(r, stream, NULL, t);
    IMFMediaType_Release(t);
    if (FAILED(hr)) printf("set_output stream=%lu hr=0x%08lx\n", stream, hr);
    return SUCCEEDED(hr);
}

int main(int argc, char **argv) {
    if (argc < 2) { printf("usage: media-probe <file> [min_frames]\nRESULT fail\n"); return 2; }
    int min_frames = argc > 2 ? atoi(argv[2]) : 1;
    WCHAR path[MAX_PATH];
    MultiByteToWideChar(CP_UTF8, 0, argv[1], -1, path, MAX_PATH);
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    hr = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    if (FAILED(hr)) { printf("MFStartup hr=0x%08lx\nRESULT fail\n", hr); return 1; }

    IMFAttributes *attr = NULL;
    MFCreateAttributes(&attr, 1);
    IMFAttributes_SetUINT32(attr, &MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE);
    IMFSourceReader *r = NULL;
    LARGE_INTEGER f, t0, t1;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t0);
    hr = MFCreateSourceReaderFromURL(path, attr, &r);
    if (FAILED(hr)) { printf("MFCreateSourceReaderFromURL hr=0x%08lx\nRESULT fail\n", hr); return 1; }

    int has_video = set_output(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video, &MFVideoFormat_RGB32);
    int has_audio = set_output(r, MF_SOURCE_READER_FIRST_AUDIO_STREAM, &MFMediaType_Audio, &MFAudioFormat_PCM);
    UINT32 w = 0, h = 0;
    if (has_video) {
        IMFMediaType *cur = NULL;
        if (SUCCEEDED(IMFSourceReader_GetCurrentMediaType(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &cur))) {
            UINT64 size = 0;
            IMFMediaType_GetUINT64(cur, &MF_MT_FRAME_SIZE, &size);
            w = (UINT32)(size >> 32); h = (UINT32)size;
            IMFMediaType_Release(cur);
        }
    }
    printf("video_stream=%d audio_stream=%d size=%ux%u\n", has_video, has_audio, w, h);

    long frames = 0, audio_bytes = 0, nonblack = 0;
    for (int pass = 0; pass < 2; pass++) {
        DWORD stream = pass == 0 ? (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM : (DWORD)MF_SOURCE_READER_FIRST_AUDIO_STREAM;
        if ((pass == 0 && !has_video) || (pass == 1 && !has_audio)) continue;
        for (;;) {
            DWORD idx = 0, flags = 0;
            LONGLONG ts = 0;
            IMFSample *s = NULL;
            hr = IMFSourceReader_ReadSample(r, stream, 0, &idx, &flags, &ts, &s);
            if (FAILED(hr)) { printf("ReadSample hr=0x%08lx\n", hr); break; }
            if (s) {
                IMFMediaBuffer *b = NULL;
                if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(s, &b))) {
                    BYTE *p = NULL; DWORD len = 0;
                    if (SUCCEEDED(IMFMediaBuffer_Lock(b, &p, NULL, &len))) {
                        if (pass == 0) {
                            frames++;
                            /* 抽查中间一行：不是全黑就算真解出了画面 */
                            DWORD off = len / 2, sum = 0;
                            for (DWORD i = off; i < off + 256 && i < len; i++) sum += p[i];
                            if (sum > 0) nonblack++;
                        } else audio_bytes += len;
                        IMFMediaBuffer_Unlock(b);
                    }
                    IMFMediaBuffer_Release(b);
                }
                IMFSample_Release(s);
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM) break;
            if (flags & MF_SOURCE_READERF_ERROR) { printf("stream error\n"); break; }
        }
    }
    QueryPerformanceCounter(&t1);
    double secs = (double)(t1.QuadPart - t0.QuadPart) / f.QuadPart;
    printf("video_frames=%ld nonblack_frames=%ld audio_bytes=%ld seconds=%.2f\n", frames, nonblack, audio_bytes, secs);
    IMFSourceReader_Release(r);
    MFShutdown();
    int ok = has_video && frames >= min_frames && nonblack == frames && (!has_audio || audio_bytes > 0);
    printf("RESULT %s\n", ok ? "ok" : "fail");
    return ok ? 0 : 1;
}
