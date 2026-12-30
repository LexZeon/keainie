// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。ExtEscape 自定义命令，最多四个以 0 结尾的 UTF-16 字符串。两边都没有对方的指针。
#include <stdint.h>
#define WV_ESCAPE 0x4b575632
enum Command {
    Probe, OpenView, Poll, CloseView, Layout, Focus, Url, Html, Refresh, Back, Forward, Halt,
    Decide, Evaluate, Inject, Uninject, Json, Plain, Configure, MapHost, UnmapHost,
    AddHost, DropHost, ReplyHost, SetCookie, DropCookie, ClearCookies, GetJar, AnswerKey, Preview, LeaveFocus,
    DeleteUri, DeletePair, ReplyDialog, RuntimeAvailable=34,
    PrintPdf, SaveDownload, CancelDownload, SendRequest, RewriteRequest, SupplyResponse, WatchMenu
};
enum Notice {
    Starting=100, Committed, Finished, Titled, Received, Evaluated, Requested, NewWindow, Closing,
    AskPermission, Downloading, HostCall, CookieItem, JarEnd, Accelerator, Ready, Fullscreen, FocusIn, FocusOut,
    TabOut, UserZoom, PreviewData, PreviewEnd, ShowDialog, BadCertificate, RendererGone,
    MenuOpening, ResponseReceived, PdfData, PdfEnd, DownloadData, DownloadEnd
};
typedef struct {
    uint32_t op, view, tag, value;
    int32_t left, top, right, bottom;
    union { double zoom; double expires; }; // SetCookie、CookieItem 同一格传 Unix 秒。
    uint8_t alpha, red, green, blue;
    uint32_t flags; // Layout 的 tag 带父窗口。PreviewData 的 value 是后面二进制的字节数。
    uint16_t text[];
} Packet;
_Static_assert(sizeof(Packet)==48, "ADR 0351");
#define WV_LIMIT (2*1024*1024 + 64)
#define WV_REPLY (128*1024)
