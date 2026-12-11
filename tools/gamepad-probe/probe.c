/* Keainie gamepad probe (B86), MIT.
 *
 * Lists what a Windows game would see of the connected game controllers:
 * XInput slots 0-3 (xinput1_4, then xinput1_3) and DirectInput 8 game controllers.
 * With --watch N it prints XInput button/stick changes for N seconds, so a person can
 * press buttons and see them arrive. With --hid it also lists the HID game controllers the
 * way a game that reads HID itself sees them: vendor/product, input report length, and
 * whether the device path carries the XInput marker "IG_". Output is ASCII only (the Wine
 * console code page would eat anything else).
 */
#define DIRECTINPUT_VERSION 0x0800
#include <windows.h>
#include <dinput.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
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

static void list_hid(void)
{
    GUID guid;
    HDEVINFO set;
    SP_DEVICE_INTERFACE_DATA iface;
    DWORD i, count = 0;

    HidD_GetHidGuid(&guid);
    set = SetupDiGetClassDevsA(&guid, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) { printf("hid: SetupDiGetClassDevs failed\n"); return; }
    iface.cbSize = sizeof(iface);
    for (i = 0; SetupDiEnumDeviceInterfaces(set, NULL, &guid, i, &iface); i++)
    {
        char buf[1024];
        SP_DEVICE_INTERFACE_DETAIL_DATA_A *detail = (SP_DEVICE_INTERFACE_DETAIL_DATA_A *)buf;
        HIDD_ATTRIBUTES attr;
        PHIDP_PREPARSED_DATA pre;
        HIDP_CAPS caps;
        HANDLE h;

        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailA(set, &iface, detail, sizeof(buf), NULL, NULL)) continue;
        h = CreateFileA(detail->DevicePath, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) continue;
        attr.Size = sizeof(attr);
        if (HidD_GetAttributes(h, &attr) && HidD_GetPreparsedData(h, &pre))
        {
            if (HidP_GetCaps(pre, &caps) == HIDP_STATUS_SUCCESS && caps.UsagePage == 1 && (caps.Usage == 4 || caps.Usage == 5))
            {
                count++;
                printf("hid: vid=%04x pid=%04x usage=%x:%x input_report=%u bytes xinput_marker=%s\n", attr.VendorID,
                       attr.ProductID, caps.UsagePage, caps.Usage, caps.InputReportByteLength,
                       strstr(detail->DevicePath, "IG_") || strstr(detail->DevicePath, "ig_") ? "yes" : "no");
            }
            HidD_FreePreparsedData(pre);
        }
        CloseHandle(h);
    }
    SetupDiDestroyDeviceInfoList(set);
    printf("hid: %lu game controller(s)\n", count);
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
    if (argc >= 2 && !strcmp(argv[1], "--hid")) list_hid();
    if (!x) { x = LoadLibraryA("xinput1_3.dll"); which = "xinput1_3"; }
    if (!x) { printf("xinput: not available\n"); return 1; }
    get_state = (get_state_fn)(void *)GetProcAddress(x, "XInputGetState");
    get_caps = (get_caps_fn)(void *)GetProcAddress(x, "XInputGetCapabilities");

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
