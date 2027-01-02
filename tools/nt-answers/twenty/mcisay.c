// 一句话放声音的老接口（MCI）：登记了哪些驱动、哪种文件归谁，没有声音设备时打开、问长短怎么答
#include <windows.h>
#include <stdio.h>
#include <mmsystem.h>
static void values(const char *path) { HKEY k; LONG r = RegOpenKeyExA(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k); printf("%s: %ld\n", strrchr(path, '\\') + 1, r); if (r) return; char n[100], v[300]; for (DWORD i = 0;; i++) { DWORD a = sizeof(n), b = sizeof(v), t; if (RegEnumValueA(k, i, n, &a, 0, &t, (BYTE *)v, &b)) break; printf("  %s = %lu %s\n", n, t, v); } RegCloseKey(k); }
static void say(const char *cmd) { char a[300] = "", e[200] = ""; MCIERROR r = mciSendStringA(cmd, a, sizeof(a), 0); printf("%s -> %lu '%s'\n", cmd, r, a); (void)e; }
static void wav(const char *name) { FILE *f = fopen(name, "wb"); DWORD n = 8000 * 2; WAVEFORMATEX w = { 1, 1, 8000, 16000, 2, 16, 0 }; DWORD v; fwrite("RIFF", 1, 4, f); v = 36 + n; fwrite(&v, 1, 4, f); fwrite("WAVEfmt ", 1, 8, f); v = 16; fwrite(&v, 1, 4, f); fwrite(&w, 1, 16, f); fwrite("data", 1, 4, f); fwrite(&n, 1, 4, f); short z = 0; for (DWORD i = 0; i < n / 2; i++) fwrite(&z, 2, 1, f); fclose(f); }
int main(int argc, char **argv)
{
    const char *g = argc > 1 ? argv[1] : "keys"; setvbuf(stdout, 0, _IONBF, 0);
    if (!strcmp(g, "keys")) { values("Software\\Microsoft\\Windows NT\\CurrentVersion\\MCI32"); values("Software\\Microsoft\\Windows NT\\CurrentVersion\\MCI Extensions"); values("Software\\Microsoft\\Windows NT\\CurrentVersion\\MCI"); char b[2000]; DWORD n = GetPrivateProfileSectionA("mci", b, sizeof(b), "system.ini"); printf("system.ini mci %lu\n", n); n = GetPrivateProfileSectionA("drivers32", b, sizeof(b), "system.ini"); printf("system.ini drivers32 %lu\n", n); n = GetPrivateProfileSectionA("mci extensions", b, sizeof(b), "win.ini"); printf("win.ini mci extensions %lu\n", n); }
    if (!strcmp(g, "says"))
    {
        char d[MAX_PATH]; GetTempPathA(sizeof(d), d); SetCurrentDirectoryA(d); wav("keainie one.wav"); CopyFileA("keainie one.wav", "keaone.wav", FALSE); CopyFileA("keainie one.wav", "keaone.odd", FALSE);
        say("sysinfo all quantity"); for (int i = 1; i < 8; i++) { char c[60]; sprintf(c, "sysinfo all name %d", i); say(c); } say("sysinfo waveaudio quantity"); say("sysinfo waveaudio quantity open");
        say("open keaone.wav type waveaudio alias a"); say("status a length"); say("set a time format milliseconds"); say("status a length"); say("status a mode"); say("status a channels"); say("status a samplespersec"); say("status a bitspersample"); say("capability a can record"); say("capability a can play"); say("capability a device type"); say("info a file"); say("play a"); say("status a position"); say("stop a"); say("close a"); say("status a mode");
        say("open keaone.wav alias b"); say("status b length"); say("close b"); say("open \"keainie one.wav\" alias c"); say("close c"); say("open keaone.odd alias d"); say("close d"); say("open nothere.wav alias e"); say("open waveaudio!keaone.wav alias f"); say("status f length"); say("close f"); say("open keaone.wav type mpegvideo alias m"); say("status m length"); say("status m mode"); say("close m"); say("open new type waveaudio alias n"); say("status n length"); say("close n"); say("open nosuchdevice"); say("open keaone.wav type nosuch alias q"); say("close all");
        printf("play sound %d missing %d\n", PlaySoundA("keaone.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), PlaySoundA("nothere.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT)); DeleteFileA("keaone.wav"); DeleteFileA("keaone.odd"); DeleteFileA("keainie one.wav");
    }
    return 0;
}
