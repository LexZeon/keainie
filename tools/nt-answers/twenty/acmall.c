// 压缩声音的老接口（ACM）：登记了哪些驱动、认哪些格式、转得了什么
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
#include <mmreg.h>
#include <msacm.h>
static BOOL CALLBACK tag(HACMDRIVERID id, LPACMFORMATTAGDETAILSA d, DWORD_PTR u, DWORD s) { printf("  tag %lx extra %lu formats %lu support %lx\n", d->dwFormatTag, d->cbFormatSize - 18, d->cStandardFormats, s); return TRUE; }
static BOOL CALLBACK driver(HACMDRIVERID id, DWORD_PTR u, DWORD s)
{
    ACMDRIVERDETAILSA d = { sizeof(d) }; MMRESULT r = acmDriverDetailsA(id, &d, 0); printf("driver %u type %.4s tags %lu filters %lu support %lx now %lx\n", r, (char *)&d.fccType, d.cFormatTags, d.cFilterTags, d.fdwSupport, s);
    HACMDRIVER h = 0; r = acmDriverOpen(&h, id, 0); ACMFORMATTAGDETAILSA t = { sizeof(t) }; if (!r) { acmFormatTagEnumA(h, &t, tag, 0, 0); acmDriverClose(h, 0); } else printf("  open %u\n", r); return TRUE;
}
static BOOL CALLBACK format(HACMDRIVERID id, LPACMFORMATDETAILSA d, DWORD_PTR u, DWORD s) { printf(" %d/%lu/%lu/%d", d->pwfx->nChannels, d->pwfx->nSamplesPerSec, d->pwfx->nAvgBytesPerSec, d->pwfx->nBlockAlign); return TRUE; }
static void convert(const char *what, WAVEFORMATEX *in, WAVEFORMATEX *out)
{
    HACMSTREAM h = 0; MMRESULT r = acmStreamOpen(&h, 0, in, out, 0, 0, 0, ACM_STREAMOPENF_QUERY), r2 = acmStreamOpen(&h, 0, in, out, 0, 0, 0, 0), r3 = acmStreamOpen(&h, 0, in, out, 0, 0, 0, ACM_STREAMOPENF_NONREALTIME); DWORD n = 0, m = 0; printf("%s: query %u open %u offline %u", what, r, r2, r3);
    if (!r3) { r = acmStreamSize(h, 10000, &n, ACM_STREAMSIZEF_SOURCE); r2 = acmStreamSize(h, 10000, &m, ACM_STREAMSIZEF_DESTINATION); printf(" size %u %lu %u %lu", r, n, r2, m); acmStreamClose(h, 0); } printf("\n");
}
int main(int argc, char **argv)
{
    const char *g = argc > 1 ? argv[1] : "drivers"; setvbuf(stdout, 0, _IONBF, 0);
    if (!strcmp(g, "drivers"))
    {
        HKEY k; if (!RegOpenKeyExA(HKEY_LOCAL_MACHINE, "Software\\Microsoft\\Windows NT\\CurrentVersion\\Drivers32", 0, KEY_READ, &k)) { char n[100], v[300]; for (DWORD i = 0;; i++) { DWORD a = sizeof(n), b = sizeof(v), t; if (RegEnumValueA(k, i, n, &a, 0, &t, (BYTE *)v, &b)) break; printf("value %s = %lu %s\n", n, t, v); } RegCloseKey(k); }
        DWORD v; acmMetrics(0, ACM_METRIC_COUNT_DRIVERS, &v); printf("drivers %lu", v); acmMetrics(0, ACM_METRIC_COUNT_CODECS, &v); printf(" codecs %lu", v); acmMetrics(0, ACM_METRIC_COUNT_CONVERTERS, &v); printf(" converters %lu", v); acmMetrics(0, ACM_METRIC_COUNT_FILTERS, &v); printf(" filters %lu", v); acmMetrics(0, ACM_METRIC_MAX_SIZE_FORMAT, &v); printf(" biggest %lu\n", v); acmDriverEnum(driver, 0, 0);
    }
    if (!strcmp(g, "formats")) { static const WORD tags[] = { 1, 2, 6, 7, 0x11, 0x31, 0x55 }; for (int i = 0; i < 7; i++) { BYTE b[256] = { 0 }; WAVEFORMATEX *w = (void *)b; w->wFormatTag = tags[i]; w->cbSize = sizeof(b) - 18; ACMFORMATDETAILSA d = { sizeof(d), 0, tags[i], 0, w, sizeof(b) }; printf("%x:", tags[i]); MMRESULT r = acmFormatEnumA(0, &d, format, 0, ACM_FORMATENUMF_WFORMATTAG); printf(" end %u\n", r); } }
    if (!strcmp(g, "convert"))
    {
        MPEGLAYER3WAVEFORMAT mp3 = { { WAVE_FORMAT_MPEGLAYER3, 2, 44100, 16000, 1, 0, 12 }, 1, 2, 417, 1, 1393 }; WAVEFORMATEX pcm = { 1, 2, 44100, 176400, 4, 16, 0 }; convert("mp3 to pcm", &mp3.wfx, &pcm); convert("pcm to mp3", &pcm, &mp3.wfx); mp3.nCodecDelay = 0; convert("mp3 without delay", &mp3.wfx, &pcm); mp3.nBlockSize = 0; convert("mp3 without block", &mp3.wfx, &pcm); mp3.nBlockSize = 417; WAVEFORMATEX low = { 1, 2, 22050, 88200, 4, 16, 0 }; convert("mp3 to half", &mp3.wfx, &low); WAVEFORMATEX mono = { 1, 1, 44100, 88200, 2, 16, 0 }; convert("mp3 to mono", &mp3.wfx, &mono); WAVEFORMATEX p48 = { 1, 2, 48000, 192000, 4, 16, 0 }; convert("mp3 to another rate", &mp3.wfx, &p48);
        WAVEFORMATEX s = { 0 }; s.wFormatTag = 1; MMRESULT r = acmFormatSuggest(0, &mp3.wfx, &s, sizeof(s), ACM_FORMATSUGGESTF_WFORMATTAG); printf("suggest %u %d %lu %lu %d %d\n", r, s.nChannels, s.nSamplesPerSec, s.nAvgBytesPerSec, s.nBlockAlign, s.wBitsPerSample);
        WAVEFORMATEX mu = { 7, 1, 8000, 8000, 1, 8, 0 }, al = { 6, 1, 8000, 8000, 1, 8, 0 }, p8 = { 1, 1, 8000, 16000, 2, 16, 0 }; convert("mu to pcm", &mu, &p8); convert("pcm to mu", &p8, &mu); convert("a to pcm", &al, &p8); convert("a to mu", &al, &mu); IMAADPCMWAVEFORMAT ima = { { 0x11, 1, 8000, 4055, 256, 4, 2 }, 505 }; convert("ima to pcm", &ima.wfx, &p8); convert("pcm to ima", &p8, &ima.wfx); GSM610WAVEFORMAT gsm = { { 0x31, 1, 8000, 1625, 65, 0, 2 }, 320 }; convert("gsm to pcm", &gsm.wfx, &p8); convert("pcm to gsm", &p8, &gsm.wfx); convert("pcm to pcm", &p8, &pcm); convert("down", &pcm, &p8);
    }
    return 0;
}
