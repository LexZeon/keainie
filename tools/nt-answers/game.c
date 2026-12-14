// SPDX-License-Identifier: MIT
// 小游戏题（ADR 0257）：一个游戏开头那几秒要用到的东西，一段一段试，打出每一步的结果，底座卡在哪一段一眼看出。
// 计时（QueryPerformanceCounter、timeBeginPeriod、Sleep）、存档（%APPDATA% 里写临时文件再换上，ReplaceFileW）、
// 手柄（XInput）、窗口和输入（原始输入、自己投的按键和鼠标消息）、D3D11（交换链、改窗口大小后 ResizeBuffers、可选全屏）、
// 固定帧率的循环、声音（WASAPI 找设备、XAudio2 放 0.25 秒正弦波，音量 0，跑的时候不出声）。
// 只用公开文档里的接口。打的都和机器无关；和机器有关的（有没有声卡、插没插手柄）打成 Game/info_…，不算分。
//
// 编译（mingw-w64）：x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o game.exe game.c -ld3d11 -ldxguid -lwinmm -lole32 -lshell32 -luuid
// 运行：game.exe [--warp] [--fullscreen]。--warp：没有显卡的真 Windows 上用 D3D 自带的软件光栅化；
// --fullscreen：试 SetFullscreenState（会把屏幕切成全屏一下，平时不开）。
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <math.h>
#include <mmdeviceapi.h>
#include <mmsystem.h>
#include <shlobj.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <xaudio2.h>
#include <xinput.h>

// 文档「IMMDeviceEnumerator」里的两个 GUID（MMDeviceEnumerator 的类、IMMDeviceEnumerator 的接口）
static const GUID clsid_enumerator = {0xbcde0395, 0xe52f, 0x467c, {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
static const GUID iid_enumerator = {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}};

static void line(const char *name, const char *format, ...) {
    char text[256];
    va_list args;
    va_start(args, format);
    vsnprintf(text, sizeof text, format, args);
    va_end(args);
    printf("Game/%s\t%s\n", name, text);
    fflush(stdout);
}

static void result(const char *name, HRESULT hr) { line(name, "%08lX", (unsigned long)hr); }

static double now_ms(void) {
    LARGE_INTEGER count, frequency;
    QueryPerformanceCounter(&count);
    QueryPerformanceFrequency(&frequency);
    return (double)count.QuadPart * 1000.0 / (double)frequency.QuadPart;
}

// ---- 一、计时 ----
static void timer(void) {
    LARGE_INTEGER frequency, a, b, c;
    line("qpc_frequency", "%s", QueryPerformanceFrequency(&frequency) && frequency.QuadPart > 0 ? "ok" : "zero");
    QueryPerformanceCounter(&a);
    QueryPerformanceCounter(&b);
    QueryPerformanceCounter(&c);
    line("qpc_monotonic", "%s", a.QuadPart <= b.QuadPart && b.QuadPart <= c.QuadPart ? "yes" : "no");
    line("time_begin_period", "%u", timeBeginPeriod(1));
    double start = now_ms();
    for (int i = 0; i < 20; i++) Sleep(1);
    double average = (now_ms() - start) / 20.0;
    // timeBeginPeriod(1) 以后 Sleep(1) 文档说「接近」1 毫秒；分三档，不打原数
    line("sleep_1ms", "%s", average <= 3.0 ? "le3ms" : average <= 17.0 ? "le17ms" : "slow");
    line("time_end_period", "%u", timeEndPeriod(1));
}

// ---- 二、存档 ----
static int write_file(const WCHAR *path, char marker) {
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) return 0;
    char bytes[64];
    memset(bytes, marker, sizeof bytes);
    DWORD done = 0;
    BOOL ok = WriteFile(file, bytes, sizeof bytes, &done, NULL) && done == sizeof bytes && FlushFileBuffers(file);
    CloseHandle(file);
    return ok;
}

