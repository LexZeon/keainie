// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的剪贴板（`NSPasteboard`）：看有哪些、读、写。都是 AppKit 公开的（`NSPasteboard.h`、`NSPasteboardItem.h`），在主线程上碰。
//! 图用 ImageIO 读（`CGImageSource.h`），也是公开的。
//!
//! - 用哪块板（[`board`]）：只有真的开着窗口、不是在测试时才用用户的那块（`generalPasteboard`）；别的时候都是自己起名的
//!   （`pasteboardWithName:`），一个 `KEAINIE_HOME` 一块：几个底座程序之间照样能复制粘贴，用户正复制着的东西不动。
//! - 看有哪些（[`contents`]）只问 `changeCount` 和 `types`，不读内容。按 Apple《AppKit updates》2025 年 4 月说明，
//!   系统可能弹窗问用户（NSPasteboardAccessBehavior）。内容等用户粘贴或程序真的要了才读（[`data`]、[`text`]、[`files`]）。
//! - 说好要了才给的（`NSPasteboardItemDataProvider`）：Mac 的程序来要时，[`provide`] 把实际兑现交给主线程。

use std::ffi::CString;
use std::path::PathBuf;

use base_nt::clipboard::convert;

use super::*;

/// 哪一块板
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Board {
    /// 用户的剪贴板
    General,
    /// 自己起名的
    Named(String),
}

/// 我们起的名字都这样开头：环境变量里写什么都碰不到用户的那块（它也有名字，`NSPasteboard.h` 的 NSPasteboardNameGeneral）
const OURS: &str = "org.keainie.";

/// 用哪一块。`quiet`：不开窗口、在测试；`name`：环境变量给了名字的用它；`home`：底座的文件夹（几个底座程序是不是一家的）
fn choose(quiet: bool, name: Option<String>, home: Option<&std::path::Path>) -> Board {
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        return Board::Named(if name.starts_with(OURS) { name } else { format!("{OURS}{name}") });
    }
    if !quiet {
        return Board::General;
    }
    Board::Named(format!("{OURS}base.{:016x}", home_number(home)))
}

/// 不开窗口、跑测试：这几个环境变量有一个有值就是（`KEAINIE_BASE_HEADLESS` 空的也算，和 [`headless`] 一样）
fn is_quiet(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    var("KEAINIE_BASE_HEADLESS").is_some()
        || ["KEAINIE_BASE_SHOW_ON", "KEAINIE_BASE_FAKE_INPUT", "KEAINIE_BASE_STAGE"]
            .iter()
            .any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// 底座的文件夹换成一个数（FNV-1a）：几个进程算出来要一样
fn home_number(home: Option<&std::path::Path>) -> u64 {
    let path = home.map(|h| h.as_os_str().as_encoded_bytes()).unwrap_or_default();
    path.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

fn this_home() -> u64 {
    static HOME: OnceLock<u64> = OnceLock::new();
    *HOME.get_or_init(|| home_number(crate::base_folder_from(|name| std::env::var_os(name)).as_deref()))
}

/// 这个进程用的那一块，头一回问时定。不开窗口、跑测试（[`is_quiet`]、单元测试）时不碰用户的；`KEAINIE_BASE_PASTEBOARD` 可以指定名字
pub fn board() -> &'static Board {
    static BOARD: OnceLock<Board> = OnceLock::new();
    BOARD.get_or_init(|| {
        let quiet = cfg!(test) || is_quiet(|name| std::env::var_os(name));
        let home = crate::base_folder_from(|name| std::env::var_os(name));
        choose(quiet, std::env::var(NAME_VARIABLE).ok(), home.as_deref())
    })
}

/// 开子进程时给它哪个环境变量，它才和这个进程用同一块；用户的那块不用给
pub fn for_child(board: &Board) -> Option<(&'static str, &str)> {
    match board {
        Board::General => None,
        Board::Named(name) => Some((NAME_VARIABLE, name)),
    }
}

const NAME_VARIABLE: &str = "KEAINIE_BASE_PASTEBOARD";

/// AppKit NSPasteboardItemDataProvider：读板本身就可能同步兑现。测试也必须交给主线程。
fn with_board<R: Send + 'static>(f: impl FnOnce(&'static Runtime, Id) -> R + Send + 'static) -> Option<R> {
    let board = board();
    let work = move |runtime: &'static Runtime| {
        // 安全：NSPasteboard 公开的类方法；板由 AppKit 持有
        unsafe {
            let class = class(runtime, c"NSPasteboard");
            let it = match board {
                Board::General => object(runtime, class, c"generalPasteboard"),
                Board::Named(name) => with_object(runtime, class, c"pasteboardWithName:", string(runtime, name)),
            };
            (!it.is_null()).then(|| f(runtime, it))
        }
    };
    on_main(work).flatten()
}

/// 一个 autorelease 的 NSString
///
/// 安全：同 [`send`]，在 autorelease pool 里
pub(super) unsafe fn string(runtime: &Runtime, text: &str) -> Id {
    let units: Vec<u16> = text.encode_utf16().collect();
    send::<extern "C" fn(Id, Id, *const u16, u64) -> Id>(runtime)(
        class(runtime, c"NSString"),
        sel(runtime, c"stringWithCharacters:length:"),
        units.as_ptr(),
        units.len() as u64,
    )
}

