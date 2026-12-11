/* Keainie gamepad probe (B86), MIT.
 *
 * Lists what a Windows game would see of the connected game controllers:
 * XInput slots 0-3 (xinput1_4, then xinput1_3) and DirectInput 8 game controllers.
 * With --watch N it prints XInput button/stick changes for N seconds, so a person can
 * press buttons and see them arrive. Output is ASCII only (the Wine console code page
 * would eat anything else).
 */
#define DIRECTINPUT_VERSION 0x0800
#include <windows.h>
#include <dinput.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    WORD wButtons;
    BYTE bLeftTrigger, bRightTrigger;
    SHORT sThumbLX, sThumbLY, sThumbRX, sThumbRY;
} PAD;
typedef struct {
    DWORD dwPacketNumber;
    PAD Gamepad;
} STATE;
typedef struct {
    BYTE Type, SubType;
    WORD Flags;
    PAD Gamepad;
    struct { WORD l, r; } Vibration;
} CAPS;
typedef DWORD (WINAPI *get_state_fn)(DWORD, STATE *);
typedef DWORD (WINAPI *get_caps_fn)(DWORD, DWORD, CAPS *);

static int di_count;

static BOOL CALLBACK on_device(const DIDEVICEINSTANCEA *d, void *ctx)
{
    (void)ctx;
    di_count++;
    printf("dinput: \"%s\" type=0x%lx vid=%04lx pid=%04lx\n", d->tszProductName, d->dwDevType,
           d->guidProduct.Data1 & 0xffff, d->guidProduct.Data1 >> 16);
    return DIENUM_CONTINUE;
}

static void buttons(WORD b, char *out)
{
    static const struct { WORD bit; const char *name; } names[] = {
        {0x0001, "up"}, {0x0002, "down"}, {0x0004, "left"}, {0x0008, "right"}, {0x0010, "start"},
        {0x0020, "back"}, {0x0040, "ls"}, {0x0080, "rs"}, {0x0100, "lb"}, {0x0200, "rb"},
        {0x0400, "guide"}, {0x1000, "a"}, {0x2000, "b"}, {0x4000, "x"}, {0x8000, "y"},
    };
    size_t i;
    out[0] = 0;
    for (i = 0; i < sizeof(names) / sizeof(names[0]); i++)
        if (b & names[i].bit) { strcat(out, names[i].name); strcat(out, " "); }
    if (!out[0]) strcpy(out, "-");
}

int main(int argc, char **argv)
{
    int watch = 0, slot;
    HMODULE x = LoadLibraryA("xinput1_4.dll");
    const char *which = "xinput1_4";
    get_state_fn get_state;
    get_caps_fn get_caps;
    IDirectInput8A *di = NULL;

    if (argc >= 3 && !strcmp(argv[1], "--watch")) watch = atoi(argv[2]);
    if (!x) { x = LoadLibraryA("xinput1_3.dll"); which = "xinput1_3"; }
    if (!x) { printf("xinput: not available\n"); return 1; }
    get_state = (get_state_fn)GetProcAddress(x, "XInputGetState");
    get_caps = (get_caps_fn)GetProcAddress(x, "XInputGetCapabilities");

    for (slot = 0; slot < 4; slot++)
    {
        STATE s;
        CAPS c;
        DWORD r = get_state(slot, &s);
        if (r != ERROR_SUCCESS) { printf("%s slot %d: not connected\n", which, slot); continue; }
        memset(&c, 0, sizeof(c));
        get_caps(slot, 0, &c);
        printf("%s slot %d: connected subtype=%d flags=0x%x\n", which, slot, c.SubType, c.Flags);
    }

    if (SUCCEEDED(DirectInput8Create(GetModuleHandleA(NULL), DIRECTINPUT_VERSION, &IID_IDirectInput8A, (void **)&di, NULL)))
    {
        IDirectInput8_EnumDevices(di, DI8DEVCLASS_GAMECTRL, on_device, NULL, DIEDFL_ATTACHEDONLY);
        printf("dinput: %d game controller(s)\n", di_count);
        IDirectInput8_Release(di);
    }
    else printf("dinput: DirectInput8Create failed\n");
    fflush(stdout);

    if (watch > 0)
    {
        STATE last[4];
        DWORD end = GetTickCount() + watch * 1000;
        memset(last, 0xff, sizeof(last));
        printf("watching xinput for %d s\n", watch);
        while (GetTickCount() < end)
        {
            for (slot = 0; slot < 4; slot++)
            {
                STATE s;
                char b[128];
                if (get_state(slot, &s) != ERROR_SUCCESS || s.dwPacketNumber == last[slot].dwPacketNumber) continue;
                last[slot] = s;
                buttons(s.Gamepad.wButtons, b);
                printf("slot %d: buttons %s lt=%d rt=%d L=(%d,%d) R=(%d,%d)\n", slot, b, s.Gamepad.bLeftTrigger,
                       s.Gamepad.bRightTrigger, s.Gamepad.sThumbLX, s.Gamepad.sThumbLY, s.Gamepad.sThumbRX,
                       s.Gamepad.sThumbRY);
                fflush(stdout);
            }
            Sleep(30);
        }
    }
    return 0;
}