static char read_marker(const WCHAR *path) {
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return '-';
    char value = 0;
    DWORD done = 0;
    BOOL ok = ReadFile(file, &value, 1, &done, NULL);
    CloseHandle(file);
    return ok && done == 1 ? value : '?';
}

static void save_game(void) {
    WCHAR appdata[MAX_PATH], from_env[MAX_PATH];
    HRESULT hr = SHGetFolderPathW(NULL, CSIDL_APPDATA, NULL, SHGFP_TYPE_CURRENT, appdata);
    result("appdata_path", hr);
    if (FAILED(hr)) return;
    DWORD got = GetEnvironmentVariableW(L"APPDATA", from_env, MAX_PATH);
    line("appdata_env", "%s", !got ? "missing" : lstrcmpiW(appdata, from_env) == 0 ? "same" : "differs");
    WCHAR dir[MAX_PATH], save[MAX_PATH], tmp[MAX_PATH], backup[MAX_PATH], pattern[MAX_PATH];
    swprintf(dir, MAX_PATH, L"%ls\\KeainieGameProbe-%lu", appdata, GetCurrentProcessId());
    swprintf(save, MAX_PATH, L"%ls\\save.dat", dir);
    swprintf(tmp, MAX_PATH, L"%ls\\save.tmp", dir);
    swprintf(backup, MAX_PATH, L"%ls\\save.bak", dir);
    swprintf(pattern, MAX_PATH, L"%ls\\*", dir);
    line("save_dir", "%s", CreateDirectoryW(dir, NULL) ? "ok" : "failed");
    // 第一次：写临时文件再改名；第二次：再写临时文件，ReplaceFileW 换上、旧的留成 .bak
    line("save_first", "%s", write_file(tmp, 'A') && MoveFileExW(tmp, save, MOVEFILE_REPLACE_EXISTING) ? "ok" : "failed");
    line("save_second_write", "%s", write_file(tmp, 'B') ? "ok" : "failed");
    BOOL replaced = ReplaceFileW(save, tmp, backup, 0, NULL, NULL);
    line("save_replace", "%s", replaced ? "ok" : "failed");
    if (!replaced) line("save_replace_error", "%lu", GetLastError());
    line("save_read", "save=%c bak=%c tmp=%c", read_marker(save), read_marker(backup), read_marker(tmp));
    WIN32_FIND_DATAW found;
    HANDLE find = FindFirstFileW(pattern, &found);
    int files = 0;
    if (find != INVALID_HANDLE_VALUE) {
        do files += !(found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY);
        while (FindNextFileW(find, &found));
        FindClose(find);
    }
    line("save_files", "%d", files);
    DeleteFileW(save);
    DeleteFileW(backup);
    DeleteFileW(tmp);
    line("save_cleanup", "%s", RemoveDirectoryW(dir) ? "ok" : "failed");
}

// 游戏常放存档的几个用户文件夹（文档「KNOWNFOLDERID」）：不带 KF_FLAG_CREATE 问，在不在、是不是 %USERPROFILE% 下面那一层
static void known_folder(const char *name, const GUID *id, const WCHAR *tail) {
    WCHAR profile[MAX_PATH], want[MAX_PATH];
    PWSTR path = NULL;
    HRESULT hr = SHGetKnownFolderPath(id, 0, NULL, &path);
    GetEnvironmentVariableW(L"USERPROFILE", profile, MAX_PATH);
    swprintf(want, MAX_PATH, L"%ls\\%ls", profile, tail);
    if (SUCCEEDED(hr)) line(name, "%s", lstrcmpiW(path, want) == 0 ? "ok" : "elsewhere");
    else result(name, hr);
    CoTaskMemFree(path);
}

