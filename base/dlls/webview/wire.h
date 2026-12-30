// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。ExtEscape 自定义命令，最多四个以 0 结尾的 UTF-16 字符串。两边都没有对方的指针。
#include <stdint.h>
#define WV_ESCAPE 0x4b575632
// WKWebView.customUserAgent 没设时，WebKit 送出去的就是这一串（base/tests/webview-set.c 和网页读到的对过）。
#define WV_AGENT "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)"
enum Command {
    Probe, OpenView, Poll, CloseView, Layout, Focus, Url, Html, Refresh, Back, Forward, Halt,
    Decide, Evaluate, Inject, Uninject, Json, Plain, Configure, MapHost, UnmapHost,
    AddHost, DropHost, ReplyHost, SetCookie, DropCookie, ClearCookies, GetJar, AnswerKey, Preview, LeaveFocus,
    DeleteUri, DeletePair, ReplyDialog, RuntimeAvailable=34,
    PrintPdf, SaveDownload, CancelDownload, SendRequest, RewriteRequest, SupplyResponse, WatchMenu,
    SetAgent, SetScheme, ClearData, AllowDrop, SetFilters, Piece
};
enum Notice {
    Starting=100, Committed, Finished, Titled, Received, Evaluated, Requested, NewWindow, Closing,
    AskPermission, Downloading, HostCall, CookieItem, JarEnd, Accelerator, Ready, Fullscreen, FocusIn, FocusOut,
    TabOut, UserZoom, PreviewData, PreviewEnd, ShowDialog, BadCertificate, RendererGone,
    MenuOpening, ResponseReceived, PdfData, PdfEnd, DownloadData, DownloadEnd,
    Cleared, Asked, FrameStarting, Part
};
// Packet.flags，SDK Settings 的开关。DefaultFlags 是各属性文档写的默认值。
enum {
    FlagScript=1, FlagMessage=2, FlagHost=4, FlagMenu=8, FlagTools=16, FlagZoom=32, FlagDialog=64, FlagStatus=128,
    FlagErrorPage=256, FlagKeys=512, FlagPinch=1024, FlagSwipe=2048, FlagReputation=4096, FlagRegion=8192,
    FlagAutoplay=16384, // 环境的启动参数，开视图时定下来
    DefaultFlags=8191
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
// ADR 0403。一次放不下的整包切成 Piece（去）、Part（来），头里 tag 是整包多长，value 是这一片从哪里起。
// SupplyResponse、Asked 的四个字符串后面跟着正文原样的字节，left 是它的长度，整包补成偶数。
#define WV_MOST (512u*1024*1024)
#define WV_LIMIT (2*1024*1024 + 64)
#define WV_REPLY (128*1024)
