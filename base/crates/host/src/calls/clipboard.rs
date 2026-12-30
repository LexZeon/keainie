// SPDX-License-Identifier: LGPL-2.1-or-later
//! 剪贴板（文档「Clipboard」），和 Mac 的剪贴板互通。规矩在 [`base_nt::clipboard`]（照真 Windows 的 `Window/clip_*`），
//! 字、图、文件怎么换在 [`base_nt::clipboard::convert`]，碰 `NSPasteboard` 在 [`crate::cocoa::pasteboard`]。这里把它们接起来：
//!
//! - Windows 上剪贴板是整个系统一份，底座每个 Windows 进程是一个 Mac 进程：共用的那一份就是 Mac 的剪贴板。程序关上剪贴板时
//!   （[`Calls::publish`]）把放的几种原样放上去（类型名 [`RawName`]，别的底座程序照原样拿），再换出 Mac 的程序认的字、网页、图、文件。
//! - 每次打开、问有什么时先看 Mac 的剪贴板变过没有（[`Calls::clipboard_sync`]）：变了就是别的程序放了新的，只记有哪几种，
//!   内容在用户明确粘贴或程序真要时才读（见 [`paste`]）。
//! - 说好要了才给的（SetClipboardData 给 NULL）：Mac 那边也说好要了才给，别的程序来要时再问主人的窗口（[`Calls::provide`]）。
//!   主人走了，没给的就没了，和真 Windows 一样（`clip_owing`、`clip_child_late`）。
//! - 同一时刻只有一个程序打开着：共用表文件上的一个字节的锁（[`crate::shared::Shared::open_clipboard`]）。
//!
//! [`State::board`] 只在查、改时拿，拿着时不等主线程、不调窗口过程。重入时记下还要再放一次。
//! 主线程放好了只记回数。Mac 来要时由工作线程问主人。

pub(crate) mod paste;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use base_nt::clipboard::convert::{self, Dropped, RawName, RAW_ADDED};
use base_nt::clipboard::{Clipboard, Entry, Source, Step};
use base_nt::clipboard::{CF_BITMAP, CF_DIB, CF_DIBV5, CF_HDROP, CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT};
use base_nt::clipboard::{ERROR_ACCESS_DENIED, WM_CHANGECBCHAIN, WM_CLIPBOARDUPDATE, WM_DESTROYCLIPBOARD};
use base_nt::clipboard::{WM_DRAWCLIPBOARD, WM_RENDERALLFORMATS, WM_RENDERFORMAT};
use base_nt::letter::Letter;
use base_nt::window::DESKTOP;

use super::file_drop::windows_can_open;
use super::*;
use crate::cocoa::pasteboard::{self, Offer, Word};

/// 主人、盯着的窗口在别的线程上时最多等它多久。真 Windows 上原来的主人不收消息时，别的程序的 EmptyClipboard 等了 5 秒多才走
/// （第一版题里父进程没收消息，`clip_child_text` 的 ready=0）
const PATIENCE: Duration = Duration::from_secs(5);
/// 要一种说好要了才给的（WM_RENDERFORMAT），主人不答时最多等多久：真 Windows 2025 等满 30000 毫秒才答空，
/// 做一份要 4 秒、10 秒的都拿得到（`Window/wh_clip_slow`）
const RENDER_PATIENCE: Duration = Duration::from_secs(30);
/// Mac 的程序来要、主人连信都没取时最多等多久：等的时候 Mac 的那个程序是卡着的，比上面短；主人取了信、正在做的照等
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const MAC_PATIENCE: Duration = Duration::from_secs(3);
/// 有窗口盯着剪贴板、是它的主人时，隔多久看一次 Mac 的剪贴板变没变（AppKit 没有通知，只能看 `changeCount`；看一次几微秒）
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// 看见新的一回以后这么久里，再看都重新数一遍有哪几种（[`Seen`]）
const SETTLE: Duration = Duration::from_millis(500);
/// 看见变了，等 Mac 的程序放完最多多久：隔一会儿看一眼的那条线程先等这么久再读，免得盯着的窗口收两次；
/// 程序打开时看见的是空的，等到有了或者过了这么久
const LET_THEM_FINISH: Duration = Duration::from_millis(20);
/// 主人走了、替它收拾 Mac 的剪贴板时，别的底座程序正打开着的最多等多久
const TURN: Duration = Duration::from_secs(1);

const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NOACCESS: u32 = 998;

/// 注册的格式里，Mac 上也有对应的几种（文档「HTML Clipboard Format」；RTF 是 RICHEDIT.H 的 CF_RTF；PNG 是各家程序通用的叫法）
const HTML_FORMAT: &str = "HTML Format";
pub(super) const RTF_FORMAT: &str = "Rich Text Format";
const PNG_FORMAT: &str = "PNG";

/// 这个进程的剪贴板
#[derive(Default)]
pub(super) struct State {
    board: Mutex<Board>,
    publishing: std::sync::atomic::AtomicU8,
    published: std::sync::atomic::AtomicI64,
}

#[derive(Default)]
struct Board {
    rules: Clipboard,
    seen: Seen,
    /// Mac 的剪贴板上的几种（[`Source::Mac`]）各从哪一种读
    sources: Vec<(u32, ReadAs)>,
    /// 问主人要、等过头了的
    late: Option<Late>,
}

/// 等过头了的那封 WM_RENDERFORMAT
struct Late {
    letter: Arc<Letter>,
    /// 答了空给 Mac 的程序：那时是第几回。NSPasteboard 记着这个空的，同一回里不会再来要
    empty_on: Option<i64>,
}

/// 看到 Mac 的剪贴板第几回了。Mac 的程序往上放是先清空、再一种一种加，只有清空时 `changeCount` 变（`NSPasteboard.h`），
/// 正好在中间看见的不全：三个底座一起跑剪贴板的题，24 遍里碰上 10 遍。所以刚看见的一回，过一会儿还要再数一遍
#[derive(Default)]
struct Seen {
    /// 上回看、上回放时是第几回；还没看过是 None
    count: Option<i64>,
    /// 别的程序放的刚看见不久（[`SETTLE`]）：那时看见的是哪几种、什么时候。放稳了、自己放的是 None
    fresh: Option<(Vec<String>, Instant)>,
}

impl Seen {
    /// 第 `count` 回的已经看全了，不用再数有哪几种
    fn is_settled(&self, count: i64) -> bool {
        self.count == Some(count) && self.fresh.is_none()
    }

    /// 第 `count` 回的上面有 `kinds` 这几种：和上回看见的不一样答 true，记下来
    fn is_news(&mut self, count: i64, kinds: Vec<String>, now: Instant) -> bool {
        if self.count == Some(count) {
            // 两条线程一起看见的、自己刚放的，也走这里
            let Some((before, since)) = &self.fresh else { return false };
            if *before == kinds {
                if now.duration_since(*since) > SETTLE {
                    self.fresh = None;
                }
                return false;
            }
        }
        (self.count, self.fresh) = (Some(count), Some((kinds, now)));
        true
    }

    /// 自己放好了，是第 `count` 回：上面有什么自己知道
    fn is_ours(&mut self, count: i64) {
        (self.count, self.fresh) = (Some(count), None);
    }
}

impl Board {
    /// 主人是不是这个进程的窗口，让别的底座进程看得到
    fn show_owner(&self) {
        if let Some(shared) = crate::shared::shared() {
            shared.own_clipboard(self.rules.owner() != 0);
        }
    }
}

impl State {
    fn board(&self) -> MutexGuard<'_, Board> {
        let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        // NSPasteboard.changeCount：写完先记编号，接着谁先拿锁谁负责合进来。
        let count = self.published.swap(0, Ordering::Acquire);
        if count != 0 {
            board.seen.is_ours(count);
        }
        board
    }
}

