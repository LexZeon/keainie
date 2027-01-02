/* SPDX-License-Identifier: MIT
 * 文档「Console Screen Buffers」「Keyboard Input Overview」「Using the Clipboard」。
 * 这扇窗口只用公开 Win32。标准输入是格子和标题，标准输出是 INPUT_RECORD 和下列七种通知。
 * 管道的另一头在 conpty/service/window.rs。读取另开线程，窗口线程不等下一幅。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <windowsx.h>
#include <stdint.h>
#include <stdlib.h>

enum { READY = 0x10000, TAKEN, RESIZE, SCROLL_ROWS, CLOSE_VIEW, SELECTION, SCROLL_TO };
enum { FRAME = WM_APP + 1, END_VIEW, TRAIL = 1 << 25, LEAD = 1 << 24, LINE = 1 << 26 };
typedef struct { DWORD scalar; COLORREF fg, bg; } Cell;
typedef struct {
    DWORD cols, rows, left, top, x, y, cursor, mode, title;
    WORD active, height;
} Header;
typedef struct { Header h; Cell cells[]; } Page;

static HANDLE input, output;
static Page *page;
/* 文档「InterlockedExchangePointer」。窗口消息只通知有了新画面，不从消息里取地址。 */
static void *volatile waiting;
static HFONT font;
static int cw, ch, anchor = -1, extent = -1;
static BOOL dragging, placing;
static DWORD buttons;
static WCHAR chars[256];