/// NSString 里的字；空指针答 None
///
/// 安全：同 [`send`]
pub(super) unsafe fn text_of(runtime: &Runtime, string: Id) -> Option<String> {
    if string.is_null() {
        return None;
    }
    // NSUTF8StringEncoding 是 4；dataUsingEncoding 不会像 UTF8String 那样停在中间的 0
    let data = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime)(string, sel(runtime, c"dataUsingEncoding:"), 4);
    bytes_of(runtime, data).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// NSData 里的字节；空指针答 None
///
/// 安全：同 [`send`]
pub(super) unsafe fn bytes_of(runtime: &Runtime, data: Id) -> Option<Vec<u8>> {
    if data.is_null() {
        return None;
    }
    let length = send::<extern "C" fn(Id, Id) -> u64>(runtime)(data, sel(runtime, c"length")) as usize;
    let bytes = send::<extern "C" fn(Id, Id) -> *const u8>(runtime)(data, sel(runtime, c"bytes"));
    if length == 0 || bytes.is_null() {
        return Some(Vec::new());
    }
    Some(std::slice::from_raw_parts(bytes, length).to_vec())
}

/// 一个 autorelease 的 NSData（拷一份）
///
/// 安全：同 [`string`]
pub(super) unsafe fn data_from(runtime: &Runtime, bytes: &[u8]) -> Id {
    send::<extern "C" fn(Id, Id, *const u8, u64) -> Id>(runtime)(
        class(runtime, c"NSData"),
        sel(runtime, c"dataWithBytes:length:"),
        bytes.as_ptr(),
        bytes.len() as u64,
    )
}

/// NSArray 里的一个个
///
/// 安全：同 [`send`]
pub(super) unsafe fn each(runtime: &Runtime, array: Id) -> Vec<Id> {
    if array.is_null() {
        return Vec::new();
    }
    let count = send::<extern "C" fn(Id, Id) -> u64>(runtime)(array, sel(runtime, c"count"));
    let at = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime);
    (0..count).map(|i| at(array, sel(runtime, c"objectAtIndex:"), i)).collect()
}

/// 板上现在是第几回的内容（`changeCount`，谁放了新东西都会变）。碰不了 AppKit 答 None
pub fn change_count() -> Option<i64> {
    with_board(|runtime, board| {
        // 安全：changeCount 是 NSInteger
        unsafe { send::<extern "C" fn(Id, Id) -> i64>(runtime)(board, sel(runtime, c"changeCount")) }
    })
}

/// 板上有哪些种（先放的在前）、是第几回的。只看种类，不读内容
pub fn contents() -> Option<(i64, Vec<String>)> {
    with_board(|runtime, board| {
        // 安全：types 答 NSString 的数组或者空
        unsafe {
            let count = send::<extern "C" fn(Id, Id) -> i64>(runtime)(board, sel(runtime, c"changeCount"));
            let types = each(runtime, object(runtime, board, c"types"));
            (count, types.into_iter().filter_map(|t| text_of(runtime, t)).collect())
        }
    })
}

/// 读一种的内容；没有、用户不让读的答 None。
///
/// 只有一件带着这一种的直接问那一件。问整块板的话，板上有好几件时 AppKit 要把带格式的字解开再拼，得用字体；这时别的线程头一回用
/// CoreText，AppKit 会抛异常，整个程序就没了（macOS 15 上见过一次）。好几件都带的才让它拼，不丢字
pub fn data(kind: &str) -> Option<Vec<u8>> {
    let kind = kind.to_string();
    // 安全：with_board 在板有效时调用。
    with_board(move |runtime, board| unsafe { read(runtime, board, &kind) })?
}

/// NSPasteboard.dataForType:，拖放板和剪贴板共用。安全：主线程，板仍有效。
pub(super) unsafe fn read(runtime: &Runtime, board: Id, kind: &str) -> Option<Vec<u8>> {
    let kind = string(runtime, kind);
    let has = send::<extern "C" fn(Id, Id, Id) -> u8>(runtime);
    let mut with = each(runtime, object(runtime, board, c"pasteboardItems"));
    with.retain(|&item| has(object(runtime, item, c"types"), sel(runtime, c"containsObject:"), kind) != 0);
    let whom = if let [only] = with[..] { only } else { board };
    bytes_of(runtime, with_object(runtime, whom, c"dataForType:", kind))
}

/// 读字（`stringForType:`，别的字的种类 AppKit 会换过来）
pub fn text() -> Option<String> {
    with_board(|runtime, board| {
        // 安全：stringForType: 答 NSString 或者空
        unsafe { text_of(runtime, with_object(runtime, board, c"stringForType:", string(runtime, TEXT))) }
    })?
}

/// 读文件列表：每件东西（NSPasteboardItem）的 `public.file-url`。访达给的可能是照文件号写的，换成照路径写的（`filePathURL`）
pub fn files() -> Vec<PathBuf> {
    with_board(|runtime, board| {
        // 安全：方法照 `NSPasteboard.h`、`NSPasteboardItem.h`、`NSURL.h`；都是 autorelease 的
        unsafe { dragged(runtime, board) }
    })
    .unwrap_or_default()
}

/// 文档「NSPasteboardTypeFileURL」：拖放、粘贴时整批收，不能默默少一件。
/// 安全：主线程上，board 是这次拖放给的板。
pub(super) unsafe fn dragged(runtime: &Runtime, board: Id) -> Vec<PathBuf> {
    items_with_paths(runtime, board).collect::<Option<Vec<_>>>().unwrap_or_default()
}

