// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的剪贴板（`NSPasteboard`）：看有哪些、读、写。都是 AppKit 公开的（`NSPasteboard.h`、`NSPasteboardItem.h`），在主线程上碰。
//! 图用 ImageIO 读（`CGImageSource.h`），也是公开的。
//!
//! - 用哪块板（[`board`]）：只有真的开着窗口、不是在测试时才用用户的那块（`generalPasteboard`）；别的时候都是自己起名的
//!   （`pasteboardWithName:`），一个 `KEAINIE_HOME` 一块：几个底座程序之间照样能复制粘贴，用户正复制着的东西不动。
//! - 看有哪些（[`contents`]）只问 `changeCount` 和 `types`，不读内容：macOS 15.4 起，不是用户按了粘贴就去读内容的，
//!   系统会弹窗问用户（`NSPasteboard.h` 的 NSPasteboardAccessBehavior）。内容等程序真的要了才读（[`data`]、[`text`]、[`files`]）。
//! - 说好要了才给的（`NSPasteboardItemDataProvider`）：Mac 的程序来要时，AppKit 在我们的主线程上叫 [`provide`]。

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

/// 在主线程上、一个 autorelease pool 里做；测试里没有主线程在等活，当场做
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
    #[cfg(test)]
    {
        // 正做着的事里又叫进来（要说好要了才给的时候）和真的主线程上一样当场做
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        thread_local!(static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        let outside = !INSIDE.replace(true);
        let _one = outside.then(|| ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        let runtime = runtime()?;
        // 安全：new 和 drain 配对
        unsafe {
            let pool = object(runtime, super::class(runtime, c"NSAutoreleasePool"), c"new");
            let answer = work(runtime);
            object(runtime, pool, c"drain");
            INSIDE.set(!outside);
            answer
        }
    }
    #[cfg(not(test))]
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
unsafe fn text_of(runtime: &Runtime, string: Id) -> Option<String> {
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
unsafe fn bytes_of(runtime: &Runtime, data: Id) -> Option<Vec<u8>> {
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
unsafe fn data_from(runtime: &Runtime, bytes: &[u8]) -> Id {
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
unsafe fn each(runtime: &Runtime, array: Id) -> Vec<Id> {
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
    with_board(move |runtime, board| {
        // 安全：方法照 `NSPasteboard.h`、`NSPasteboardItem.h`；dataForType: 答 NSData 或者空
        unsafe {
            let kind = string(runtime, &kind);
            let has = send::<extern "C" fn(Id, Id, Id) -> u8>(runtime);
            let mut with = each(runtime, object(runtime, board, c"pasteboardItems"));
            with.retain(|&item| has(object(runtime, item, c"types"), sel(runtime, c"containsObject:"), kind) != 0);
            let whom = if let [only] = with[..] { only } else { board };
            bytes_of(runtime, with_object(runtime, whom, c"dataForType:", kind))
        }
    })?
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
        unsafe { items_with_paths(runtime, board).flatten().collect() }
    })
    .unwrap_or_default()
}

/// 文档「NSPasteboardTypeFileURL」：拖进来时整批收，不能默默少一件。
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
pub const FILE: &str = "public.file-url";

/// 放上去的一种：叫什么、内容；None 是要了才给（[`Provide`]）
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
                    eprintln!("底座：Mac 的剪贴板不收「{name}」这一种，别的程序粘不到它");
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

/// `pasteboard:item:provideDataForType:`：Mac 来要说好要了才给的一种。等主人答的时候主线程照样做别的线程交来的事
/// （[`crate::main_thread::serve_while`]），里头可能正好有一次 [`write`]：板一清空，AppKit 就放掉正在要的这一件。
/// 所以自己先留一份，用完再放（没留的，主人那时又复制了一次就崩）
extern "C" fn provide(_provider: Id, _selector: Id, _board: Id, item: Id, kind: Id) {
    let Some(runtime) = runtime() else { return };
    // 安全：AppKit 在主线程上叫，给的是活着的 NSPasteboardItem、NSString；retain 和 release 配对
    unsafe {
        for it in [item, kind] {
            object(runtime, it, c"retain");
        }
        if let Some(name) = text_of(runtime, kind) {
            if let Some(data) = PROVIDE.get().and_then(|ask| ask(&name)) {
                // 这一件已经不在板上的答 NO，不要紧：那边再看就是新的
                send::<extern "C" fn(Id, Id, Id, Id) -> u8>(runtime)(
                    item,
                    sel(runtime, c"setData:forType:"),
                    data_from(runtime, &data),
                    kind,
                );
            }
        }
        for it in [item, kind] {
            object(runtime, it, c"release");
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
struct Owned(Id, unsafe extern "C" fn(Id));

impl Drop for Owned {
    fn drop(&mut self) {
        // 安全：Create、Copy 来的，只放这一次
        unsafe { (self.1)(self.0) }
    }
}

fn find(name: &CStr) -> Option<*mut c_void> {
    // 安全：名字以 0 结尾
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// 读一张图（PNG、TIFF、JPEG……，ImageIO 认得的都行，几页的取头一页），换成 sRGB、没乘过透明度的
pub fn picture(bytes: &[u8]) -> Option<convert::Picture> {
    type MakeData = unsafe extern "C" fn(Id, *const u8, isize) -> Id;
    type MakeSource = unsafe extern "C" fn(Id, Id) -> Id;
    type ImageAt = unsafe extern "C" fn(Id, usize, Id) -> Id;
    type Size = unsafe extern "C" fn(Id) -> usize;
    type MakeContext = unsafe extern "C" fn(*mut c_void, usize, usize, usize, usize, Id, u32) -> Id;
    type Draw = unsafe extern "C" fn(Id, Rect, Id);
    const MOST_PIXELS: usize = 1 << 28;
    // kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little（`CGImage.h`）：内存里 B、G、R、A
    const PREMULTIPLIED_FIRST_LITTLE: u32 = 2 | 2 << 12;
    let graphics = graphics()?;
    let io = c"/System/Library/Frameworks/ImageIO.framework/ImageIO";
    // 安全：路径以 0 结尾；函数照 `CGImageSource.h`、`CGBitmapContext.h`、`CGContext.h` 的样子取，Create 来的用 Owned 放
    unsafe {
        if libc::dlopen(io.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null() {
            return None;
        }
        let own = |made: Id| (!made.is_null()).then(|| Owned(made, graphics.release));
        let make_data = std::mem::transmute::<*mut c_void, MakeData>(find(c"CFDataCreate")?);
        let make_source = std::mem::transmute::<*mut c_void, MakeSource>(find(c"CGImageSourceCreateWithData")?);
        let image_at = std::mem::transmute::<*mut c_void, ImageAt>(find(c"CGImageSourceCreateImageAtIndex")?);
        let (width, height) = (find(c"CGImageGetWidth")?, find(c"CGImageGetHeight")?);
        let [width, height] = [width, height].map(|f| std::mem::transmute::<*mut c_void, Size>(f));
        let make_context = std::mem::transmute::<*mut c_void, MakeContext>(find(c"CGBitmapContextCreate")?);
        let draw = std::mem::transmute::<*mut c_void, Draw>(find(c"CGContextDrawImage")?);
        let null = std::ptr::null_mut();
        let data = own(make_data(null, bytes.as_ptr(), bytes.len() as isize))?;
        let source = own(make_source(data.0, null))?;
        let image = own(image_at(source.0, 0, null))?;
        let (width, height) = (width(image.0), height(image.0));
        let count = width.checked_mul(height).filter(|&n| n > 0 && n <= MOST_PIXELS)?;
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
        draw(context.0, Rect { x: 0.0, y: 0.0, width: width as f64, height: height as f64 }, image.0);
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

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

    /// 几条测试用同一块板，一条测试里挨个来
    #[test]
    fn what_is_written_is_read_back() {
        let before = change_count().expect("AppKit 装得上");
        let raw = convert::RawName::Name("My Format".encode_utf16().collect()).to_type();
        let offer = |kind: &str, data: &[u8]| Offer { kind: kind.into(), data: Some(data.into()) };
        set_provide(Box::new(|kind: &str| match kind {
            RTF => Some(b"{\\rtf1 later}".to_vec()),
            // 主人答的时候又复制了一次
            HTML => {
                write(vec![Offer { kind: TEXT.into(), data: Some(b"again"[..].into()) }], Vec::new(), |_| ());
                Some(b"too late".to_vec())
            }
            _ => None,
        }));
        let told = Arc::new(Mutex::new(0));
        let tell = Arc::clone(&told);
        let files = vec![PathBuf::from("/tmp/图 1%.txt"), PathBuf::from("/tmp/b#?.txt")];
        let offers = vec![
            offer(&raw, &[1, 0, 2]),
            offer(TEXT, "中文\n😀".as_bytes()),
            offer(HTML, b"<b>x</b>"),
            Offer { kind: RTF.into(), data: None },
        ];
        let count = write(offers, files.clone(), move |count| *tell.lock().unwrap() = count).unwrap();
        assert!(count > before);
        assert_eq!(*told.lock().unwrap(), count);
        let (now, kinds) = contents().unwrap();
        assert_eq!(now, count, "看不算改");
        let at = |kind: &str| kinds.iter().position(|k| k == kind).unwrap_or_else(|| panic!("没有 {kind}：{kinds:?}"));
        assert!(at(&raw) < at(TEXT) && at(TEXT) < at(HTML) && at(HTML) < at(RTF), "次序照放的：{kinds:?}");
        assert_eq!(data(&raw).unwrap(), [1, 0, 2]);
        assert_eq!(text().unwrap(), "中文\n😀");
        assert_eq!(data(RTF).unwrap(), b"{\\rtf1 later}");
        assert_eq!(super::files(), files);
        assert_eq!(data("org.keainie.nothing"), None);
        // 要的时候又换了一份：正在要的那一件没了，不能崩，板上是新的
        write(vec![Offer { kind: HTML.into(), data: None }], Vec::new(), |_| ());
        assert_eq!(data(HTML), None);
        assert_eq!(text().as_deref(), Some("again"));
        // 起名的格式叫什么都放得上去
        let longest = "中".repeat(255);
        for name in ["中文格式", "_x", "$x", "{0000010B}", " ", "-", "1a", &longest] {
            let kind = convert::RawName::Name(name.encode_utf16().collect()).to_type();
            write(vec![offer(&kind, b"x")], Vec::new(), |_| ());
            assert_eq!(contents().unwrap().1, std::slice::from_ref(&kind), "{name}");
            assert_eq!(data(&kind).as_deref(), Some(&b"x"[..]), "{name}");
        }
        // 清空
        let count = change_count().unwrap();
        let cleared = write(Vec::new(), Vec::new(), |_| ()).unwrap();
        assert!(cleared > count);
        assert_eq!(contents().unwrap(), (cleared, Vec::new()));
        assert_eq!(text(), None);
        assert!(super::files().is_empty());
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