static BOOL get(void *into, DWORD size) {
    DWORD n;
    BYTE *p = into;
    while (size) {
        if (!ReadFile(input, p, size, &n, NULL) || !n) return FALSE;
        size -= n;
        p += n;
    }
    return TRUE;
}
static DWORD WINAPI read_pages(void *window) {
    Header h;
    while (get(&h, sizeof h)) {
        if (!h.cols || !h.rows || h.cols > 32767 || h.rows > 32767 ||
            h.cols * h.rows > 262144 || h.title > 32767) break;
        DWORD size = h.cols * h.rows * sizeof(Cell) + h.title * sizeof(WCHAR);
        Page *p = calloc(1, sizeof h + size + sizeof(WCHAR));
        if (!p) break;
        p->h = h;
        if (!get(p->cells, size)) { free(p); break; }
        InterlockedExchangePointer(&waiting, p);
        if (!PostMessageW(window, FRAME, 0, 0)) {
            free(InterlockedExchangePointer(&waiting, NULL));
            break;
        }
    }
    PostMessageW(window, END_VIEW, 0, 0);
    return 0;
}
static void send_record(const void *record) {
    DWORD n;
    if (!WriteFile(output, record, 20, &n, NULL) || n != 20) PostQuitMessage(1);
}
static void tell(DWORD what, DWORD value) {
    DWORD record[5] = {what, value};
    send_record(record);
}
static DWORD modifiers(void) {
    DWORD flags = 0;
    if (GetKeyState(VK_SHIFT) < 0) flags |= SHIFT_PRESSED;
    if (GetKeyState(VK_LCONTROL) < 0) flags |= LEFT_CTRL_PRESSED;
    if (GetKeyState(VK_RCONTROL) < 0) flags |= RIGHT_CTRL_PRESSED;
    if (GetKeyState(VK_LMENU) < 0) flags |= LEFT_ALT_PRESSED;
    if (GetKeyState(VK_RMENU) < 0) flags |= RIGHT_ALT_PRESSED;
    if (GetKeyState(VK_CAPITAL) & 1) flags |= CAPSLOCK_ON;
    return flags;
}
static void key(WORD vk, WCHAR c, LPARAM data, BOOL down) {
    INPUT_RECORD record = {.EventType = KEY_EVENT};
    KEY_EVENT_RECORD *k = &record.Event.KeyEvent;
    k->bKeyDown = down;
    k->wRepeatCount = LOWORD(data) ? LOWORD(data) : 1;
    k->wVirtualKeyCode = vk;
    k->wVirtualScanCode = (data >> 16) & 255;
    k->uChar.UnicodeChar = c;
    k->dwControlKeyState = modifiers() | ((data & (1 << 24)) ? ENHANCED_KEY : 0);
    send_record(&record);
}
static int encode(Cell cell, WCHAR *p) {
    DWORD c = cell.scalar & 0x1fffff;
    if (cell.scalar & TRAIL) return 0;
    if (c < 32 || c > 0x10ffff) c = ' ';
    if (c <= 65535) { p[0] = (WCHAR)c; return 1; }
    c -= 65536;
    p[0] = 0xd800 + (c >> 10);
    p[1] = 0xdc00 + (c & 1023);
    return 2;
}
static void selection(HWND w) {
    DWORD record[5] = {SELECTION, anchor, extent};
    send_record(record);
    InvalidateRect(w, NULL, FALSE);
}
static void deselect(HWND w) {
    anchor = extent = -1;
    dragging = FALSE;
    if (GetCapture() == w) ReleaseCapture();
    selection(w);
}
static void copy_text(HWND w) {
    if (anchor < 0 || !page) return;
    int first = min(anchor, extent), last = max(anchor, extent), cols = page->h.cols;
    if ((page->cells[first].scalar & TRAIL) && first % cols) --first;
    HGLOBAL block = GlobalAlloc(GMEM_MOVEABLE, (4 * (last - first + 1) + 1) * sizeof(WCHAR));
    if (!block) return;
    WCHAR *p = GlobalLock(block);
    if (!p) { GlobalFree(block); return; }
    for (int i = first; i <= last; ++i) {
        if (i != first && i % cols == 0) { *p++ = '\r'; *p++ = '\n'; }
        p += encode(page->cells[i], p);
    }
    *p = 0;
    GlobalUnlock(block);
    if (OpenClipboard(w)) {
        if (EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, block)) block = NULL;
        CloseClipboard();
    }
    if (block) GlobalFree(block);
    deselect(w);
}
static void paste(HWND w) {
    if (!OpenClipboard(w)) return;
    HANDLE block = GetClipboardData(CF_UNICODETEXT);
    const WCHAR *s = block ? GlobalLock(block) : NULL;
    WCHAR *text = NULL;
    if (s) {
        size_t n = 0, end = GlobalSize(block) / sizeof(WCHAR);
        while (n < end && n < 32768 && s[n]) ++n;
        text = calloc(n + 1, sizeof(WCHAR));
        if (text) memcpy(text, s, n * sizeof(WCHAR));
        GlobalUnlock(block);
    }
    CloseClipboard();
    if (text) {
        for (WCHAR *p = text; *p; ++p) {
            if (*p == '\n' && p != text && p[-1] == '\r') continue;
            key(0, *p == '\n' ? '\r' : *p, 0, TRUE);
        }
        free(text);
    }
}
static void mouse(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (!page) return;
    Header h = page->h;
    POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
    if (msg == WM_MOUSEWHEEL) ScreenToClient(w, &pt);
    int x = min((int)h.cols - 1, max(0, pt.x / cw)), y = min((int)h.rows - 1, max(0, pt.y / ch));
    int pos = y * h.cols + x;
    BOOL report = (h.mode & (ENABLE_QUICK_EDIT_MODE | ENABLE_MOUSE_INPUT)) == ENABLE_MOUSE_INPUT;
    if (!report || dragging || GetKeyState(VK_SHIFT) < 0) {
        if (msg == WM_MOUSEWHEEL) tell(SCROLL_ROWS, -3 * GET_WHEEL_DELTA_WPARAM(wp) / WHEEL_DELTA);
        if (msg == WM_RBUTTONDOWN) {
            if (anchor >= 0) copy_text(w); else paste(w);
        }
        if (msg == WM_LBUTTONDOWN) {
            SetCapture(w);
            dragging = TRUE;
            anchor = extent = pos;
        }
        if (dragging) {
            extent = pos;
            selection(w);
            if (msg == WM_LBUTTONUP) { dragging = FALSE; ReleaseCapture(); }
        }
        return;
    }
    INPUT_RECORD record = {.EventType = MOUSE_EVENT};
    MOUSE_EVENT_RECORD *m = &record.Event.MouseEvent;
    m->dwMousePosition = (COORD){x + h.left, y + h.top};
    if (msg == WM_LBUTTONDOWN) buttons |= 1;
    if (msg == WM_LBUTTONUP) buttons &= ~1;
    if (msg == WM_RBUTTONDOWN) buttons |= 2;
    if (msg == WM_RBUTTONUP) buttons &= ~2;
    if (msg == WM_MBUTTONDOWN) buttons |= 4;
    if (msg == WM_MBUTTONUP) buttons &= ~4;
    m->dwButtonState = buttons;
    m->dwControlKeyState = modifiers();
    if (msg == WM_MOUSEMOVE) m->dwEventFlags = MOUSE_MOVED;
    if (msg == WM_MOUSEWHEEL) {
        m->dwButtonState |= wp & 0xffff0000;
        m->dwEventFlags = MOUSE_WHEELED;
    }
    send_record(&record);
}