static void known_folders(void) {
    known_folder("folder_documents", &FOLDERID_Documents, L"Documents");
    known_folder("folder_saved_games", &FOLDERID_SavedGames, L"Saved Games");
    known_folder("folder_local_low", &FOLDERID_LocalAppDataLow, L"AppData\\LocalLow");
    known_folder("folder_local", &FOLDERID_LocalAppData, L"AppData\\Local");
    known_folder("folder_roaming", &FOLDERID_RoamingAppData, L"AppData\\Roaming");
    known_folder("folder_desktop", &FOLDERID_Desktop, L"Desktop");
    known_folder("folder_pictures", &FOLDERID_Pictures, L"Pictures");
}

// ---- 三、手柄 ----
typedef DWORD(WINAPI *get_state_fn)(DWORD, XINPUT_STATE *);
typedef DWORD(WINAPI *get_caps_fn)(DWORD, DWORD, XINPUT_CAPABILITIES *);

static void gamepad(void) {
    const WCHAR *names[] = {L"xinput1_4.dll", L"xinput1_3.dll", L"xinput9_1_0.dll"};
    const char *short_names[] = {"1_4", "1_3", "9_1_0"};
    HMODULE xinput = NULL;
    int which = -1;
    for (int i = 0; i < 3 && !xinput; i++) {
        xinput = LoadLibraryW(names[i]);
        which = xinput ? i : -1;
    }
    line("xinput_dll", "%s", which < 0 ? "none" : short_names[which]);
    if (!xinput) return;
    get_state_fn get_state = (get_state_fn)(void *)GetProcAddress(xinput, "XInputGetState");
    get_caps_fn get_caps = (get_caps_fn)(void *)GetProcAddress(xinput, "XInputGetCapabilities");
    line("xinput_exports", "%s%s", get_state ? "state" : "-", get_caps ? "+caps" : "");
    if (!get_state) return;
    // 没插手柄答 ERROR_DEVICE_NOT_CONNECTED（1167）；插了答 0。插没插和机器有关，打成 info
    char codes[64] = "";
    int connected = 0;
    for (DWORD user = 0; user < 4; user++) {
        XINPUT_STATE state;
        DWORD code = get_state(user, &state);
        connected += code == ERROR_SUCCESS;
        if (code != ERROR_SUCCESS && code != ERROR_DEVICE_NOT_CONNECTED) {
            snprintf(codes + strlen(codes), sizeof codes - strlen(codes), "%lu,", code);
        }
    }
    line("xinput_codes", "%s", codes[0] ? codes : "ok");
    line("info_xinput_connected", "%d", connected);
    XINPUT_STATE state;
    line("xinput_user_4", "%lu", get_state(4, &state));
}

// ---- 四、窗口和输入 ----
static struct {
    int key_down, key_char, mouse_x, mouse_y, size_events, raw_input;
} seen = {0, -1, -1, -1, 0, 0};