unsafe fn items_with_paths(runtime: &Runtime, board: Id) -> impl Iterator<Item = Option<PathBuf>> + '_ {
    let kind = string(runtime, FILE);
    let items = each(runtime, object(runtime, board, c"pasteboardItems"));
    let path = move |item: Id| {
        let url = with_object(runtime, item, c"stringForType:", kind);
        if url.is_null() {
            return None;
        }
        let url = with_object(runtime, class(runtime, c"NSURL"), c"URLWithString:", url);
        let url =
            if answer_bool(runtime, url, c"isFileURL") { object(runtime, url, c"filePathURL") } else { return None };
        (!url.is_null()).then(|| text_of(runtime, object(runtime, url, c"path"))).flatten()
    };

    items.into_iter().map(move |item| path(item).map(PathBuf::from))
}

/// Mac 上这几样叫什么（`NSPasteboard.h` 的 NSPasteboardType…，`UTCoreTypes.h`）
pub const TEXT: &str = "public.utf8-plain-text";
pub const HTML: &str = "public.html";
pub const RTF: &str = "public.rtf";
pub const TIFF: &str = "public.tiff";
pub const PNG: &str = "public.png";
pub const URL: &str = "public.url";
pub const FILE: &str = "public.file-url";

/// 放上去的一种：叫什么、内容；None 是要了才给（[`Provide`]）
#[derive(Clone)]
pub struct Offer {
    pub kind: String,
    pub data: Option<Arc<[u8]>>,
}

/// Mac 来要说好要了才给的一种：在主线程上叫，给不出答 None
pub type Provide = Box<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// 说好要了才给的找谁要（[`set_provide`]）
static PROVIDE: OnceLock<Provide> = OnceLock::new();

/// 底座起来时给一次
pub fn set_provide(provide: Provide) {
    let _ = PROVIDE.set(provide);
}

/// 清空，放上新的：`offers` 是同一件东西的几种写法，`files` 一个文件一件。都是空的就只清空。
/// 放好了在主线程上叫 `done`，给它这是第几回的：别的线程再问 [`change_count`] 问到新的时，`done` 一定做完了
pub fn write(offers: Vec<Offer>, files: Vec<PathBuf>, done: impl FnOnce(i64) + Send + 'static) -> Option<i64> {
    with_board(move |runtime, board| {
        // 安全：方法照 `NSPasteboard.h`、`NSPasteboardItem.h`；建的件交给数组，自己的那份放掉
        unsafe {
            // 清空就是新的一回，往里放不再变：别的程序插在中间又清了一次的，回数对不上，下次看就当别人放的
            let count = send::<extern "C" fn(Id, Id) -> i64>(runtime)(board, sel(runtime, c"clearContents"));
            let array = object(runtime, class(runtime, c"NSMutableArray"), c"array");
            let new_item = || {
                let item = object(runtime, class(runtime, c"NSPasteboardItem"), c"new");
                with_object(runtime, array, c"addObject:", item);
                object(runtime, item, c"release");
                item
            };
            let set = send::<extern "C" fn(Id, Id, Id, Id) -> u8>(runtime);
            // 类型名不合规矩的 AppKit 不收、答 NO：别的程序看不见这一种，要说出来
            let put = |item: Id, how: &CStr, what: Id, kind: Id, name: &str| {
                if set(item, sel(runtime, how), what, kind) == 0 {
                    diagnostic!("底座：Mac 的剪贴板不收「{name}」这一种，别的程序粘不到它");
                }
            };
            let mut first = None;
            if !offers.is_empty() {
                let item = new_item();
                first = Some(item);
                for offer in &offers {
                    let kind = string(runtime, &offer.kind);
                    match &offer.data {
                        Some(data) => put(item, c"setData:forType:", data_from(runtime, data), kind, &offer.kind),
                        None => {
                            let kinds = with_object(runtime, class(runtime, c"NSArray"), c"arrayWithObject:", kind);
                            if let Some(provider) = provider(runtime) {
                                put(item, c"setDataProvider:forTypes:", provider, kinds, &offer.kind);
                            }
                        }
                    }
                }
            }
            for file in &files {
                let url = with_object(
                    runtime,
                    class(runtime, c"NSURL"),
                    c"fileURLWithPath:",
                    string(runtime, &file.to_string_lossy()),
                );
                let url = if url.is_null() { url } else { object(runtime, url, c"absoluteString") };
                if !url.is_null() {
                    // 头一个文件和别的写法放在同一件里
                    let item = first.take().unwrap_or_else(new_item);
                    put(item, c"setString:forType:", url, string(runtime, FILE), FILE);
                }
            }
            let items = send::<extern "C" fn(Id, Id) -> u64>(runtime)(array, sel(runtime, c"count"));
            if items != 0 {
                let write = send::<extern "C" fn(Id, Id, Id) -> u8>(runtime);
                write(board, sel(runtime, c"writeObjects:"), array);
            }
            done(count);
            count
        }
    })
}

/// 我们的 `NSPasteboardItemDataProvider`，头一回要时建一个，一直留着
///
/// 安全：在主线程上
unsafe fn provider(runtime: &Runtime) -> Option<Id> {
    static PROVIDER: OnceLock<usize> = OnceLock::new();
    let made = *PROVIDER.get_or_init(|| {
        let ours = (runtime.allocate_class)(class(runtime, c"NSObject"), c"KeainieClipboardProvider".as_ptr(), 0);
        if ours.is_null() {
            return 0;
        }
        let provide_fn: extern "C" fn(Id, Id, Id, Id, Id) = provide;
        (runtime.add_method)(
            ours,
            sel(runtime, c"pasteboard:item:provideDataForType:"),
            provide_fn as *const c_void,
            c"v@:@@@".as_ptr(),
        );
        // 说一声我们照着这个协议做（`objc/runtime.h`）
        let find = |name: &CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
        let (get, add) = (find(c"objc_getProtocol"), find(c"class_addProtocol"));
        if !get.is_null() && !add.is_null() {
            let get = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char) -> Id>(get);
            let add = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> bool>(add);
            let protocol = get(c"NSPasteboardItemDataProvider".as_ptr());
            if !protocol.is_null() {
                add(ours, protocol);
            }
        }
        (runtime.register_class)(ours);
        object(runtime, object(runtime, ours, c"alloc"), c"init") as usize
    });
    (made != 0).then_some(made as Id)
}