/// 从 Mac 的剪贴板读一种，读哪一样、怎么换
#[derive(Clone, Debug, PartialEq, Eq)]
enum ReadAs {
    /// 别的底座程序原样放的
    Raw(String),
    /// 不用读：从剪贴板上的这一种换，那边说的
    Made(u32),
    Text,
    Html,
    Rtf,
    Png,
    TiffAsPng,
    /// 一张图，换成 CF_DIB、CF_DIBV5
    Dib(String),
    DibV5(String),
    Files,
}

/// 起名的格式在这里只写名字
#[derive(Clone, Debug, PartialEq, Eq)]
enum Format {
    Number(u32),
    Name(Vec<u16>),
}

impl Format {
    fn name(name: &str) -> Format {
        Format::Name(name.encode_utf16().collect())
    }
}

/// Mac 的剪贴板上的是谁放的
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// Mac 的程序（也算空的）：自动有的在这里补
    Mac,
    /// 别的底座程序：自动有的已经补好了
    Ours,
    /// 别的底座程序，在原来有的上面加的：主人还是主人
    OursOnTop,
}

/// Mac 的剪贴板上有这几种，Windows 的程序看见哪几种。照 Mac 上的次序（两边都是最能说明内容的在前）。
/// 有我们原样放的就只看那些：别的几种是从它们换的。有文件的只给文件，和 Windows 的资源管理器复制文件时一样，
/// 访达顺带放的文件名、图标不要
fn formats_of(kinds: &[String]) -> (Vec<(Format, ReadAs)>, By) {
    let raw = kinds.iter().filter_map(|kind| {
        Some(match RawName::from_type(kind)? {
            RawName::Number(number) => (Format::Number(number), ReadAs::Raw(kind.clone())),
            RawName::Name(name) => (Format::Name(name), ReadAs::Raw(kind.clone())),
            RawName::Made { format, from } => (Format::Number(format), ReadAs::Made(from)),
        })
    });
    let raw: Vec<_> = raw.collect();
    if !raw.is_empty() {
        let on_top = kinds.iter().any(|kind| kind == RAW_ADDED);
        return (raw, if on_top { By::OursOnTop } else { By::Ours });
    }
    if kinds.iter().any(|kind| kind == pasteboard::FILE) {
        return (vec![(Format::Number(CF_HDROP), ReadAs::Files)], By::Mac);
    }
    let mut out: Vec<(Format, ReadAs)> = Vec::new();
    for kind in kinds {
        let picture = [
            (Format::Number(CF_DIBV5), ReadAs::DibV5(kind.clone())),
            (Format::Number(CF_DIB), ReadAs::Dib(kind.clone())),
        ];
        // 名字是 `UTCoreTypes.h`、`NSPasteboard.h` 里的；老程序放的老名字，AppKit 自己会补上新的
        let found: Vec<(Format, ReadAs)> = match kind.as_str() {
            pasteboard::TEXT | "public.utf16-plain-text" | "public.utf16-external-plain-text" => {
                vec![(Format::Number(CF_UNICODETEXT), ReadAs::Text)]
            }
            pasteboard::HTML => vec![(Format::name(HTML_FORMAT), ReadAs::Html)],
            pasteboard::RTF => vec![(Format::name(RTF_FORMAT), ReadAs::Rtf)],
            pasteboard::PNG => [(Format::name(PNG_FORMAT), ReadAs::Png)].into_iter().chain(picture).collect(),
            pasteboard::TIFF
            | "public.jpeg"
            | "public.heic"
            | "com.compuserve.gif"
            | "org.webmproject.webp"
            | "com.microsoft.bmp" => picture.into(),
            _ => Vec::new(),
        };
        for (format, from) in found {
            if !out.iter().any(|(have, _)| *have == format) {
                out.push((format, from));
            }
        }
    }
    // Apple NSPasteboardTypeTIFF、微软 RegisterClipboardFormatW。和拖图时一样提供
    // 注册的 PNG 格式。排在原生格式后面，有原图即沿用，不让 TIFF 抢先。
    if kinds.iter().any(|k| k == pasteboard::TIFF) && !kinds.iter().any(|k| k == pasteboard::PNG) {
        out.push((Format::name(PNG_FORMAT), ReadAs::TiffAsPng));
    }
    (out, By::Mac)
}

/// 剪贴板上的几种原样放到 Mac 上，各叫什么（`name`）、内容是什么。自动有的只说从哪种换：看见的程序照着自己换，
/// 那一种已经没了的（`Window/clip_owing` 的 bitmap）也照样列着、拿不到
fn raw_offers(entries: &[Entry], name: impl Fn(u32) -> String) -> Vec<Offer> {
    let offer = |entry: &Entry| {
        let (kind, data) = match entry.source {
            Source::Made(from) => (RawName::Made { format: entry.format, from }.to_type(), Some(Arc::default())),
            Source::Late => (name(entry.format), None),
            // 别的程序放的、读不来的（用户不让读）不放
            _ => (name(entry.format), Some(entry.data.clone()?)),
        };
        Some(Offer { kind, data })
    };
    entries.iter().filter_map(offer).collect()
}

/// `C:\a\b` 这样的完整路径拆开；不是文件的路径、名字不合规矩的答 None
pub(super) fn dos_path(path: impl IntoIterator<Item = u16>) -> Option<base_nt::dos::FilePath> {
    let text = r"\??\".encode_utf16().chain(path).collect();
    match base_nt::dos::parse(&Name { root: 0, text: Some(text), flags: 0 }) {
        Ok(base_nt::dos::Target::File(path)) => Some(path),
        _ => None,
    }
}

/// 起来时给一次：Mac 的程序来要、隔一会儿看一眼，都找这个进程的剪贴板
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn start<H, P>(calls: &Arc<Calls<H, P>>)
where
    H: Host<File = crate::files::MacFile>,
    P: ThisProcess,
    Calls<H, P>: Send + Sync + 'static,
{
    let weak = Arc::downgrade(calls);
    pasteboard::set_provide(Box::new(move |kind| weak.upgrade()?.provide(kind)));
    let weak = Arc::downgrade(calls);
    let _ = WATCHED.set(Box::new(move || weak.upgrade().is_some_and(|calls| calls.clipboard_is_watched())));
    let weak = Arc::downgrade(calls);
    let _ = LOOK.set(Box::new(move || {
        if let Some(calls) = weak.upgrade().filter(|calls| calls.clipboard_is_watched()) {
            // 先问 Mac 再拿锁。主线程在兑现内容时，可能正在等工作线程读板。
            let count = pasteboard::change_count();
            if calls.clipboard.board().seen.count != count {
                std::thread::sleep(LET_THEM_FINISH);
            }
            calls.offer_again();
            calls.clipboard_sync();
        }
    }));
    let weak = Arc::downgrade(calls);
    let _ = EMPTIED.set(Box::new(move || {
        if let Some(calls) = weak.upgrade() {
            calls.emptied_elsewhere();
        }
    }));
    let weak = Arc::downgrade(calls);
    let _ = GIVE_FILES.set(Box::new(move || {
        if let Some(calls) = weak.upgrade() {
            calls.ask_for_files();
        }
    }));
}

type Job = Box<dyn Fn() + Send + Sync>;
static WATCHED: OnceLock<Box<dyn Fn() -> bool + Send + Sync>> = OnceLock::new();
static LOOK: OnceLock<Job> = OnceLock::new();
static EMPTIED: OnceLock<Job> = OnceLock::new();
static GIVE_FILES: OnceLock<Job> = OnceLock::new();