static LRESULT CALLBACK procedure(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    switch (message) {
    case WM_KEYDOWN:
        seen.key_down += wparam == VK_SPACE;
        return 0;
    case WM_CHAR:
        seen.key_char = (int)wparam;
        return 0;
    case WM_MOUSEMOVE:
        seen.mouse_x = (short)LOWORD(lparam);
        seen.mouse_y = (short)HIWORD(lparam);
        return 0;
    case WM_SIZE:
        seen.size_events++;
        return 0;
    case WM_INPUT:
        seen.raw_input++;
        break;
    case WM_DESTROY:
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

static void pump(void) {
    MSG message;
    while (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

static void client_size(HWND hwnd, int width, int height) {
    RECT rect = {0, 0, width, height};
    AdjustWindowRectEx(&rect, WS_OVERLAPPEDWINDOW, FALSE, 0);
    SetWindowPos(hwnd, NULL, 0, 0, rect.right - rect.left, rect.bottom - rect.top, SWP_NOMOVE | SWP_NOZORDER);
}

static HWND open_window(void) {
    WNDCLASSW window_class = {0};
    window_class.lpfnWndProc = procedure;
    window_class.hInstance = GetModuleHandleW(NULL);
    window_class.lpszClassName = L"KeainieGame";
    window_class.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    if (!RegisterClassW(&window_class)) {
        line("window", "register");
        return NULL;
    }
    RECT rect = {0, 0, 320, 240};
    AdjustWindowRectEx(&rect, WS_OVERLAPPEDWINDOW, FALSE, 0);
    HWND hwnd = CreateWindowExW(0, L"KeainieGame", L"Keainie game probe", WS_OVERLAPPEDWINDOW, 100, 100,
                                rect.right - rect.left, rect.bottom - rect.top, NULL, NULL, window_class.hInstance, NULL);
    if (!hwnd) {
        line("window", "create");
        return NULL;
    }
    ShowWindow(hwnd, SW_SHOWNORMAL);
    UpdateWindow(hwnd);
    pump();
    RECT client;
    GetClientRect(hwnd, &client);
    line("window", "%s", client.right == 320 && client.bottom == 240 ? "ok" : "size");
    return hwnd;
}

static void input(HWND hwnd) {
    RAWINPUTDEVICE devices[2] = {{0x01, 0x02, 0, hwnd}, {0x01, 0x06, 0, hwnd}};
    BOOL registered = RegisterRawInputDevices(devices, 2, sizeof devices[0]);
    line("raw_register", "%s", registered ? "ok" : "failed");
    if (!registered) line("raw_register_error", "%lu", GetLastError());
    UINT count = 0;
    UINT listed = GetRawInputDeviceList(NULL, &count, sizeof(RAWINPUTDEVICELIST));
    line("raw_device_list", "%s", listed == 0 ? "ok" : "failed");
    UINT registered_count = 0;
    GetRegisteredRawInputDevices(NULL, &registered_count, sizeof(RAWINPUTDEVICE));
    line("raw_registered", "%u", registered_count);
    // 自己投给自己的按键、鼠标消息（不碰真的键盘）：窗口过程收得到，TranslateMessage 把空格键变成 WM_CHAR 32
    PostMessageW(hwnd, WM_KEYDOWN, VK_SPACE, 0x00390001);
    PostMessageW(hwnd, WM_MOUSEMOVE, 0, MAKELPARAM(10, 20));
    pump();
    line("key_down", "%d", seen.key_down);
    line("key_char", "%d", seen.key_char);
    line("mouse_move", "%d,%d", seen.mouse_x, seen.mouse_y);
    SHORT state = GetKeyState(VK_SPACE);
    line("key_state_after_post", "%s", state & 0x8000 ? "down" : "up");
}

// ---- 五、D3D11：交换链、改大小、可选全屏 ----
static void back_size(IDXGISwapChain *chain, const char *name, UINT width, UINT height) {
    ID3D11Texture2D *back = NULL;
    HRESULT hr = IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back);
    if (FAILED(hr)) {
        result(name, hr);
        return;
    }
    D3D11_TEXTURE2D_DESC desc;
    ID3D11Texture2D_GetDesc(back, &desc);
    if (desc.Width == width && desc.Height == height) line(name, "match");
    else line(name, "%ux%u", desc.Width, desc.Height);
    ID3D11Texture2D_Release(back);
}

static void frame(ID3D11Device *device, ID3D11DeviceContext *context, IDXGISwapChain *chain, const char *name) {
    ID3D11Texture2D *back = NULL;
    ID3D11RenderTargetView *target = NULL;
    static const float color[4] = {0.0f, 0.0f, 0.4f, 1.0f};
    HRESULT hr = IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back);
    if (SUCCEEDED(hr)) hr = ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &target);
    if (SUCCEEDED(hr)) {
        ID3D11DeviceContext_OMSetRenderTargets(context, 1, &target, NULL);
        ID3D11DeviceContext_ClearRenderTargetView(context, target, color);
        ID3D11DeviceContext_OMSetRenderTargets(context, 0, NULL, NULL);
        hr = IDXGISwapChain_Present(chain, 0, 0);
    }
    if (name) result(name, hr);
    if (target) ID3D11RenderTargetView_Release(target);
    if (back) ID3D11Texture2D_Release(back);
}

static void graphics(HWND hwnd, int warp, int fullscreen) {
    DXGI_SWAP_CHAIN_DESC desc = {0};
    desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.OutputWindow = hwnd;
    desc.Windowed = TRUE;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    desc.Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH;
    IDXGISwapChain *chain = NULL;
    ID3D11Device *device = NULL;
    ID3D11DeviceContext *context = NULL;
    HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, warp ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL,
                                               0, D3D11_SDK_VERSION, &desc, &chain, &device, NULL, &context);
    result("device", hr);
    if (FAILED(hr)) return;
    back_size(chain, "buffer_size", 320, 240);
    frame(device, context, chain, "present");

    // 改窗口大小：等 WM_SIZE，放掉对后备缓冲的引用，ResizeBuffers 给 0 跟着窗口走（文档「IDXGISwapChain::ResizeBuffers」）
    int before = seen.size_events;
    client_size(hwnd, 400, 300);
    pump();
    line("resize_event", "%s", seen.size_events > before ? "seen" : "missing");
    result("resize_buffers", IDXGISwapChain_ResizeBuffers(chain, 0, 0, 0, DXGI_FORMAT_UNKNOWN, desc.Flags));
    back_size(chain, "buffer_after_resize", 400, 300);
    frame(device, context, chain, "present_after_resize");

    if (fullscreen) {
        hr = IDXGISwapChain_SetFullscreenState(chain, TRUE, NULL);
        result("fullscreen_on", hr);
        if (SUCCEEDED(hr)) {
            BOOL state = FALSE;
            IDXGISwapChain_GetFullscreenState(chain, &state, NULL);
            line("fullscreen_state", "%s", state ? "on" : "off");
            pump();
            result("fullscreen_resize", IDXGISwapChain_ResizeBuffers(chain, 0, 0, 0, DXGI_FORMAT_UNKNOWN, desc.Flags));
            frame(device, context, chain, "present_fullscreen");
            result("fullscreen_off", IDXGISwapChain_SetFullscreenState(chain, FALSE, NULL));
            pump();
        }
    }

    // ---- 六、固定帧率：60 帧每秒走 30 帧，到点前 Sleep(1) 让出去 ----
    timeBeginPeriod(1);
    double start = now_ms(), next = start;
    for (int i = 0; i < 30; i++) {
        pump();
        frame(device, context, chain, NULL);
        next += 1000.0 / 60.0;
        while (now_ms() < next - 1.0) Sleep(1);
        while (now_ms() < next) {
        }
    }
    double elapsed = now_ms() - start;
    timeEndPeriod(1);
    line("loop_frames", "30");
    // 应该是 500 毫秒左右
    line("loop_pace", "%s", elapsed < 450 ? "fast" : elapsed <= 700 ? "paced" : "slow");

    IDXGISwapChain_Release(chain);
    ID3D11DeviceContext_Release(context);
    ID3D11Device_Release(device);
}