/// AppKit「NSPasteboardItemDataProvider」：方法返回前须把数据填进 item。
/// 回调参数在返回前有效；等 WM_RENDERFORMAT 时板可能重写，另持一份。
extern "C" fn provide(_: Id, _: Id, _: Id, item: Id, kind: Id) {
    let (item, kind) = (item as usize, kind as usize);
    on_main(move |r| unsafe {
        let (item, kind) = (item as Id, kind as Id);
        for it in [item, kind] {
            object(r, it, c"retain");
        }
        if let Some(data) = text_of(r, kind).and_then(render) {
            send::<extern "C" fn(Id, Id, Id, Id) -> u8>(r)(
                item,
                sel(r, c"setData:forType:"),
                data_from(r, &data),
                kind,
            );
        }
        for it in [item, kind] {
            object(r, it, c"release");
        }
    });
}

// 文档「WM_RENDERFORMAT」：向主人要内容。Windows 的锁只在工作线程拿；主线程
// 等待期间仍能承接窗口、换板等请求。失去响应按真机 wh_clip_slow 的上限放弃。
fn render(name: String) -> Option<Vec<u8>> {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::{Duration, Instant};
    let ask = PROVIDE.get()?;
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("keainie-render".into())
        .spawn(move || {
            let _ = tx.send(ask(&name));
        })
        .ok()?;
    let until = Instant::now() + Duration::from_secs(31);
    loop {
        match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(data) => return data,
            Err(RecvTimeoutError::Timeout) if Instant::now() < until => crate::main_thread::serve_drag(),
            _ => return None,
        }
    }
}

/// 几个底座程序之间说一声（`notify.h`：不带内容，只有名字）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// 正在清空剪贴板，别的程序里原来的主人该知道了
    Emptied,
    /// 剪贴板换了内容
    Changed,
}

unsafe extern "C" {
    fn notify_post(name: *const c_char) -> u32;
    fn notify_register_file_descriptor(name: *const c_char, fd: *mut i32, flags: i32, token: *mut i32) -> u32;
}

/// 名字里带着底座的文件夹，不是一家的听不到
fn word_name(word: Word, home: u64) -> CString {
    let word = match word {
        Word::Emptied => "emptied",
        Word::Changed => "changed",
    };
    CString::new(format!("org.keainie.base.{home:016x}.clipboard-{word}")).unwrap_or_default()
}

/// 说一声；没人听着什么也不发生
pub fn say(word: Word) {
    // 安全：名字以 0 结尾
    unsafe { notify_post(word_name(word, this_home()).as_ptr()) };
}

/// 听着别的底座程序说的
pub struct Ears {
    fd: std::os::fd::OwnedFd,
    emptied: i32,
}

impl Ears {
    /// 从这时起说的都听得到
    pub fn new() -> Option<Ears> {
        const NOTIFY_REUSE: i32 = 1;
        let (mut fd, mut emptied, mut changed) = (-1, -1, -1);
        let register = |word, fd: &mut i32, flags, token: &mut i32| {
            // 安全：名字以 0 结尾，两个出口都是自己的；第二个和第一个用同一个 fd（`notify.h` 的 NOTIFY_REUSE）
            unsafe { notify_register_file_descriptor(word_name(word, this_home()).as_ptr(), fd, flags, token) == 0 }
        };
        if !register(Word::Emptied, &mut fd, 0, &mut emptied) {
            return None;
        }
        // 安全：刚登记出来的 fd，归我们
        let owned = unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) };
        register(Word::Changed, &mut fd, NOTIFY_REUSE, &mut changed);
        Some(Ears { fd: owned, emptied })
    }

    /// 最多等 `most`；听到一声就回来，没听到答 None
    pub fn wait(&self, most: std::time::Duration) -> Option<Word> {
        use std::os::fd::AsRawFd;
        let mut ready = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let mut token = [0u8; 4];
        // 安全：pollfd、token 是自己的；一声是 4 个字节、网络字节序的号（`notify.h`）
        let heard = unsafe {
            libc::poll(&mut ready, 1, most.as_millis() as i32) == 1
                && libc::read(ready.fd, token.as_mut_ptr().cast(), 4) == 4
        };
        heard.then(|| if i32::from_be_bytes(token) == self.emptied { Word::Emptied } else { Word::Changed })
    }
}

/// CoreFoundation 的对象，用完放一次
pub(super) struct Owned(pub(super) Id, unsafe extern "C" fn(Id));

impl Drop for Owned {
    fn drop(&mut self) {
        // 安全：Create、Copy 来的，只放这一次
        unsafe { (self.1)(self.0) }
    }
}

/// Create、Copy 来的收进来，空的是 None
pub(super) unsafe fn own(made: Id) -> Option<Owned> {
    let release = graphics()?.release;
    (!made.is_null()).then(|| Owned(made, release))
}