/* AppKit 的 NSTextInputClient 从同一帧取光标位置。组合中的文字留在那里，只接收确认的字符。 */
static BOOL selected(int i) {
    return i >= min(anchor, extent) && i <= max(anchor, extent);
}
/* 文档「ExtTextOutW」：每段有自己的背景和裁剪框，相邻同色的单格字合画。 */
static void paint(HWND w) {
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(w, &ps);
    FillRect(dc, &ps.rcPaint, GetStockObject(BLACK_BRUSH));
    if (page) {
        Header h = page->h;
        HGDIOBJ old = SelectObject(dc, font);
        for (int y = 0; y < (int)h.rows; ++y) {
            if ((y+1)*ch <= ps.rcPaint.top || y*ch >= ps.rcPaint.bottom) continue;
            for (int x = 0; x < (int)h.cols;) {
                int at = y*h.cols + x;
                Cell c = page->cells[at];
                if (c.scalar & TRAIL) { ++x; continue; }
                BOOL pick = selected(at);
                int start = x, n = 0, dx[256];
                WCHAR text[256];
                do {
                    Cell v = page->cells[y*h.cols + x];
                    if (v.fg != c.fg || v.bg != c.bg || ((v.scalar ^ c.scalar) & LINE) ||
                        (v.scalar & TRAIL) || selected(y*h.cols+x) != pick) break;
                    int count = encode(v, text+n);
                    int width = (v.scalar & LEAD) ? 2 : 1;
                    dx[n] = width * cw;
                    if (count == 2) dx[n+1] = 0;
                    n += count;
                    x += width;
                } while (x < (int)h.cols && n < 255);
                RECT rect = {start*cw, y*ch, x*cw, (y+1)*ch};
                SetTextColor(dc, pick ? c.bg : c.fg);
                SetBkColor(dc, pick ? c.fg : c.bg);
                ExtTextOutW(dc, rect.left, rect.top, ETO_OPAQUE|ETO_CLIPPED, &rect, text, n, dx);
                if (c.scalar & LINE) {
                    HBRUSH brush = CreateSolidBrush(pick ? c.bg : c.fg);
                    rect.top = rect.bottom-1;
                    FillRect(dc, &rect, brush);
                    DeleteObject(brush);
                }
            }
        }
        SelectObject(dc, old);
        if (HIWORD(h.cursor) && h.x >= h.left && h.y >= h.top &&
            h.x-h.left < h.cols && h.y-h.top < h.rows) {
            int x = (h.x-h.left)*cw, bottom = (h.y-h.top+1)*ch;
            RECT cursor = {x, bottom-max(1, ch*LOWORD(h.cursor)/100), x+cw, bottom};
            InvertRect(dc, &cursor);
        }
    }
    EndPaint(w, &ps);
}
static void fit(HWND w, int cols, int rows) {
    /* 文档「AdjustWindowRectExForDpi」不算滚动条。conwin 的 650 宽去掉
     * 两边各 8 和竖条 17，客户区 617，刚好 77 列。WM_SIZE 已经扣过。 */
    RECT rect = {0, 0, cols*cw + GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(w)), rows*ch};
    AdjustWindowRectExForDpi(&rect, WS_OVERLAPPEDWINDOW, FALSE, 0, GetDpiForWindow(w));
    placing = TRUE;
    SetWindowPos(w, NULL, 0, 0, rect.right-rect.left, rect.bottom-rect.top, SWP_NOZORDER|SWP_NOMOVE|SWP_NOACTIVATE);
    placing = FALSE;
}
static void set_font(HWND w) {
    UINT dpi = GetDpiForWindow(w);
    cw = max(1, MulDiv(8, dpi, 96));
    ch = max(1, MulDiv(16, dpi, 96));
    if (font) DeleteObject(font);
    /* 高给正数：字连头带尾正好一格。给负数是只算字身，g、p 的尾巴会被下一行盖掉（文档「CreateFontW」的 cHeight）。 */
    font = CreateFontW(ch, cw, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                       OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, FIXED_PITCH|FF_MODERN, L"Consolas");
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    /* 文档「WM_COPY」「WM_PASTE」。Mac 的编辑命令复用下方 Ctrl+Shift+C/V 的操作。 */
    case WM_COPY: copy_text(w); return 0;
    case WM_PASTE: paste(w); return 0;
    case FRAME: {
        Page *next = InterlockedExchangePointer(&waiting, NULL);
        if (!next) return 0;
        Header h = next->h;
        BOOL resize = !page || h.cols != page->h.cols || h.rows != page->h.rows;
        BOOL scroll = resize || h.top != page->h.top || h.height != page->h.height;
        if (resize || h.active != page->h.active || h.top != page->h.top || h.left != page->h.left) deselect(w);
        WCHAR *title = (WCHAR *)(next->cells + h.rows*h.cols);
        if (!page || wcscmp(title, (WCHAR *)(page->cells + page->h.rows*page->h.cols))) SetWindowTextW(w, title);
        free(page);
        page = next;
        if (resize && !IsZoomed(w) && !IsIconic(w)) {
            /* conwin 的 SetWindowPos 要原样保留外框，不把整格以外的几个像素裁掉。 */
            RECT rect;
            if (!GetClientRect(w, &rect) || (DWORD)(rect.right/cw) != h.cols || (DWORD)(rect.bottom/ch) != h.rows)
                fit(w, h.cols, h.rows);
        }
        if (scroll) {
            /* 文档「SetScrollInfo」：末行也算一行，滚动条不可用时仍保留宽度。 */
            SCROLLINFO info = {.cbSize = sizeof info, .fMask = SIF_RANGE|SIF_PAGE|SIF_POS|SIF_DISABLENOSCROLL,
                               .nMax = h.height-1, .nPage = h.rows, .nPos = (int)h.top};
            SetScrollInfo(w, SB_VERT, &info, TRUE);
        }
        InvalidateRect(w, NULL, FALSE);
        tell(TAKEN, 0);
        return 0;
    }
    case END_VIEW: DestroyWindow(w); return 0;
    case WM_CLOSE: tell(CLOSE_VIEW, 0); return 0;
    case WM_DESTROY: PostQuitMessage(0); return 0;
    case WM_PAINT: paint(w); return 0;
    case WM_ERASEBKGND: return 1;
    case WM_DPICHANGED:
        set_font(w);
        if (page) fit(w, page->h.cols, page->h.rows);
        return 0;
    case WM_SIZE:
        if (page && !placing && wp != SIZE_MINIMIZED)
            tell(RESIZE, MAKELONG(max(1, LOWORD(lp)/cw), max(1, HIWORD(lp)/ch)));
        return 0;
    /* 文档「WM_VSCROLL」。行号至多 32766，消息的高半字装得下。 */
    case WM_VSCROLL:
        if (!page) return 0;
        switch (LOWORD(wp)) {
        case SB_LINEUP: tell(SCROLL_ROWS, -1); break;
        case SB_LINEDOWN: tell(SCROLL_ROWS, 1); break;
        case SB_PAGEUP: tell(SCROLL_ROWS, -page->h.rows); break;
        case SB_PAGEDOWN: tell(SCROLL_ROWS, page->h.rows); break;
        case SB_TOP: tell(SCROLL_TO, 0); break;
        case SB_BOTTOM: tell(SCROLL_TO, page->h.height-1); break;
        case SB_THUMBTRACK: case SB_THUMBPOSITION: tell(SCROLL_TO, HIWORD(wp)); break;
        }
        return 0;
    case WM_MOUSEWHEEL: case WM_MOUSEMOVE:
    case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_RBUTTONDOWN: case WM_RBUTTONUP:
    case WM_MBUTTONDOWN: case WM_MBUTTONUP: mouse(w, msg, wp, lp); return 0;
    case WM_KEYDOWN:
        if (wp == VK_F11) { ShowWindow(w, IsZoomed(w) ? SW_RESTORE : SW_MAXIMIZE); return 0; }
        if (wp < 256 && (wp < VK_SPACE || wp > VK_HELP) && MapVirtualKeyW(wp, MAPVK_VK_TO_CHAR)) return 0;
        if (wp == VK_SPACE || wp == VK_PACKET || wp == VK_PROCESSKEY || wp == VK_RETURN || wp == VK_BACK || wp == VK_TAB) return 0;
        key(wp, 0, lp, TRUE);
        return 0;
    case WM_CHAR: {
        /* KEYBDINPUT 的 Unicode 包扫描码为零，代理对分两条 WM_CHAR 传来。 */
        WORD scan = (lp >> 16) & 255;
        WORD vk = scan ? MapVirtualKeyW(scan, MAPVK_VSC_TO_VK) : VK_PACKET;
        if (vk < 256) chars[vk] = wp;
        key(vk, wp, lp, TRUE);
        return 0;
    }
    case WM_KEYUP:
        if (wp < 256) {
            key(wp, chars[wp], lp, FALSE);
            chars[wp] = 0;
        }
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}
int WINAPI wWinMain(HINSTANCE instance, HINSTANCE previous, WCHAR *args, int show) {
    (void)previous; (void)args;
    _Static_assert(sizeof(INPUT_RECORD) == 20, "INPUT_RECORD");
    input = GetStdHandle(STD_INPUT_HANDLE);
    output = GetStdHandle(STD_OUTPUT_HANDLE);
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    WNDCLASSW wc = {.lpfnWndProc = proc, .hInstance = instance, .lpszClassName = L"ConsoleWindowClass",
                    .hCursor = LoadCursorW(NULL, IDC_IBEAM)};
    if (!RegisterClassW(&wc)) return 1;
    HWND w = CreateWindowW(wc.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VSCROLL, CW_USEDEFAULT, CW_USEDEFAULT,
                           640, 400, NULL, NULL, instance, NULL);
    if (!w) return 2;
    set_font(w);
    fit(w, 120, 30);
    HANDLE reader = CreateThread(NULL, 0, read_pages, w, 0, NULL);
    if (!reader) return 3;
    CloseHandle(reader);
    ShowWindow(w, show);
    tell(READY, (DWORD)(uintptr_t)w);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) {
        if (m.message == WM_KEYDOWN && GetKeyState(VK_CONTROL) < 0 && GetKeyState(VK_SHIFT) < 0 && GetKeyState(VK_MENU) >= 0) {
            if (m.wParam == 'C') { copy_text(w); continue; }
            if (m.wParam == 'V') { paste(w); continue; }
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    free(page);
    DeleteObject(font);
    return 0;
}