// ---- 七、声音 ----
typedef HRESULT(WINAPI *xaudio2_create_fn)(IXAudio2 **, UINT32, XAUDIO2_PROCESSOR);

static void sound(void) {
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("com_init", hr);
    IMMDeviceEnumerator *enumerator = NULL;
    hr = CoCreateInstance(&clsid_enumerator, NULL, CLSCTX_ALL, &iid_enumerator, (void **)&enumerator);
    result("wasapi_enumerator", hr);
    if (SUCCEEDED(hr)) {
        IMMDevice *speaker = NULL;
        hr = IMMDeviceEnumerator_GetDefaultAudioEndpoint(enumerator, eRender, eConsole, &speaker);
        // 有没有声卡和机器有关（GitHub 的 Windows 没有）
        line("info_wasapi_default", "%08lX", (unsigned long)hr);
        if (speaker) IMMDevice_Release(speaker);
        IMMDeviceEnumerator_Release(enumerator);
    }

    HMODULE dll = LoadLibraryW(L"xaudio2_9.dll");
    line("xaudio2_dll", "%s", dll ? "ok" : "missing");
    xaudio2_create_fn create = dll ? (xaudio2_create_fn)(void *)GetProcAddress(dll, "XAudio2Create") : NULL;
    if (!create) return;
    IXAudio2 *audio = NULL;
    hr = create(&audio, 0, XAUDIO2_DEFAULT_PROCESSOR);
    result("xaudio2_create", hr);
    if (FAILED(hr)) return;
    IXAudio2MasteringVoice *master = NULL;
    hr = IXAudio2_CreateMasteringVoice(audio, &master, 2, 48000, 0, NULL, NULL, AudioCategory_GameEffects);
    line("info_xaudio2_master", "%08lX", (unsigned long)hr);
    if (SUCCEEDED(hr)) {
        // 0.25 秒 440 Hz 正弦波，16 位单声道，音量 0：走一遍放声音的路，不出声
        static short samples[12000];
        for (int i = 0; i < 12000; i++) samples[i] = (short)(8000.0 * sin(2.0 * 3.14159265358979 * 440.0 * i / 48000.0));
        WAVEFORMATEX format = {WAVE_FORMAT_PCM, 1, 48000, 96000, 2, 16, 0};
        IXAudio2SourceVoice *voice = NULL;
        hr = IXAudio2_CreateSourceVoice(audio, &voice, &format, 0, XAUDIO2_DEFAULT_FREQ_RATIO, NULL, NULL, NULL);
        line("info_xaudio2_source", "%08lX", (unsigned long)hr);
        if (SUCCEEDED(hr)) {
            IXAudio2SourceVoice_SetVolume(voice, 0.0f, XAUDIO2_COMMIT_NOW);
            XAUDIO2_BUFFER buffer = {0};
            buffer.Flags = XAUDIO2_END_OF_STREAM;
            buffer.AudioBytes = sizeof samples;
            buffer.pAudioData = (const BYTE *)samples;
            hr = IXAudio2SourceVoice_SubmitSourceBuffer(voice, &buffer, NULL);
            if (SUCCEEDED(hr)) hr = IXAudio2SourceVoice_Start(voice, 0, XAUDIO2_COMMIT_NOW);
            line("info_xaudio2_start", "%08lX", (unsigned long)hr);
            XAUDIO2_VOICE_STATE state;
            DWORD until = GetTickCount() + 2000;
            do {
                Sleep(10);
                IXAudio2SourceVoice_GetState(voice, &state, 0);
            } while (state.BuffersQueued > 0 && (LONG)(until - GetTickCount()) > 0);
            line("info_xaudio2_played", "%s", state.BuffersQueued == 0 ? "yes" : "stuck");
            IXAudio2SourceVoice_DestroyVoice(voice);
        }
        IXAudio2MasteringVoice_DestroyVoice(master);
    }
    IXAudio2_Release(audio);
    CoUninitialize();
}

int main(int argc, char **argv) {
    int warp = 0, fullscreen = 0;
    for (int i = 1; i < argc; i++) {
        warp |= strcmp(argv[i], "--warp") == 0;
        fullscreen |= strcmp(argv[i], "--fullscreen") == 0;
    }
    timer();
    save_game();
    known_folders();
    gamepad();
    HWND hwnd = open_window();
    if (hwnd) {
        input(hwnd);
        graphics(hwnd, warp, fullscreen);
    }
    sound();
    if (hwnd) DestroyWindow(hwnd);
    line("done", "ok");
    return 0;
}