/// 一张图的 CGImageSource（`CGImageSource.h`），字节抄一份归它
pub(super) unsafe fn source(bytes: &[u8]) -> Option<Owned> {
    type MakeData = unsafe extern "C" fn(Id, *const u8, isize) -> Id;
    type MakeSource = unsafe extern "C" fn(Id, Id) -> Id;
    let io = c"/System/Library/Frameworks/ImageIO.framework/ImageIO";
    if libc::dlopen(io.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null() {
        return None;
    }
    let make_data = std::mem::transmute::<*mut c_void, MakeData>(find(c"CFDataCreate")?);
    let make_source = std::mem::transmute::<*mut c_void, MakeSource>(find(c"CGImageSourceCreateWithData")?);
    let data = own(make_data(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as isize))?;
    own(make_source(data.0, std::ptr::null_mut()))
}

pub(super) fn find(name: &CStr) -> Option<*mut c_void> {
    // 安全：名字以 0 结尾
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// 读一张图（PNG、TIFF、JPEG……，ImageIO 认得的都行，几页的取头一页），换成 sRGB、没乘过透明度的
pub fn picture(bytes: &[u8]) -> Option<convert::Picture> {
    decode(bytes, 1 << 28, |_| ())
}

/// ImageIO 的 CGImageDestination 可以直接从源图写出 PNG，保留透明通道和色彩配置。
/// 拖入已有 PNG 的交原字节；只有 TIFF 等格式时才要另存。
pub(crate) fn drag_picture(bytes: &[u8], png: bool) -> Option<(convert::Picture, Vec<u8>)> {
    let png = png && bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let mut encoded = None;
    // 两个 DIB、PNG、回调的副本同时在内存里，先限像素数。
    let image = decode(bytes, 32 << 20, |source| {
        if !png {
            // 安全：源图或摆正的图在 decode 返回前都有效。
            encoded = unsafe { encode(source, c"public.png") };
        }
    })?;
    Some((image, if png { bytes.to_vec() } else { encoded? }))
}

// Apple CGImageDestinationAddImageFromSource 保留原图的色彩配置。已经摆正的图用
// CGImageDestinationAddImage，只交摆好的像素，不再把原方向带给下一个读者。
enum ImageInput {
    Source(Id),
    Upright(Id),
}

unsafe fn encode(source: ImageInput, kind: &CStr) -> Option<Vec<u8>> {
    // Apple「CGImageDestinationCreateWithData」「CGImageDestinationAddImageFromSource」。
    // 使用 CoreFoundation，离线测图不装 AppKit。
    type New = unsafe extern "C" fn(Id, isize) -> Id;
    type Text = unsafe extern "C" fn(Id, *const c_char, u32) -> Id;
    type Make = unsafe extern "C" fn(Id, Id, usize, Id) -> Id;
    type Add = unsafe extern "C" fn(Id, Id, usize, Id);
    type End = unsafe extern "C" fn(Id) -> u8;
    type Size = unsafe extern "C" fn(Id) -> isize;
    type Ptr = unsafe extern "C" fn(Id) -> *const u8;
    let release = graphics()?.release;
    let own = |it: Id| (!it.is_null()).then_some(it).map(|p| Owned(p, release));
    let null = std::ptr::null_mut();
    let data = own(std::mem::transmute::<*mut c_void, New>(find(c"CFDataCreateMutable")?)(null, 0))?;
    let kind = own(std::mem::transmute::<*mut c_void, Text>(find(c"CFStringCreateWithCString")?)(
        null,
        kind.as_ptr(),
        0x08000100,
    ))?;
    let out = own(std::mem::transmute::<*mut c_void, Make>(find(c"CGImageDestinationCreateWithData")?)(
        data.0, kind.0, 1, null,
    ))?;
    match source {
        ImageInput::Source(raw) => {
            std::mem::transmute::<*mut c_void, Add>(find(c"CGImageDestinationAddImageFromSource")?)(
                out.0, raw, 0, null,
            );
        }
        ImageInput::Upright(image) => {
            type Write = unsafe extern "C" fn(Id, Id, Id);
            std::mem::transmute::<*mut c_void, Write>(find(c"CGImageDestinationAddImage")?)(out.0, image, null);
        }
    }
    if std::mem::transmute::<*mut c_void, End>(find(c"CGImageDestinationFinalize")?)(out.0) == 0 {
        return None;
    }
    let len = std::mem::transmute::<*mut c_void, Size>(find(c"CFDataGetLength")?)(data.0);
    let ptr = std::mem::transmute::<*mut c_void, Ptr>(find(c"CFDataGetBytePtr")?)(data.0);
    (len > 0 && !ptr.is_null()).then(|| std::slice::from_raw_parts(ptr, len as usize).to_vec())
}

// Apple CGImageDestinationAddImageFromSource。只取 PNG 时沿用拖图的像素上限，
// 不生成给 DIB 用的第二份像素。程序实际索取时才转换。
pub(crate) fn as_png(bytes: &[u8]) -> Option<Vec<u8>> {
    with_image(bytes, 32 << 20, |source, _, _, _| {
        // 安全：with_image 持有源图直到回调结束。
        unsafe { encode(source, c"public.png") }
    })
}

// Apple CGImageSourceCopyPropertiesAtIndex、kCGImagePropertyOrientation。
// 和取像素一样只问第 0 页。没有方向时照原图画。
// 安全：source 是 with_image 持有的 CGImageSource，属性字典活到读完数字。
pub(super) unsafe fn orientation(source: Id) -> Option<i32> {
    type Copy = unsafe extern "C" fn(Id, usize, Id) -> Id;
    type Get = unsafe extern "C" fn(Id, Id) -> Id;
    type TypeOf = unsafe extern "C" fn(Id) -> usize;
    type NumberType = unsafe extern "C" fn() -> usize;
    type Number = unsafe extern "C" fn(Id, isize, *mut i32) -> u8;
    let release = graphics()?.release;
    let copy = std::mem::transmute::<*mut c_void, Copy>(find(c"CGImageSourceCopyPropertiesAtIndex")?);
    let properties = copy(source, 0, std::ptr::null_mut());
    if properties.is_null() {
        return None;
    }
    let properties = Owned(properties, release);
    let key = *find(c"kCGImagePropertyOrientation")?.cast::<Id>();
    let value = std::mem::transmute::<*mut c_void, Get>(find(c"CFDictionaryGetValue")?)(properties.0, key);
    let type_of = std::mem::transmute::<*mut c_void, TypeOf>(find(c"CFGetTypeID")?);
    let number_type = std::mem::transmute::<*mut c_void, NumberType>(find(c"CFNumberGetTypeID")?);
    if value.is_null() || type_of(value) != number_type() {
        return None;
    }
    // CGImageProperties.h 指定为 CFNumber，按 kCFNumberSInt32Type 读。
    let mut tag = 0;
    let number = std::mem::transmute::<*mut c_void, Number>(find(c"CFNumberGetValue")?);
    (number(value, 3, &mut tag) != 0).then_some(tag)
}

// Apple CGImageSourceCreateThumbnailAtIndex。Always 从原图生成，不用相机内嵌的小图。
// WithTransform 处理旋转和镜像。最长边给原长，调用处再核对两边都没缩。
// 安全：source 在调用期间有效，字典用 CoreFoundation 的回调持有键和值。
pub(super) unsafe fn upright(source: Id, longest: usize) -> Option<Owned> {
    type Number = unsafe extern "C" fn(Id, isize, *const i64) -> Id;
    type Dict = unsafe extern "C" fn(Id, *const Id, *const Id, isize, Id, Id) -> Id;
    type Create = unsafe extern "C" fn(Id, usize, Id) -> Id;
    let release = graphics()?.release;
    let own = |it: Id| (!it.is_null()).then(|| Owned(it, release));
    let null = std::ptr::null_mut();
    let keys = [
        *find(c"kCGImageSourceCreateThumbnailFromImageAlways")?.cast::<Id>(),
        *find(c"kCGImageSourceCreateThumbnailWithTransform")?.cast::<Id>(),
        *find(c"kCGImageSourceThumbnailMaxPixelSize")?.cast::<Id>(),
    ];
    let yes = *find(c"kCFBooleanTrue")?.cast::<Id>();
    let number = std::mem::transmute::<*mut c_void, Number>(find(c"CFNumberCreate")?);
    let size = own(number(null, 4, &(longest as i64)))?; // kCFNumberSInt64Type
    let values = [yes, yes, size.0];
    let dict = std::mem::transmute::<*mut c_void, Dict>(find(c"CFDictionaryCreate")?);
    let options = own(dict(
        null,
        keys.as_ptr(),
        values.as_ptr(),
        3,
        find(c"kCFTypeDictionaryKeyCallBacks")?,
        find(c"kCFTypeDictionaryValueCallBacks")?,
    ))?;
    let create = std::mem::transmute::<*mut c_void, Create>(find(c"CGImageSourceCreateThumbnailAtIndex")?);
    own(create(source, 0, options.0))
}

fn with_image<T>(
    bytes: &[u8],
    limit: usize,
    read: impl FnOnce(ImageInput, Id, usize, usize) -> Option<T>,
) -> Option<T> {
    type ImageAt = unsafe extern "C" fn(Id, usize, Id) -> Id;
    type Size = unsafe extern "C" fn(Id) -> usize;
    // 安全：路径以 0 结尾；函数照 `CGImageSource.h`、`CGBitmapContext.h`、`CGContext.h` 的样子取，Create 来的用 Owned 放
    unsafe {
        let source = source(bytes)?;
        let image_at = std::mem::transmute::<*mut c_void, ImageAt>(find(c"CGImageSourceCreateImageAtIndex")?);
        let (width, height) = (find(c"CGImageGetWidth")?, find(c"CGImageGetHeight")?);
        let [width, height] = [width, height].map(|f| std::mem::transmute::<*mut c_void, Size>(f));
        let null = std::ptr::null_mut();
        let image = own(image_at(source.0, 0, null))?;
        let (w, h) = (width(image.0), height(image.0));
        w.checked_mul(h).filter(|&n| n > 0 && n <= limit)?;
        // Apple CGImagePropertyOrientation 的 5～8 交换宽高。DIB 里没有这项，
        // 先把像素摆正，拖图和粘贴时从同一张图给 DIB 和新生成的 PNG。
        let Some(tag @ 2..=8) = orientation(source.0) else {
            return read(ImageInput::Source(source.0), image.0, w, h);
        };
        drop(image);
        let image = upright(source.0, w.max(h))?;
        let (w, h) = if tag >= 5 { (h, w) } else { (w, h) };
        if (width(image.0), height(image.0)) != (w, h) {
            return None;
        }
        read(ImageInput::Upright(image.0), image.0, w, h)
    }
}

fn decode(bytes: &[u8], limit: usize, extra: impl FnOnce(ImageInput)) -> Option<convert::Picture> {
    type MakeContext = unsafe extern "C" fn(*mut c_void, usize, usize, usize, usize, Id, u32) -> Id;
    type Draw = unsafe extern "C" fn(Id, Rect, Id);
    // kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little（`CGImage.h`）：内存里 B、G、R、A
    const PREMULTIPLIED_FIRST_LITTLE: u32 = 2 | 2 << 12;
    let graphics = graphics()?;
    // 安全：with_image 持有图和源，宽高乘积已查过上限。绘图上下文在像素交出前释放。
    with_image(bytes, limit, |source, image, width, height| unsafe {
        let count = width * height;
        let own = |made: Id| (!made.is_null()).then(|| Owned(made, graphics.release));
        let make_context = std::mem::transmute::<*mut c_void, MakeContext>(find(c"CGBitmapContextCreate")?);
        let draw = std::mem::transmute::<*mut c_void, Draw>(find(c"CGContextDrawImage")?);
        extra(source);
        let mut pixels = vec![0u32; count];
        let context = own(make_context(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            graphics.space as Id,
            PREMULTIPLIED_FIRST_LITTLE,
        ))?;
        draw(context.0, Rect { x: 0.0, y: 0.0, width: width as f64, height: height as f64 }, image);
        drop(context);
        let mut clear = false;
        for pixel in &mut pixels {
            let alpha = *pixel >> 24;
            if alpha != 0xff {
                clear = true;
                let one = |shift: u32| {
                    ((*pixel >> shift & 0xff) * 0xff + alpha / 2).checked_div(alpha).unwrap_or(0).min(0xff) << shift
                };
                *pixel = alpha << 24 | one(16) | one(8) | one(0);
            }
        }
        Some(convert::Picture { width: width as u32, height: height as u32, pixels, alpha: clear })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用户的剪贴板只有真的开着窗口、不在测试时才碰
    #[test]
    fn only_a_real_window_uses_the_users_clipboard() {
        let (one, two) = (std::path::Path::new("/a/base"), std::path::Path::new("/b/base"));
        assert_eq!(choose(false, None, Some(one)), Board::General);
        assert_eq!(choose(false, Some(String::new()), Some(one)), Board::General);
        assert_eq!(choose(false, Some("org.keainie.x".into()), Some(one)), Board::Named("org.keainie.x".into()));
        let general = "Apple CFPasteboard general";
        assert_eq!(choose(true, Some(general.into()), Some(one)), Board::Named(format!("org.keainie.{general}")));
        let with = |set: &'static str, value: &'static str| is_quiet(|name| (name == set).then(|| value.into()));
        assert!(with("KEAINIE_BASE_HEADLESS", "1") && with("KEAINIE_BASE_HEADLESS", ""));
        assert!(
            with("KEAINIE_BASE_SHOW_ON", "1")
                && with("KEAINIE_BASE_FAKE_INPUT", "1")
                && with("KEAINIE_BASE_STAGE", "x")
        );
        assert!(!with("KEAINIE_BASE_SHOW_ON", "") && !with("KEAINIE_BASE_VERBOSE", "1"));
        let quiet = choose(true, None, Some(one));
        assert!(matches!(&quiet, Board::Named(name) if name.starts_with("org.keainie.base.")), "{quiet:?}");
        assert_eq!(quiet, choose(true, None, Some(one)), "同一个文件夹的几个进程要算出同一块");
        assert_ne!(quiet, choose(true, None, Some(two)));
        assert!(matches!(choose(true, None, None), Board::Named(_)));
        // 子进程的环境变量不一样了（自己的 FAKE_INPUT 不给它），照样是同一块
        let (variable, name) = for_child(&quiet).unwrap();
        assert_eq!((variable, choose(false, Some(name.into()), Some(two))), ("KEAINIE_BASE_PASTEBOARD", quiet.clone()));
        assert_eq!(for_child(&Board::General), None);
        // 单元测试自己也不碰
        assert!(matches!(board(), Board::Named(_)));
        // 源码里只有一处拿得到用户的那块，就在 Board::General 那一支
        let source = include_str!("pasteboard.rs");
        let uses = source.matches(&["c\"general", "Pasteboard\""].concat()).count();
        assert_eq!(uses, 1);
        assert!(source.contains(&["Board::General => object(runtime, class, c\"general", "Pasteboard\")"].concat()));
    }

    #[test]
    fn other_programs_hear_what_is_said() {
        let second = std::time::Duration::from_secs(5);
        let ears = Ears::new().expect("notifyd 一直在");
        say(Word::Emptied);
        assert_eq!(ears.wait(second), Some(Word::Emptied));
        say(Word::Changed);
        assert_eq!(ears.wait(second), Some(Word::Changed));
        assert_ne!(word_name(Word::Changed, 1), word_name(Word::Changed, 2));
    }

    // Apple「CGColorSpaceCopyICCData」和 TIFF 的 ICC Profile 标签 34675。
    // 在内存中造一张真的 Display P3 半透明图，不取用户的图或屏幕描述文件。
    fn p3() -> Option<Vec<u8>> {
        let g = graphics()?;
        // 安全：两个 Create/Copy 结果各还一次，字节在 CFData 有效时拷出。
        unsafe {
            type Make = unsafe extern "C" fn(Id) -> Id;
            type Len = unsafe extern "C" fn(Id) -> isize;
            type Data = unsafe extern "C" fn(Id) -> *const u8;
            let make = std::mem::transmute::<*mut c_void, Make>(find(c"CGColorSpaceCreateWithName")?);
            let copy = std::mem::transmute::<*mut c_void, Make>(find(c"CGColorSpaceCopyICCData")?);
            let own = |v: Id| (!v.is_null()).then(|| Owned(v, g.release));
            let space = own(make(*find(c"kCGColorSpaceDisplayP3")?.cast::<Id>()))?;
            let profile = own(copy(space.0))?;
            let len = std::mem::transmute::<*mut c_void, Len>(find(c"CFDataGetLength")?)(profile.0);
            let p = std::mem::transmute::<*mut c_void, Data>(find(c"CFDataGetBytePtr")?)(profile.0);
            (len > 0 && !p.is_null()).then(|| std::slice::from_raw_parts(p, len as usize).to_vec())
        }
    }

    #[test]
    fn p3_and_alpha_take_the_same_route() -> Result<(), &'static str> {
        let icc = p3().ok_or("缺 Display P3")?;
        let image = convert::Picture { width: 2, height: 1, alpha: true, pixels: vec![0xffce7848, 0x8050ab70] };
        let mut tiff = convert::to_tiff(&image);
        // to_tiff 的末两项是分辨率单位和透明度。省掉可选的单位，挪一格给色彩配置。
        let last = 10 + 13 * 12;
        let offset = tiff.len() as u32;
        tiff.copy_within(last..last + 12, last - 12);
        tiff[last..last + 2].copy_from_slice(&34675u16.to_le_bytes());
        tiff[last + 2..last + 4].copy_from_slice(&7u16.to_le_bytes());
        tiff[last + 4..last + 8].copy_from_slice(&(icc.len() as u32).to_le_bytes());
        tiff[last + 8..last + 12].copy_from_slice(&offset.to_le_bytes());
        tiff.extend(icc);
        let paste = picture(&tiff).ok_or("读不了 TIFF")?;
        let (drag, png) = drag_picture(&tiff, false).ok_or("写不了 PNG")?;
        assert_ne!(paste.pixels[0], image.pixels[0]);
        assert_eq!(paste.pixels[1] >> 24, 128);
        assert_eq!(drag, paste);
        let pasted_png = as_png(&tiff).ok_or("粘贴没写出 PNG")?;
        assert!(pasted_png.windows(4).any(|s| s == b"iCCP"));
        assert_eq!(picture(&pasted_png), Some(paste.clone()));
        assert_eq!(picture(&png), Some(paste));
        assert!(png.windows(4).any(|s| s == b"iCCP"));

        // TIFF 6.0 的方向 6。省掉默认的 PlanarConfiguration，转成一列。
        tiff.copy_within(10 + 6 * 12..10 + 11 * 12, 10 + 7 * 12);
        tiff[82..94].copy_from_slice(&[18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
        let (vertical, png) = drag_picture(&tiff, false).ok_or("竖图没换成 PNG")?;
        assert_eq!((vertical.width, vertical.height), (1, 2));
        assert_eq!(vertical.pixels, drag.pixels);
        assert!(png.windows(4).any(|s| s == b"iCCP"));
        assert_eq!(picture(&png), Some(vertical));
        Ok(())
    }

    // Exif 的 APP1 段含一个小端 TIFF 目录。用 ImageIO 在内存里做一幅左黑右白的
    // JPEG，尺寸取奇数，核对方向 8 逆时针 90 度后上白下黑，没有套用缩略图大小。
    #[test]
    fn photo_orientation_in_jpeg() -> Result<(), &'static str> {
        let pixels = (0..41 * 23).map(|i| if i % 41 < 20 { 0xff000000 } else { 0xffffffff }).collect();
        let tiff = convert::to_tiff(&convert::Picture { width: 41, height: 23, alpha: false, pixels });
        let jpeg = with_image(&tiff, 41 * 23, |_, image, _, _| {
            // 安全：image 在回调中有效。只写像素，方向由题目另附。
            unsafe { encode(ImageInput::Upright(image), c"public.jpeg") }
        })
        .ok_or("写不了 JPEG")?;
        assert!(jpeg.starts_with(b"\xff\xd8"));
        let app1 = b"\xff\xe1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0\0\0\0\0";
        let photo = [&jpeg[..2], app1, &jpeg[2..]].concat();
        assert!(with_image(&photo, 41 * 23 - 1, |_, _, _, _| Some(())).is_none());
        let pasted = picture(&photo).ok_or("读不了带方向的 JPEG")?;
        assert_eq!((pasted.width, pasted.height), (23, 41));
        assert!(pasted.pixels[11] & 255 > 240);
        assert!(pasted.pixels[40 * 23 + 11] & 255 < 16);
        let (dragged, png) = drag_picture(&photo, false).ok_or("拖入没出图")?;
        assert_eq!(dragged, pasted);
        assert_eq!(picture(&png), Some(pasted));
        Ok(())
    }

    #[test]
    fn our_tiff_is_read_by_the_system() {
        for alpha in [false, true] {
            let top = if alpha { 0 } else { 0xff00_0000 };
            let pixels = vec![0xffff_0000, 0xff00_ff00, top | 0x0000_00ff, 0xff12_3456, 0xffff_ffff, 0xff00_0000];
            let made = convert::Picture { width: 3, height: 2, pixels: pixels.clone(), alpha };
            let read = picture(&convert::to_tiff(&made)).unwrap();
            assert_eq!((read.width, read.height, read.alpha), (3, 2, alpha));
            let wanted: Vec<u32> = pixels.iter().map(|&p| if p >> 24 == 0 { 0 } else { p }).collect();
            assert_eq!(read.pixels, wanted);
        }
        assert_eq!(picture(b"not a picture"), None);
        assert_eq!(picture(b""), None);
    }
}