/// 微软 RemoveClipboardFormatListener、真 Windows Window/clip_viewer_chain、clip_owing。
/// 没有听者、查看链和主人就不用看 Mac。留着通知的 fd，下一回登记先叫醒，不能漏掉别的进程清空。
/// park 前已经 unpark 也会留下凭据。查板和等通知时都不拿初始化的锁。
fn keep_looking() {
    static WATCHER: OnceLock<Option<std::thread::Thread>> = OnceLock::new();
    let (Some(watched), Some(look), Some(emptied)) = (WATCHED.get(), LOOK.get(), EMPTIED.get()) else { return };
    let thread = WATCHER.get_or_init(|| {
        let ears = pasteboard::Ears::new();
        let started = std::thread::Builder::new().name("keainie-clipboard".into()).spawn(move || loop {
            while !watched() {
                std::thread::park();
            }
            let heard = match &ears {
                Some(ears) => ears.wait(LOOK_EVERY),
                None => {
                    std::thread::sleep(LOOK_EVERY);
                    None
                }
            };
            match heard {
                Some(Word::Emptied) => emptied(),
                _ => look(),
            }
        });
        match started {
            Ok(handle) => Some(handle.thread().clone()),
            Err(error) => {
                diagnostic!("底座：看着剪贴板的线程开不了，别的程序复制了东西，盯着剪贴板的窗口收不到通知：{error}");
                None
            }
        }
    });
    if let Some(thread) = thread {
        thread.unpark();
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 失败：写错误码、答 0
    fn clipboard_failed(&self, code: u32) -> Status {
        self.set_last_error(code);
        Status(0)
    }

    /// 参数里的窗口；0 是没给，不在的答 None。桌面窗口不在窗口表里，一样能当主人（`Window/clip_desktop`）
    fn clipboard_window(&self, hwnd: u64) -> Option<u32> {
        match hwnd as u32 {
            _ if hwnd == 0 => Some(0),
            DESKTOP => Some(DESKTOP),
            _ => self.windows.full(hwnd),
        }
    }

    /// 字自动带的语言（CF_LOCALE）
    fn clipboard_language() -> u32 {
        crate::nls::default_locale(true)
    }

    /// 把不要了的句柄交给 user32 放掉。只在 Windows 的线程上、不拿着锁时叫
    fn free_stale_handles(&self) {
        let stale = self.clipboard.board().rules.take_stale();
        for (format, handle) in stale {
            let block = crate::wine::free_cached_clipboard_data(format, handle);
            let _ = crate::callback::user_callback(crate::wine::CALLBACK_FREE_CACHED_CLIPBOARD_DATA, &block);
        }
    }

    /// 看一眼 Mac 的剪贴板：变过了就是别的程序放了新的，换成它的，告诉原来的主人和盯着的窗口。
    /// 正打开着的不看；别的底座程序打开着的，可能正放到一半，等它关上再看
    fn clipboard_sync(&self) {
        if self.clipboard.board().rules.is_closed() {
            self.look_at_mac(false);
        }
    }

    fn look_at_mac(&self, opening: bool) {
        let Some(count) = pasteboard::change_count() else { return };
        paste::discard_older_than(count);
        if self.clipboard.board().seen.is_settled(count) {
            return;
        }
        if !opening && crate::shared::shared().is_some_and(|shared| shared.clipboard_open_elsewhere()) {
            return;
        }
        let Some((mut count, mut kinds)) = pasteboard::contents() else { return };
        // Mac 的程序刚清空、还没放（它不认我们的「打开着」）：这时就给程序看，它会当剪贴板是空的。
        // 真清空了的只头一回看见时等
        let started = Instant::now();
        let is_new = |count: i64| self.clipboard.board().seen.count != Some(count);
        while opening && kinds.is_empty() && is_new(count) && started.elapsed() < LET_THEM_FINISH {
            std::thread::sleep(Duration::from_millis(1));
            let Some(again) = pasteboard::contents() else { return };
            (count, kinds) = again;
        }
        let (formats, by) = formats_of(&kinds);
        let sources: Vec<(u32, ReadAs)> =
            formats.into_iter().filter_map(|(format, from)| Some((self.format_number(format)?, from))).collect();
        let owner = {
            let mut board = self.clipboard.board();
            // 程序自己改到一半的不动，关上时照它的放
            if board.rules.is_changed() {
                return;
            }
            let first = board.seen.count.is_none();
            if !board.seen.is_news(count, kinds, Instant::now()) || first && sources.is_empty() {
                return;
            }
            let made = |from: &ReadAs| if let ReadAs::Made(from) = from { Some(*from) } else { None };
            let numbers: Vec<_> = sources.iter().map(|(format, from)| (*format, made(from))).collect();
            board.sources = sources;
            board.rules.replace(&numbers, (by == By::Mac).then(Self::clipboard_language));
            // 在这边放的上面加的，主人不变、不收 WM_DESTROYCLIPBOARD（`Window/clip_leave_add`）
            let owner = if by == By::OursOnTop { 0 } else { board.rules.lose_owner() };
            board.show_owner();
            owner
        };
        if owner != 0 {
            self.notify(owner, WM_DESTROYCLIPBOARD, 0, 0);
        }
        self.clipboard_changed();
    }

    /// 起名的格式换成这个进程里的号，没有就注册
    fn format_number(&self, format: Format) -> Option<u32> {
        match format {
            Format::Number(number) => Some(number).filter(|&n| n != 0),
            Format::Name(name) => {
                let atom = self.user_atoms.find(&name).or_else(|_| self.user_atoms.add(&name)).ok()?;
                Some(u32::from(atom))
            }
        }
    }

    /// RegisterClipboardFormatW 的号和剪贴板、OLE 共用同一张表。
    pub(super) fn named_format(&self, name: &str) -> Option<u32> {
        self.format_number(Format::name(name))
    }

    /// 一种格式在 Mac 的剪贴板上叫什么
    fn raw_kind(&self, format: u32) -> String {
        let name = u16::try_from(format).ok().filter(|&atom| atom >= base_nt::atom::FIRST_STRING);
        match name.and_then(|atom| self.user_atoms.basic(atom).ok()) {
            Some(basic) => RawName::Name(basic.name).to_type(),
            None => RawName::Number(format).to_type(),
        }
    }

    /// 内容换了：盯着的那一串的头一个收 WM_DRAWCLIPBOARD（wParam 是主人，`Window/clip_viewer_change`），
    /// 登记了的收投递的 WM_CLIPBOARDUPDATE（wParam 是有几种，`clip_listener_change`）
    fn clipboard_changed(&self) {
        let (viewer, owner, listeners, count) = {
            let board = self.clipboard.board();
            let rules = &board.rules;
            (rules.viewer(), rules.owner(), rules.listeners().to_vec(), rules.entries().len())
        };
        if viewer != 0 {
            self.notify(viewer, WM_DRAWCLIPBOARD, u64::from(owner), 0);
        }
        for listener in listeners {
            self.post(u64::from(listener), WM_CLIPBOARDUPDATE, count as u64, 0);
        }
    }

    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    fn clipboard_is_watched(&self) -> bool {
        let board = self.clipboard.board();
        board.rules.viewer() != 0 || !board.rules.listeners().is_empty() || board.rules.owner() != 0
    }

    /// 别的底座程序正在清空剪贴板、等着：主人是这里的窗口的，告诉它，做完放开。
    /// 那个程序已经不等了、关上了的（主人那时卡着），等看到新内容时再说（[`Calls::look_at_mac`]）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    fn emptied_elsewhere(&self) {
        let owner = self.clipboard.board().rules.owner();
        let waiting = crate::shared::shared().is_some_and(|shared| shared.clipboard_open_elsewhere());
        if owner == 0 || !waiting {
            return;
        }
        self.send_within(owner, WM_DESTROYCLIPBOARD, 0, PATIENCE);
        let mut board = self.clipboard.board();
        if board.rules.owner() == owner {
            board.rules.lose_owner();
        }
        board.show_owner();
    }

    /// 主人在别的底座程序里：告诉它、等它的窗口做完 WM_DESTROYCLIPBOARD（`Window/clip_child_serve` 的 exit=7：
    /// 清空的程序关上剪贴板以前，原来的主人已经收到了）
    fn tell_owner_elsewhere(&self) {
        let Some(shared) = crate::shared::shared() else { return };
        if !shared.clipboard_owned_elsewhere() {
            return;
        }
        pasteboard::say(Word::Emptied);
        let started = std::time::Instant::now();
        while shared.clipboard_owned_elsewhere() && started.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// `NtUserOpenClipboard(窗口, 没用的)`（文档「OpenClipboard」）：别的程序、别的窗口开着答 FALSE、错误码 5
    pub(super) fn open_clipboard(&self, a: &Arguments) -> Status {
        let Some(window) = self.clipboard_window(a.get(0)) else {
            return self.clipboard_failed(ERROR_INVALID_WINDOW_HANDLE);
        };
        let opened = {
            let mut board = self.clipboard.board();
            let was_closed = board.rules.is_closed();
            if was_closed && !crate::shared::shared().is_none_or(|shared| shared.open_clipboard()) {
                Err(ERROR_ACCESS_DENIED)
            } else {
                board.rules.open(window, Self::thread_id()).map(|()| was_closed)
            }
        };
        match opened {
            Ok(was_closed) => {
                // 别的底座程序这时改不了了，看到的就是要用的那一份
                if was_closed {
                    self.look_at_mac(true);
                }
                Status(1)
            }
            Err(code) => self.clipboard_failed(code),
        }
    }

    /// `NtUserCloseClipboard()`（文档「CloseClipboard」）。这一次打开里建的句柄留到下一次关：有的程序关上以后还接着用
    pub(super) fn close_clipboard(&self, _: &Arguments) -> Status {
        self.free_stale_handles();
        match self.finish_clipboard(Self::thread_id()) {
            Ok(()) => Status(1),
            Err(code) => self.clipboard_failed(code),
        }
    }

    /// `thread` 开着的关上：改过的放到 Mac 上，再告诉盯着的
    fn finish_clipboard(&self, thread: u64) -> Result<(), u32> {
        let changed = self.clipboard.board().rules.close(thread, Self::clipboard_language())?;
        self.after_clipboard_close(changed);
        Ok(())
    }

    /// 关上和销毁窗口共用收尾，放开表锁以后再发布和通知。
    fn after_clipboard_close(&self, changed: bool) {
        if changed {
            self.publish();
        }
        self.let_others_open();
        if changed {
            pasteboard::say(Word::Changed);
            self.clipboard_changed();
        }
    }

    /// 放好了，别的程序可以打开了；这个进程别的线程已经又打开了的，由它关的时候放开
    fn let_others_open(&self) {
        let board = self.clipboard.board();
        if let Some(shared) = crate::shared::shared().filter(|_| board.rules.is_closed()) {
            shared.close_clipboard();
        }
    }

    /// 没打开剪贴板时重放一遍（主人走了、问来了文件）：占着「打开着」放，别的底座程序不会看见放到一半的。
    /// 占不上、等的时候别的程序放了新的，不盖掉它。放了答 true
    fn publish_again(&self) -> bool {
        let started = Instant::now();
        let shared = crate::shared::shared();
        while self.clipboard.board().rules.is_closed() && !shared.is_none_or(|shared| shared.open_clipboard()) {
            if started.elapsed() > TURN {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let count = pasteboard::change_count();
        let ours = count.is_some() && self.clipboard.board().seen.count == count;
        if ours {
            self.publish();
        }
        self.let_others_open();
        if ours {
            pasteboard::say(Word::Changed);
        }
        ours
    }

    /// 等过头了的那封信主人答完了、不忙了：Mac 的程序那时拿到的是空的，重放一遍，它再来要就再问主人。
    /// 真 Windows 上主人不忙了以后再读，又收到一次 WM_RENDERFORMAT、拿得到（`Window/wh_clip_busy`）。剪贴板开着的下回再看
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    fn offer_again(&self) {
        let ours = {
            let mut board = self.clipboard.board();
            if !board.rules.is_closed() {
                return;
            }
            let Some(late) = board.late.take_if(|late| late.letter.is_over()) else { return };
            late.empty_on.is_some() && late.empty_on == board.seen.count
        };
        if ours {
            self.publish_again();
        }
    }

    /// 叫 `ask` 问主人 `owner` 要 `format`（不拿着锁）：它等过头了答那封信。上回等过头的主人还没答完的不问，马上算没给
    /// （真 Windows 2025：主人还忙着的时候再读，0 毫秒答空）；主人自己的线程来要的直接问得到。`mac`：是 Mac 的程序来要。答是不是等过头了
    fn ask_owner(&self, owner: u32, format: u32, mac: bool, ask: impl FnOnce() -> Option<Arc<Letter>>) -> bool {
        let own = self.windows.with(u64::from(owner), |w| w.thread) == Some(Self::thread_id());
        {
            let mut board = self.clipboard.board();
            let count = board.seen.count.filter(|_| mac);
            let busy = |late: &&mut Late| !own && late.letter.hwnd == owner && !late.letter.is_over();
            if let Some(late) = board.late.as_mut().filter(busy) {
                late.empty_on = count.or(late.empty_on);
                return false;
            }
            board.rules.ask(format);
        }
        let letter = ask();
        let mut board = self.clipboard.board();
        board.rules.asked(format);
        let Some(letter) = letter else { return false };
        let before = board.late.take().and_then(|late| late.empty_on);
        let empty_on = board.seen.count.filter(|_| mac).or(before);
        board.late = Some(Late { letter, empty_on });
        true
    }

    /// `NtUserEmptyClipboard()`（文档「EmptyClipboard」）：原来的主人先收 WM_DESTROYCLIPBOARD，自己清空自己的也收
    pub(super) fn empty_clipboard(&self, _: &Arguments) -> Status {
        let me = Self::thread_id();
        let pending = self.clipboard.board().rules.begin_empty(me);
        let done = pending.and_then(|(owner, id)| {
            if owner != 0 {
                self.send_within(owner, WM_DESTROYCLIPBOARD, 0, PATIENCE);
            } else {
                self.tell_owner_elsewhere();
            }
            self.clipboard.board().rules.finish_empty(me, id)
        });
        if self.clipboard.board().rules.owner() != 0 {
            keep_looking();
        }
        self.clipboard.board().show_owner();
        match done {
            Ok(()) => {
                self.free_stale_handles();
                Status(1)
            }
            Err(code) => self.clipboard_failed(code),
        }
    }

    /// `NtUserSetClipboardData(格式, 句柄, 参数)`（[`crate::wine::SET_CLIPBOARD_SIZE`]；文档「SetClipboardData」）
    pub(super) fn set_clipboard_data(&self, a: &Arguments) -> Status {
        /// 答一个状态，借来的 user32 用 RtlNtStatusToDosError 换成错误码：0xC001 开头的低 16 位就是错误码
        const WIN32: u32 = 0xC001_0000;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let (format, handle) = (a.get(0) as u32, a.get(1));
        let mut block = [0u8; crate::wine::SET_CLIPBOARD_SIZE];
        if !self.memory.read(a.get(2), &mut block) {
            return Status::ACCESS_VIOLATION;
        }
        let word = |at: usize| u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
        let long = |at: usize| u64::from(word(at)) | u64::from(word(at + 4)) << 32;
        if word(0x10) != 0 {
            let kept = self.clipboard.board().rules.keep_handle(format, word(0x14), handle);
            return if kept { Status::SUCCESS } else { Status::UNSUCCESSFUL };
        }
        let data = if handle == 0 {
            None
        } else {
            let (at, Ok(size)) = (long(0), usize::try_from(long(8))) else { return Status::INVALID_PARAMETER };
            let Some(data) = self.program_bytes(at, size) else { return Status::ACCESS_VIOLATION };
            Some(data)
        };
        let known = |format: u32| u16::try_from(format).is_ok_and(|atom| self.user_atoms.basic(atom).is_ok());
        // user32 换出来的 CF_DIBV5 和真 Windows 的差一段：补上，它建的那个句柄不要，照补好的另建
        let better = match &data {
            Some(data) if format == CF_DIBV5 && self.clipboard.board().rules.is_making(format) => {
                convert::with_masks_again(data).map(Arc::from)
            }
            _ => None,
        };
        self.free_stale_handles();
        let set = {
            let mut board = self.clipboard.board();
            if better.is_some() {
                board.rules.discard(format, handle);
                board.rules.set(format, better, 0, known)
            } else {
                board.rules.set(format, data, handle, known)
            }
        };
        if let Err(code) = set {
            return Status(WIN32 | code);
        }
        if handle != 0 {
            // `Window/clip_owner`：放成了错误码是 0，说好要了才给的不动
            self.set_last_error(0);
        }
        Status::SUCCESS
    }

    /// 程序内存里的一段；太长、读不到答 None
    pub(super) fn program_bytes(&self, at: u64, size: usize) -> Option<Arc<[u8]>> {
        if size == 0 {
            return Some(Arc::from([]));
        }
        if !self.memory.can_read(at, size) {
            return None;
        }
        // 一张 4K 的图有 32 MB：直接读进要留着的那一块，不多抄一遍
        let mut data: Arc<[u8]> = std::iter::repeat_n(0, size).collect();
        self.memory.read(at, Arc::get_mut(&mut data)?).then_some(data)
    }

    /// `NtUserGetClipboardData(格式, 参数)`（[`crate::wine::GET_CLIPBOARD_SIZE`]；文档「GetClipboardData」）：还没有内容的，
    /// 问主人要、叫 user32 换、到 Mac 上读，各试一次。没给的答 NULL、错误码 0（`Window/clip_later` 的 not_given），
    /// 主人一直不答的 1460（真 Windows 2025）
    pub(super) fn get_clipboard_data(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            self.not_done("NtUserGetClipboardData", 0, Some("借来的 win32u.dll 没核过"));
            return Status(0);
        }
        let (format, params) = (a.get(0) as u32, a.get(1));
        let me = Self::thread_id();
        let mut failure = 0;
        for tried in [false, true] {
            let step = match self.clipboard.board().rules.get(me, format) {
                Ok(step) => step,
                Err(code) => return self.clipboard_failed(code),
            };
            match step {
                Step::Ready(entry) => return self.hand_out(&entry, params),
                _ if tried => break,
                Step::Ask { owner } => {
                    let ask = || self.ask_within(owner, WM_RENDERFORMAT, u64::from(format), RENDER_PATIENCE);
                    if self.ask_owner(owner, format, false, ask) {
                        failure = send::ERROR_TIMEOUT;
                    }
                }
                Step::Make { from } => {
                    self.clipboard.board().rules.make(Some(format));
                    let block = crate::wine::render_synthesized_format(format, from);
                    let _ = crate::callback::user_callback(crate::wine::CALLBACK_RENDER_SYNTHESIZED_FORMAT, &block);
                    self.clipboard.board().rules.make(None);
                }
                Step::Fetch { serial } => self.fetch(format, serial),
            }
        }
        self.clipboard_failed(failure)
    }

    /// 有句柄的答句柄；没有的把字节交给 user32 去建
    fn hand_out(&self, entry: &Entry, params: u64) -> Status {
        let mut block = [0u8; crate::wine::GET_CLIPBOARD_SIZE];
        if !self.memory.read(params, &mut block) {
            return Status(0);
        }
        let long = |at: usize| u64::from_le_bytes(std::array::from_fn(|i| block[at + i]));
        let (at, room, only_data) = (long(0), long(8), block[0x1c..0x20] != [0; 4]);
        if entry.handle != 0 && !only_data {
            return wide(entry.handle);
        }
        let data = entry.data.as_deref().unwrap_or_default();
        self.memory.write(params + 0x18, &entry.serial.to_le_bytes());
        if data.len() as u64 > room {
            self.memory.write(params + 0x10, &(data.len() as u64).to_le_bytes());
            return Status(0);
        }
        if !data.is_empty() && !self.memory.write(at, data) {
            return Status(0);
        }
        self.memory.write(params + 8, &(data.len() as u64).to_le_bytes());
        self.memory.write(params + 0x10, &u64::MAX.to_le_bytes());
        wide(if only_data { at } else { 0 })
    }

    /// 到 Mac 的剪贴板上读一种。读的当口又换了新的，读到的不算
    fn fetch(&self, format: u32, serial: u32) {
        let (from, seen) = {
            let board = self.clipboard.board();
            (board.sources.iter().find(|(f, _)| *f == format).map(|(_, from)| from.clone()), board.seen.count)
        };
        let Some(from) = from else { return };
        let data = match seen.and_then(paste::at) {
            Some(paste) => paste.windows(&from, &self.drives),
            None => self.read_mac(&from),
        };
        let Some(data) = data else { return };
        if pasteboard::change_count() == seen {
            self.clipboard.board().rules.fetched(format, serial, data.into());
        }
    }

    fn read_mac(&self, from: &ReadAs) -> Option<Vec<u8>> {
        paste::Paste::one(from).windows(from, &self.drives)
    }

    /// 把剪贴板上的放到 Mac 的剪贴板上：放的几种原样，加上 Mac 的程序认的
    fn publish(&self) {
        // NSPasteboard 放数据时可以要求兑现，也可能连带让程序重写。跨回调不持锁。
        // 0 空闲，1 正在放，2 放完后再读一次最新的内容。
        let state = &self.clipboard.publishing;
        if state.swap(2, Ordering::AcqRel) != 0 {
            return;
        }
        loop {
            state.swap(1, Ordering::AcqRel);
            self.publish_once();
            if state.compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                break;
            }
        }
    }

    fn publish_once(&self) {
        // 没清空、往别的程序放的上面加：下面要整个重放，原来那几种先读过来
        let far: Vec<(u32, u32)> = {
            let board = self.clipboard.board();
            let far = board.rules.entries().iter().filter(|e| e.source == Source::Mac && e.data.is_none());
            far.map(|e| (e.format, e.serial)).collect()
        };
        for (format, serial) in far {
            self.fetch(format, serial);
        }
        paste::forget();
        let (entries, theirs) = {
            let board = self.clipboard.board();
            (board.rules.entries().to_vec(), board.rules.is_theirs())
        };
        let mut offers = raw_offers(&entries, |format| self.raw_kind(format));
        if theirs {
            offers.push(Offer { kind: RAW_ADDED.into(), data: Some(Arc::default()) });
        }
        let mut files = Vec::new();
        for kind in [pasteboard::HTML, pasteboard::RTF, pasteboard::TEXT, pasteboard::PNG, pasteboard::TIFF] {
            let Some(entry) = self.source_of(kind, &entries) else { continue };
            let late = entry.source == Source::Late;
            let data = entry.data.as_deref().and_then(|data| self.for_mac(kind, entry.format, data, &entries));
            if late || data.is_some() {
                offers.push(Offer { kind: kind.into(), data: data.map(Arc::from) });
            }
        }
        if let Some(data) = entries.iter().find(|e| e.format == CF_HDROP).and_then(|e| e.data.as_deref()) {
            files = self.mac_paths(data);
        }
        let state = Arc::clone(&self.clipboard);
        pasteboard::write(offers, files, move |count| {
            state.published.store(count, Ordering::Release);
        });
    }

    /// Mac 的一种从剪贴板上的哪一种换：程序放了的里头挑最合适的，没有答 None
    fn source_of<'e>(&self, kind: &str, entries: &'e [Entry]) -> Option<&'e Entry> {
        let named = |name: &str| {
            let name: Vec<u16> = name.encode_utf16().collect();
            self.user_atoms.find(&name).map(u32::from).unwrap_or(0)
        };
        let wanted = match kind {
            pasteboard::TEXT => vec![CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT],
            pasteboard::HTML => vec![named(HTML_FORMAT)],
            pasteboard::RTF => vec![named(RTF_FORMAT)],
            pasteboard::PNG => vec![named(PNG_FORMAT)],
            pasteboard::TIFF => vec![CF_DIBV5, CF_DIB, CF_BITMAP],
            _ => Vec::new(),
        };
        let real = |e: &&Entry| !matches!(e.source, Source::Made(_));
        wanted.into_iter().find_map(|format| entries.iter().filter(real).find(|e| e.format == format))
    }

    /// 换成 Mac 的一种；看不懂的答 None
    pub(super) fn for_mac(&self, kind: &str, format: u32, data: &[u8], entries: &[Entry]) -> Option<Vec<u8>> {
        let to_zero = |data: &[u8]| data.iter().position(|&b| b == 0).map_or(data.to_vec(), |end| data[..end].to_vec());
        match (kind, format) {
            (pasteboard::TEXT, CF_UNICODETEXT) => Some(convert::mac_text(data).into_bytes()),
            (pasteboard::TEXT, _) => {
                // 字是哪种代码页看 CF_LOCALE（文档「Standard Clipboard Formats」）
                let locale = entries.iter().find(|e| e.format == CF_LOCALE).and_then(|e| e.data.as_deref());
                let locale = locale.and_then(|d| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)));
                let page = convert::code_page(locale.unwrap_or_else(Self::clipboard_language), format == CF_OEMTEXT);
                self.code_page(page).map(|page| convert::mac_lines(&page.decode(&to_zero(data))).into_bytes())
            }
            (pasteboard::HTML, _) => Some(convert::mac_html(data).into_bytes()),
            (pasteboard::RTF, _) => convert::mac_rtf(data).map(<[u8]>::to_vec),
            (pasteboard::PNG, _) => Some(data.to_vec()),
            (pasteboard::TIFF, CF_BITMAP) => convert::from_bitmap(data).map(|picture| convert::to_tiff(&picture)),
            (pasteboard::TIFF, _) => convert::dib_to_tiff(data),
            _ => None,
        }
    }

    /// 运行时里的代码页表（[`crate::nls::CodePage`]）。只放了 CF_TEXT 的才要，不留着
    fn code_page(&self, page: u32) -> Option<crate::nls::CodePage> {
        let read = || {
            let name = crate::nls::file_name(11, page).ok()?;
            crate::nls::CodePage::parse(&std::fs::read(self.nls.get()?.join(name)).ok()?)
        };
        let found = read();
        if found.is_none() {
            self.not_done("剪贴板的字换给 Mac", page, Some("这种代码页，运行时里没有它的表"));
        }
        found
    }

    /// 文档「DROPFILES」。Windows 原样格式仍留着，换成文件网址时和反方向一样整批交。
    pub(super) fn mac_paths(&self, data: &[u8]) -> Vec<PathBuf> {
        let names = match convert::from_drop(data) {
            Some(Dropped::Wide(names)) => names,
            Some(Dropped::Ansi(names)) => {
                let page = self.code_page(convert::code_page(Self::clipboard_language(), false));
                let decode = |page: crate::nls::CodePage| {
                    names.iter().map(|name| page.decode(name).encode_utf16().collect()).collect()
                };
                page.map(decode).unwrap_or_default()
            }
            None => Vec::new(),
        };
        let find = |name: Vec<u16>| Some(crate::files::find(&self.drives, &dos_path(name)?).ok()?.path);
        names.into_iter().map(find).collect::<Option<_>>().unwrap_or_default()
    }

    /// 别的程序来要说好要了才给的一种：工作线程问主人的窗口，换成它要的
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    fn provide(&self, kind: &str) -> Option<Vec<u8>> {
        let entries = self.clipboard.board().rules.entries().to_vec();
        let raw = match RawName::from_type(kind) {
            Some(RawName::Number(number)) => Some(number),
            Some(RawName::Name(name)) => Some(u32::from(self.user_atoms.find(&name).ok()?)),
            Some(RawName::Made { .. }) => return None,
            None => None,
        };
        let format = match raw {
            Some(format) => format,
            None => self.source_of(kind, &entries)?.format,
        };
        let data = self.given(format, true, |owner| {
            self.send_for_pasteboard(owner, WM_RENDERFORMAT, u64::from(format), MAC_PATIENCE, RENDER_PATIENCE)
        })?;
        match raw {
            Some(_) => Some(data.to_vec()),
            None => self.for_mac(kind, format, &data, &entries),
        }
    }

    /// 剪贴板上的一种的内容，还没给的叫 `ask` 问主人（[`Calls::ask_owner`]）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    fn given(&self, format: u32, mac: bool, ask: impl FnOnce(u32) -> Option<Arc<Letter>>) -> Option<Arc<[u8]>> {
        let look = || self.clipboard.board().rules.look(format).ok();
        if let Step::Ask { owner } = look()? {
            self.ask_owner(owner, format, mac, || ask(owner));
        }
        match look()? {
            Step::Ready(entry) => entry.data,
            _ => None,
        }
    }

    /// 这个程序离开前台：文件说好要了才给的（OLE 都是这样放的），这时就问主人要，把文件放上去。
    /// Mac 的剪贴板上一个文件是一件东西，不问不知道有几个，没法说好要了才给。另开一条线程，叫的人（输入线程）不等
    pub(super) fn clipboard_give_files(&self) {
        let owed = |e: &Entry| e.format == CF_HDROP && e.source == Source::Late;
        if self.clipboard.board().rules.entries().iter().any(owed) {
            if let Some(give) = GIVE_FILES.get() {
                let _ = std::thread::Builder::new().name("keainie-clipboard-files".into()).spawn(give);
            }
        }
    }

    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    fn ask_for_files(&self) {
        let given = self.given(CF_HDROP, false, |owner| {
            self.ask_within(owner, WM_RENDERFORMAT, u64::from(CF_HDROP), RENDER_PATIENCE)
        });
        if given.is_some() {
            self.publish_again();
        }
    }

    /// 窗口要销毁了（[`Calls::destroy`]，跟着父窗口没的子窗口也算，[`Calls::send_destroy`]）：是主人的先收 WM_RENDERALLFORMATS，
    /// 没欠着的也收；还没给的就没了（`Window/clip_gone`、`clip_owing`、`clip_all_gone`、`clip_child_window`）
    pub(super) fn clipboard_owner_leaves(&self, hwnd: u32) {
        if self.clipboard.board().rules.owner() == hwnd {
            let _ = self.send(hwnd, WM_RENDERALLFORMATS, 0, 0);
            self.clipboard_owner_gone(hwnd);
        }
    }

    fn clipboard_owner_gone(&self, hwnd: u32) {
        let dropped = {
            let mut board = self.clipboard.board();
            if board.rules.owner() != hwnd {
                return;
            }
            let owed = board.rules.drop_owed();
            board.show_owner();
            owed
        };
        if dropped {
            self.publish_again();
            self.clipboard_changed();
        }
    }

    /// 窗口没了（[`Calls::forget_window`]）：它开着的关上，不再盯着，不再是主人
    pub(super) fn clipboard_window_gone(&self, hwnd: u32) {
        self.clipboard_owner_gone(hwnd);
        let closed = {
            let mut board = self.clipboard.board();
            let closed = board.rules.window_gone(hwnd, Self::clipboard_language());
            if closed == Some(true) {
                board.show_owner();
            }
            closed
        };
        if let Some(changed) = closed {
            self.after_clipboard_close(changed);
        }
    }

    /// 线程没了：它开着的关上（`Window/clip_open_none`）
    pub(super) fn clipboard_thread_gone(&self, thread: u64) {
        let opened = self.clipboard.board().rules.opened_by(thread);
        if opened {
            let _ = self.finish_clipboard(thread);
        }
    }

    /// 进程要走了：开着的替它关上，放的照样放到 Mac 上（`Window/clip_leave_*`）；说好要了才给、还没给的没了，不问主人
    /// （`clip_child_late`）。别的线程可能停在拿着锁的地方，拿不到就算了
    pub(super) fn clipboard_leave(&self) {
        if self.clipboard.publishing.load(Ordering::Acquire) != 0 {
            return;
        }
        let left = self.clipboard.board.try_lock().map(|mut board| board.rules.leave(Self::clipboard_language()));
        match left {
            Ok((true, _)) => {
                self.publish();
                self.let_others_open();
                pasteboard::say(Word::Changed);
            }
            Ok((false, true)) => {
                self.publish_again();
            }
            _ => {}
        }
    }

    /// `NtUserIsClipboardFormatAvailable(格式)`：不用打开
    pub(super) fn is_clipboard_format_available(&self, a: &Arguments) -> Status {
        self.clipboard_sync();
        Status(self.clipboard.board().rules.has(a.get(0) as u32).into())
    }

    /// `NtUserEnumClipboardFormats(上一种)`：完了答 0、错误码 0
    pub(super) fn enum_clipboard_formats(&self, a: &Arguments) -> Status {
        let next = self.clipboard.board().rules.next(Self::thread_id(), a.get(0) as u32);
        match next {
            Ok(0) => self.clipboard_failed(0),
            Ok(format) => Status(format),
            Err(code) => self.clipboard_failed(code),
        }
    }

    /// `NtUserCountClipboardFormats()`：不用打开
    pub(super) fn count_clipboard_formats(&self, _: &Arguments) -> Status {
        self.clipboard_sync();
        Status(self.clipboard.board().rules.entries().len() as u32)
    }

    /// `NtUserGetPriorityClipboardFormat(单子, 几个)`
    pub(super) fn priority_clipboard_format(&self, a: &Arguments) -> Status {
        self.clipboard_sync();
        let count = usize::try_from(a.get(1) as u32 as i32).unwrap_or(0);
        let mut wanted = Vec::new();
        for i in 0..count as u64 {
            let mut one = [0u8; 4];
            if !self.memory.read(a.get(0) + i * 4, &mut one) {
                break;
            }
            wanted.push(u32::from_le_bytes(one));
        }
        Status(self.clipboard.board().rules.first_of(&wanted) as u32)
    }

    /// `NtUserGetUpdatedClipboardFormats(放在哪, 放得下几个, 有几个)`（文档「GetUpdatedClipboardFormats」）：
    /// 放不下答 FALSE、错误码 122，有几个照样写（`Window/clip_unicode_ask` 的 small）
    pub(super) fn updated_clipboard_formats(&self, a: &Arguments) -> Status {
        self.clipboard_sync();
        let formats: Vec<u8> = {
            let board = self.clipboard.board();
            board.rules.entries().iter().flat_map(|e| e.format.to_le_bytes()).collect()
        };
        let count = formats.len() as u64 / 4;
        if !self.memory.write(a.get(2), &(count as u32).to_le_bytes()) {
            return self.clipboard_failed(ERROR_NOACCESS);
        }
        if count > u64::from(a.get(1) as u32) {
            return self.clipboard_failed(ERROR_INSUFFICIENT_BUFFER);
        }
        if !formats.is_empty() && !self.memory.write(a.get(0), &formats) {
            return self.clipboard_failed(ERROR_NOACCESS);
        }
        Status(1)
    }

    /// `NtUserGetClipboardOwner()`。主人在别的程序里的答 0：别的底座进程的窗口这里还没有
    pub(super) fn clipboard_owner(&self, _: &Arguments) -> Status {
        self.clipboard_sync();
        wide(self.clipboard.board().rules.owner().into())
    }

    /// `NtUserGetOpenClipboardWindow()`。同上，别的程序开着的答 0
    pub(super) fn open_clipboard_window(&self, _: &Arguments) -> Status {
        wide(self.clipboard.board().rules.open_window().into())
    }

    /// `NtUserGetClipboardSequenceNumber()`
    pub(super) fn clipboard_sequence_number(&self, _: &Arguments) -> Status {
        self.clipboard_sync();
        Status(self.clipboard.board().rules.sequence())
    }

    /// `NtUserGetClipboardViewer()`
    pub(super) fn clipboard_viewer(&self, _: &Arguments) -> Status {
        wide(self.clipboard.board().rules.viewer().into())
    }

    /// `NtUserSetClipboardViewer(窗口)`（文档「SetClipboardViewer」）：排到最前，马上收一次 WM_DRAWCLIPBOARD
    /// （`Window/clip_viewer_first`），登记了的也收一次（`clip_add_messages`）。答原来最前的
    pub(super) fn set_clipboard_viewer(&self, a: &Arguments) -> Status {
        // 桌面窗口：答 0，没换，错误码不动（`Window/clip_desktop` 的 viewer）
        if a.get(0) as u32 == DESKTOP {
            return Status(0);
        }
        let Some(window) = self.clipboard_window(a.get(0)) else {
            return self.clipboard_failed(ERROR_INVALID_WINDOW_HANDLE);
        };
        self.clipboard_sync();
        let before = self.clipboard.board().rules.set_viewer(window);
        self.clipboard_changed();
        keep_looking();
        wide(before.into())
    }

    /// `NtUserChangeClipboardChain(要走的, 它后面的)`（文档「ChangeClipboardChain」）：最前的走，后面的接上；不是最前的，
    /// 告诉最前的（WM_CHANGECBCHAIN），答它答的（`Window/clip_viewer_chain`）
    pub(super) fn change_clipboard_chain(&self, a: &Arguments) -> Status {
        let (Some(window), Some(next)) = (self.clipboard_window(a.get(0)), self.clipboard_window(a.get(1))) else {
            return self.clipboard_failed(ERROR_INVALID_WINDOW_HANDLE);
        };
        let first = {
            let mut board = self.clipboard.board();
            if board.rules.viewer() == window {
                board.rules.set_viewer(next);
                return Status(1);
            }
            board.rules.viewer()
        };
        if first == 0 {
            return Status(0);
        }
        let answer = self.send(first, WM_CHANGECBCHAIN, window.into(), next.into());
        Status(answer.is_some_and(|answer| answer != 0).into())
    }

    /// `NtUserAddClipboardFormatListener(窗口)`。桌面窗口真 Windows 答的是 5、错误码不动（`Window/clip_desktop` 的 listen、stop）
    pub(super) fn add_clipboard_listener(&self, a: &Arguments) -> Status {
        if a.get(0) as u32 == DESKTOP {
            return Status(ERROR_ACCESS_DENIED);
        }
        let Some(window) = self.windows.full(a.get(0)) else {
            return self.clipboard_failed(ERROR_INVALID_WINDOW_HANDLE);
        };
        self.clipboard_sync();
        let added = self.clipboard.board().rules.listen(window);
        match added {
            Ok(()) => {
                keep_looking();
                Status(1)
            }
            Err(code) => self.clipboard_failed(code),
        }
    }

    /// `NtUserRemoveClipboardFormatListener(窗口)`；桌面窗口的同上
    pub(super) fn remove_clipboard_listener(&self, a: &Arguments) -> Status {
        if a.get(0) as u32 == DESKTOP {
            return Status(ERROR_ACCESS_DENIED);
        }
        let Some(window) = self.windows.full(a.get(0)) else {
            return self.clipboard_failed(ERROR_INVALID_WINDOW_HANDLE);
        };
        let removed = self.clipboard.board().rules.stop_listening(window);
        match removed {
            Ok(()) => Status(1),
            Err(code) => self.clipboard_failed(code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(kinds: &[&str]) -> (Vec<(Format, ReadAs)>, By) {
        formats_of(&kinds.iter().map(|kind| kind.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn what_windows_programs_see_of_a_mac_clipboard() {
        // 浏览器里复制一段：照 Mac 上的次序，老名字的不重
        let (formats, by) =
            seen(&["public.html", "public.utf8-plain-text", "NSStringPboardType", "public.utf16-plain-text"]);
        assert_eq!(by, By::Mac);
        assert_eq!(
            formats,
            [(Format::name("HTML Format"), ReadAs::Html), (Format::Number(CF_UNICODETEXT), ReadAs::Text)]
        );
        // 截屏
        let (formats, _) = seen(&["public.png", "public.tiff"]);
        let png = || "public.png".to_string();
        assert_eq!(
            formats,
            [
                (Format::name("PNG"), ReadAs::Png),
                (Format::Number(CF_DIBV5), ReadAs::DibV5(png())),
                (Format::Number(CF_DIB), ReadAs::Dib(png()))
            ]
        );
        // 访达复制文件：只有文件
        let (formats, _) = seen(&["public.file-url", "public.utf8-plain-text", "public.tiff"]);
        assert_eq!(formats, [(Format::Number(CF_HDROP), ReadAs::Files)]);
        assert_eq!(seen(&["com.example.own"]), (vec![], By::Mac));
    }

    /// 问 Mac 的剪贴板要等 Mac 的主线程，主线程放完了要拿剪贴板的锁：一句里又拿锁又问 Mac 的，两边互相等，谁也不动
    /// （连着复制 200 遍的程序碰上过）
    #[test]
    fn the_lock_is_not_held_while_asking_the_mac() {
        let source = include_str!("clipboard.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        let asks = ["change_count(", "contents(", "data(", "text(", "files(", "write("]
            .map(|call| format!("pasteboard::{call}"));
        assert!(asks.iter().any(|ask| code.contains(ask)));
        for sentence in code.split([';', '{', '}']) {
            let both = sentence.contains(".board()") && asks.iter().any(|ask| sentence.contains(ask));
            assert!(!both, "先问 Mac，再拿锁：{sentence}");
        }
    }

    #[test]
    fn a_half_written_clipboard_is_counted_again() {
        let (mut seen, start) = (Seen::default(), Instant::now());
        let after = |ms: u64| start + Duration::from_millis(ms);
        let kinds = |kinds: &[&str]| kinds.iter().map(|kind| (*kind).to_owned()).collect::<Vec<_>>();
        // 清空了还没放、放了一种、又放了一种，都是第 7 回的
        assert!(!seen.is_settled(7) && seen.is_news(7, kinds(&[]), after(0)));
        assert!(!seen.is_settled(7) && seen.is_news(7, kinds(&["a"]), after(1)));
        assert!(seen.is_news(7, kinds(&["a", "b"]), after(400)));
        // 从最后一回变了的算起，过了一会儿还是这几种，就不再数了
        assert!(!seen.is_news(7, kinds(&["a", "b"]), after(800)) && !seen.is_settled(7));
        assert!(!seen.is_news(7, kinds(&["a", "b"]), after(1000)) && seen.is_settled(7));
        assert!(!seen.is_settled(8) && seen.is_news(8, kinds(&["a", "b"]), after(1001)));
        // 自己放的不用数；别的线程慢了一步、数到的是放到一半的，不算
        seen.is_ours(9);
        assert!(seen.is_settled(9) && !seen.is_news(9, kinds(&["a"]), after(1002)));
    }

    #[test]
    fn only_paths_windows_can_open_are_files() {
        let good = windows_can_open;
        assert!(good(r"d:\资料\"));
        for path in [r"1:\a", r"C:a", r"C:\\a", r"C:\a\\", r"C:\a\..\b", r"C:\.\b", r"C:\a/b"] {
            assert!(!good(path), "{path}");
        }
        assert!(good(r"C:\图 1%.txt") && good(r"Z:\a\b") && good(r"C:\"));
        assert!(!good(r"C:\b#?.txt") && !good(r"Z:\a:b") && !good("") && !good("a.txt") && !good("NUL"));
    }

    #[test]
    fn what_our_own_programs_put_is_taken_as_it_was() {
        let html = RawName::Name("HTML Format".encode_utf16().collect()).to_type();
        let text = RawName::Number(CF_TEXT).to_type();
        let (formats, by) = seen(&[&html, &text, "public.html", "public.utf8-plain-text"]);
        assert_eq!(by, By::Ours);
        assert_eq!(
            formats,
            [(Format::name("HTML Format"), ReadAs::Raw(html.clone())), (Format::Number(CF_TEXT), ReadAs::Raw(text))]
        );
        assert_eq!(seen(&[&html, RAW_ADDED]).1, By::OursOnTop);
        assert_eq!(seen(&[]), (vec![], By::Mac), "主人走了、什么都没留下");
    }

    /// `Window/clip_child_half`：主人给了字、欠着图就走了。别的程序看得见的几种，字换得出来，图拿不到
    #[test]
    fn what_was_given_can_still_be_changed_into_others() {
        let mut theirs = Clipboard::default();
        theirs.open(1, 1).unwrap();
        theirs.empty(1).unwrap();
        theirs.set(CF_TEXT, Some((*b"a").into()), 1, |_| true).unwrap();
        theirs.set(CF_DIB, None, 0, |_| true).unwrap();
        theirs.close(1, 0x409).unwrap();
        assert!(theirs.drop_owed());
        let offers = raw_offers(theirs.entries(), |format| RawName::Number(format).to_type());
        let kinds: Vec<String> = offers.into_iter().map(|offer| offer.kind).collect();
        let (formats, by) = formats_of(&kinds);
        assert_eq!(by, By::Ours);
        let formats = formats.into_iter().map(|(format, from)| match (format, from) {
            (Format::Number(format), ReadAs::Made(from)) => (format, Some(from)),
            (Format::Number(format), _) => (format, None),
            other => panic!("{other:?}"),
        });
        let mut mine = Clipboard::default();
        mine.replace(&formats.collect::<Vec<_>>(), None);
        let listed: Vec<u32> = mine.entries().iter().map(|e| e.format).collect();
        assert_eq!(listed, [CF_TEXT, CF_LOCALE, CF_OEMTEXT, CF_UNICODETEXT, CF_BITMAP, CF_DIBV5]);
        assert_eq!(mine.look(CF_UNICODETEXT), Ok(Step::Make { from: CF_TEXT }));
        assert_eq!(mine.look(CF_BITMAP), Ok(Step::Make { from: CF_DIB }));
        assert!(mine.look(CF_DIB).is_err());
    }
}

#[cfg(any(test, feature = "named-board"))]
pub(super) mod matrix;
